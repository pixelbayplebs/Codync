# Profiles (fork feature, draft)

Status: in progress. Decisions at the end.

## Progress

- **Built: shared bots** (`host/src/profiles/`). A host started with `CODYNC_SHARED=<folder>` writes its top-level
  bots to `<folder>/shared.db` on create, update and delete (`hub/bots.rs`) and applies the other profiles' changes
  every second through the same paths, so its clients get ordinary `bot` events under its own rev. Login, roster place,
  section and lead stay per profile. The bot's own folder is shared as `@own` and lives under each profile's data folder.
  A profile that joins bots already shared makes no lead of its own (`chat/lead.rs`). Checked with two sandbox hosts:
  create, rename and delete cross over, the shared rows settle (no ping-pong), and B's `/events` carries A's bot.
- Known gaps: direct `store.save_bot` writes outside `Hub` (project settings migration, recall) aren't shared until
  the bot is next edited. On a profile's first pass the shared copy wins over a local edit made while it was down.
- **Built: shared memory, files and settings.** `profiles::shared_or_data_dir()` puts bot memory, shared memory,
  skills and login-profile folders in the root folder. The kv keys in `profiles/shared_kv.rs` (`login-profiles`,
  `login-profile-default-names`, `skills`, `custom_icons_v1`) are read and written in `shared.db` (`store/mod.rs`
  `kv_get`/`kv_set`). Connectors and the vault stay per profile (their secrets are sealed per profile).
- **Built: a profile's own logins.** `profile.json` `logins` (`profiles/config.rs`); `login_profiles::settled` refuses
  another login with an error naming the profile (the phone, which lists every login, shows it), and a bot saved with
  none gets the profile's first unless `default` is listed. An adopted shared bot arrives without a login, so it runs
  on the receiving profile's.
- **Built: routines.** A routine stays in its profile (its state and scheduler live in one kv key, `routines.v1`, which
  two hosts would overwrite). The desktop routine editor's **Profile** field moves it: saved in the target profile,
  then deleted in the source.
- **Built: CLI.** `codync-host profile add|list|remove` (`profiles/cli.rs`): the root data folder is the first
  profile, the others live in `<root>/profiles/<slug>`; `--profile <name>` (read in `main()` before the runtime) sets
  `CODYNC_HOME` and `CODYNC_SHARED=<root>`, and `serve` takes the profile's port. `hello.profile` carries the
  profile; the computer name defaults to `<host> · <profile>`.
- **Built: desktop.** `main/profiles.ts` polls `<data>/profiles/*/profile.json` every 10 s and attaches each profile
  that answers as a loopback store (`HostSnapshot.profiles`, `AppModel.syncProfiles`), with its colour; the existing
  per-computer roster sections show them. Windows: `CalculateNativeWinOcclusion` is off (`main/index.ts`), the likely
  cause of the window that stops painting after Alt+Tab.
- Checked in a sandbox (two profiles from `profile add`, ports 19301/19302, `CODYNC_CLOUD=off`): bots both ways,
  login profiles shared, a foreign login refused, a profile's own login applied, no ping-pong, one lead; the desktop
  dev app shows both profiles and the routine editor's Profile field.
- Not done: a supervisor that starts every profile's host with the app (today each runs `serve --profile`), split
  chat panes, and moving the existing `~/.codync-work` setup into `~/.codync/profiles/work` (stop its host, move the
  folder, write its `profile.json` with port 19223, start it with `--profile Work`). The pre-commit hook needs
  `cargo-nextest` and, on Windows, `tools/sync-tree.py` instead of rsync. On Windows `CODYNC_HOME` must use
  backslashes: the login-profile `mklink` reads `C:/…` as switches.

## Goal

N profiles on one computer, any number. Each is reachable from the official iPhone app as a computer of its own,
shares bots, memory and configuration with the others, and keeps its own chats and work. Bots can't message across
profiles. One desktop window shows several profiles at once. This replaces the hand-made `~/.codync-work` setup
(start-work.ps1, tag-work.ps1, codync-url.ps1, the `login-profiles` symlink).

## The constraint that decides the design

The official iPhone app can't change. It sees one profile as one computer: its own `identity.json` (computer id),
relay connection, `devices` ACL, `account_owner`, push tickets, and its own monotonic `rev` that the phone's
`since` cursor follows. Each profile must look exactly like today's host on that side.

## Chosen shape: one host process per profile, plus a shared layer

Considered and rejected: one process holding N identities. `Hub` holds one identity, store, cloud, token and port
(`host/src/hub.rs:136-205`). `data_dir()` is a free function with about 40 callers. About 20 statics assume one data dir
(`crates/agent/src/setup.rs:17`, `mcp.rs:67`, `login_profiles.rs:147`…). That rewrite would touch hundreds of
upstream lines and conflict on every upstream merge.

What we do instead:

- **Layout.** `~/.codync` is the shared root: skills, `login-profiles/`, `shared-memory/`, `bots/<id>/bot-memory`,
  `agents/`, `registry.json`, `vault.key`, and a new `shared.db`. Each profile is
  `~/.codync/profiles/<name>/` (a full data dir for what belongs to the profile: `codync.db`, `identity.json`,
  `token`, logs, `worktrees/`, `threads/`, `background/`, `dev-servers/`) plus `profile.json` (`name`, `color`,
  `port`, agent → login profile).
- **Paths.** `service::data_dir()` stays the profile dir. A new `shared_dir()` is used by the dozen call sites
  that own shared files (`chat/memory/files.rs`, `market/mod.rs:188`, `login_profiles/account.rs`, `market/vault.rs`,
  `crates/agent` setup).
- **Bots.** A profile's `codync.db` keeps upstream's `bots` table unchanged, so upstream migrations still merge.
  `shared.db` holds `shared_bots(id, deleted, config, seq)`, for top-level bots only: no threads, no groups. Two hooks:
  - the store's bot-config write also writes `shared_bots`;
  - a watcher in each profile polls `shared.db` (`PRAGMA data_version`, about 1 s) and applies rows it hasn't seen
    through the normal `emit_bot` path. The phone gets an ordinary `bot` event with that profile's own rev.

  `session_id`, `read_rev`, the transcript (`entries`), threads, plans and work stay in the profile.
- **Memory.** The memory tables (`crates/memory/src/schema.rs`) move to `shared.db`, attached to each profile's
  connection. Unqualified table names resolve to the attached db when `main` lacks them, so the crate's queries
  stay as they are; only where its schema is created changes. Memory files are already in shared paths. The watcher also
  picks up `memory.rev` changes and emits a memory event.
- **Login.** `profile.json` maps agent → login profile. It replaces the bot's default login in that profile
  (`login_profiles.rs:384` `of_bot`), so one shared bot runs on the Work Claude account in Work and on the Personal
  one in Personal.
- **Isolation.** Each profile runs its own `team` MCP, its own `visible_bots` and its own groups, so cross-profile messages
  are impossible by construction. `codync-network` stays per profile.
- **Lifecycle.** `codync-host profile add|list|remove|rename` and `codync-host serve --profile <name>`. One
  supervisor (the installed service) starts one `serve` per profile, each on its own port. `computer_name` defaults to
  `<host> · <profile>` so phone headings differ.

## Desktop: one window, all profiles

The renderer already keys stores by computer id and groups the sidebar by computer
(`store/app-model.ts:46`, `store/computer-roster.ts`). Changes:

1. The main process reads `profiles/*/profile.json` and attaches every running profile as a loopback store (port + its
   `token`). Today it has exactly one `host.local` (`host-controller.ts:105`).
2. Sidebar sections are profiles, with the name and a colour.
3. **Split chat**: up to 2 to 4 chat panes side by side (`ChatSplitView`, `ChatWindow.tsx:227` holds one `app.selection`
   today), each with its own bot from any profile and a profile-coloured header.
4. One tray icon showing per-profile status, and one `codync://` handler for the single app instance, so codync-url.ps1
   goes away.

## Separate fix found on the way

The Work window stops painting after alt-tab: no new frames, stale viewport after resize, text selection still
works. Suspects: Chromium's native occlusion on Windows (`backgroundThrottling` is on, `CalculateNativeWinOcclusion`
is not disabled), or tag-work.ps1 poking the window every 2 s. Fix in `apps/desktop/src/main/index.ts`. Profiling: the
app honours `CODYNC_REMOTE_DEBUG=<port>` (`index.ts:59`).

Built: native occlusion is off on Windows (`index.ts`), background throttling is off for the chat window
only (`webPreferences(…, 'live')` in `main/headless.ts`; the island and the pairing window stay throttled), and the events stream applies queued lines in time-boxed drains (`HostClient.events`), so a
backlog after alt-tab re-renders once per drain instead of once per event (`store/event-backlog.test.ts`).

## Decisions (2026-12-11)

1. **Chats are per profile.**
2. **Logins are assigned to a profile.** `profile.json` lists the login profiles the profile may use. A bot's
   `loginProfile` is per profile: it is kept in the profile's `bots` row and never in `shared_bots`. A bot may pick only
   logins assigned to its profile. The host drops the others from the lists it sends (the phone reads them from the
   host, so the unchanged app shows only the allowed ones). A save naming another login is refused with an error the
   phone shows, as a backstop.
3. **Routines and workflows are shared, with a profile field.** Each definition names the profile it runs in, picked when
   it is made and changeable. Only that profile's host schedules it; the others list it as running elsewhere.
4. **One Codync account for all profiles** (pending the user's OK). Every profile is its own computer in that
   account, so the unchanged iPhone app lists them all at once, grouped by computer (`BotListView` headings), and
   each profile approves the phone once. Today Personal and Work sit in two different accounts, so moving Work means it
   leaves its account and joins Personal's (a claim, `docs/reference/remote-relay.md` §4). Agent sign-ins (Claude
   accounts) are unaffected: they stay per profile through point 2.

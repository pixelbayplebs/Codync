# Host watchdog

Three layers bring a stopped host back, from the inside out:

1. **The host's own watchdog** (`host/src/watchdog.rs`, [work](work.md#watchdog)): a host whose runtime stops answering
   for 5 minutes aborts, so its service starts a fresh one.
2. **The service**: launchd's `KeepAlive`, systemd's `Restart=always`, `codync-hostw` on Windows.
3. **The desktop app** (this page): restarts a host that stopped answering while nothing above brought it back (the
   Windows supervisor killed with its job object, a service that gave up, a crash loop the service throttled).

## Desktop app

`apps/desktop/src/main/host-controller.ts` already asks the host's `/health` every 5 seconds. Once the host has run
in this app session, each look also goes to the watchdog (`src/shared/host-watchdog.ts`, pure and tested;
`src/main/host-watchdog.ts` for its files and the processor samples):

- A host that answers resets everything.
- A host that doesn't answer is restarted (`HostController.install`: the service is set up again and started) once
  the computer has settled: at least 3 minutes since it started and the processors under 90% busy (six samples over
  30 seconds). Once the host has been down 10 minutes it restarts regardless, as a busy computer may stay busy.
- A restart after which the host doesn't answer within a minute counts as failed; the next waits 2, then 5, then
  15 minutes (and 15 after that) after the last.
- `watchdog.pause` in the host's data folder (`~/.codync`, or `CODYNC_HOME`) holds every restart. **Settings →
  Computers → Restart Codync when it stops** writes and removes it, so a script of the user's can do the same.
- `watchdog.busy` is there while a restart runs, and `watchdog.log` gets a line (`app:` first) for each restart, its
  outcome and each pause or resume from Settings.

Each instance of the app (a [profile](../plans/profiles.md) with its own port and `CODYNC_HOME`) watches only its own host.
The app can't watch itself: when the app is closed, nothing restarts it or its host but the service.

## Resume notice

After a host came back from a stop it didn't make itself, it can tell a bot, so a team's lead picks up the work that
was cut off (`host/src/resume_notice.rs`). Each start writes `host.running` in the data folder and a clean stop
removes it (the end of `serve`, or `codync-host stop` on Windows, whose `taskkill /F` gives the host no clean stop of
its own): a start that finds it follows a crash, the watchdog's abort, a kill or a power cut.

Off until a bot is picked: **Settings → Computers → After a restart, tell** (desktop), or the loopback API
`setResumeNotice {botId, text}` (`botId` null for off; `text` the notice in the user's words, up to 2000 characters,
`{computer}` and `{time}` filled in, null for the default). `resumeNotice` reads both. `setResumeNotice` is
[local only](../reference/remote-relay.md). Twenty seconds after such a start (`CODYNC_RESUME_NOTICE_SECS` for tests),
so the bots' sessions are back, the host sends the bot, as the user's message:

> [watchdog] Host *computer* restarted at *HH:mm* after it stopped unexpectedly. Check bot_status and BOARD, resume
> interrupted team tasks, and report briefly what you resumed.

Analytics: `resume_notice_sent` with `ok`.

## Retiring a scheduled-task watchdog

A watchdog of the user's own (such as a Windows scheduled task running a PowerShell script every two minutes, with a
tray icon) does the same job from outside. The desktop app's watchdog reads and writes the same `watchdog.pause`,
`watchdog.busy` and `watchdog.log`, so both can run side by side while the user tries it. To retire the scheduled
task, the user removes it themselves: Task Scheduler → the task → **Disable** (or **Delete**), or
`Unregister-ScheduledTask -TaskName "<name>"` in PowerShell, then quits its tray icon and removes it from startup.
Codync never touches a task or script it didn't install. What the app's watchdog doesn't do that such a script may: it
doesn't start a closed desktop app (the app is what runs it), and it watches one instance per running app rather than
every instance from one place.

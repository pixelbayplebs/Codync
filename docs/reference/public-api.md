# Public API (v1)

Programs on this computer (scripts, dashboards, other agents' tools) can read and change Codync through the host's
loopback API with an **API token** of their own, instead of the host's own token (`~/.codync/token`, which is this
computer's apps' and reaches everything). Code: `host/src/public_api/`, the HTTP check in `host/src/api/http.rs`
(`caller`), the per-call check and audit in `host/src/api/mod.rs` (`dispatch`).

## Calling it

`POST http://127.0.0.1:19222/api/<method>` with `Authorization: Bearer cdy_api_…` and a JSON body; the answer is JSON,
an error `{"error": "…"}` with 400 (refused or invalid), 401 (no such token), 403 (not this scope) or 404 (no such
method). Only from this computer: a request from any other address is refused whatever its token, as for the host's
own token. Phones and other computers use the E2E channel ([remote relay](remote-relay.md)), never API tokens.
There is no event stream (`/events`) in v1.

## Tokens

Made and revoked only on this computer: the desktop app (**Settings → Computers → API tokens**) or
`codync-host api-token create <name> --scope read|bots:write|admin`, `codync-host api-token list`,
`codync-host api-token revoke <id>`. The local methods behind them (`apiTokens`, `createApiToken {name, scope}`,
`revokeApiToken {id}`) are refused to devices and to API tokens. A token is printed once and kept only as its
sha256; at most 50. `apiTokens` lists each token (`id`, `name`, `scope`, `createdAt`, `lastUsedAt`) and the audit.

## Scopes and methods

Each scope reaches everything below it. A method not listed here is refused to every token (403).
v1 only ever gains methods; none is renamed or removed.

| Scope | Methods |
|---|---|
| `read` | `hello` (bots, settings), `history`, `botConversation`, `routines`, `routineSchedule`, `olderThreads`, `threadEntries`, `memory`, `workflows`, `usage` |
| `bots:write` | `createBot`, `updateBot`, `send`, `stop`, `newSession`, `markRead`, `startThread` (on its bot's own settings: no `setup`), `saveRoutine`, `setRoutineEnabled`, `deleteRoutine`, `runRoutine` |
| `admin` | `deleteBot`, `previewImport`, `importBots`, `exportBots`, `setComputerName`, `setThreadKeepDays`, `setAutoOrder`, `setBotThreadStatus`, `setAutoResend` |

Each method takes the body the apps send (the method's handler validates it as for them).

## What no token can change

A token of any scope, `admin` included, sets on a bot only `name`, `description`, `avatarColor`, `avatarShape`,
`pinned`, `hidden` (and, when creating one, `backend`, `cwd`, `projects`; `id` names the bot to update). Any other
field in `createBot` or `updateBot` (its mode and permissions, model and options, `reportsTo` and team lead, members,
MCP servers and connectors, computer use, agent command, login, fallbacks) refuses the whole call and names the field,
so a program a bot runs with a token can never widen its own or another bot's permissions. Tokens, access rules,
devices, MCP apps, approvals (`respondPermission`), screen and agent setup are never part of the API, so a token can't
mint a wider token or answer its own approval.

## Audit

Every call a token makes above `read` is recorded, newest first, the last 500 (`publicApi.audit` in the store,
returned by `apiTokens`): when, the token's id, the method, the body's field names (never their values) and whether
it went through. Analytics: `api_token_created` (`scope`) and `api_token_revoked`; calls are counted under the
method's own events as for the apps.

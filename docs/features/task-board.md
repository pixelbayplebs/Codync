# Task board

An optional board of cards per computer, off by default, in five columns: **Ideas → To do → In progress → Review →
Done**. The user adds cards from the desktop app and the terminal UI; bots add, move and comment on them with their
`chat` tools. A card linked to a thread or to a request between bots moves by itself as that work goes. With the
board off nothing changes: its methods are refused, its tools aren't listed and the apps show nothing new.

Clients: the desktop app (macOS, Linux, Windows) and the terminal UI. The iPhone and Android apps don't show the board;
they ignore its `hello` fields and `card` events (additive, [compatibility](../reference/compatibility.md)).

## Turning it on

- Desktop: Settings > Computers, the computer's **Task board** switch; with it on, **Check ideas in free time** below it.
  The rail then has a **Board** entry (`NavRail.tsx`, `views/board/`).
- Terminal UI: the palette (`^k`) rows **Task board**, **Check ideas in free time** and **Board** (the page).
- Host: `setTaskBoard` / `setTaskBoardIdeas` `{enabled}`, kept in the store (`taskBoard`, `taskBoardIdeas`), sent as
  events of those names and in `hello` (`taskBoard`, `taskBoardIdeas`; `hub/task_board.rs`). Both count as
  `setting_changed` (`task_board`, `task_board_ideas`). `setTaskBoardIdeas` is refused while the board is off.

## Cards

A card (`chat/board.rs`) has `id`, `title` (≤ 200 characters), `body`, `column` (`ideas`, `todo`, `inProgress`,
`review`, `done`), `order` (when it entered its column: a card goes to the bottom), the bot to work on it (`botId`),
the task it started (`taskId`, `taskStatus`), the request it follows (`delegationId`, `delegationStatus`), `comments`
(`{text, bot, at}`; no `bot`: the user's; at most 100, each up to 4 000 characters), `at` and `rev`. Every change stamps a rev and goes out as
`{"type":"card","rev","card"}`; the catch-up (`/events?since=`) replays them while the board is on. A deleted card goes
out once with `deleted: true` and is pruned after a week.

Methods (all refused while the board is off, with *The task board is off on this computer*): `boardCards`, `addCard`
`{title, body?, column?, botId?, delegationId?}` (default Ideas), `updateCard` `{id, title?, body?, botId?}`,
`moveCard` `{id, column}`, `commentCard` `{id, text}`, `deleteCard` `{id}`, `startCard` `{id, botId?}`
(`api/board.rs`).

- **A "fix X" comment**: the user's comment on a card in Review or Done sends it back to To do. A bot's comment moves
  nothing.
- **Start** gives the card's bot a thread on it (title, body and the user's comments as its brief) and links its task.
  A card whose thread still works can't be started again. Its Start is reserved under the board's lock, so two at once make one thread.

## Cards that move by themselves (`chat/board/moves.rs`)

The bot's task box saves (`work::tasks::change`) and a request's status saves (`team::track::save`) each move their
linked cards after the locks are released, off the caller's thread:

| Linked to | Status | Column |
| --- | --- | --- |
| a task | waiting, working, needs you | In progress |
| a task | done | Review |
| a task | failed, stopped | To do |
| a request | requested, failed | To do |
| a request | working, waiting | In progress |
| a request | answered | Review |

Each status is read under the board's lock as it is applied, so a late pass never puts an older one back. A card moves only when its linked status changed, so the user's own move holds until the work moves again.

## Bots' tools

While the board is on, each bot's `chat` server (in its own chat and its threads; not a group's or a plan thread's, `work::thread_may`) starts with `--board` and lists `add_card`,
`move_card`, `comment_card` and `list_cards` (`chat/board/tools.rs`); calls go through `chatCall` and act as the bot
(its threads' too). `add_card` takes `requestId` (what `message_bot` answered) to follow a request. A session started
before the board was turned on gets the tools on its next session.

## Ideas in free time (`chat/board/ideas.rs`)

With **Check ideas in free time** on, every 10 minutes (`CODYNC_BOARD_IDEAS_SECS` overrides it) each bot with no
running turn and no open task takes its top Ideas card assigned to it and starts it, with a brief to look into the idea
and report without changing anything yet. The card goes to In progress, then Review when the thread reports.

## Analytics

`board_card_changed` `{action: add|update|move|comment|delete, by: user|bot|task|delegation|ideas, column}` and
`board_card_started` `{by, outcome: started|failed}` ([analytics events](../reference/analytics-events.md)).

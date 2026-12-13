/**
 * The computer's task board (the host's `card` events, docs/features/task-board.md): cards in five columns that the
 * user and the bots add, and that move by themselves as the thread or request behind them goes.
 */
export type BoardColumn = 'ideas' | 'todo' | 'inProgress' | 'review' | 'done'

export const COLUMNS: readonly BoardColumn[] = ['ideas', 'todo', 'inProgress', 'review', 'done']

export const COLUMN_TITLES: Record<BoardColumn, string> = {
  ideas: 'Ideas', todo: 'To do', inProgress: 'In progress', review: 'Review', done: 'Done',
}

export interface CardComment {
  text: string
  /** The bot that wrote it; null: the user. */
  bot: string | null
  at: number
}

export interface Card {
  id: string
  title: string
  body: string
  column: BoardColumn
  /** Its place in its column: when it got there. */
  order: number
  botId?: string
  /** The thread's task that moves it (`startCard`). */
  taskId?: string
  taskStatus?: string
  delegationId?: string
  comments: CardComment[]
  at: number
  rev: number
  deleted?: boolean
}

/** The event's card, null when it can't be read (a column from a newer host included). */
export function parseCard(raw: unknown): Card | null {
  const c = raw as Record<string, unknown> | null | undefined
  if (!c || typeof c.id !== 'string' || typeof c.title !== 'string' || !COLUMNS.includes(c.column as BoardColumn)) return null
  const str = (v: unknown) => (typeof v === 'string' ? v : undefined)
  const comments = Array.isArray(c.comments) ? c.comments : []
  return {
    id: c.id, title: c.title, body: str(c.body) ?? '', column: c.column as BoardColumn,
    order: typeof c.order === 'number' ? c.order : 0,
    botId: str(c.botId), taskId: str(c.taskId), taskStatus: str(c.taskStatus), delegationId: str(c.delegationId),
    comments: comments.flatMap((m: Record<string, unknown>) =>
      typeof m?.text === 'string' ? [{ text: m.text, bot: str(m.bot) ?? null, at: typeof m.at === 'number' ? m.at : 0 }] : []),
    at: typeof c.at === 'number' ? c.at : 0, rev: typeof c.rev === 'number' ? c.rev : 0,
    deleted: c.deleted === true || undefined,
  }
}

/** `all` with `card` upserted by id: a deleted one leaves, an older rev than the one held changes nothing. */
export function withCard(all: Record<string, Card>, card: Card): Record<string, Card> {
  const held = all[card.id]
  if (held && held.rev > card.rev) return all
  const { [card.id]: _gone, ...rest } = all
  return card.deleted ? rest : { ...rest, [card.id]: card }
}

/** `all` read again from `snapshot` (`boardCards`), keeping what changed since the read: a rev past all of its.
 *  shortcut: a card deleted while the read was on its way comes back until the next read; tombstones if it matters. */
export function withSnapshot(all: Record<string, Card>, snapshot: Card[]): Record<string, Card> {
  const newest = Math.max(0, ...snapshot.map((c) => c.rev))
  const since = Object.fromEntries(Object.entries(all).filter(([, c]) => c.rev > newest))
  return snapshot.reduce(withCard, since)
}

/** Every column, in board order, with its cards in theirs. */
export function boardColumns(all: Record<string, Card>): { column: BoardColumn; cards: Card[] }[] {
  const cards = Object.values(all).sort((a, b) => a.order - b.order)
  return COLUMNS.map((column) => ({ column, cards: cards.filter((c) => c.column === column) }))
}

/** The column `step` (−1 left, 1 right) from `column`, null past the board's edge. */
export function nextColumn(column: BoardColumn, step: -1 | 1): BoardColumn | null {
  return COLUMNS[COLUMNS.indexOf(column) + step] ?? null
}

/** The host methods that change a card. */
export type BoardMethod = 'addCard' | 'updateCard' | 'moveCard' | 'commentCard' | 'deleteCard' | 'startCard'

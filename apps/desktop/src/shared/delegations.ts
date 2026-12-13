/**
 * Where each request between a computer's bots stands (the host's `delegation` events): a lead's thread lists the
 * parts it handed the bots that report to its bot (docs/features/bot-collaboration.md#delegation-down-the-team).
 */
export type DelegationStatus = 'requested' | 'working' | 'waiting' | 'answered' | 'failed'

const STATUSES: readonly string[] = ['requested', 'working', 'waiting', 'answered', 'failed'] satisfies DelegationStatus[]

export interface Delegation {
  id: string
  /** The sending bot's id. */
  from: string
  /** The asked bot's id. */
  to: string
  /** The sender's request thread that handed it down, if one did. */
  thread: string | null
  /** Null: a status from a newer host. */
  status: DelegationStatus | null
  at: number
  rev: number
}

/** The event's delegation, null when it can't be read. */
export function parseDelegation(raw: unknown): Delegation | null {
  const d = raw as Record<string, unknown> | null | undefined
  if (!d || typeof d.id !== 'string' || typeof d.from !== 'string' || typeof d.to !== 'string') return null
  const status = typeof d.status === 'string' && STATUSES.includes(d.status) ? (d.status as DelegationStatus) : null
  return {
    id: d.id, from: d.from, to: d.to, thread: typeof d.thread === 'string' ? d.thread : null, status,
    at: typeof d.at === 'number' ? d.at : 0, rev: typeof d.rev === 'number' ? d.rev : 0,
  }
}

/** The parts thread `thread` handed down, oldest first. */
export function handedDown(all: Record<string, Delegation>, thread: string): Delegation[] {
  return Object.values(all).filter((d) => d.thread === thread).sort((a, b) => a.at - b.at)
}

const WORDS: Record<DelegationStatus, string> = {
  requested: 'Requested', working: 'Working', waiting: 'Waiting for its team', answered: 'Answered', failed: 'Failed',
}

/** One part's line: the bot asked, and how it goes, translated by `tr`. */
export function delegationLine(d: Delegation, name: (id: string) => string, tr: (text: string) => string): string {
  return d.status ? `${name(d.to)}: ${tr(WORDS[d.status])}` : name(d.to)
}

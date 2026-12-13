/**
 * When the desktop app restarts a host that stopped answering ([host watchdog](../../../../docs/features/host-watchdog.md)):
 * once the computer has settled (3 minutes after it started, processors under 90% busy), or regardless once the host
 * has been down 10 minutes; a restart that didn't bring it back waits 2, then 5, then 15 minutes before the next.
 */

const MINUTE = 60_000
const SETTLE_AFTER_BOOT = 3 * MINUTE
const BUSY_PERCENT = 90
const DOWN_TOO_LONG = 10 * MINUTE
const BACKOFF = [2, 5, 15] as const

export type Look = { now: number; up: boolean; uptimeMs: number; cpuPercent: number; paused: boolean }
export type Verdict = 'fine' | 'paused' | 'wait' | 'restart'

/** The wait, in minutes, after the `fails`th restart in a row that didn't bring the host back. */
export function backoffMinutes(fails: number): number {
  return BACKOFF[Math.min(Math.max(fails, 1), BACKOFF.length) - 1]!
}

type CpuTimes = { times: { user: number; nice: number; sys: number; idle: number; irq: number } }

/** How busy the processors were between two `os.cpus()` samples, in percent. */
export function cpuBusyPercent(before: CpuTimes[], after: CpuTimes[]): number {
  let busy = 0
  let total = 0
  after.forEach((cpu, i) => {
    const was = before[i]?.times
    if (!was) return
    const all = (t: CpuTimes['times']) => t.user + t.nice + t.sys + t.idle + t.irq
    const spent = all(cpu.times) - all(was)
    total += spent
    busy += spent - (cpu.times.idle - was.idle)
  })
  return total > 0 ? Math.round((busy / total) * 100) : 0
}

/** The watchdog's memory of one host: since when it is down and how its restarts went. */
export class HostWatchdog {
  fails = 0
  private downSince: number | null = null
  private nextAt = 0

  look({ now, up, uptimeMs, cpuPercent, paused }: Look): Verdict {
    if (up) {
      this.fails = 0
      this.nextAt = 0
      this.downSince = null
      return 'fine'
    }
    this.downSince ??= now
    if (paused) return 'paused'
    if (now < this.nextAt) return 'wait'
    const unsettled = uptimeMs < SETTLE_AFTER_BOOT || cpuPercent > BUSY_PERCENT
    return unsettled && now - this.downSince < DOWN_TOO_LONG ? 'wait' : 'restart'
  }

  /** How the restart started at `now` went: back up, or the next one waits its turn. */
  restarted(now: number, ok: boolean) {
    if (ok) {
      this.fails = 0
      this.nextAt = 0
      this.downSince = null
      return
    }
    this.fails++
    this.nextAt = now + backoffMinutes(this.fails) * MINUTE
  }
}

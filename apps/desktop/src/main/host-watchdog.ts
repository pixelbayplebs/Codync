import { appendFile, rm, writeFile } from 'node:fs/promises'
import { existsSync } from 'node:fs'
import { cpus, uptime } from 'node:os'
import { join } from 'node:path'
import { cpuBusyPercent, type Look } from '../shared/host-watchdog'

/**
 * The files the host watchdog shares with the user's own tools in the host's data folder: `watchdog.pause` holds it,
 * `watchdog.busy` says a restart is under way, `watchdog.log` keeps what it did
 * ([host watchdog](../../../../docs/features/host-watchdog.md)).
 */
export class WatchdogFiles {
  constructor(private readonly dir: string) {}

  get paused() {
    return existsSync(join(this.dir, 'watchdog.pause'))
  }

  async setPaused(on: boolean) {
    const file = join(this.dir, 'watchdog.pause')
    if (on) await writeFile(file, '')
    else await rm(file, { force: true })
    await this.log(on ? 'paused from Settings' : 'resumed from Settings')
  }

  async busy(on: boolean) {
    const file = join(this.dir, 'watchdog.busy')
    if (on) await writeFile(file, '')
    else await rm(file, { force: true })
  }

  async log(line: string) {
    const at = new Date().toISOString().replace('T', ' ').slice(0, 19)
    try {
      await appendFile(join(this.dir, 'watchdog.log'), `${at} app: ${line}\n`)
    } catch (error) {
      console.warn('host watchdog: could not write its log', error)
    }
  }
}

/** How busy the processors are: six samples, five seconds apart. */
export async function cpuPercent(samples = 6, gapMs = 5000): Promise<number> {
  let total = 0
  for (let i = 0; i < samples; i++) {
    const before = cpus()
    await new Promise((resolve) => setTimeout(resolve, gapMs))
    total += cpuBusyPercent(before, cpus())
  }
  return Math.round(total / samples)
}

/** What the watchdog looks at now; the processors are sampled only for a host that is down. */
export async function lookNow(up: boolean, paused: boolean): Promise<Look> {
  const cpuNow = up || paused ? 0 : await cpuPercent()
  return { now: Date.now(), up, paused, uptimeMs: uptime() * 1000, cpuPercent: cpuNow }
}

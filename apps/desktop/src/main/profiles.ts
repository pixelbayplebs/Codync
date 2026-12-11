// Fork: the other profiles' hosts on this computer (`codync-host profile`, docs/plans/profiles.md). Each lives in
// `<data dir>/profiles/<slug>` with a `profile.json` naming its port; the ones that answer are attached as loopback
// computers beside the app's own host, so one window shows every profile.
import { EventEmitter } from 'node:events'
import { promises as fs } from 'node:fs'
import { join } from 'node:path'
import type { LocalHost } from '../shared/ipc'
import { dataDir, fetchHealth } from './host-controller'

const POLL_MS = 10_000

interface ProfileFile {
  name: string
  port: number
  color?: string
}

async function readProfile(dir: string): Promise<LocalHost | null> {
  try {
    const profile = JSON.parse(await fs.readFile(join(dir, 'profile.json'), 'utf8')) as ProfileFile
    const token = (await fs.readFile(join(dir, 'token'), 'utf8')).trim()
    const baseURL = `http://127.0.0.1:${profile.port}`
    const health = await fetchHealth(baseURL)
    return token && health?.computerId ? { computerId: health.computerId, baseURL, token, color: profile.color ?? null } : null
  } catch {
    // Not set up yet, or its host isn't running: it shows once it answers.
    return null
  }
}

/** The running profiles other than the app's own host, kept current. */
export class Profiles extends EventEmitter {
  hosts: LocalHost[] = []

  start() {
    void this.refresh()
    setInterval(() => void this.refresh(), POLL_MS).unref()
  }

  private async refresh() {
    const root = join(dataDir, 'profiles')
    const dirs = await fs.readdir(root).catch(() => [] as string[])
    const found = (await Promise.all(dirs.map((d) => readProfile(join(root, d))))).filter((h): h is LocalHost => !!h)
    const key = (hosts: LocalHost[]) => hosts.map((h) => `${h.computerId}@${h.baseURL}#${h.token}`).sort().join('|')
    if (key(found) === key(this.hosts)) return
    this.hosts = found
    this.emit('change')
  }
}

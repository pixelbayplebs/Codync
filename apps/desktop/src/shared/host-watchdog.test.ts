import assert from 'node:assert/strict'
import { test } from 'node:test'
import { HostWatchdog, backoffMinutes, cpuBusyPercent } from './host-watchdog.ts'

const minute = 60_000
const settled = { uptimeMs: 10 * minute, cpuPercent: 20, paused: false }

test('a host that stops answering is restarted once the computer is settled, and only then', () => {
  const dog = new HostWatchdog()
  assert.equal(dog.look({ now: 0, up: true, ...settled }), 'fine')
  assert.equal(dog.look({ now: minute, up: false, ...settled }), 'restart')
  const fresh = new HostWatchdog()
  assert.equal(fresh.look({ now: minute, up: false, ...settled, uptimeMs: 2 * minute }), 'wait', 'under 3 minutes after boot')
  assert.equal(fresh.look({ now: 2 * minute, up: false, ...settled, cpuPercent: 95 }), 'wait', 'a busy computer')
  assert.equal(fresh.look({ now: 12 * minute, up: false, ...settled, cpuPercent: 95 }), 'restart', 'down over 10 minutes: busy or not')
})

test('a pause holds every restart, and a host back up forgets the trouble', () => {
  const dog = new HostWatchdog()
  assert.equal(dog.look({ now: 0, up: false, ...settled, paused: true }), 'paused')
  assert.equal(dog.look({ now: minute, up: false, ...settled }), 'restart')
  dog.restarted(minute, false)
  assert.equal(dog.look({ now: 2 * minute, up: true, ...settled }), 'fine')
  assert.equal(dog.fails, 0)
  assert.equal(dog.look({ now: 3 * minute, up: false, ...settled }), 'restart', 'no backoff left from before')
})

test('failed restarts back off 2, 5, then 15 minutes', () => {
  assert.deepEqual([1, 2, 3, 4, 9].map(backoffMinutes), [2, 5, 15, 15, 15])
  const dog = new HostWatchdog()
  assert.equal(dog.look({ now: 0, up: false, ...settled }), 'restart')
  dog.restarted(0, false)
  assert.equal(dog.look({ now: minute, up: false, ...settled }), 'wait', 'the first backoff')
  assert.equal(dog.look({ now: 2 * minute, up: false, ...settled }), 'restart')
  dog.restarted(2 * minute, false)
  assert.equal(dog.look({ now: 6 * minute, up: false, ...settled }), 'wait')
  assert.equal(dog.look({ now: 7 * minute, up: false, ...settled }), 'restart')
  dog.restarted(7 * minute, true)
  assert.equal(dog.fails, 0, 'a restart that worked')
})

test('the busy share of the processors comes from the difference of two samples', () => {
  const cpu = (idle: number, user: number) => ({ times: { user, nice: 0, sys: 0, idle, irq: 0 } })
  assert.equal(cpuBusyPercent([cpu(100, 100), cpu(100, 100)], [cpu(110, 190), cpu(190, 110)]), 50)
  assert.equal(cpuBusyPercent([cpu(1, 1)], [cpu(1, 1)]), 0, 'no time went by')
})

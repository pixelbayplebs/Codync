import assert from 'node:assert/strict'
import ts from 'typescript'
import { existsSync, readFileSync } from 'node:fs'
import { registerHooks } from 'node:module'
import { test } from 'node:test'
import type { HostEvent } from '../client/host-client'

registerHooks({ resolve(specifier, context, nextResolve) {
  if (specifier.startsWith('@shared/')) return nextResolve(new URL(`../../shared/${specifier.slice(8)}.ts`, import.meta.url).href, context)
  if (specifier.startsWith('.') && context.parentURL && !/\.[a-z]+$/.test(specifier)) {
    const url = new URL(`${specifier}.ts`, context.parentURL)
    if (existsSync(url)) return nextResolve(url.href, context)
  }
  return nextResolve(specifier, context)
}, load(url, context, nextLoad) {
  if (url.endsWith('.ts')) return { format: 'module', shortCircuit: true, source: ts.transpileModule(readFileSync(new URL(url), 'utf8'), { compilerOptions: { target: ts.ScriptTarget.ESNext, module: ts.ModuleKind.ESNext } }).outputText }
  return nextLoad(url, context)
} })

const { drained, parseEvent } = await import('../client/host-client.ts')
const { Observable } = await import('../lib/observable.ts')

/** Counts the tasks (drains) it is called in: a task ends at the next microtask checkpoint. */
function taskCounter() {
  const counter = { tasks: 0, inTask: false, tick() {
    if (counter.inTask) return
    counter.tasks++
    counter.inTask = true
    queueMicrotask(() => { counter.inTask = false })
  } }
  return counter
}

/** A model that changes on every event, as the store does: its views re-render once per notification. */
class Counted extends Observable {
  seen: HostEvent[] = []
  drains = taskCounter()
  take(event: HostEvent) {
    this.drains.tick()
    this.seen.push(event)
    this.changed()
  }
}

/** 500 events: fewer than 50 drains, even on a loaded machine, is far from one re-render per event. */
const few = 50

/** A stream whose lines arrive the way a hidden window gets them back: one IPC message (task) each, all queued. */
function backlog(lines: string[]) {
  return (onData: (line: string) => void, onEnd: (error: null) => void) => {
    for (const line of lines) setImmediate(() => onData(line))
    setImmediate(() => onEnd(null))
    return () => {}
  }
}

test('a backlog of queued events re-renders once per drain, not once per event', async () => {
  const lines = Array.from({ length: 500 }, (_, i) => JSON.stringify({ type: 'entry', entry: { id: `e${i}`, botId: 'b', data: {} } }))
  const model = new Counted()
  let renders = 0
  let reported = 0
  model.subscribe(() => renders++)
  await new Promise<void>((resolve) => { drained(backlog(lines), (line) => model.take(parseEvent(line)!), () => resolve(), (size) => { reported = size }) })
  await new Promise((r) => setTimeout(r, 10))
  assert.equal(model.seen.length, 500, 'every event is still applied, in order')
  assert.deepEqual(model.seen.slice(0, 2).map((e) => (e.type === 'entry' ? e.entry.id : e.type)), ['e0', 'e1'])
  assert.equal(renders, model.drains.tasks, 'one re-render per drain')
  assert.ok(renders < few, `${renders} re-renders for one backlog`)
  assert.equal(reported, 500, 'the backlog is reported with its size')
})

test('a backlog that takes several drains is reported once', async () => {
  const lines = Array.from({ length: 300 }, () => '{}')
  const reports: number[] = []
  const drains = taskCounter()
  await new Promise<void>((resolve) => {
    drained(backlog(lines), () => {
      drains.tick()
      const now = performance.now()
      while (performance.now() - now < 0.2) { /* each event costs 0.2 ms: 60 ms in all, past the 12 ms budget */ }
    }, () => resolve(), (size) => reports.push(size))
  })
  assert.ok(drains.tasks > 1, `${drains.tasks} drains`)
  assert.deepEqual(reports, [300])
})

test('the events stream through the real transport re-renders once per drain for a backlog', async () => {
  const lines = Array.from({ length: 500 }, (_, i) => JSON.stringify({ type: 'entry', entry: { id: `e${i}`, botId: 'b', data: {} } }))
  const { HostClient, LoopbackTransport } = await import('../client/host-client.ts')
  const stream = backlog(lines)
  Object.assign(globalThis, { window: { codync: { host: { stream: (_url: string, _token: string, onData: (l: string) => void, onEnd: (e: null) => void) => stream(onData, onEnd) } } } })
  const model = new Counted()
  let renders = 0
  model.subscribe(() => renders++)
  try {
    await new Promise<void>((resolve) => { new HostClient(new LoopbackTransport('http://127.0.0.1:1', 't')).events(0, 'desktop', (e) => model.take(e), () => resolve()) })
    await new Promise((r) => setTimeout(r, 10))
  } finally {
    Reflect.deleteProperty(globalThis, 'window')
  }
  assert.equal(model.seen.length, 500)
  assert.equal(renders, model.drains.tasks, 'one re-render per drain')
  assert.ok(renders < few, `${renders} re-renders for one backlog`)
})

test('the end of the stream comes after its last event', async () => {
  const order: string[] = []
  await new Promise<void>((resolve) => { drained(backlog(['{}']), () => order.push('event'), () => { order.push('end'); resolve() }) })
  assert.deepEqual(order, ['event', 'end'])
})

test('an event that throws is dropped and reported, and the rest keep applying', async () => {
  const seen: string[] = []
  const thrown: unknown[] = []
  // The renderer's `reportError` fires the window `error` event main.tsx reports, as an uncaught throw did per line.
  Object.assign(globalThis, { reportError: (error: unknown) => thrown.push(error) })
  try {
    await new Promise<void>((resolve) => {
      drained(backlog(['a', 'bad', 'c']), (line) => { if (line === 'bad') throw new Error('bad event'); seen.push(line) }, () => resolve())
    })
  } finally {
    Reflect.deleteProperty(globalThis, 'reportError')
  }
  assert.deepEqual(seen, ['a', 'c'])
  assert.deepEqual(thrown.map((e) => (e as Error).message), ['bad event'])
})

test('a closed stream applies nothing more', async () => {
  const seen: string[] = []
  const close = drained(backlog(['a', 'b']), (line) => seen.push(line), () => seen.push('end'))
  close()
  await new Promise((r) => setTimeout(r, 10))
  assert.deepEqual(seen, [])
})

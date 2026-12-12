import assert from 'node:assert/strict'
import { test } from 'node:test'
import { RunSheet, wantsPrompt, type RunPrompt } from './run-prompt.ts'
import type { Graph, Node } from './workflow.ts'

function node(id: string, kind: Node['kind'], fields: Node['fields'] = {}): Node {
  return { id, kind, at: { x: 0, y: 0 }, locked: false, fields, schedule: null }
}

const graph = (trigger: string): Graph => ({
  nodes: [node('t', 'trigger', { trigger }), node('m', 'trigger', { trigger: 'manual' }), node('a', 'approval')],
  edges: [{ id: 't>a:text', from: 't', to: 'a', type: 'text', branch: null }],
  strokes: [],
})

function sheet(fail = false) {
  const started: [string | undefined, RunPrompt | undefined][] = []
  const model = new RunSheet(async (fromNodeId, prompt) => {
    if (fail) throw new Error('A run is already in progress')
    started.push([fromNodeId, prompt])
  })
  return { model, started }
}

test('only a run through a prompted trigger asks for a prompt', () => {
  assert.equal(wantsPrompt(graph('manualWithPrompt')), true)
  assert.equal(wantsPrompt(graph('manualWithPrompt'), 't'), true)
  assert.equal(wantsPrompt(graph('manualWithPrompt'), 'm'), false)
  assert.equal(wantsPrompt(graph('manualWithPrompt'), 'a'), false)
  assert.equal(wantsPrompt(graph('manual')), false)
})

test('a plain manual workflow runs at once', async () => {
  const { model, started } = sheet()
  await model.run(graph('manual'))
  assert.equal(model.asking, null)
  assert.deepEqual(started, [[undefined, undefined]])
})

test('a prompted workflow opens the sheet, and cancel starts nothing', async () => {
  const { model, started } = sheet()
  await model.run(graph('manualWithPrompt'), 't')
  assert.deepEqual(model.asking, { fromNodeId: 't' })
  assert.deepEqual(started, [])
  model.cancel()
  assert.equal(model.asking, null)
  assert.deepEqual(started, [])
})

test('submit uploads the files, then starts the run with the prompt', async () => {
  const { model, started } = sheet()
  await model.run(graph('manualWithPrompt'))
  const uploaded: string[] = []
  await model.submit('  Summarize the brief \n', [{ id: 'f1', name: 'brief.txt', data: new Uint8Array([1]) }], async (files) => {
    uploaded.push(...files.map((f) => f.name))
    return ['u1']
  })
  assert.deepEqual(uploaded, ['brief.txt'])
  assert.deepEqual(started, [[undefined, { text: 'Summarize the brief', attachments: ['u1'] }]])
  assert.equal(model.asking, null)
})

test('an empty prompt starts nothing and leaves the sheet open', async () => {
  const { model, started } = sheet()
  await model.run(graph('manualWithPrompt'))
  await assert.rejects(model.submit('   ', [], async () => []), /Write a prompt/)
  assert.deepEqual(started, [])
  assert.deepEqual(model.asking, { fromNodeId: undefined })
})

test('files alone are a prompt', async () => {
  const { model, started } = sheet()
  await model.run(graph('manualWithPrompt'))
  await model.submit('', [{ id: 'f1', name: 'shot.png', data: new Uint8Array([1]) }], async () => ['u1'])
  assert.deepEqual(started, [[undefined, { text: '', attachments: ['u1'] }]])
})

test('a refused run keeps the sheet open so the words stay', async () => {
  const { model } = sheet(true)
  await model.run(graph('manualWithPrompt'))
  await assert.rejects(model.submit('Go', [], async () => []), /already in progress/)
  assert.deepEqual(model.asking, { fromNodeId: undefined })
})

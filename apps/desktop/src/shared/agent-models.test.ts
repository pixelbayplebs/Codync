import assert from 'node:assert/strict'
import { test } from 'node:test'
import { effortLevel, effortSelection, modelMatches, type ModelOption } from './agent-models.ts'

const levels = (ids: string[]) => ids.map((id) => ({ id, name: id.toUpperCase() }))

test('the effort shows the chosen level, else the agent’s own, else the middle one', () => {
  const effort: ModelOption = { id: 'effort', name: 'Effort', values: levels(['low', 'medium', 'high']), default: 'medium' }
  assert.equal(effortLevel(effort, 'high'), 2)
  assert.equal(effortLevel(effort, undefined), 1)
  assert.equal(effortLevel(effort, 'xhigh'), 1)
  assert.equal(effortLevel({ ...effort, values: levels(['a', 'b', 'c', 'd', 'e']), default: 'max' }, undefined), 2)
})

test('picking the agent’s own effort removes the override', () => {
  const effort: ModelOption = { id: 'effort', name: 'Effort', values: levels(['low', 'medium', 'high']), default: 'medium' }
  assert.equal(effortSelection(effort, 'low'), 'low')
  assert.equal(effortSelection(effort, 'medium'), undefined)
  assert.equal(effortSelection({ ...effort, default: 'max' }, 'medium'), 'medium')
})

test("the model picker's search finds a model by its name, its id or its provider, in any case", () => {
  const sonnet = { id: 'anthropic/claude-sonnet-4-5', label: 'Sonnet 4.5' }
  assert.ok(modelMatches(sonnet, ''), 'nothing typed lists every model')
  assert.ok(modelMatches(sonnet, '  sonnet '), 'by name, typed with spaces around')
  assert.ok(modelMatches(sonnet, 'CLAUDE-SONNET'), 'by id, in another case')
  assert.ok(modelMatches(sonnet, 'Anthropic'), 'by provider')
  assert.ok(!modelMatches(sonnet, 'gpt'), 'another model')
})

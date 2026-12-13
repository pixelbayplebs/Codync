import assert from 'node:assert/strict'
import { test } from 'node:test'
import { apiScopes, readApiTokens, tokenDetail } from './api-tokens.ts'

test('the token list reads every token and leaves out rows it cannot read', () => {
  const read = readApiTokens({ tokens: [{ id: 't1', name: 'Grafana', scope: 'read', createdAt: 1, lastUsedAt: null }, { id: 't2', scope: 'admin' }, { id: 't3', name: 'X', scope: 'root' }] })
  assert.deepEqual(read, [{ id: 't1', name: 'Grafana', scope: 'read', createdAt: 1, lastUsedAt: null }])
  assert.deepEqual(readApiTokens(null), [])
})

test('each scope has a label, lowest first, and a row says its scope and when it was last used', () => {
  assert.deepEqual(apiScopes.map((s) => s.id), ['read', 'bots:write', 'admin'])
  const tr = (s: string) => s
  assert.equal(tokenDetail({ id: 't', name: 'n', scope: 'bots:write', createdAt: 1, lastUsedAt: null }, tr), 'Edit bots · Never used')
})

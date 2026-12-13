import assert from 'node:assert/strict'
import { test } from 'node:test'
import { delegationLine, handedDown, parseDelegation, type Delegation } from './delegations.ts'

const part = (id: string, change: Partial<Delegation> = {}): Delegation =>
  ({ id, from: 'lead', to: 'dev', thread: 'thread-1', status: 'working', at: 1, rev: 1, ...change })

test('a delegation reads from its event, and one this app cannot read is left out', () => {
  assert.deepEqual(parseDelegation({ id: 'r1', from: 'a', to: 'b', thread: 't', status: 'waiting', at: 5, rev: 9 }), part('r1', { from: 'a', to: 'b', thread: 't', status: 'waiting', at: 5, rev: 9 }))
  assert.equal(parseDelegation({ id: 'r1', from: 'a', to: 'b', status: 'later' })?.status, null, 'a status from a newer host')
  assert.equal(parseDelegation({ from: 'a' }), null)
  assert.equal(parseDelegation({ id: 'r1', from: 'a', to: 'b', status: 'working' })?.thread, null)
})

test("a lead's thread lists the parts it handed down, oldest first, each with its bot and how it goes", () => {
  const all = { r2: part('r2', { at: 2, status: 'answered' }), r1: part('r1', { at: 1, to: 'qa' }), other: part('other', { thread: 'thread-2' }) }
  assert.deepEqual(handedDown(all, 'thread-1').map((d) => d.id), ['r1', 'r2'])
  assert.deepEqual(handedDown(all, 'thread-9'), [])
  const names: Record<string, string> = { qa: 'QA', dev: 'Dev' }
  const name = (id: string) => names[id] ?? id
  assert.equal(delegationLine(part('r1', { to: 'qa' }), name, (s) => s), 'QA: Working')
  assert.equal(delegationLine(part('r1', { status: 'waiting' }), name, (s) => s), 'Dev: Waiting for its team')
  assert.equal(delegationLine(part('r1', { status: 'requested' }), name, (s) => s), 'Dev: Requested')
  assert.equal(delegationLine(part('r1', { status: 'answered' }), name, (s) => s), 'Dev: Answered')
  assert.equal(delegationLine(part('r1', { status: 'failed' }), name, (s) => s), 'Dev: Failed')
  assert.equal(delegationLine(part('r1', { status: null }), name, (s) => s), 'Dev')
})

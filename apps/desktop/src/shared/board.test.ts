import { test } from 'node:test'
import assert from 'node:assert/strict'
import { boardColumns, nextColumn, parseCard, withCard, withSnapshot } from './board.ts'

const raw = { id: 'c1', title: 'Fix login', body: '', column: 'review', order: 2, comments: [{ text: 'fix X', at: 1 }], at: 5, rev: 9 }

test('a card is read, and one it cannot read is dropped', () => {
  const card = parseCard(raw)
  assert.equal(card?.column, 'review')
  assert.deepEqual(card?.comments, [{ text: 'fix X', bot: null, at: 1 }])
  assert.equal(parseCard({ id: 'c2', title: 'x', column: 'someday' }), null, 'a column from a newer host')
  assert.equal(parseCard({ title: 'no id' }), null)
})

test('the board upserts by id, a deleted card leaves it, an older rev is kept out', () => {
  const card = parseCard(raw)!
  let all = withCard({}, card)
  all = withCard(all, { ...card, title: 'old', rev: 3 })
  assert.equal(all.c1?.title, 'Fix login')
  all = withCard(all, { ...card, deleted: true, rev: 10 })
  assert.deepEqual(all, {})
})

test('columns list their cards in order, and a card steps to its neighbour column', () => {
  const a = { ...parseCard(raw)!, id: 'a', column: 'todo' as const, order: 2 }
  const b = { ...a, id: 'b', order: 1 }
  const columns = boardColumns({ a, b })
  assert.deepEqual(columns.map((c) => c.column), ['ideas', 'todo', 'inProgress', 'review', 'done'])
  assert.deepEqual(columns[1]!.cards.map((c) => c.id), ['b', 'a'])
  assert.equal(nextColumn('ideas', -1), null)
  assert.equal(nextColumn('ideas', 1), 'todo')
  assert.equal(nextColumn('done', 1), null)
})

test('a board read merges with the cards that changed while it was on its way', () => {
  const card = parseCard(raw)!
  // Held: c1 moved after the read was taken (rev 12), c3 added after it; c4 deleted before it.
  const held = { c1: { ...card, column: 'done' as const, rev: 12 }, c3: { ...card, id: 'c3', rev: 13 }, c4: { ...card, id: 'c4', rev: 2 } }
  const read = [{ ...card, rev: 9 }, { ...card, id: 'c2', rev: 11 }]
  const all = withSnapshot(held, read)
  assert.deepEqual(Object.keys(all).sort(), ['c1', 'c2', 'c3'])
  assert.equal(all.c1?.column, 'done', 'the newer move stays')
})

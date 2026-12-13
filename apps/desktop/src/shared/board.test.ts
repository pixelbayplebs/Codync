import { test } from 'node:test'
import assert from 'node:assert/strict'
import { boardColumns, nextColumn, parseCard, withCard } from './board.ts'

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

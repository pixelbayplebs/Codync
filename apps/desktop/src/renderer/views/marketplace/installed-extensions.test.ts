import assert from 'node:assert/strict'
import { test } from 'node:test'
import { extensionGroups, extensionNote, shown, type AgentExtension } from './installed-extensions.ts'

const item = (over: Partial<AgentExtension>): AgentExtension => ({
  kind: 'skill', name: 'x', detail: '', agent: 'claude', source: 'agent', plugin: null, scope: 'user', project: null, enabled: true, status: 'unknown', ...over,
})

test('the agents\' extensions group by agent, then kind, and the filters narrow them', () => {
  const items = [
    item({ name: 'review' }),
    item({ name: 'github', kind: 'connector' }),
    item({ name: 'ship', agent: 'codex' }),
    item({ name: 'search', agent: 'codex', kind: 'connector' }),
  ]
  const all = extensionGroups(items, { agent: 'all', kind: 'all' })
  assert.deepEqual(all.map((g) => [g.agent, g.kind, g.items.map((i) => i.name)]), [
    ['claude', 'skill', ['review']], ['claude', 'connector', ['github']], ['codex', 'skill', ['ship']], ['codex', 'connector', ['search']],
  ])
  assert.deepEqual(extensionGroups(items, { agent: 'codex', kind: 'connector' }).map((g) => g.items[0].name), ['search'])
  assert.deepEqual(extensionGroups(items, { agent: 'codync', kind: 'all' }), [])
  assert.equal(shown({ agent: 'claude', kind: 'all' }, 'codync', 'skill'), false)
  assert.equal(shown({ agent: 'all', kind: 'skill' }, 'codync', 'connector'), false)
  assert.equal(shown({ agent: 'codync', kind: 'skill' }, 'codync', 'skill'), true)
})

test('an extension\'s note names its source, scope and state', () => {
  assert.deepEqual(extensionNote(item({ detail: 'npx gh-mcp' })), ['npx gh-mcp', 'Status unknown'])
  assert.deepEqual(
    extensionNote(item({ source: 'plugin', plugin: 'tools', scope: 'project', project: '/work/app', enabled: false })),
    ['Plugin: tools', 'Project: /work/app', 'Off', 'Status unknown'],
  )
})

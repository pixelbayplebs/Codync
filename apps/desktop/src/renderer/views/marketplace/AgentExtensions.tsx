import { useEffect, useState } from 'react'
import { AgentIcon } from '../../components/AgentIcon'
import { ChoicePicker } from '../../components/Controls'
import { HStack } from '../../components/Stack'
import { Text } from '../../components/Text'
import { useStore } from '../../store/context'
import { useTr } from '../../lib/use-language'
import { extensionGroups, extensionNote, type AgentExtension, type ExtensionFilter, type ExtensionKind } from './installed-extensions'
import { ItemGrid, ItemRow, MarketSection, SkillGlyph } from './pieces'

/** What the agents can use, loaded when Installed opens (`null` while it loads, `[]` when it couldn't). */
export function useAgentExtensions(): { items: AgentExtension[] | null; failed: boolean } {
  const store = useStore()
  const [items, setItems] = useState<AgentExtension[] | null>(null)
  const [failed, setFailed] = useState(false)
  const online = store.connection.kind === 'online'
  useEffect(() => {
    if (!online) return
    let cancel = false
    store.agentExtensions().then((loaded) => {
      if (!cancel) setItems(loaded)
    }).catch(() => {
      if (!cancel) setFailed(true)
    })
    return () => { cancel = true }
  }, [store, online])
  return { items, failed }
}

/** The agent and kind filters above Installed. */
export function ExtensionFilters({ filter, agents, onChange }: {
  filter: ExtensionFilter
  agents: string[]
  onChange: (filter: ExtensionFilter) => void
}) {
  const store = useStore()
  const agentOptions = [
    { id: 'all', label: 'All sources' },
    { id: 'codync', label: 'Codync' },
    ...agents.map((id) => ({ id, label: agentName(store, id), leading: <AgentIcon registry={store.agentRegistry(id)} size={14} /> })),
  ]
  const kindOptions: { id: ExtensionKind | 'all'; label: string }[] = [
    { id: 'all', label: 'Skills & MCP servers' },
    { id: 'skill', label: 'Skills' },
    { id: 'connector', label: 'MCP servers' },
  ]
  return (
    <HStack align="center" gap={8} wrap>
      <ChoicePicker selection={filter.agent} options={agentOptions} onChange={(agent) => onChange({ ...filter, agent })} />
      <ChoicePicker selection={filter.kind} options={kindOptions} onChange={(kind) => onChange({ ...filter, kind })} />
    </HStack>
  )
}

/** One section per agent and kind: each row names its source, scope, state and status. */
export function AgentExtensionSections({ items, failed, filter }: { items: AgentExtension[] | null; failed: boolean; filter: ExtensionFilter }) {
  const store = useStore()
  const tr = useTr()
  if (failed) return <Text size="footnote" tone="danger">{tr("Couldn't load what the agents can use.")}</Text>
  return (
    <>
      {extensionGroups(items ?? [], filter).map((group) => (
        <MarketSection key={`${group.agent}-${group.kind}`} title={`${agentName(store, group.agent)} · ${tr(group.kind === 'skill' ? 'Skills' : 'MCP servers')}`}>
          <ItemGrid>
            {group.items.map((item) => (
              <ItemRow
                key={`${item.scope}-${item.project ?? ''}-${item.plugin ?? ''}-${item.name}`}
                title={item.name}
                subtitle={extensionNote(item, tr).join(' · ')}
                icon={item.kind === 'skill' ? <SkillGlyph /> : <AgentIcon registry={store.agentRegistry(item.agent)} size={24} />}
              />
            ))}
          </ItemGrid>
        </MarketSection>
      ))}
    </>
  )
}

function agentName(store: ReturnType<typeof useStore>, id: string): string {
  return store.hello?.backends.find((b) => b.id === id)?.name ?? id
}

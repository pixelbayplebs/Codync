/** What Claude Code and Codex can use on this computer (`agentExtensions`), grouped and filtered for Installed. */
export interface AgentExtension {
  kind: ExtensionKind
  name: string
  detail: string
  agent: string
  source: 'agent' | 'plugin'
  plugin: string | null
  scope: 'user' | 'project'
  project: string | null
  enabled: boolean
  /** The host never starts a server to ask, so this is `unknown`. */
  status: 'unknown'
}

export type ExtensionKind = 'skill' | 'connector'

/** The agent filter: everything, Codync's own, or one agent's (`claude`, `codex`). */
export interface ExtensionFilter {
  agent: string
  kind: ExtensionKind | 'all'
}

export interface ExtensionGroup {
  agent: string
  kind: ExtensionKind
  items: AgentExtension[]
}

/** Whether `filter` shows the `agent`'s `kind` (`codync`: Codync's own skills and connectors). */
export function shown(filter: ExtensionFilter, agent: string, kind: ExtensionKind): boolean {
  return (filter.agent === 'all' || filter.agent === agent) && (filter.kind === 'all' || filter.kind === kind)
}

/** One group per agent and kind, in the host's agent order, skills before servers; empty groups left out. */
export function extensionGroups(items: AgentExtension[], filter: ExtensionFilter): ExtensionGroup[] {
  const agents = [...new Set(items.map((i) => i.agent))]
  return agents.flatMap((agent) => (['skill', 'connector'] as const)
    .filter((kind) => shown(filter, agent, kind))
    .map((kind) => ({ agent, kind, items: items.filter((i) => i.agent === agent && i.kind === kind) }))
    .filter((g) => g.items.length > 0))
}

/** The parts of a row's subtitle: detail, source, scope, state, status. */
export function extensionNote(item: AgentExtension, tr: (text: string) => string = (text) => text): string[] {
  return [
    item.detail,
    item.source === 'plugin' && item.plugin ? tr('Plugin: {name}').replaceAll('{name}', item.plugin) : '',
    item.scope === 'project' && item.project ? tr('Project: {path}').replaceAll('{path}', item.project) : '',
    item.enabled ? '' : tr('Off'),
    tr('Status unknown'),
  ].filter(Boolean)
}

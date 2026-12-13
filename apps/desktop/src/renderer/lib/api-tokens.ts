/** API tokens for the public API (`apiTokens`): programs on this computer with a scope of their own. */

export type ApiScope = 'read' | 'bots:write' | 'admin'
export type ApiToken = { id: string; name: string; scope: ApiScope; createdAt: number; lastUsedAt: number | null }

/** Lowest first; each scope also reaches everything below it. */
export const apiScopes: { id: ApiScope; label: string }[] = [
  { id: 'read', label: 'Read only' },
  { id: 'bots:write', label: 'Edit bots' },
  { id: 'admin', label: 'Admin' },
]

const isScope = (s: unknown): s is ApiScope => apiScopes.some((a) => a.id === s)

export function readApiTokens(raw: unknown): ApiToken[] {
  const rows = (raw as { tokens?: unknown } | null)?.tokens
  if (!Array.isArray(rows)) return []
  return rows.flatMap((r: Record<string, unknown>) =>
    typeof r.id === 'string' && typeof r.name === 'string' && isScope(r.scope)
      ? [{ id: r.id, name: r.name, scope: r.scope, createdAt: Number(r.createdAt) || 0, lastUsedAt: typeof r.lastUsedAt === 'number' ? r.lastUsedAt : null }]
      : [])
}

export function tokenDetail(token: ApiToken, tr: (s: string) => string): string {
  const scope = tr(apiScopes.find((s) => s.id === token.scope)!.label)
  const used = token.lastUsedAt ? tr('Last used {date}').replace('{date}', new Date(token.lastUsedAt).toLocaleString()) : tr('Never used')
  return `${scope} · ${used}`
}

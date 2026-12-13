import { useCallback, useEffect, useState } from 'react'
import { CardSection, ChoicePicker, IconButton } from '../../components/Controls'
import { Dialog, DialogField } from '../../components/Overlay'
import { HStack, VStack } from '../../components/Stack'
import { Text } from '../../components/Text'
import { apiScopes, readApiTokens, tokenDetail, type ApiScope, type ApiToken } from '../../lib/api-tokens'
import { useTr } from '../../lib/use-language'
import type { BotStore } from '../../store/bot-store'
import { errorText } from './parts'

/** API tokens for programs on this computer (the public API): made, shown once and revoked here. */
export function ApiTokensSection({ store }: { store: BotStore }) {
  const tr = useTr()
  const [tokens, setTokens] = useState<ApiToken[] | null>(null)
  const [naming, setNaming] = useState<string | null>(null)
  const [scope, setScope] = useState<ApiScope>('read')
  const [shown, setShown] = useState<string | null>(null)
  const [confirmRevoke, setConfirmRevoke] = useState<ApiToken | null>(null)
  const load = useCallback(() => void store.apiTokens().then((raw) => setTokens(readApiTokens(raw))).catch(() => setTokens(null)), [store])
  useEffect(load, [load])
  const act = (work: Promise<unknown>) => void work.catch((e: unknown) => store.setError(errorText(e))).finally(load)
  const create = () => {
    const name = (naming ?? '').trim()
    if (name) act(store.createApiToken(name, scope).then(setShown))
    setNaming(null)
  }
  // A host from before API tokens shows nothing.
  if (!tokens) return null
  return (
    <>
      <CardSection
        title={tr('API tokens')}
        accessory={<IconButton title="Make an API token" icon="plus" onClick={() => { setScope('read'); setNaming('') }} />}
        footer={tr("Programs on this computer use them on Codync's local API. A token never changes a bot's permissions, model or tools.")}
      >
        {tokens.map((token) => (
          <HStack key={token.id} gap={8} className="settings-row settings-appear">
            <VStack grow className="settings-stack">
              <span>{token.name}</span>
              <Text size="caption" tone="tertiary">{tokenDetail(token, tr)}</Text>
            </VStack>
            <IconButton title="Revoke token" icon="xmark.circle" onClick={() => setConfirmRevoke(token)} />
          </HStack>
        ))}
      </CardSection>
      <Dialog
        open={naming !== null}
        title={tr('Make an API token')}
        message={tr('Read only reads; Edit bots also changes bots and routines and sends messages; Admin also deletes, imports and changes settings.')}
        actions={[{ title: 'Create', disabled: !(naming ?? '').trim(), action: create }]}
        onClose={() => setNaming(null)}
      >
        <DialogField value={naming ?? ''} onChange={setNaming} onSubmit={create} placeholder={tr('Name')} label={tr('Name')} />
        <ChoicePicker selection={scope} options={apiScopes.map((s) => ({ id: s.id, label: tr(s.label) }))} onChange={setScope} />
      </Dialog>
      <Dialog
        open={shown !== null}
        title={tr('Copy its token now')}
        message={tr("It isn't shown again. Anyone with it can act as this app: keep it out of chats and repositories.")}
        actions={shown ? [{ title: 'Copy', action: () => void navigator.clipboard.writeText(shown) }] : []}
        cancel="Done"
        onClose={() => setShown(null)}
      >
        <Text as="div" size="caption" mono className="settings-token">{shown ?? ''}</Text>
      </Dialog>
      <Dialog
        open={confirmRevoke !== null}
        title={tr('Revoke {name}?').replaceAll('{name}', confirmRevoke?.name ?? '')}
        message={tr('Its token stops working right away.')}
        actions={confirmRevoke ? [{ title: 'Revoke token', destructive: true, action: () => act(store.revokeApiToken(confirmRevoke.id)) }] : []}
        onClose={() => setConfirmRevoke(null)}
      />
    </>
  )
}

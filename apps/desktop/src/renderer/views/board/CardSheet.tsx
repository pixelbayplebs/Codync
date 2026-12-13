import { useContext, useState } from 'react'
import { Button, CardSection, ChoicePicker } from '../../components/Controls'
import { ModalHeader, Sheet, SheetPage } from '../../components/Overlay'
import { HStack, VStack } from '../../components/Stack'
import { Text } from '../../components/Text'
import { errorText } from '../../lib/error-text'
import { useTr } from '../../lib/use-language'
import { useStore } from '../../store/context'
import { isGroup } from '@shared/models'
import { COLUMN_TITLES, type Card } from '@shared/board'
import { OpenThread } from '../NavRail'

/** A thread works on it now: no second Start. */
const working = (card: Card) => !!card.taskId && !['done', 'failed', 'stopped', undefined].includes(card.taskStatus)

/**
 * One card of the task board: its text, the bot to work on it, its comments (a comment on a card in Review or Done
 * sends it back to To do), its thread, and Start, which gives the bot a thread on it.
 */
export function CardSheet({ card, onClose }: { card: Card | null; onClose: () => void }) {
  return (
    <Sheet open={card !== null} onClose={onClose} width={520}>
      {card ? <CardPage key={card.id} card={card} onClose={onClose} /> : null}
    </Sheet>
  )
}

function CardPage({ card, onClose }: { card: Card; onClose: () => void }) {
  const tr = useTr()
  const store = useStore()
  const openThread = useContext(OpenThread)
  const [comment, setComment] = useState('')
  const fail = (e: unknown) => store.setError(errorText(e))
  const call = (method: Parameters<typeof store.boardCall>[0], body: Record<string, unknown>) =>
    void store.boardCall(method, { id: card.id, ...body }).catch(fail)
  const thread = card.taskId && card.botId ? { botId: card.botId, taskId: card.taskId } : null
  const bots = [...store.bots.values()].filter((b) => !b.plain && !isGroup(b))
  const send = () => {
    if (!comment.trim()) return
    call('commentCard', { text: comment.trim() })
    setComment('')
  }
  return (
    <SheetPage>
      <ModalHeader icon="list.bullet.rectangle" title={card.title} subtitle={tr(COLUMN_TITLES[card.column])} />
      <VStack gap={16} className="card-sheet">
        {card.body ? <Text as="div" size="body" className="card-sheet-body">{card.body}</Text> : null}
        <CardSection>
          <HStack gap={8}>
            <Text grow>{tr('Bot')}</Text>
            <ChoicePicker selection={card.botId ?? ''} options={bots.map((b) => ({ id: b.id, label: b.name }))}
              onChange={(botId) => call('updateCard', { botId })} />
          </HStack>
        </CardSection>
        <CardSection title="Comments">
          {card.comments.map((c, i) => (
            <VStack key={i} gap={2}>
              <Text size="caption" tone="secondary">{c.bot ? store.bots.get(c.bot)?.name ?? c.bot : tr('You')}</Text>
              <Text>{c.text}</Text>
            </VStack>
          ))}
          <textarea className="card-sheet-input" value={comment} placeholder={tr('Add a comment')} aria-label={tr('Add a comment')}
            onChange={(e) => setComment(e.target.value)}
            onKeyDown={(e) => { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); send() } }} />
        </CardSection>
        <HStack gap={8}>
          <Button kind="destructive" onClick={() => { call('deleteCard', {}); onClose() }}>Delete</Button>
          <span className="card-sheet-space" />
          {thread && openThread ? (
            <Button kind="secondary" onClick={() => { onClose(); openThread({ computerId: store.computer.id, botId: thread.botId }, thread.taskId) }}>Open thread</Button>
          ) : null}
          <Button disabled={!card.botId || working(card)} onClick={() => call('startCard', {})}>Start</Button>
        </HStack>
      </VStack>
    </SheetPage>
  )
}

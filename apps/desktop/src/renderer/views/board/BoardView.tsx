import { useEffect, useRef, useState } from 'react'
import { IconButton } from '../../components/Controls'
import { HStack, Spacer, VStack } from '../../components/Stack'
import { Text } from '../../components/Text'
import { pointerDrag } from '../../lib/pointer-drag'
import { errorText } from '../../lib/error-text'
import { useTr } from '../../lib/use-language'
import { useStore } from '../../store/context'
import { boardColumns, COLUMN_TITLES, type BoardColumn, type Card } from '@shared/board'
import { NameDialog, type Naming } from '../NameDialog'
import { CardSheet } from './CardSheet'
import './board.css'

/** The column under the pointer, from its `data-board-column`. */
const columnUnder = (under: Element | null) =>
  (under?.closest('[data-board-column]')?.getAttribute('data-board-column') as BoardColumn | null | undefined) ?? null

/**
 * The computer's task board (docs/features/task-board.md): five columns of cards, dragged from one to another; a card
 * opens its sheet; + puts a new idea in Ideas.
 */
export function BoardView() {
  const tr = useTr()
  const store = useStore()
  const [open, setOpen] = useState<string | null>(null)
  const [naming, setNaming] = useState<Naming | null>(null)
  const [dragging, setDragging] = useState<{ id: string; over: BoardColumn | null } | null>(null)
  // Where the drag would drop, read as it ends.
  const over = useRef<BoardColumn | null>(null)
  const fail = (e: unknown) => store.setError(errorText(e))

  useEffect(() => {
    void store.loadCards().catch(fail)
  }, [store])

  const move = (card: Card, column: BoardColumn | null) => {
    if (column && column !== card.column) void store.boardCall('moveCard', { id: card.id, column }).catch(fail)
  }
  const drag = (card: Card) => pointerDrag({
    start: () => {
      over.current = card.column
      setDragging({ id: card.id, over: card.column })
    },
    over: (_, under) => {
      over.current = columnUnder(under)
      setDragging({ id: card.id, over: over.current })
    },
    drop: () => {
      setDragging(null)
      move(card, over.current)
    },
    cancel: () => setDragging(null),
  })
  const addIdea = () => setNaming({
    title: 'New idea', name: '',
    save: (title) => {
      setNaming(null)
      void store.boardCall('addCard', { title }).catch(fail)
    },
  })

  return (
    <VStack gap={12} className="board">
      <HStack gap={8}>
        <Text size="title2" weight="semibold">{tr('Board')}</Text>
        <Spacer />
        <IconButton title="New idea" icon="plus" size={32} onClick={addIdea} />
      </HStack>
      <div className="board-columns">
        {boardColumns(store.cards).map(({ column, cards }) => (
          <section key={column} data-board-column={column} className={`board-column ${dragging?.over === column ? 'drop-target' : ''}`}>
            <HStack gap={6} className="board-column-head">
              <Text size="callout" weight="semibold">{tr(COLUMN_TITLES[column])}</Text>
              <Text size="callout" tone="secondary" tabular>{cards.length}</Text>
            </HStack>
            <VStack gap={8}>
              {cards.map((card) => (
                <button key={card.id} className={`board-card ${dragging?.id === card.id ? 'dragged' : ''}`} {...drag(card)} onClick={() => setOpen(card.id)}>
                  <Text as="div" size="body" lines={3}>{card.title}</Text>
                  {card.botId ? <Text as="div" size="caption" tone="secondary" truncate>{store.bots.get(card.botId)?.name ?? card.botId}</Text> : null}
                </button>
              ))}
            </VStack>
          </section>
        ))}
      </div>
      <CardSheet card={open ? store.cards[open] ?? null : null} onClose={() => setOpen(null)} />
      <NameDialog naming={naming} placeholder="Title" limit={(t) => t.slice(0, 200)} clean={(t) => t.trim() || null} onClose={() => setNaming(null)} />
    </VStack>
  )
}

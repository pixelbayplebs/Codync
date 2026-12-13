import { delegationLine, handedDown } from '@shared/delegations'
import { HStack } from '../../components/Stack'
import { Text } from '../../components/Text'
import { useTr } from '../../lib/use-language'
import { useStore } from '../../store/context'
import { ComposerReveal } from './Composer'
import './work.css'

/**
 * The parts a lead's thread handed the bots that report to its bot, in one capsule above the thread's message box, as
 * the background capsule is: each bot asked and how its part goes.
 */
export function TeamCapsule({ threadId }: { threadId: string }) {
  const tr = useTr()
  const store = useStore()
  const parts = handedDown(store.delegations, threadId)
  const name = (id: string) => store.bots.get(id)?.name ?? id
  return (
    <ComposerReveal open={parts.length > 0}>
      {parts.length > 0 ? (
        <div className="work-capsule-slot">
          <HStack gap={6} className="work-capsule plain" data-team-capsule>
            <Text size="callout" tone="secondary" className="work-capsule-lead">{tr('Team')} ·</Text>
            <Text size="callout" tone="text" truncate className="work-capsule-text">
              {parts.map((part) => delegationLine(part, name, tr)).join(' · ')}
            </Text>
          </HStack>
        </div>
      ) : null}
    </ComposerReveal>
  )
}

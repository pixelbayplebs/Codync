import { useState } from 'react'
import { ModalHeader, Sheet } from '../../components/Overlay'
import { Text } from '../../components/Text'
import { useModel } from '../../lib/observable'
import { useTr } from '../../lib/use-language'
import { useStore } from '../../store/context'
import { Composer } from '../chat/Composer'
import { uploadRunFiles } from './api'
import type { RunSheet } from './run-prompt'

/** The run sheet of a prompted trigger: the chat's own box, whose words and files start the run. */
export function RunPromptSheet({ model, workflowId, title }: { model: RunSheet; workflowId: string; title: string }) {
  useModel(model)
  const store = useStore()
  const tr = useTr()
  const [failed, setFailed] = useState<string | null>(null)
  const close = () => {
    setFailed(null)
    model.cancel()
  }
  const send = async (text: string, files: Parameters<RunSheet['submit']>[1]) => {
    setFailed(null)
    try {
      await model.submit(text, files, async (picked) => uploadRunFiles(await store.ready(), workflowId, picked))
    } catch (error) {
      setFailed(tr(error instanceof Error ? error.message : String(error)))
      throw error
    }
  }
  return (
    <Sheet open={model.asking !== null} onClose={close} width={560}>
      <ModalHeader title={tr('Run with a prompt')} subtitle={title} icon="play.fill" onClose={close} />
      <Composer
        botId=""
        thread={{
          draftKey: `workflow/${workflowId}/run`,
          placeholder: tr('What should this run work on?'),
          working: false,
          files: true,
          send,
        }}
      />
      {failed ? <Text as="div" size="caption" tone="danger" role="alert">{failed}</Text> : null}
    </Sheet>
  )
}

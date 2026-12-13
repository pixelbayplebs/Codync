import { useEffect, useState } from 'react'
import { ChoicePicker, Switch, ValueRow } from '../../components/Controls'
import { Text } from '../../components/Text'
import type { BotStore } from '../../store/bot-store'
import { useTr } from '../../lib/use-language'
import { errorText } from './parts'

const OFF = ''

/** This computer's host watchdog: whether the app restarts a host that stopped, and which bot hears about it. */
export function HostWatchdogRows({ store }: { store: BotStore }) {
  const tr = useTr()
  const [on, setOn] = useState(true)
  const [bot, setBot] = useState<string>(OFF)
  useEffect(() => void window.codync.app.hostWatchdog().then(setOn), [])
  useEffect(() => void store.resumeNoticeBot().then((id) => setBot(id ?? OFF)).catch((e: unknown) => store.setError(errorText(e))), [store])
  const pick = (id: string) => void store.setResumeNoticeBot(id === OFF ? null : id).then((saved) => setBot(saved ?? OFF)).catch((e: unknown) => store.setError(errorText(e)))
  return (
    <>
      <Switch on={on} onChange={(next) => void window.codync.app.setHostWatchdog(next).then(setOn)}>
        <span className="settings-stack">
          <Text>{tr('Restart Codync when it stops')}</Text>
          <Text size="caption" tone="secondary">{tr('When this computer stops answering, the app starts it again once the computer has settled.')}</Text>
        </span>
      </Switch>
      <ValueRow label="After a restart, tell" detail="That bot hears that the computer restarted, to pick up interrupted work.">
        <ChoicePicker
          selection={bot}
          options={[{ id: OFF, label: tr('No one') }, ...store.roster.map((b) => ({ id: b.id, label: b.name }))]}
          onChange={pick}
        />
      </ValueRow>
    </>
  )
}

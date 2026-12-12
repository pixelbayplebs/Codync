import { Observable } from '../../lib/observable.ts'
import type { OutgoingFile } from '../../store/outgoing-files.ts'
import { fieldString, type Graph } from './workflow.ts'

/** What a person wrote in the run sheet: the trigger's output and the run's files (upload ids). */
export interface RunPrompt {
  text: string
  attachments: string[]
}

/** A manual run from `fromNodeId` (the whole workflow when absent) starts at a trigger that asks for a prompt. */
export function wantsPrompt(graph: Graph, fromNodeId?: string): boolean {
  return graph.nodes.some((node) => node.kind === 'trigger' && fieldString(node.fields, 'trigger') === 'manualWithPrompt' && (fromNodeId === undefined || node.id === fromNodeId))
}

/** Runs a workflow, first asking for a prompt when its trigger wants one (`asking` while the sheet is open). */
export class RunSheet extends Observable {
  asking: { fromNodeId: string | undefined } | null = null
  readonly #start: (fromNodeId?: string, prompt?: RunPrompt) => Promise<unknown>

  constructor(start: (fromNodeId?: string, prompt?: RunPrompt) => Promise<unknown>) {
    super()
    this.#start = start
  }

  async run(graph: Graph, fromNodeId?: string) {
    if (!wantsPrompt(graph, fromNodeId)) {
      await this.#start(fromNodeId)
      return
    }
    this.asking = { fromNodeId }
    this.changed()
  }

  cancel() {
    this.asking = null
    this.changed()
  }

  /** Throws, leaving the sheet open, when the prompt is empty or the host refuses the run. */
  async submit(text: string, files: OutgoingFile[], upload: (files: OutgoingFile[]) => Promise<string[]>) {
    const asking = this.asking
    if (!asking) return
    const trimmed = text.trim()
    if (!trimmed && files.length === 0) throw new Error('Write a prompt to run this workflow')
    const attachments = files.length ? await upload(files) : []
    await this.#start(asking.fromNodeId, { text: trimmed, attachments })
    this.asking = null
    this.changed()
  }
}

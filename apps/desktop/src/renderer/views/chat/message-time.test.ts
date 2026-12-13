import assert from 'node:assert/strict'
import ts from 'typescript'
import { existsSync, readFileSync } from 'node:fs'
import { registerHooks } from 'node:module'
import { test } from 'node:test'

registerHooks({ resolve(specifier, context, nextResolve) {
  if (specifier.startsWith('@shared/')) return nextResolve(new URL(`../../../shared/${specifier.slice(8)}.ts`, import.meta.url).href, context)
  if (specifier.startsWith('.') && context.parentURL && !/\.[a-z]+$/.test(specifier)) {
    const url = new URL(`${specifier}.ts`, context.parentURL)
    if (existsSync(url)) return nextResolve(url.href, context)
  }
  return nextResolve(specifier, context)
}, load(url, context, nextLoad) {
  if (url.endsWith('.ts')) return { format: 'module', shortCircuit: true, source: ts.transpileModule(readFileSync(new URL(url), 'utf8'), { compilerOptions: { target: ts.ScriptTarget.ESNext, module: ts.ModuleKind.ESNext } }).outputText }
  return nextLoad(url, context)
} })

const { relativeTime } = await import('./chat-items.ts')

const clock = new Intl.DateTimeFormat(undefined, { hour: 'numeric', minute: '2-digit' })
const day = new Intl.DateTimeFormat(undefined, { month: 'short', day: 'numeric' })

test("a message's time is its clock today and a short date before it", () => {
  const now = new Date(2026, 11, 12, 15, 40)
  const earlier = new Date(2026, 11, 12, 9, 5)
  assert.equal(relativeTime.message(earlier.getTime(), now), clock.format(earlier), 'today: the time alone, in the locale')
  const lastWeek = new Date(2026, 11, 3, 22, 17)
  assert.equal(relativeTime.message(lastWeek.getTime(), now), `${day.format(lastWeek)} ${clock.format(lastWeek)}`)
  const lastNight = new Date(2026, 11, 11, 23, 59)
  assert.equal(relativeTime.message(lastNight.getTime(), now), `${day.format(lastNight)} ${clock.format(lastNight)}`, 'yesterday is another day')
})

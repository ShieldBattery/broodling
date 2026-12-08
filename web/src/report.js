// The report's state: the map's bases and every measurement known so far, and the jobs that
// fill in the rest.
//
// A measurement slot holds `undefined` while it is pending, `{ error }` when its job failed,
// and otherwise the bindings' result: a patch object (or `null` when the worker made no two
// deposits), or an income point `{ workers, per_minute }`.

import { RACES } from './format.js'

export const isPending = value => value === undefined
export const isFailed = value => value != null && typeof value.error === 'string'
export const isMeasured = value => value != null && !isFailed(value)

const slots = length => Array.from({ length }, () => undefined)

function emptyEntry(base) {
  return {
    patches: slots(base.minerals.length),
    income: slots(base.workers.length),
    gas: base.geysers.map(() => slots(base.gas_workers.length)),
  }
}

/**
 * A report for a map as the bindings describe it: `bases` is `basesJson()` parsed, sizes in
 * tiles. Start locations come first, as the command line lists them.
 */
export function createReport({ fileName, widthTiles, heightTiles, bases, boost }) {
  const ordered = [...bases].sort((a, b) => (a.start == null) - (b.start == null))
  return {
    fileName,
    widthTiles,
    heightTiles,
    width: widthTiles * 32,
    height: heightTiles * 32,
    boost,
    bases: ordered.map(base => ({
      ...base,
      // The bindings' index: the base's place in `basesJson()`.
      index: base.number - 1,
      byRace: Object.fromEntries(RACES.map(race => [race, emptyEntry(base)])),
    })),
  }
}

/** The report's base for a bindings index. */
export const baseAt = (report, index) => report.bases.find(b => b.index === index)

/** Every job the report needs, measured or not, for the report's boost. */
export function allJobs(report) {
  const jobs = []
  for (const base of report.bases) {
    for (const race of RACES) {
      base.minerals.forEach((_, patch) => {
        jobs.push({ kind: 'patch', base: base.index, race, patch, boost: report.boost })
      })
      for (const workers of base.workers) jobs.push({ kind: 'income', base: base.index, race, workers })
      base.geysers.forEach((_, geyser) => {
        for (const workers of base.gas_workers) {
          jobs.push({ kind: 'gas', base: base.index, race, geyser, workers })
        }
      })
    }
  }
  return jobs
}

/** The slot array and index a job's result goes to. */
function slotOf(report, job) {
  const base = baseAt(report, job.base)
  const entry = base?.byRace[job.race]
  if (!entry) return null
  switch (job.kind) {
    case 'patch': return { list: entry.patches, at: job.patch }
    case 'income': return { list: entry.income, at: base.workers.indexOf(job.workers) }
    case 'gas': return { list: entry.gas[job.geyser], at: base.gas_workers.indexOf(job.workers) }
    default: return null
  }
}

export function valueOf(report, job) {
  const slot = slotOf(report, job)
  return slot?.list?.[slot.at]
}

/** The jobs still to do. */
export const pendingJobs = report => allJobs(report).filter(job => isPending(valueOf(report, job)))

/**
 * Stores a job's result; `false` if it does not belong (a patch measured with another boost,
 * or a slot the report does not have).
 */
export function applyResult(report, job, value) {
  if (job.kind === 'patch' && job.boost !== report.boost) return false
  const slot = slotOf(report, job)
  if (!slot?.list || slot.at < 0 || slot.at >= slot.list.length) return false
  slot.list[slot.at] = value
  return true
}

export const applyFailure = (report, job, message) => applyResult(report, job, { error: message })

/** A new boost: every patch is pending again; income and gas do not depend on it. */
export function setBoost(report, boost) {
  report.boost = boost
  for (const base of report.bases) {
    for (const race of RACES) base.byRace[race].patches.fill(undefined)
  }
}

export function progress(report) {
  const jobs = allJobs(report)
  const done = jobs.filter(job => !isPending(valueOf(report, job))).length
  return { done, total: jobs.length, complete: done === jobs.length }
}

/** One race's problems at a base: `{ what, message }`, `what` in the command line's words. */
export function problemItems(base, race) {
  const entry = base.byRace[race]
  const out = []
  entry.patches.forEach((value, i) => {
    if (value === null) out.push({ what: `patch ${i + 1}`, message: 'the worker made no two deposits' })
    else if (isFailed(value)) out.push({ what: `patch ${i + 1}`, message: value.error })
  })
  entry.income.forEach((value, i) => {
    if (isFailed(value)) out.push({ what: `income of ${base.workers[i]} workers`, message: value.error })
  })
  entry.gas.forEach((curve, geyser) => curve.forEach((value, i) => {
    if (isFailed(value)) {
      out.push({ what: `gas of ${base.gas_workers[i]} workers at geyser ${geyser + 1}`, message: value.error })
    }
  }))
  return out
}

/** One race's problems at a base as the command line writes them: "patch 2: message". */
export const problems = (base, race) => problemItems(base, race).map(p => `${p.what}: ${p.message}`)

/**
 * Problems with the same message, together: `[{ message, items }]` in order of first appearance,
 * `items` being what each problem is about.
 */
export function groupProblems(problems) {
  const groups = new Map()
  for (const { what, message } of problems) {
    if (!groups.has(message)) groups.set(message, [])
    groups.get(message).push(what)
  }
  return [...groups].map(([message, items]) => ({ message, items }))
}

/** How many jobs failed in the whole report, and the first failure's message. */
export function failures(report) {
  let count = 0
  let first = null
  for (const job of allJobs(report)) {
    const value = valueOf(report, job)
    if (isFailed(value)) {
      count += 1
      first ??= value.error
    }
  }
  return { count, first }
}

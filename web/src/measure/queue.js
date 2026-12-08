// The priority queue of measuring jobs, shared by every measurer.
//
// Jobs are `{ kind, base, race, ... }` with indices from 0:
//   { kind: 'patch', base, race, patch, boost }
//   { kind: 'income', base, race, workers }
//   { kind: 'gas', base, race, geyser, workers }
//   { kind: 'patchReplay', base, race, patch, boost }
//   { kind: 'setupReplay', base, race, patch }
//   { kind: 'workersReplay', base, race, workers, frames }
//
// Order: replays first (someone is waiting on a download), then the selected base and race,
// then patches before income before gas, start locations before other bases, then base, race
// and item order.

import { RACES } from '../format.js'

const KIND = { patch: 0, income: 1, gas: 2 }
const REPLAYS = new Set(['patchReplay', 'setupReplay', 'workersReplay'])
export const isReplay = job => REPLAYS.has(job.kind)

/** A job's identity: equal for the same measurement. */
export function jobId(job) {
  switch (job.kind) {
    case 'patch': return `patch/${job.base}/${job.race}/${job.patch}/${job.boost}`
    case 'income': return `income/${job.base}/${job.race}/${job.workers}`
    case 'gas': return `gas/${job.base}/${job.race}/${job.geyser}/${job.workers}`
    case 'patchReplay': return `patchReplay/${job.base}/${job.race}/${job.patch}/${job.boost}`
    case 'setupReplay': return `setupReplay/${job.base}/${job.race}/${job.patch}`
    case 'workersReplay': return `workersReplay/${job.base}/${job.race}/${job.workers}/${job.frames}`
    default: throw new Error(`unknown job kind ${job.kind}`)
  }
}

/**
 * The rank function for a focus (`{ base, race }`, the selected base and race) and the set of
 * bindings indices that are start locations. Lower ranks go first.
 */
export function ranker({ focus, starts }) {
  return job => {
    if (isReplay(job)) return [-1]
    const focused = focus && job.base === focus.base && job.race === focus.race ? 0 : 1
    const item = job.kind === 'patch' ? job.patch
      : job.kind === 'income' ? job.workers
        : job.geyser * 1000 + job.workers
    return [focused, KIND[job.kind], starts.has(job.base) ? 0 : 1, job.base, RACES.indexOf(job.race), item]
  }
}

function compare(a, b) {
  const n = Math.max(a.key.length, b.key.length)
  for (let i = 0; i < n; i++) {
    const d = (a.key[i] ?? 0) - (b.key[i] ?? 0)
    if (d !== 0) return d
  }
  return a.seq - b.seq
}

/** The group a job shares its worker's cached field with: patches of one base and race. */
export const fieldGroup = job => (job.kind === 'patch' ? `${job.base}/${job.race}` : null)

export function createQueue(rank) {
  let items = []
  let seq = 0
  const sort = () => items.sort(compare)
  const takeAt = i => items.splice(i, 1)[0].job

  return {
    get size() { return items.length },

    /** The queued jobs in the order they would be taken without affinity. */
    jobs: () => items.map(item => item.job),

    push(jobs) {
      for (const job of jobs) items.push({ job, key: rank(job), seq: seq++ })
      sort()
    },

    reprioritize(newRank) {
      rank = newRank
      for (const item of items) item.key = rank(item.job)
      sort()
    },

    /**
     * The next job for a worker. Within the head's tier (its focus and kind), a worker takes a
     * patch of the field it already holds (`affinity`, a `fieldGroup`), else a patch of a field
     * no other worker holds (`claimed`), so each field is built once. The focused base and race
     * are spread over every free worker instead: someone is looking at them.
     */
    take({ affinity = null, claimed = new Set() } = {}) {
      if (items.length === 0) return undefined
      const head = items[0]
      if (isReplay(head.job) || fieldGroup(head.job) === null) return takeAt(0)
      const tier = item => item.key[0] === head.key[0] && item.key[1] === head.key[1]
      let end = 0
      while (end < items.length && tier(items[end])) end++
      if (affinity !== null) {
        for (let i = 0; i < end; i++) if (fieldGroup(items[i].job) === affinity) return takeAt(i)
      }
      if (head.key[0] === 0) return takeAt(0)
      for (let i = 0; i < end; i++) if (!claimed.has(fieldGroup(items[i].job))) return takeAt(i)
      return takeAt(0)
    },

    /** Removes and returns the jobs `predicate` accepts. */
    remove(predicate) {
      const removed = items.filter(item => predicate(item.job)).map(item => item.job)
      items = items.filter(item => !predicate(item.job))
      return removed
    },

    clear() {
      const removed = items.map(item => item.job)
      items = []
      return removed
    },
  }
}

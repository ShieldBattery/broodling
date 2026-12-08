// A measurer for development and tests: it answers jobs from a `broodling-survey --json` file
// instead of measuring, a few at a time with a short delay, so the page fills in the way it does
// with the real pool. Same interface as the pool (see pool.js).

import { RACE_NAMES } from '../format.js'
import { Cancelled } from './pool.js'
import { createQueue, isReplay } from './queue.js'

/**
 * A patch object as the bindings return it for `boost`, with the setup: rates not asked for are
 * `null`.
 */
function patchFor(patch, boost) {
  if (patch === null) return null
  if (!patch.setup) throw new Error('the recording has no setups')
  const out = { plain: patch.plain, return_cargo: null, both: null, setup: patch.setup }
  if (boost === 'return' || boost === 'both') {
    if (!patch.return_cargo) throw new Error('the recording has no Return Cargo rates')
    out.return_cargo = patch.return_cargo
  }
  if (boost === 'both') {
    if (!patch.both) throw new Error('the recording has no Return Cargo + re-click rates')
    out.both = patch.both
  }
  return out
}

/** The value the bindings would return for `job`, read from a recording; throws if it has none. */
export function recordedResult(recording, job) {
  if (isReplay(job)) throw new Error('replays cannot be made from a recording')
  const base = recording.bases.find(b => b.number === job.base + 1)
  const race = base?.races.find(r => r.race === RACE_NAMES[job.race])
  if (!race) throw new Error(`the recording has no ${job.race} at base ${job.base + 1}`)
  const missing = () => new Error('not in the recording')
  switch (job.kind) {
    case 'patch': {
      if (job.patch >= race.patches.length) throw missing()
      return patchFor(race.patches[job.patch], job.boost)
    }
    case 'income': {
      const point = race.income.find(p => p.workers === job.workers)
      if (!point) throw missing()
      return point
    }
    case 'gas': {
      const point = race.gas[job.geyser]?.find(p => p.workers === job.workers)
      if (!point) throw missing()
      return point
    }
    default: throw new Error(`unknown job kind ${job.kind}`)
  }
}

export function createRecordedMeasurer({
  recording, rank, onResult, onFailure, size = 4, delay = 8,
  schedule = setTimeout, cancel = clearTimeout,
}) {
  const queue = createQueue(rank)
  const requests = new Map()
  const timers = new Set()
  let running = 0
  let disposed = false

  function finish(job) {
    let value
    let error = null
    try {
      value = recordedResult(recording, job)
    } catch (e) {
      error = e.message
    }
    const request = requests.get(job)
    if (request) {
      requests.delete(job)
      if (error === null) request.resolve(value)
      else request.reject(new Error(error))
    } else if (error === null) {
      onResult(job, value)
    } else {
      onFailure(job, error)
    }
  }

  function pump() {
    while (!disposed && running < size && queue.size > 0) {
      const job = queue.take()
      running += 1
      const timer = schedule(() => {
        timers.delete(timer)
        running -= 1
        if (disposed) return
        finish(job)
        pump()
      }, delay)
      timers.add(timer)
    }
  }

  return {
    size,
    submit(jobs) {
      if (disposed) return
      queue.push(jobs)
      pump()
    },
    request(job) {
      return new Promise((resolve, reject) => {
        if (disposed) return reject(new Cancelled())
        requests.set(job, { resolve, reject })
        queue.push([job])
        pump()
      })
    },
    reprioritize(newRank) {
      queue.reprioritize(newRank)
    },
    dispose() {
      disposed = true
      for (const timer of timers) cancel(timer)
      timers.clear()
      queue.clear()
      for (const request of requests.values()) request.reject(new Cancelled())
      requests.clear()
    },
  }
}

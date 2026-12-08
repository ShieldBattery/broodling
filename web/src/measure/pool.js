// The measurer the page runs: a pool of Web Workers, each with its own wasm instance and its own
// `MapSurvey` of the map, fed one job at a time from the queue this thread owns.
//
// A measurer, whichever kind, is:
//   submit(jobs)           queue measurements; each ends in onResult(job, value) or
//                          onFailure(job, message)
//   request(job)           a replay download, ahead of the queue: a promise of its bytes
//   reprioritize(rank)     reorder what is still queued
//   dispose()              stop: queued and running jobs are dropped without a word
//   size                   how many jobs run at once
//
// A wasm panic leaves its instance unusable, so the worker that hit one is replaced.

import { createQueue, fieldGroup, isReplay } from './queue.js'

/** Workers for this machine: one core is left to the page, and eight are plenty. */
export const poolSize = (cores = globalThis.navigator?.hardwareConcurrency ?? 2) => Math.min(Math.max(1, cores - 1), 8)

/** A worker that fails this many times in a row before it opens the map ends the pool. */
const MAX_START_FAILURES = 2

export class Cancelled extends Error {
  constructor() {
    super('cancelled')
    this.name = 'Cancelled'
  }
}

/**
 * `spawn()` makes a worker (`postMessage`, `terminate`, `onmessage`, `onerror`), `bytes` is the
 * map file and `module` the compiled wasm (or `undefined` for the worker to fetch it).
 */
export function createPoolMeasurer({ spawn, bytes, module, size = poolSize(), rank, onResult, onFailure }) {
  const queue = createQueue(rank)
  const requests = new Map()
  let nextId = 1
  let broken = null
  let disposed = false
  const slots = []

  const fail = (job, message) => {
    const request = requests.get(job)
    if (request) {
      requests.delete(job)
      request.reject(new Error(message))
    } else {
      onFailure(job, message)
    }
  }

  const succeed = (job, value) => {
    const request = requests.get(job)
    if (request) {
      requests.delete(job)
      request.resolve(value)
    } else {
      onResult(job, value)
    }
  }

  function breakPool(message) {
    broken = message
    for (const slot of slots) {
      slot.worker?.terminate()
      slot.worker = null
      if (slot.current) fail(slot.current.job, message)
      slot.current = null
    }
    for (const job of queue.clear()) fail(job, message)
  }

  function start(slot) {
    const worker = spawn()
    slot.worker = worker
    slot.state = 'starting'
    slot.affinity = null
    worker.onmessage = ({ data }) => {
      if (disposed || slot.worker !== worker) return
      if (data.type === 'ready') {
        slot.state = 'idle'
        slot.startFailures = 0
        pump()
      } else if (data.type === 'failed') {
        breakPool(data.error)
      } else if (data.type === 'done') {
        const current = slot.current
        slot.current = null
        if (current?.id !== data.id) return
        if (data.error != null) fail(current.job, data.error)
        else succeed(current.job, data.result)
        if (data.fatal) restart(slot)
        else {
          slot.state = 'idle'
          pump()
        }
      }
    }
    worker.onerror = event => {
      if (disposed || slot.worker !== worker) return
      event?.preventDefault?.()
      const message = event?.message || 'the measuring worker stopped'
      const current = slot.current
      slot.current = null
      if (slot.state === 'starting') slot.startFailures += 1
      if (current) fail(current.job, message)
      if (slot.startFailures >= MAX_START_FAILURES) breakPool(message)
      else restart(slot)
    }
    // Not transferred: every worker gets its own copy of the map.
    worker.postMessage({ type: 'open', bytes, module })
  }

  function restart(slot) {
    slot.worker?.terminate()
    slot.worker = null
    start(slot)
  }

  function pump() {
    if (disposed || broken) return
    for (const slot of slots) {
      if (slot.state !== 'idle') continue
      const claimed = new Set(slots.filter(s => s !== slot && s.state === 'busy').map(s => s.affinity))
      const job = queue.take({ affinity: slot.affinity, claimed })
      if (!job) return
      const group = fieldGroup(job)
      if (group !== null) slot.affinity = group
      slot.state = 'busy'
      slot.current = { id: nextId++, job }
      slot.worker.postMessage({ type: 'job', id: slot.current.id, job })
    }
  }

  for (let i = 0; i < size; i++) {
    const slot = { worker: null, state: 'starting', current: null, affinity: null, startFailures: 0 }
    slots.push(slot)
    start(slot)
  }

  return {
    size,

    submit(jobs) {
      if (disposed) return
      if (broken) {
        for (const job of jobs) fail(job, broken)
        return
      }
      queue.push(jobs)
      pump()
    },

    request(job) {
      if (!isReplay(job)) throw new Error(`${job.kind} is not a download`)
      return new Promise((resolve, reject) => {
        if (disposed) return reject(new Cancelled())
        if (broken) return reject(new Error(broken))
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
      for (const slot of slots) {
        slot.worker?.terminate()
        slot.worker = null
      }
      queue.clear()
      for (const request of requests.values()) request.reject(new Cancelled())
      requests.clear()
    },
  }
}

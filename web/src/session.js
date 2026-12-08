// One map's measuring: the report, the measurer that fills it in, and what reorders or restarts
// it. A changed boost drops the measurer and starts a new one on what is still to do (every
// patch, and whatever income or gas had not come in yet).

import { ranker } from './measure/queue.js'
import { applyFailure, applyResult, createReport, pendingJobs, setBoost } from './report.js'

/**
 * `info` is the map as the bindings describe it; `makeMeasurer({ rank, onResult, onFailure })`
 * makes a measurer (pool.js); `onChange(job)` is called after every stored result, and with
 * `null` when the report changed as a whole.
 */
export function createSession({ info, fileName, boost, makeMeasurer, onChange }) {
  const report = createReport({ fileName, ...info, boost })
  const starts = new Set(report.bases.filter(b => b.start != null).map(b => b.index))
  let focus = { base: report.bases[0]?.index ?? 0, race: 'terran' }
  let measurer = null
  let disposed = false

  const rank = () => ranker({ focus, starts })
  const onResult = (job, value) => {
    if (!disposed && applyResult(report, job, value)) onChange(job)
  }
  const onFailure = (job, message) => {
    if (!disposed && applyFailure(report, job, message)) onChange(job)
  }

  function launch() {
    measurer?.dispose()
    measurer = makeMeasurer({ rank: rank(), onResult, onFailure })
    measurer.submit(pendingJobs(report))
  }

  launch()

  return {
    report,
    get focus() { return focus },
    get workers() { return measurer.size },

    setFocus(next) {
      if (next.base === focus.base && next.race === focus.race) return
      focus = { base: next.base, race: next.race }
      measurer.reprioritize(rank())
    },

    setBoost(next) {
      if (next === report.boost) return
      setBoost(report, next)
      launch()
      onChange(null)
    },

    /** A replay of one patch with the current boost: a promise of the file's bytes. */
    patchReplay(base, race, patch) {
      return measurer.request({ kind: 'patchReplay', base, race, patch, boost: report.boost })
    },

    /** A replay of one patch's setup: the worker moved to its point first, then sent. */
    setupReplay(base, race, patch) {
      return measurer.request({ kind: 'setupReplay', base, race, patch })
    },

    /** A replay of `workers` workers left alone. */
    workersReplay(base, race, workers) {
      return measurer.request({ kind: 'workersReplay', base, race, workers, frames: 3000 })
    },

    dispose() {
      disposed = true
      measurer?.dispose()
    },
  }
}

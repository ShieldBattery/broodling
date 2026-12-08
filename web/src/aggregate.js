// The numbers the report derives from the measurements: sums over a base's patches, how far
// apart the start locations are, the gain from boosting, and the rules that mark a slow patch or
// a last worker worth adding. The rules are the command line's.

import { isMeasured, isPending } from './report.js'

/** A patch is slow when its plain trip is more than this much longer than the base's median. */
export const SLOW = 1.1
/** A last worker on a geyser is worth a word when it adds more than this. */
export const WORTH_SAYING = 1.05

/** The percent by which `to` exceeds `from`. */
export const percentOver = (from, to) => (to / from - 1) * 100

/** A patch's rate with the chosen boost, or `null` when that boost was not measured. */
export function boostedRate(patch, boost) {
  if (!patch) return null
  if (boost === 'both') return patch.both ?? patch.return_cargo ?? null
  if (boost === 'return') return patch.return_cargo ?? null
  return null
}

/** A patch's gain from boosting in percent, or `null`. */
export function patchGain(patch, boost) {
  const boosted = boostedRate(patch, boost)
  return boosted ? percentOver(patch.plain.per_minute, boosted.per_minute) : null
}

/**
 * Where a patch's setup moves the worker before it is sent, `{ x, y }` in map pixels, or `null`
 * when the setup was not measured or the plain right click already takes the fastest path.
 */
export function setupMove(patch) {
  const to = patch?.setup?.move_to
  return to ? { x: to[0], y: to[1] } : null
}

/** A patch's gain from its setup in percent: 0 when it has no point to move to; `null` unmeasured. */
export function setupGain(patch) {
  return patch?.setup ? percentOver(patch.plain.per_minute, patch.setup.per_minute) : null
}

/**
 * A race's minerals a minute at a base with one worker a patch, summed over its patches: left
 * alone (`plain`), from each patch's setup (`setup`) and with the boost (`boosted`), the last
 * two `null` when not measured. `state` is `pending` while a patch is, `missing` when a patch has no rate (its job failed or
 * the worker made no two deposits), and otherwise `done`.
 */
export function baseSums(entry, boost) {
  const patches = entry.patches
  if (patches.length === 0) return { state: 'missing' }
  if (patches.some(isPending)) return { state: 'pending' }
  if (!patches.every(isMeasured)) return { state: 'missing' }
  const sum = rates => (rates.every(Boolean) ? rates.reduce((total, r) => total + r.per_minute, 0) : null)
  const plain = sum(patches.map(p => p.plain))
  const setup = sum(patches.map(p => p.setup))
  const boosted = sum(patches.map(p => boostedRate(p, boost)))
  return { state: 'done', plain, setup, boosted, gain: boosted == null ? null : percentOver(plain, boosted) }
}

/**
 * How far apart the start locations' sums are, for one race: the lowest and highest start
 * (`{ base, value }`) and the percent between them, without commands (`plain`), from each
 * patch's setup (`setup`, `null` when not measured) and with the boost (`boosted`, `null` when
 * boosting is off). `pending` until every start is in; `null`
 * when the map has fewer than two start locations.
 */
export function startSpread(report, race, boost) {
  const starts = report.bases.filter(b => b.start != null)
  if (starts.length < 2) return null
  const sums = starts.map(base => ({ base, sums: baseSums(base.byRace[race], boost) }))
  if (sums.some(s => s.sums.state === 'pending')) return { pending: true }
  const done = sums.filter(s => s.sums.state === 'done')
  const spread = pick => {
    const values = done.map(s => ({ base: s.base, value: pick(s.sums) }))
    if (values.length < 2 || values.some(v => v.value == null)) return null
    const low = values.reduce((a, b) => (b.value < a.value ? b : a))
    const high = values.reduce((a, b) => (b.value > a.value ? b : a))
    return { low, high, percent: percentOver(low.value, high.value) }
  }
  return {
    pending: false,
    // Starts whose patches could not all be measured are left out of the comparison.
    missing: sums.filter(s => s.sums.state === 'missing').map(s => s.base),
    plain: spread(s => s.plain),
    setup: spread(s => s.setup),
    boosted: boost === 'none' ? null : spread(s => s.boosted),
  }
}

export function median(values) {
  if (values.length === 0) return NaN
  const sorted = [...values].sort((a, b) => a - b)
  const mid = sorted.length >> 1
  return sorted.length % 2 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2
}

/**
 * Which patches are slow: a plain trip more than 10% longer than the median of the base's
 * measured patches. `null` while a patch is pending, since the median would still move.
 */
export function slowPatches(entry) {
  if (entry.patches.some(isPending)) return null
  const trips = entry.patches.filter(isMeasured).map(p => p.plain.frames_per_trip)
  const mid = median(trips)
  return entry.patches.map(p => isMeasured(p) && p.plain.frames_per_trip > mid * SLOW)
}

/**
 * The last point of a curve against the one before, when it adds more than 5%:
 * `{ workers, percent }`, else `null`. `points` are the curve's slots in worker order.
 */
export function lastWorkerGain(points) {
  if (points.length < 2) return null
  const [before, last] = points.slice(-2)
  if (!isMeasured(before) || !isMeasured(last)) return null
  if (!(before.per_minute > 0) || !(last.per_minute > before.per_minute * WORTH_SAYING)) return null
  return { workers: last.workers, percent: percentOver(before.per_minute, last.per_minute) }
}

import assert from 'node:assert/strict'
import test from 'node:test'
import {
  baseSums, boostedRate, lastWorkerGain, median, patchGain, percentOver, slowPatches, startSpread,
} from './aggregate.js'
import { income, info, patch } from './fixtures.mjs'
import { applyFailure, applyResult, createReport } from './report.js'

const close = (actual, expected, eps = 1e-9) => assert.ok(Math.abs(actual - expected) < eps, `${actual} != ${expected}`)

function filled(boost, trips) {
  const r = createReport({ fileName: 'x.scx', ...info(), boost })
  for (const [base, pairs] of Object.entries(trips)) {
    pairs.forEach((frames, p) => {
      applyResult(r, { kind: 'patch', base: Number(base), race: 'terran', patch: p, boost }, patch(...frames))
    })
  }
  return r
}

test('the boosted rate follows the chosen boost', () => {
  const p = patch(150, 140, 130)
  assert.equal(boostedRate(p, 'none'), null)
  assert.equal(boostedRate(p, 'return').frames_per_trip, 140)
  assert.equal(boostedRate(p, 'both').frames_per_trip, 130)
  assert.equal(boostedRate(patch(150, 140), 'both').frames_per_trip, 140)
  close(patchGain(p, 'return'), (150 / 140 - 1) * 100)
  assert.equal(patchGain(p, 'none'), null)
  close(percentOver(584, 595), 1.8835616438356)
})

test('sums wait for every patch and say when one is missing', () => {
  const r = filled('return', { 0: [[150, 140], [200, 160]] })
  const sums = baseSums(r.bases[0].byRace.terran, 'return')
  assert.equal(sums.state, 'done')
  close(sums.plain, patch(150).plain.per_minute + patch(200).plain.per_minute)
  close(sums.boosted, patch(140).plain.per_minute + patch(160).plain.per_minute)
  close(sums.gain, percentOver(sums.plain, sums.boosted))
  assert.equal(baseSums(r.bases[1].byRace.terran, 'return').state, 'pending')
  applyResult(r, { kind: 'patch', base: 1, race: 'terran', patch: 0, boost: 'return' }, patch(150, 150))
  applyResult(r, { kind: 'patch', base: 1, race: 'terran', patch: 1, boost: 'return' }, null)
  assert.equal(baseSums(r.bases[1].byRace.terran, 'return').state, 'missing')
  const off = filled('none', { 0: [[150], [200]] })
  assert.equal(baseSums(off.bases[0].byRace.terran, 'none').boosted, null)
})

test('the start locations\' spread names the lowest and highest', () => {
  const r = filled('return', { 0: [[150, 140], [150, 140]], 1: [[160, 150], [200, 160]] })
  const spread = startSpread(r, 'terran', 'return')
  assert.equal(spread.pending, false)
  assert.equal(spread.plain.low.base.name, "Start 2 (6 o'clock)")
  assert.equal(spread.plain.high.base.name, "Start 1 (12 o'clock)")
  close(spread.plain.percent, percentOver(spread.plain.low.value, spread.plain.high.value))
  assert.equal(spread.boosted.low.base.number, 2)
  // Other bases are not start locations and do not count, measured or not.
  assert.deepEqual(spread.missing, [])
  assert.equal(startSpread(r, 'zerg', 'return').pending, true)
  assert.equal(startSpread(filled('none', { 0: [[1], [1]], 1: [[2], [2]] }), 'terran', 'none').boosted, null)
})

test('a start whose patches failed is left out and named', () => {
  const r = filled('return', { 0: [[150, 140], [150, 140]], 1: [[160, 150]] })
  applyFailure(r, { kind: 'patch', base: 1, race: 'terran', patch: 1, boost: 'return' }, 'boom')
  const spread = startSpread(r, 'terran', 'return')
  assert.deepEqual(spread.missing.map(b => b.number), [2])
  assert.equal(spread.plain, null)
})

test('a map with one start location has no spread', () => {
  const one = info()
  one.bases[1].start = null
  const r = createReport({ ...one, boost: 'none' })
  assert.equal(startSpread(r, 'terran', 'none'), null)
})

test('a patch is slow when its plain trip is over 10% longer than the median', () => {
  assert.equal(median([3, 1, 2]), 2)
  assert.equal(median([4, 1, 2, 3]), 2.5)
  const entry = { patches: [patch(150), patch(152), patch(166), patch(168)] }
  // Median 159: 166 is 4.4% longer, 168 is 5.7%.
  assert.deepEqual(slowPatches(entry), [false, false, false, false])
  entry.patches.push(patch(176))
  // Median 166; the limit is 182.6 frames.
  assert.deepEqual(slowPatches(entry), [false, false, false, false, false])
  entry.patches.push(patch(200), null)
  // Median of the six measured is 167; 200 frames is 19.8% over, the unmeasured patch is not slow.
  assert.deepEqual(slowPatches(entry), [false, false, false, false, false, true, false])
  assert.equal(slowPatches({ patches: [patch(150), undefined] }), null)
})

test('a last worker is worth a word when it adds more than 5%', () => {
  assert.deepEqual(lastWorkerGain([income(2, 100), income(3, 150), income(4, 187.5)]), { workers: 4, percent: 25 })
  assert.equal(lastWorkerGain([income(2, 100), income(3, 150), income(4, 157.5)]), null)
  assert.equal(lastWorkerGain([income(2, 100), income(3, 150), income(4, 157.6)]).workers, 4)
  assert.equal(lastWorkerGain([income(3, 150), undefined]), null)
  assert.equal(lastWorkerGain([income(3, 150), { error: 'x' }]), null)
  assert.equal(lastWorkerGain([income(4, 150)]), null)
})

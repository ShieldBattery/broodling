import assert from 'node:assert/strict'
import test from 'node:test'
import { info, patch } from '../fixtures.mjs'
import { applyFailure, applyResult, createReport } from '../report.js'
import { spreadSentence } from './summary.js'

/** Each start's two patches with the same trip, plain then with Return Cargo. */
function measured(trips, boost = 'return') {
  const r = createReport({ fileName: 'x.scx', ...info(), boost })
  trips.forEach(([plain, ret], base) => {
    for (const p of [0, 1]) applyResult(r, { kind: 'patch', base, race: 'terran', patch: p, boost }, patch(plain, ret))
  })
  return r
}

test('the start locations in plain words, lowest and highest named', () => {
  // Two patches of 8 minerals a trip: 2 * 8 * 60000 / 42 / frames a minute.
  const r = measured([[160, 150], [150, 150]])
  assert.equal(spreadSentence(r, 'terran', 'return'),
    'Terran: 143 (Start 1) to 152 (Start 2) minerals a minute, 6.7% apart. With Return Cargo: 152 at every start location.')
  assert.equal(spreadSentence(measured([[160], [150]], 'none'), 'terran', 'none'),
    'Terran: 143 (Start 1) to 152 (Start 2) minerals a minute, 6.7% apart.')
  assert.equal(spreadSentence(r, 'zerg', 'return'), 'Zerg: measuring…')
})

test('starts that could not be measured are said', () => {
  const r = measured([[160, 150]])
  applyFailure(r, { kind: 'patch', base: 1, race: 'terran', patch: 0, boost: 'return' }, 'boom')
  applyFailure(r, { kind: 'patch', base: 1, race: 'terran', patch: 1, boost: 'return' }, 'boom')
  assert.equal(spreadSentence(r, 'terran', 'return'),
    'Terran: too few start locations could be measured to compare. Left out, not fully measured: Start 2.')
  for (const p of [0, 1]) applyFailure(r, { kind: 'patch', base: 0, race: 'terran', patch: p, boost: 'return' }, 'boom')
  assert.equal(spreadSentence(r, 'terran', 'return'), 'Terran: the start locations could not be measured; each base lists its problems.')
})

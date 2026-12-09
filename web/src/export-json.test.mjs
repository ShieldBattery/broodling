import assert from 'node:assert/strict'
import test from 'node:test'
import { surveyJson } from './export-json.js'
import { income, info, patch } from './fixtures.mjs'
import { allJobs, applyFailure, applyResult, createReport } from './report.js'

function complete(boost) {
  const r = createReport({ fileName: 'x.scx', ...info(), boost })
  for (const job of allJobs(r)) {
    applyResult(r, job, job.kind === 'patch' ? patch(150, boost === 'none' ? null : 140) : income(job.workers, job.workers * 50))
  }
  return r
}

test('the download has the command line\'s shape, members in its order', () => {
  const text = surveyJson(complete('return'))
  assert.ok(text.startsWith('{"width":4096,"height":3072,"bases":[\n{"number":1,'))
  assert.ok(text.endsWith('\n]}\n'))
  // One line a base, as the command line writes it.
  assert.equal(text.split('\n').length, 3 + 3)
  const json = JSON.parse(text)
  const base = json.bases[0]
  assert.deepEqual(Object.keys(base), ['number', 'name', 'start', 'depot', 'minerals', 'geysers', 'races'])
  assert.deepEqual(base.races.map(r => r.race), ['Terran', 'Protoss', 'Zerg'])
  const race = base.races[0]
  assert.deepEqual(Object.keys(race), ['race', 'patches', 'income', 'gas', 'problems'])
  assert.deepEqual(Object.keys(race.patches[0]), ['plain', 'return_cargo', 'both', 'setup'])
  assert.deepEqual(Object.keys(race.patches[0].plain), ['trips', 'frames_per_trip', 'per_minute'])
  assert.deepEqual(Object.keys(race.patches[0].setup), ['trips', 'frames_per_trip', 'per_minute', 'move_to', 'cost', 'paths'])
  assert.equal(race.patches[0].both, null)
  assert.deepEqual(race.income, [{ workers: 2, per_minute: 100 }, { workers: 3, per_minute: 150 }])
  assert.deepEqual(race.gas, [[100, 150, 200].map((per_minute, i) => ({ workers: i + 2, per_minute }))])
  assert.deepEqual(race.problems, [])
  // No page-only members leak out.
  assert.equal(base.workers, undefined)
  assert.equal(base.byRace, undefined)
})

test('a setup goes out as the bindings gave it, and a patch without one has it null', () => {
  const r = complete('return')
  const moved = patch(175, 150, null, { frames: 150, moveTo: [3904, 144], paths: [[150, 74], [175.4, 18]] })
  applyResult(r, { kind: 'patch', base: 0, race: 'zerg', patch: 1, boost: 'return' }, moved)
  applyResult(r, { kind: 'patch', base: 0, race: 'zerg', patch: 0, boost: 'return' }, { ...patch(150), setup: undefined })
  const zerg = JSON.parse(surveyJson(r)).bases[0].races[2]
  assert.deepEqual(zerg.patches[1].setup, moved.setup)
  assert.deepEqual(zerg.patches[1].setup.move_to, [3904, 144])
  assert.equal(zerg.patches[0].setup, null)
})

test('bases are listed by number, whatever the page\'s order', () => {
  const r = complete('none')
  r.bases.reverse()
  assert.deepEqual(JSON.parse(surveyJson(r)).bases.map(b => b.number), [1, 2, 3])
})

test('failures leave a patch null and an income point out, with the problem said', () => {
  const r = complete('return')
  applyFailure(r, { kind: 'patch', base: 2, race: 'zerg', patch: 0, boost: 'return' }, 'boom')
  applyFailure(r, { kind: 'income', base: 2, race: 'zerg', workers: 2 }, 'bang')
  const zerg = JSON.parse(surveyJson(r)).bases[2].races[2]
  assert.equal(zerg.patches[0], null)
  assert.deepEqual(zerg.income.map(p => p.workers), [3])
  assert.deepEqual(zerg.problems, ['patch 1: boom', 'income of 2 workers: bang'])
})

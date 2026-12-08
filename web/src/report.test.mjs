import assert from 'node:assert/strict'
import test from 'node:test'
import { income, info, patch } from './fixtures.mjs'
import {
  allJobs, applyFailure, applyResult, baseAt, createReport, failures, groupProblems, pendingJobs, problemItems, problems,
  progress, setBoost,
} from './report.js'

const report = () => createReport({ fileName: 'x.scx', ...info(), boost: 'return' })

test('start locations come first and keep their bindings index', () => {
  const r = report()
  assert.deepEqual(r.bases.map(b => b.index), [0, 1, 2])
  assert.equal(r.width, 4096)
  assert.equal(r.height, 3072)
  const shuffled = createReport({ ...info(), bases: info().bases.reverse(), boost: 'none' })
  assert.deepEqual(shuffled.bases.map(b => b.start), [2, 1, null])
  assert.deepEqual(shuffled.bases.map(b => b.index), [1, 0, 2])
})

test('every base, race, patch, worker count and geyser is a job', () => {
  const jobs = allJobs(report())
  // 3 bases, 3 races: 2 patches, 2 income points and 3 gas points each.
  assert.equal(jobs.length, 3 * 3 * (2 + 2 + 3))
  assert.deepEqual(jobs[0], { kind: 'patch', base: 0, race: 'terran', patch: 0, boost: 'return' })
  assert.ok(jobs.some(j => j.kind === 'gas' && j.workers === 4 && j.geyser === 0))
})

test('results fill slots; patches of another boost and unknown slots are refused', () => {
  const r = report()
  assert.ok(applyResult(r, { kind: 'patch', base: 1, race: 'zerg', patch: 1, boost: 'return' }, patch(150, 140)))
  assert.equal(r.bases[1].byRace.zerg.patches[1].plain.frames_per_trip, 150)
  assert.equal(applyResult(r, { kind: 'patch', base: 1, race: 'zerg', patch: 0, boost: 'none' }, patch(1)), false)
  assert.equal(applyResult(r, { kind: 'income', base: 1, race: 'zerg', workers: 7 }, income(7, 1)), false)
  assert.equal(applyResult(r, { kind: 'patch', base: 9, race: 'zerg', patch: 0, boost: 'return' }, patch(1)), false)
  assert.ok(applyResult(r, { kind: 'gas', base: 2, race: 'terran', geyser: 0, workers: 3 }, income(3, 160)))
  assert.equal(baseAt(r, 2).byRace.terran.gas[0][1].per_minute, 160)
})

test('progress counts results and failures as done', () => {
  const r = report()
  const jobs = allJobs(r)
  assert.deepEqual(progress(r), { done: 0, total: jobs.length, complete: false })
  applyResult(r, jobs[0], patch(150))
  applyFailure(r, jobs[1], 'boom')
  assert.equal(progress(r).done, 2)
  assert.equal(pendingJobs(r).length, jobs.length - 2)
  for (const job of jobs) applyResult(r, job, job.kind === 'patch' ? patch(150) : income(job.workers, 1))
  assert.equal(progress(r).complete, true)
})

test('a new boost makes every patch pending and keeps income and gas', () => {
  const r = report()
  for (const job of allJobs(r)) applyResult(r, job, job.kind === 'patch' ? patch(150) : income(job.workers, 1))
  setBoost(r, 'both')
  const pending = pendingJobs(r)
  assert.equal(pending.length, 3 * 3 * 2)
  assert.ok(pending.every(j => j.kind === 'patch' && j.boost === 'both'))
})

test('problems are said in the command line\'s words', () => {
  const r = report()
  const base = r.bases[0]
  applyResult(r, { kind: 'patch', base: 0, race: 'protoss', patch: 1, boost: 'return' }, null)
  applyFailure(r, { kind: 'patch', base: 0, race: 'protoss', patch: 0, boost: 'return' }, 'time not implemented')
  applyFailure(r, { kind: 'income', base: 0, race: 'protoss', workers: 3 }, 'oops')
  applyFailure(r, { kind: 'gas', base: 0, race: 'protoss', geyser: 0, workers: 4 }, 'no gas')
  assert.deepEqual(problems(base, 'protoss'), [
    'patch 1: time not implemented',
    'patch 2: the worker made no two deposits',
    'income of 3 workers: oops',
    'gas of 4 workers at geyser 1: no gas',
  ])
  assert.deepEqual(problems(base, 'terran'), [])
  assert.deepEqual(failures(r), { count: 3, first: 'time not implemented' })
})

test('problems with the same message are grouped', () => {
  const r = report()
  for (const patch of [0, 1]) applyFailure(r, { kind: 'patch', base: 0, race: 'zerg', patch, boost: 'return' }, 'time')
  applyResult(r, { kind: 'patch', base: 0, race: 'terran', patch: 0, boost: 'return' }, null)
  applyFailure(r, { kind: 'income', base: 0, race: 'zerg', workers: 2 }, 'time')
  const items = ['terran', 'zerg'].flatMap(race => problemItems(r.bases[0], race).map(p => ({ ...p, what: `${race} ${p.what}` })))
  assert.deepEqual(groupProblems(items), [
    { message: 'the worker made no two deposits', items: ['terran patch 1'] },
    { message: 'time', items: ['zerg patch 1', 'zerg patch 2', 'zerg income of 2 workers'] },
  ])
})

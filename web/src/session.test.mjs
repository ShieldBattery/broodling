import assert from 'node:assert/strict'
import test from 'node:test'
import { income, info, patch } from './fixtures.mjs'
import { jobId } from './measure/queue.js'
import { progress } from './report.js'
import { createSession } from './session.js'

/** A measurer that keeps what it is given, for the test to answer by hand. */
function fakeMeasurers() {
  const made = []
  const make = ({ rank, onResult, onFailure }) => {
    const m = {
      size: 3, rank, onResult, onFailure, submitted: [], disposed: false, requested: [],
      submit(jobs) { this.submitted.push(...jobs) },
      request(job) { this.requested.push(job); return Promise.resolve(new ArrayBuffer(1)) },
      reprioritize(r) { this.rank = r },
      dispose() { this.disposed = true },
    }
    made.push(m)
    return m
  }
  return { made, make }
}

const answer = job => (job.kind === 'patch' ? patch(150, 140) : income(job.workers, 1))

test('a session submits every job and stores what comes back', () => {
  const { made, make } = fakeMeasurers()
  const changes = []
  const s = createSession({ info: info(), fileName: 'x.scx', boost: 'return', makeMeasurer: make, onChange: j => changes.push(j) })
  assert.equal(made.length, 1)
  assert.equal(made[0].submitted.length, 63)
  assert.equal(s.workers, 3)
  const [first] = made[0].submitted
  made[0].onResult(first, answer(first))
  made[0].onFailure(made[0].submitted[1], 'boom')
  assert.deepEqual(changes, [first, made[0].submitted[1]])
  assert.equal(progress(s.report).done, 2)
})

test('the first start location and Terran are the focus to begin with, and focus reorders', () => {
  const { made, make } = fakeMeasurers()
  const s = createSession({ info: info(), fileName: 'x.scx', boost: 'return', makeMeasurer: make, onChange() {} })
  assert.deepEqual(s.focus, { base: 0, race: 'terran' })
  const before = made[0].rank
  s.setFocus({ base: 2, race: 'zerg' })
  assert.notEqual(made[0].rank, before)
  assert.equal(made[0].rank({ kind: 'gas', base: 2, race: 'zerg', geyser: 0, workers: 2 })[0], 0)
})

test('a new boost restarts the measurer on the patches and on what was still to come', () => {
  const { made, make } = fakeMeasurers()
  const changes = []
  const s = createSession({ info: info(), fileName: 'x.scx', boost: 'return', makeMeasurer: make, onChange: j => changes.push(j) })
  const old = made[0]
  for (const job of old.submitted.filter(j => j.kind !== 'gas')) old.onResult(job, answer(job))
  s.setBoost('both')
  assert.equal(old.disposed, true)
  assert.equal(made.length, 2)
  const resubmitted = made[1].submitted
  assert.equal(resubmitted.filter(j => j.kind === 'patch').length, 18)
  assert.ok(resubmitted.filter(j => j.kind === 'patch').every(j => j.boost === 'both'))
  assert.equal(resubmitted.filter(j => j.kind === 'income').length, 0)
  assert.equal(resubmitted.filter(j => j.kind === 'gas').length, 27)
  assert.equal(changes.at(-1), null)
  // A late answer from the old measurer for the old boost is not stored.
  const stale = old.submitted.find(j => j.kind === 'patch')
  old.onResult(stale, answer(stale))
  assert.equal(s.report.bases[0].byRace.terran.patches[0], undefined)
  s.setBoost('both')
  assert.equal(made.length, 2)
})

test('replays ask for the current boost and the documented length', async () => {
  const { made, make } = fakeMeasurers()
  const s = createSession({ info: info(), fileName: 'x.scx', boost: 'none', makeMeasurer: make, onChange() {} })
  await s.patchReplay(1, 'protoss', 1)
  await s.setupReplay(1, 'protoss', 1)
  await s.workersReplay(0, 'zerg', 3)
  assert.deepEqual(made[0].requested.map(jobId),
    ['patchReplay/1/protoss/1/none', 'setupReplay/1/protoss/1', 'workersReplay/0/zerg/3/3000'])
  s.dispose()
  assert.equal(made[0].disposed, true)
})

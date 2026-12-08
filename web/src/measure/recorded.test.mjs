import assert from 'node:assert/strict'
import test from 'node:test'
import { setImmediate } from 'node:timers/promises'
import { patch } from '../fixtures.mjs'
import { ranker } from './queue.js'
import { createRecordedMeasurer, recordedResult } from './recorded.js'

const recording = {
  width: 4096,
  height: 4096,
  bases: [{
    number: 1,
    races: [{
      race: 'Terran',
      patches: [patch(150, 140, 130, { frames: 145, moveTo: [3904, 144], paths: [[145, 30], [150, 42]] }), null],
      income: [{ workers: 9, per_minute: 595 }],
      gas: [[{ workers: 3, per_minute: 160 }]],
      problems: [],
    }],
  }],
}

test('a recording answers as the bindings would for the boost asked', () => {
  const job = boost => ({ kind: 'patch', base: 0, race: 'terran', patch: 0, boost })
  const none = recordedResult(recording, job('none'))
  assert.equal(none.return_cargo, null)
  assert.equal(none.both, null)
  assert.equal(recordedResult(recording, job('return')).both, null)
  assert.equal(recordedResult(recording, job('both')).both.frames_per_trip, 130)
  // The setup does not depend on the boost; it is answered for every one.
  for (const boost of ['none', 'return', 'both']) {
    assert.deepEqual(recordedResult(recording, job(boost)).setup, recording.bases[0].races[0].patches[0].setup)
  }
  assert.equal(recordedResult(recording, { ...job('return'), patch: 1 }), null)
  assert.deepEqual(recordedResult(recording, { kind: 'income', base: 0, race: 'terran', workers: 9 }), { workers: 9, per_minute: 595 })
  assert.equal(recordedResult(recording, { kind: 'gas', base: 0, race: 'terran', geyser: 0, workers: 3 }).per_minute, 160)
})

test('what a recording lacks is an error', () => {
  const noBoth = { bases: [{ number: 1, races: [{ race: 'Terran', patches: [patch(150, 140)], income: [], gas: [] }] }] }
  assert.throws(() => recordedResult(noBoth, { kind: 'patch', base: 0, race: 'terran', patch: 0, boost: 'both' }), /re-click/)
  const noSetup = { bases: [{ number: 1, races: [{ race: 'Terran', patches: [{ ...patch(150), setup: null }], income: [], gas: [] }] }] }
  assert.throws(() => recordedResult(noSetup, { kind: 'patch', base: 0, race: 'terran', patch: 0, boost: 'none' }), /no setups/)
  assert.throws(() => recordedResult(recording, { kind: 'income', base: 0, race: 'zerg', workers: 9 }), /no zerg/)
  assert.throws(() => recordedResult(recording, { kind: 'income', base: 0, race: 'terran', workers: 10 }), /not in the recording/)
  assert.throws(() => recordedResult(recording, { kind: 'patchReplay', base: 0, race: 'terran', patch: 0, boost: 'none' }), /replays/)
  assert.throws(() => recordedResult(recording, { kind: 'setupReplay', base: 0, race: 'terran', patch: 0 }), /replays/)
})

test('the recorded measurer delivers every job and rejects downloads', async () => {
  const results = []
  const failed = []
  const m = createRecordedMeasurer({
    recording,
    rank: ranker({ focus: null, starts: new Set([0]) }),
    onResult: (job, value) => results.push(job.kind),
    onFailure: (job, message) => failed.push(message),
    size: 2,
    schedule: fn => { queueMicrotask(fn); return {} },
    cancel: () => {},
  })
  m.submit([
    { kind: 'gas', base: 0, race: 'terran', geyser: 0, workers: 3 },
    { kind: 'patch', base: 0, race: 'terran', patch: 0, boost: 'return' },
    { kind: 'income', base: 0, race: 'terran', workers: 7 },
  ])
  await assert.rejects(m.request({ kind: 'patchReplay', base: 0, race: 'terran', patch: 0, boost: 'return' }), /replays/)
  for (let i = 0; i < 10; i++) await setImmediate()
  assert.deepEqual(results, ['patch', 'gas'])
  assert.deepEqual(failed, ['not in the recording'])
})

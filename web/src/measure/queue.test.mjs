import assert from 'node:assert/strict'
import test from 'node:test'
import { info } from '../fixtures.mjs'
import { allJobs, createReport } from '../report.js'
import { createQueue, fieldGroup, jobId, ranker } from './queue.js'

const starts = new Set([0, 1])
const jobs = () => allJobs(createReport({ fileName: 'x.scx', ...info(), boost: 'return' }))
const label = job => jobId(job)

function drain(queue, options) {
  const out = []
  for (let job = queue.take(options); job; job = queue.take(options)) out.push(job)
  return out
}

test('patches before income before gas, start locations before other bases', () => {
  const queue = createQueue(ranker({ focus: null, starts }))
  queue.push(jobs().reverse())
  const order = drain(queue)
  const kinds = order.map(j => j.kind)
  assert.equal(kinds.lastIndexOf('patch') < kinds.indexOf('income'), true)
  assert.equal(kinds.lastIndexOf('income') < kinds.indexOf('gas'), true)
  const patches = order.filter(j => j.kind === 'patch')
  assert.deepEqual(patches.slice(0, 6).map(label), [
    'patch/0/terran/0/return', 'patch/0/terran/1/return', 'patch/0/protoss/0/return',
    'patch/0/protoss/1/return', 'patch/0/zerg/0/return', 'patch/0/zerg/1/return',
  ])
  assert.ok(patches.slice(0, 12).every(j => starts.has(j.base)))
  assert.ok(patches.slice(12).every(j => j.base === 2))
  const gas = order.filter(j => j.kind === 'gas').slice(0, 3)
  assert.deepEqual(gas.map(j => j.workers), [2, 3, 4])
})

test('the selected base and race go first of all, and a new focus reorders the queue', () => {
  const queue = createQueue(ranker({ focus: { base: 2, race: 'zerg' }, starts }))
  queue.push(jobs())
  const first = queue.jobs().slice(0, 7)
  assert.ok(first.every(j => j.base === 2 && j.race === 'zerg'))
  assert.deepEqual(first.map(j => j.kind), ['patch', 'patch', 'income', 'income', 'gas', 'gas', 'gas'])
  queue.reprioritize(ranker({ focus: { base: 1, race: 'protoss' }, starts }))
  assert.deepEqual(queue.jobs().slice(0, 2).map(label), ['patch/1/protoss/0/return', 'patch/1/protoss/1/return'])
})

test('replays jump the queue, first come first served', () => {
  const queue = createQueue(ranker({ focus: null, starts }))
  queue.push(jobs())
  const a = { kind: 'patchReplay', base: 2, race: 'zerg', patch: 1, boost: 'return' }
  const b = { kind: 'workersReplay', base: 1, race: 'terran', workers: 3, frames: 3000 }
  const c = { kind: 'setupReplay', base: 0, race: 'protoss', patch: 4 }
  queue.push([a])
  queue.push([b])
  queue.push([c])
  assert.equal(queue.take({ affinity: '0/terran' }), a)
  assert.equal(queue.take(), b)
  assert.equal(queue.take({ affinity: '0/terran' }), c)
  assert.equal(jobId(c), 'setupReplay/0/protoss/4')
})

test('a worker keeps to the field it holds, and others take fields nobody holds', () => {
  const queue = createQueue(ranker({ focus: null, starts }))
  queue.push(jobs())
  const first = queue.take()
  assert.equal(fieldGroup(first), '0/terran')
  // A second worker skips the field the first one holds.
  const second = queue.take({ claimed: new Set(['0/terran']) })
  assert.equal(fieldGroup(second), '0/protoss')
  // The first worker comes back for its own field's next patch.
  assert.equal(label(queue.take({ affinity: '0/terran', claimed: new Set(['0/protoss']) })), 'patch/0/terran/1/return')
  // Affinity never reaches past the head's tier: once patches are done, income comes in order.
  const rest = drain(createQueueWithIncome(), { affinity: '0/terran' })
  assert.equal(rest[0].kind, 'income')
})

function createQueueWithIncome() {
  const queue = createQueue(ranker({ focus: null, starts }))
  queue.push(jobs().filter(j => j.kind !== 'patch'))
  return queue
}

test('the focused field is spread over every free worker', () => {
  const queue = createQueue(ranker({ focus: { base: 2, race: 'terran' }, starts }))
  queue.push(jobs())
  const a = queue.take({ affinity: '0/zerg' })
  const b = queue.take({ claimed: new Set(['2/terran']) })
  assert.deepEqual([a, b].map(label), ['patch/2/terran/0/return', 'patch/2/terran/1/return'])
})

test('jobs can be removed and the queue cleared', () => {
  const queue = createQueue(ranker({ focus: null, starts }))
  queue.push(jobs())
  const removed = queue.remove(j => j.kind === 'gas')
  assert.equal(removed.length, 27)
  assert.ok(queue.jobs().every(j => j.kind !== 'gas'))
  assert.equal(queue.clear().length, 36)
  assert.equal(queue.size, 0)
  assert.equal(queue.take(), undefined)
})

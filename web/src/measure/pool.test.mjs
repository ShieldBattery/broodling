import assert from 'node:assert/strict'
import test from 'node:test'
import { setImmediate } from 'node:timers/promises'
import { createPoolMeasurer, poolSize } from './pool.js'
import { ranker } from './queue.js'

/** Fake workers: each records what it was sent and answers through `answer(job)`. */
function fakes(answer, { failOpen = null, crashOnStart = 0 } = {}) {
  const spawned = []
  let crashes = crashOnStart
  const spawn = () => {
    const worker = {
      sent: [],
      terminated: false,
      postMessage(message) {
        this.sent.push(message)
        queueMicrotask(() => {
          if (this.terminated) return
          if (message.type === 'open') {
            if (crashes > 0) {
              crashes -= 1
              return this.onerror({ message: 'worker script failed', preventDefault() {} })
            }
            this.onmessage({ data: failOpen ? { type: 'failed', error: failOpen } : { type: 'ready' } })
          } else if (message.type === 'job') {
            this.onmessage({ data: { type: 'done', id: message.id, ...answer(message.job, this) } })
          }
        })
      },
      terminate() { this.terminated = true },
    }
    spawned.push(worker)
    return worker
  }
  return { spawn, spawned }
}

const rank = ranker({ focus: null, starts: new Set([0]) })
const patchJobs = n => Array.from({ length: n }, (_, patch) => ({ kind: 'patch', base: 0, race: 'terran', patch, boost: 'none' }))

function harness(answer, options = {}, size = 2) {
  const { spawn, spawned } = fakes(answer, options)
  const results = []
  const failed = []
  const pool = createPoolMeasurer({
    spawn, bytes: new Uint8Array([1, 2, 3]), module: undefined, size, rank,
    onResult: (job, value) => results.push({ job, value }),
    onFailure: (job, message) => failed.push({ job, message }),
  })
  return { pool, spawned, results, failed }
}

const settle = async () => { for (let i = 0; i < 20; i++) await setImmediate() }

test('the pool size leaves a core to the page and stops at eight', () => {
  assert.deepEqual([1, 2, 4, 9, 32].map(poolSize), [1, 1, 3, 8, 8])
})

test('every job ends in a result, one job at a time per worker', async () => {
  const h = harness(job => ({ result: { patch: job.patch } }))
  h.pool.submit(patchJobs(5))
  await settle()
  assert.deepEqual(h.results.map(r => r.value.patch).sort(), [0, 1, 2, 3, 4])
  assert.equal(h.spawned.length, 2)
  for (const worker of h.spawned) assert.equal(worker.sent[0].type, 'open')
})

test('a failed job is reported and the worker carries on', async () => {
  const h = harness(job => (job.patch === 1 ? { error: 'bad patch' } : { result: {} }))
  h.pool.submit(patchJobs(3))
  await settle()
  assert.deepEqual(h.failed.map(f => [f.job.patch, f.message]), [[1, 'bad patch']])
  assert.equal(h.results.length, 2)
  assert.equal(h.spawned.length, 2)
})

test('a panic replaces the worker, and every job still ends', async () => {
  const h = harness(() => ({ error: 'time not implemented on this platform', fatal: true }))
  h.pool.submit(patchJobs(4))
  await settle()
  assert.equal(h.failed.length, 4)
  assert.ok(h.failed.every(f => f.message === 'time not implemented on this platform'))
  // Two to start with and one more for every panic.
  assert.equal(h.spawned.length, 2 + 4)
  assert.equal(h.spawned.filter(w => !w.terminated).length, 2)
})

test('a map the workers cannot open fails every job, now and later', async () => {
  const h = harness(() => ({ result: {} }), { failOpen: 'not a readable map: bad header' })
  h.pool.submit(patchJobs(3))
  await settle()
  assert.equal(h.failed.length, 3)
  h.pool.submit(patchJobs(1))
  assert.equal(h.failed.length, 4)
  assert.ok(h.failed.every(f => f.message === 'not a readable map: bad header'))
  await assert.rejects(h.pool.request({ kind: 'patchReplay', base: 0, race: 'terran', patch: 0, boost: 'none' }), /bad header/)
})

test('a worker that cannot start twice in a row ends the pool with its message', async () => {
  const h = harness(() => ({ result: {} }), { crashOnStart: 99 }, 1)
  h.pool.submit(patchJobs(2))
  await settle()
  assert.deepEqual(h.failed.map(f => f.message), ['worker script failed', 'worker script failed'])
})

test('one crash on start is retried', async () => {
  const h = harness(() => ({ result: {} }), { crashOnStart: 1 }, 1)
  h.pool.submit(patchJobs(2))
  await settle()
  assert.equal(h.results.length, 2)
})

test('a replay request jumps the queue and resolves to its bytes', async () => {
  const order = []
  const h = harness(job => {
    order.push(job.kind)
    return { result: job.kind === 'patchReplay' ? new ArrayBuffer(4) : {} }
  }, {}, 1)
  h.pool.submit(patchJobs(3))
  await settle()
  h.pool.submit(patchJobs(3).map(j => ({ ...j, race: 'zerg' })))
  const replay = h.pool.request({ kind: 'patchReplay', base: 0, race: 'terran', patch: 2, boost: 'none' })
  const bytes = await replay
  assert.equal(bytes.byteLength, 4)
  await settle()
  // The first zerg patch was sent as soon as it was submitted; the replay goes next.
  assert.deepEqual(order, ['patch', 'patch', 'patch', 'patch', 'patchReplay', 'patch', 'patch'])
  assert.equal(h.results.length, 6)
})

test('dispose stops the workers, drops the queue and cancels downloads', async () => {
  const h = harness(() => ({ result: {} }), {}, 1)
  h.pool.submit(patchJobs(10))
  const replay = h.pool.request({ kind: 'workersReplay', base: 0, race: 'terran', workers: 9, frames: 3000 })
  h.pool.dispose()
  await assert.rejects(replay, { name: 'Cancelled' })
  await settle()
  assert.equal(h.results.length + h.failed.length, 0)
  assert.ok(h.spawned.every(w => w.terminated))
})

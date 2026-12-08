// A measuring worker: one wasm instance and one `MapSurvey` of the map, answering one job at a
// time. Messages in:
//   { type: 'open', bytes, module, describe }   read the map; `describe` also returns its size,
//                                               bases and minimap
//   { type: 'job', id, job }                    run one job (see queue.js)
// Messages out:
//   { type: 'ready', info? } or { type: 'failed', error }
//   { type: 'done', id, result } or { type: 'done', id, error, fatal }
//
// A panic in the wasm code throws a bare `RuntimeError: unreachable` and leaves the instance
// unusable; the panic hook's message goes to `console.error`, so it is kept from there and the
// failure is marked fatal for the pool to replace this worker.

import init, { MapSurvey } from '../../../crates/broodling-wasm/pkg/broodling_wasm.js'

/** The replay length of a worker-count download, in frames. */
const WORKERS_REPLAY_FRAMES = 3000

let survey = null
let panic = null

const consoleError = console.error.bind(console)
console.error = (...args) => {
  panic = args.map(String).join(' ')
  consoleError(...args)
}

const messageOf = error => error?.message || String(error)

/** A byte array's own buffer, to transfer without sending more than the bytes. */
function own(bytes) {
  const whole = bytes.byteOffset === 0 && bytes.byteLength === bytes.buffer.byteLength
  return whole ? bytes.buffer : bytes.slice().buffer
}

function failure(error) {
  const fatal = error instanceof WebAssembly.RuntimeError
  const message = fatal && panic ? panicMessage(panic) : messageOf(error)
  return { error: message, fatal }
}

/** A panic hook line reads `panicked at src/x.rs:1:2:\nmessage`; the message is what matters. */
function panicMessage(line) {
  const at = line.match(/panicked at [^\n]*:\n([\s\S]*)$/)
  return (at ? at[1] : line).trim()
}

/** A wasm image as plain data the page can keep; the wasm object is freed. */
function image(picture) {
  try {
    return { width: picture.width, height: picture.height, rgba: own(picture.rgba) }
  } finally {
    picture.free()
  }
}

function describe() {
  return {
    widthTiles: survey.widthTiles,
    heightTiles: survey.heightTiles,
    bases: JSON.parse(survey.basesJson()),
    minimap: image(survey.minimap(1)),
    // The minimap without its dots: the base drawing puts its own shapes on it.
    terrain: image(survey.terrain(1)),
  }
}

function run(job) {
  switch (job.kind) {
    case 'patch': return JSON.parse(survey.patchJson(job.base, job.race, job.patch, job.boost))
    case 'income': return JSON.parse(survey.incomeJson(job.base, job.race, job.workers))
    case 'gas': return JSON.parse(survey.gasJson(job.base, job.race, job.geyser, job.workers))
    case 'patchReplay': return own(survey.patchReplay(job.base, job.race, job.patch, job.boost))
    case 'setupReplay': return own(survey.setupReplay(job.base, job.race, job.patch))
    case 'workersReplay':
      return own(survey.workersReplay(job.base, job.race, job.workers, job.frames ?? WORKERS_REPLAY_FRAMES))
    default: throw new Error(`unknown job kind ${job.kind}`)
  }
}

self.onmessage = async ({ data }) => {
  if (data.type === 'open') {
    try {
      await init(data.module ? { module_or_path: data.module } : undefined)
      survey = new MapSurvey(new Uint8Array(data.bytes))
      if (data.describe) {
        const info = describe()
        self.postMessage({ type: 'ready', info }, [info.minimap.rgba, info.terrain.rgba])
      } else {
        self.postMessage({ type: 'ready' })
      }
    } catch (error) {
      self.postMessage({ type: 'failed', error: failure(error).error })
    }
  } else if (data.type === 'job') {
    panic = null
    try {
      const result = run(data.job)
      self.postMessage({ type: 'done', id: data.id, result }, result instanceof ArrayBuffer ? [result] : [])
    } catch (error) {
      self.postMessage({ type: 'done', id: data.id, ...failure(error) })
    }
  }
}

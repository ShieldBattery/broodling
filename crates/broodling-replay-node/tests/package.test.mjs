// The package as a consumer gets it: both ways of loading it, the results it reports, and the files
// npm publishes. Run `pnpm run build` first.
import assert from 'node:assert/strict'
import { execSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import path from 'node:path'
import { test } from 'node:test'
import { Worker } from 'node:worker_threads'
import * as esm from '@shieldbattery/broodling-replay'

const commonjs = createRequire(import.meta.url)('@shieldbattery/broodling-replay')
const game = name =>
  readFileSync(new URL(`../../../testdata/games/${name}.rep`, import.meta.url))

for (const [name, api] of [
  ['ES modules', esm],
  ['CommonJS', commonjs],
]) {
  test(`${name}: playReplay reports each player's result`, () => {
    assert.deepEqual(api.playReplay(game('pvp-fighting-spirit-b13515')), {
      frames: 10702,
      exact: true,
      players: [
        { slot: 1, result: 'victorious' },
        { slot: 3, result: 'defeated' },
      ],
    })
  })

  test(`${name}: playReplay throws an Error for a file that is no replay`, () => {
    assert.throws(() => api.playReplay(new Uint8Array([1, 2, 3])), Error)
    // A refused file leaves the module usable
    assert.equal(api.playReplay(game('zvz-gaia-1.16')).players.length, 2)
  })
}

// A worker can only be terminated while it runs JavaScript, so this fails if a whole game is played
// in one call.
test('terminating a worker stops the game it is playing', async () => {
  const data = game('ums-2v2v2v2-unity-b13515')
  const started = performance.now()
  commonjs.playReplay(data)
  const wholeGame = performance.now() - started

  for (let i = 0; i < 5; i++) {
    const worker = new Worker(
      `const { parentPort, workerData } = require('node:worker_threads')
       const { playReplay } = require(workerData.entry)
       parentPort.postMessage('playing')
       playReplay(workerData.data)
       parentPort.postMessage('finished')`,
      {
        eval: true,
        workerData: { entry: path.resolve(import.meta.dirname, '../index.js'), data },
      },
    )
    const messages = []
    await new Promise((resolve, reject) => {
      worker.on('error', reject).on('message', message => {
        messages.push(message)
        resolve()
      })
    })
    await new Promise(resolve => setTimeout(resolve, wholeGame / 10))
    const terminating = performance.now()
    await worker.terminate()
    assert.ok(performance.now() - terminating < wholeGame / 2, 'the worker played on')
    assert.deepEqual(messages, ['playing'])
  }
  // The module still works for the threads that are left
  assert.equal(commonjs.playReplay(game('zvz-gaia-1.16')).players.length, 2)
})

test('the published package holds the module, its types and the licenses', () => {
  const [packed] = JSON.parse(
    execSync('npm pack --dry-run --ignore-scripts --json', {
      cwd: path.resolve(import.meta.dirname, '..'),
      encoding: 'utf8',
    }),
  )
  const files = new Set(packed.files.map(file => file.path))
  for (const file of [
    'index.js',
    'index.d.ts',
    'prebuilds/x64.node',
    'README.md',
    'LICENSE-APACHE',
    'LICENSE-MIT',
  ]) {
    assert.ok(files.has(file), `the published package is missing ${file}`)
  }
})

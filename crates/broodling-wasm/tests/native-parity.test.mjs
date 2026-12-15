// The wasm build must compute exactly what the native build does. The native command line is the
// reference: its JSON for base 1 (index 0) and its replay files are compared with what the wasm
// API returns, as parsed values and as bytes.
//
// Run `pnpm run build` (the wasm package) and `pnpm run build:native` (the command line) first.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { pathToFileURL } from 'node:url'
import { test } from 'node:test'

const crateDir = path.resolve(import.meta.dirname, '..')
const repoDir = path.resolve(crateDir, '../..')
const exe = path.join(
  process.env.CARGO_TARGET_DIR ?? path.join(repoDir, 'target'),
  'release',
  process.platform === 'win32' ? 'broodling-survey.exe' : 'broodling-survey',
)
const mapsDir = process.env.BROODLING_MAPS ?? 'C:/Program Files (x86)/StarCraft/Maps'
const mapName = 'ladder/2024Season1/(4)Fighting_Spirit_1.3.scx'
const mapPath = path.join(mapsDir, ...mapName.split('/'))

// A missing Maps folder skips the test (a failure under BROODLING_REQUIRE_MAPS=1); a Maps folder
// without the map is a mistake in the test.
const skip = !fs.existsSync(mapsDir)
if (skip) {
  const notice = `not checked: no maps folder ${mapsDir}; set BROODLING_MAPS to the install's Maps folder`
  assert.notEqual(process.env.BROODLING_REQUIRE_MAPS, '1', notice)
  console.error(notice)
} else {
  assert.ok(fs.existsSync(mapPath), `the map ${mapName} is not in ${mapsDir}`)
}

const RACES = ['terran', 'zerg']
const BASE = 0

test('the wasm build computes what the native build does', { skip }, async t => {
  const { default: _init, initSync, MapSurvey } = await import(pathToFileURL(path.join(crateDir, 'pkg/broodling_wasm.js')).href)
  initSync({ module: fs.readFileSync(path.join(crateDir, 'pkg/broodling_wasm_bg.wasm')) })

  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'broodling-wasm-'))
  t.after(() => fs.rmSync(tmp, { recursive: true, force: true }))
  const run = (...args) => execFileSync(exe, args, { stdio: ['ignore', 'pipe', 'inherit'] })

  const jsonPath = path.join(tmp, 'survey.json')
  run(mapPath, '--base', String(BASE + 1), '--race', RACES.join(','), '--boost', 'return', '--json', jsonPath)
  const native = JSON.parse(fs.readFileSync(jsonPath, 'utf8'))
  assert.equal(native.bases.length, 1)
  const nativeBase = native.bases[0]

  const survey = new MapSurvey(fs.readFileSync(mapPath))
  t.after(() => survey.free())
  assert.equal(survey.widthTiles * 32, native.width)
  assert.equal(survey.heightTiles * 32, native.height)

  await t.test('the base list', () => {
    const base = JSON.parse(survey.basesJson())[BASE]
    const { workers, gas_workers, races, ...members } = base
    const { races: _races, ...nativeMembers } = nativeBase
    assert.deepEqual(members, nativeMembers)
    assert.deepEqual(races, [])
    assert.deepEqual(gas_workers, [2, 3, 4])
    assert.deepEqual(workers, nativeBase.races[0].income.map(point => point.workers))
  })

  for (const race of RACES) {
    const nativeRace = nativeBase.races.find(r => r.race.toLowerCase() === race)
    assert.ok(nativeRace, `the command line measured ${race}`)
    const base = JSON.parse(survey.basesJson())[BASE]

    await t.test(`${race}: every patch`, () => {
      assert.equal(nativeRace.patches.length, base.minerals.length)
      nativeRace.patches.forEach((expected, patch) => {
        assert.ok(expected.setup, `the command line measured patch ${patch}'s setup`)
        assert.deepEqual(JSON.parse(survey.patchJson(BASE, race, patch, 'return')), expected, `patch ${patch}`)
      })
    })

    await t.test(`${race}: every income point`, () => {
      assert.ok(nativeRace.income.length > 0)
      for (const expected of nativeRace.income) {
        const got = JSON.parse(survey.incomeJson(BASE, race, expected.workers))
        assert.deepEqual(got, expected, `${expected.workers} workers`)
      }
    })

    await t.test(`${race}: every gas point`, () => {
      assert.equal(nativeRace.gas.length, base.geysers.length)
      nativeRace.gas.forEach((curve, geyser) => {
        assert.equal(curve.length, base.gas_workers.length)
        for (const expected of curve) {
          const got = JSON.parse(survey.gasJson(BASE, race, geyser, expected.workers))
          assert.deepEqual(got, expected, `geyser ${geyser}, ${expected.workers} workers`)
        }
      })
    })
  }

  await t.test('a patch replay is the command line replay, byte for byte', () => {
    const out = path.join(tmp, 'patch.rep')
    run('replay', mapPath, '--base', '1', '--race', 'terran', '--patch', '2', '--boost', 'return', '--out', out)
    const got = Buffer.from(survey.patchReplay(BASE, 'terran', 1, 'return'))
    assert.ok(got.equals(fs.readFileSync(out)))
  })

  await t.test('a setup replay is the command line replay, byte for byte', () => {
    // Zerg's second patch at this base is one where a move first puts the worker on a faster path.
    const zerg = nativeBase.races.find(r => r.race === 'Zerg')
    const setup = zerg.patches[1].setup
    assert.ok(setup.move_to, 'the setup moves the worker first')
    assert.ok(setup.paths.length >= 2, 'the patch has a speed slower than the setup')
    assert.ok(setup.paths[0].frames_per_trip < setup.paths[1].frames_per_trip)
    const out = path.join(tmp, 'setup.rep')
    run('replay', mapPath, '--base', '1', '--race', 'zerg', '--patch', '2', '--setup', 'on', '--out', out)
    const got = Buffer.from(survey.setupReplay(BASE, 'zerg', 1))
    assert.ok(got.equals(fs.readFileSync(out)))
  })

  await t.test('a workers replay is the command line replay, byte for byte', () => {
    const out = path.join(tmp, 'workers.rep')
    run('replay', mapPath, '--base', '1', '--race', 'zerg', '--workers', '9', '--frames', '1200', '--out', out)
    const got = Buffer.from(survey.workersReplay(BASE, 'zerg', 9, 1200))
    assert.ok(got.equals(fs.readFileSync(out)))
  })

  await t.test('bad arguments throw', () => {
    assert.throws(() => survey.patchJson(99, 'terran', 0, 'none'), /out of range/)
    assert.throws(() => survey.patchJson(0, 'orc', 0, 'none'), /unknown race/)
    assert.throws(() => survey.patchJson(0, 'terran', 0, 'lots'), /unknown boost/)
    assert.throws(() => survey.setupReplay(0, 'terran', 99), /out of range/)
    assert.equal(JSON.parse(survey.patchJson(0, 'terran', 0, 'none', false)).setup, null)
    assert.throws(() => new MapSurvey(new Uint8Array([1, 2, 3])), /not a readable map/)
  })

  await t.test('the minimap is an image', () => {
    const image = survey.minimap(2)
    assert.equal(image.rgba.length, image.width * image.height * 4)
    image.free()
  })
})

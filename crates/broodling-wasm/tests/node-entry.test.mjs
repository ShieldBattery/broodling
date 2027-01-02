// The package as Node imports it, and the measurements that are kept by base: they have to agree
// with each other, and with the native build, whose rates `broodling-survey/tests/best.rs` pins.
//
// Run `pnpm run build` first. Without the Maps folder (`BROODLING_MAPS`, else the standard
// install) the map test is skipped, unless `BROODLING_REQUIRE_MAPS=1`.
import assert from 'node:assert/strict'
import fs from 'node:fs'
import path from 'node:path'
import { test } from 'node:test'
import init, { MapSurvey, resultsVersion } from '@shieldbattery/broodling'

const mapsDir = process.env.BROODLING_MAPS ?? 'C:/Program Files (x86)/StarCraft/Maps'
const mapPath = path.join(mapsDir, 'ladder/2024Season1/(4)Fighting_Spirit_1.3.scx')
const skip = !fs.existsSync(mapsDir)
if (skip) {
  const notice = `not checked: no maps folder ${mapsDir}; set BROODLING_MAPS to the install's Maps folder`
  assert.notEqual(process.env.BROODLING_REQUIRE_MAPS, '1', notice)
  console.error(notice)
}

test('the package is ready once imported', async () => {
  assert.ok(resultsVersion() >= 1)
  assert.throws(() => new MapSurvey(new Uint8Array([1, 2, 3])), /not a readable map/)
  await init()
  assert.ok(resultsVersion() >= 1)
})

test('what is kept by base', { skip }, async t => {
  const survey = new MapSurvey(fs.readFileSync(mapPath))
  t.after(() => survey.free())
  const best = (...args) => JSON.parse(survey.bestJson(...args))

  await t.test('the rates are the native build’s', () => {
    const { spots, ...rates } = best(0, 'terran', 2)
    assert.deepEqual(rates, { straight: 62.657, best: 64.774 })
    assert.ok(spots.length > 0)
    assert.deepEqual(best(0, 'terran', 0), { straight: 65.097, best: 65.097, spots: [] })
    assert.equal(JSON.parse(survey.gasJson(0, 'terran', 0, 3, true)).per_minute, 305.594)
  })

  await t.test('a result’s own spots give it again', () => {
    const found = best(0, 'zerg', 0)
    assert.ok(found.best > found.straight)
    const again = survey.bestFromJson(0, 'zerg', 0, Uint16Array.from(found.spots.flat()))
    assert.deepEqual(JSON.parse(again), found)
    const none = JSON.parse(survey.bestFromJson(0, 'zerg', 0, new Uint16Array()))
    assert.deepEqual(none, { straight: found.straight, best: found.straight, spots: [] })
  })

  await t.test('pressing Return Cargo gains where it does, and a result’s own moment gives it again', () => {
    const { best: rate, spots } = best(0, 'terran', 2)
    const found = JSON.parse(
      survey.timedReturnJson(0, 'terran', 2, rate, Uint16Array.from(spots.flat())),
    )
    assert.deepEqual([Math.round(found.per_minute), found.acts, found.window], [73, 9, [6, 16]])
    assert.ok([...found.walk, ...found.walk_alone].every(at => at.length === 2))
    const from = Uint16Array.from(found.from ?? [])
    const again = acts => JSON.parse(survey.timedReturnFromJson(0, 'terran', 2, rate, from, acts))
    assert.deepEqual(again(found.acts), found)
    assert.equal(again(30), null)
    const other = best(0, 'protoss', 3)
    assert.equal(survey.timedReturnJson(0, 'protoss', 3, other.best, new Uint16Array()), 'null')
  })

  await t.test('a building beside a geyser gives what the base does once it stands', t => {
    const isBase = ({ depot }) => depot.x === 3808 && depot.y === 1712
    const find = of => JSON.parse(of.basesJson()).findIndex(isBase)
    const { building, spots } = JSON.parse(survey.gasSpotsJson(find(survey), 'protoss', 0))
    assert.equal(building, 0x9c)
    const [{ pos, per_minute: perMinute }] = spots
    assert.deepEqual([pos, Math.round(perMinute)], [[3808, 1824], 306])

    const none = new Uint16Array()
    const built = survey.asItStands(none, Uint16Array.of(building, ...pos), none)
    t.after(() => built.free())
    const gas = JSON.parse(built.gasJson(find(built), 'protoss', 0, 3, true))
    assert.equal(gas.per_minute, perMinute)
    assert.throws(() => survey.gasSpotsJson(0, 'protoss', 9), /geyser/)
  })

  await t.test('every base has its own identity, the same each time', () => {
    const bases = JSON.parse(survey.basesJson())
    const identities = bases.map((_, i) => Buffer.from(survey.baseIdentity(i)).toString('base64'))
    assert.equal(new Set(identities).size, bases.length)
    assert.equal(Buffer.from(survey.baseIdentity(0)).toString('base64'), identities[0])
  })

  await t.test('a running game’s map has the bases there are then', t => {
    const [first, ...others] = JSON.parse(survey.basesJson())
    const identity = (of, i) => Buffer.from(of.baseIdentity(i)).toString('base64')
    const hall = Uint16Array.of(0x6a, first.depot.x, first.depot.y)
    const none = new Uint16Array()

    const untouched = survey.asItStands(none, none, hall)
    t.after(() => untouched.free())
    assert.deepEqual(JSON.parse(untouched.basesJson()), [first, ...others])
    assert.equal(identity(untouched, 0), identity(survey, 0))

    const geyser = Uint16Array.of(0xbc, first.geysers[0].x, first.geysers[0].y)
    const changed = survey.asItStands(geyser, none, hall)
    t.after(() => changed.free())
    const [now] = JSON.parse(changed.basesJson())
    assert.deepEqual(now.minerals, first.minerals)
    assert.deepEqual(now.geysers, [])
    assert.notEqual(identity(changed, 0), identity(survey, 0))
    assert.equal(identity(changed, 1), identity(survey, 1))
    assert.ok(JSON.parse(changed.bestJson(0, 'terran', 0)).straight > 0)
    assert.throws(() => survey.asItStands(Uint16Array.of(1, 2), none, none), /by turns/)
  })

  await t.test('bad arguments throw', () => {
    assert.throws(() => survey.bestJson(0, 'terran', 99), /out of range/)
    assert.throws(() => survey.bestFromJson(0, 'terran', 0, Uint16Array.of(1)), /by turns/)
    assert.throws(() => survey.timedReturnJson(0, 'terran', 99, 65, new Uint16Array()), /out of range/)
    const two = Uint16Array.of(1, 2, 3, 4)
    assert.throws(() => survey.timedReturnFromJson(0, 'terran', 0, 65, two, 9), /one spot/)
    assert.throws(() => survey.baseIdentity(99), /out of range/)
  })
})

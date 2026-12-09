import assert from 'node:assert/strict'
import test from 'node:test'
import {
  costText, fileSize, fileStem, frames, ordinal, percent, rate, replayFileName, shortName, signedPercent, speeds,
  tile,
} from './format.js'

test('rates are whole numbers with a thousands separator, and a dash when there is none', () => {
  assert.equal(rate(594.6), '595')
  assert.equal(rate(1178.4), '1,178')
  assert.equal(rate(null), '–')
  assert.equal(rate(NaN), '–')
})

test('frames and percentages have one decimal', () => {
  assert.equal(frames(174.75), '174.8')
  assert.equal(percent(1.849), '1.8%')
  assert.equal(signedPercent(12.44), '+12.4%')
  assert.equal(signedPercent(-3), '−3.0%')
  assert.equal(signedPercent(0.01), '0.0%')
})

test('a setup\'s cost in words', () => {
  assert.equal(costText({ late: 28, ahead_from: 4 }),
    'First hand-in 28 frames later than a plain right-click\'s; ahead from the 4th hand-in.')
  assert.equal(costText({ late: 1, ahead_from: 2 }),
    'First hand-in 1 frame later than a plain right-click\'s; ahead from the 2nd hand-in.')
  assert.equal(costText({ late: -9, ahead_from: 1 }),
    'First hand-in 9 frames sooner than a plain right-click\'s; ahead from the 1st hand-in.')
  assert.equal(costText({ late: 0, ahead_from: null }),
    'First hand-in on the same frame as a plain right-click\'s; not ahead within the frames measured.')
  assert.equal(costText(null), null)
  assert.equal(costText(undefined), null)
})

test('ordinals', () => {
  assert.deepEqual([1, 2, 3, 4, 11, 12, 13, 21, 22, 103, 111].map(ordinal),
    ['1st', '2nd', '3rd', '4th', '11th', '12th', '13th', '21st', '22nd', '103rd', '111th'])
})

test('tiles and short names', () => {
  assert.equal(tile(4000), 125)
  assert.equal(tile(31), 0)
  assert.equal(shortName("Start 1 (1 o'clock)"), 'Start 1')
  assert.equal(shortName('Base 9 (center)'), 'Base 9')
})

test('replay file names start with the map name and count from 1', () => {
  assert.equal(replayFileName('(4)Fighting_Spirit_1.3.scx', { base: 0, race: 'terran', patch: 2 }),
    '(4)Fighting_Spirit_1.3-base1-terran-patch3.rep')
  assert.equal(replayFileName('(4)CircuitBreakers1.0.scx', { base: 3, race: 'zerg', patch: 5, setup: true }),
    '(4)CircuitBreakers1.0-base4-zerg-patch6-setup.rep')
  assert.equal(replayFileName('Blitz Y.SCM', { base: 4, race: 'zerg', workers: 18 }), 'Blitz Y-base5-zerg-18workers.rep')
  assert.equal(fileStem('a:b?.scx'), 'a_b_')
  assert.equal(fileStem('.scx'), 'map')
})

test('a patch\'s speeds with their shares of the points tried, none for a patch of one speed', () => {
  const path = (frames_per_trip, points) => ({ frames_per_trip, points })
  assert.deepEqual(speeds([path(149.579, 74), path(175.4, 18)]), ['149.6 (80%)', '175.4 (20%)'])
  assert.deepEqual(speeds([path(150, 1), path(160, 1), path(170, 1)]), ['150.0 (33%)', '160.0 (33%)', '170.0 (33%)'])
  assert.deepEqual(speeds([path(150, 0), path(160, 0)]), ['150.0', '160.0'])
  assert.equal(speeds([path(150, 72)]), null)
  assert.equal(speeds([]), null)
  assert.equal(speeds(undefined), null)
})

test('file sizes', () => {
  assert.equal(fileSize(200), '1 KB')
  assert.equal(fileSize(150 * 1024), '150 KB')
  assert.equal(fileSize(3.5 * 1024 * 1024), '3.5 MB')
})

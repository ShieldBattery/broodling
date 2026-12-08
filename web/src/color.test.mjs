import assert from 'node:assert/strict'
import test from 'node:test'
import { domain, inkOn, legendStops, scaleEnds, sequential } from './color.js'
import { baseRegion, centered, linear, nearestIndex, niceTicks } from './geometry.js'

const lightness = hex => {
  const [r, g, b] = [1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16))
  return 0.2126 * r + 0.7152 * g + 0.0722 * b
}

test('more is darker in light mode and lighter in dark mode', () => {
  const light = [0, 0.25, 0.5, 0.75, 1].map(t => lightness(sequential(t, [0, 1], 'light')))
  const dark = [0, 0.25, 0.5, 0.75, 1].map(t => lightness(sequential(t, [0, 1], 'dark')))
  for (let i = 1; i < light.length; i++) {
    assert.ok(light[i] < light[i - 1], `light ${i}`)
    assert.ok(dark[i] > dark[i - 1], `dark ${i}`)
  }
  assert.deepEqual(scaleEnds('light'), ['#b6d5f8', '#0f4a96'])
  assert.deepEqual(scaleEnds('dark'), ['#0f4a96', '#b6d5f8'])
  assert.equal(legendStops('light', 3)[1], sequential(0.5, [0, 1]))
  // Values past the domain stay at its ends; a flat domain sits in the middle.
  assert.equal(sequential(5, [0, 1]), sequential(1, [0, 1]))
  assert.equal(sequential(3, [3, 3]), sequential(0.5, [0, 1]))
})

test('a domain is widened to its minimum span around its middle', () => {
  assert.deepEqual(domain([150, 175, 160], 10), [150, 175])
  assert.deepEqual(domain([150, 152], 10), [146, 156])
  assert.deepEqual(domain([NaN, null], 10), null)
})

test('labels inside a fill pick white or near black', () => {
  assert.equal(inkOn('#0f4a96'), '#ffffff')
  assert.equal(inkOn('#cce3fd'), '#0b0b0b')
})

test('boxes are centered and the base region holds them with a margin', () => {
  assert.deepEqual(centered({ x: 100, y: 100 }, { w: 64, h: 32 }), { x: 68, y: 84, w: 64, h: 32 })
  const base = { depot: { x: 3808, y: 272 }, minerals: [{ x: 4000, y: 240 }, { x: 4032, y: 400 }], geysers: [{ x: 3808, y: 96 }] }
  const region = baseRegion(base, { width: 4096, height: 4096 }, 64)
  // Inside the map: pushed left off the right edge and down off the top.
  assert.ok(region.x + region.w <= 4096 && region.y >= 0, JSON.stringify(region))
  assert.ok(Math.abs(region.w / region.h - 4 / 3) < 1e-9)
  for (const box of [centered(base.depot, { w: 128, h: 96 }), centered(base.minerals[1], { w: 64, h: 32 })]) {
    assert.ok(box.x >= region.x && box.x + box.w <= region.x + region.w)
    assert.ok(box.y >= region.y && box.y + box.h <= region.y + region.h)
  }
})

test('chart scales and ticks', () => {
  assert.equal(linear([0, 10], [100, 0])(2.5), 75)
  assert.deepEqual(niceTicks(1178), [0, 250, 500, 750, 1000, 1250])
  assert.deepEqual(niceTicks(180, 4), [0, 50, 100, 150, 200])
  assert.deepEqual(niceTicks(0), [0])
  assert.equal(nearestIndex([9, 14, 18, 23, 27], 20), 2)
  assert.equal(nearestIndex([9, 14, 18, 23, 27], 100), 4)
})

// Shapes in map pixels: the boxes the base drawing shows, the region around a base, and the
// chart's scales and ticks.

/** Footprints, in pixels, centered on a unit's position. */
export const TOWN_HALL = { w: 128, h: 96 }
export const MINERAL = { w: 64, h: 32 }
export const GEYSER = { w: 128, h: 64 }

/** A box of `size` centered on a point: `{ x, y, w, h }` with `x, y` its top left. */
export const centered = (point, size) => ({ x: point.x - size.w / 2, y: point.y - size.h / 2, w: size.w, h: size.h })

/**
 * The region the base drawing shows: the town hall, minerals and geysers with `margin` around
 * them, widened to at least `aspect` (width over height) and kept inside the map when it fits.
 */
export function baseRegion(base, { width, height }, margin = 96, aspect = 4 / 3) {
  const boxes = [
    centered(base.depot, TOWN_HALL),
    ...base.minerals.map(m => centered(m, MINERAL)),
    ...base.geysers.map(g => centered(g, GEYSER)),
  ]
  let x0 = Math.min(...boxes.map(b => b.x)) - margin
  let y0 = Math.min(...boxes.map(b => b.y)) - margin
  let x1 = Math.max(...boxes.map(b => b.x + b.w)) + margin
  let y1 = Math.max(...boxes.map(b => b.y + b.h)) + margin
  const w = x1 - x0
  const h = y1 - y0
  if (w / h < aspect) {
    const grow = (h * aspect - w) / 2
    x0 -= grow
    x1 += grow
  } else {
    const grow = (w / aspect - h) / 2
    y0 -= grow
    y1 += grow
  }
  // Slid back inside the map; a region wider than the map stays centered on the base.
  const shift = (lo, hi, max) => {
    if (hi - lo >= max) return 0
    if (lo < 0) return -lo
    if (hi > max) return max - hi
    return 0
  }
  const dx = shift(x0, x1, width)
  const dy = shift(y0, y1, height)
  return { x: x0 + dx, y: y0 + dy, w: x1 - x0, h: y1 - y0 }
}

/** A linear map from `[d0, d1]` to `[r0, r1]`. */
export function linear([d0, d1], [r0, r1]) {
  const k = d1 === d0 ? 0 : (r1 - r0) / (d1 - d0)
  return value => r0 + (value - d0) * k
}

/** Round tick values from 0 covering `max`, about `count` of them. */
export function niceTicks(max, count = 5) {
  if (!(max > 0)) return [0]
  const raw = max / count
  const power = 10 ** Math.floor(Math.log10(raw))
  const step = [1, 2, 2.5, 5, 10].map(m => m * power).find(s => s >= raw)
  const ticks = []
  for (let v = 0; v < max + step * 0.999; v += step) ticks.push(Math.round(v * 1e6) / 1e6)
  return ticks
}

/** The index of the value in a sorted list nearest to `x`. */
export function nearestIndex(values, x) {
  let best = 0
  for (let i = 1; i < values.length; i++) {
    if (Math.abs(values[i] - x) < Math.abs(values[best] - x)) best = i
  }
  return best
}

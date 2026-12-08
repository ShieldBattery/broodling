// Small hand-written maps and measurements for the unit tests.

/** `basesJson()` for a map of two start locations and one other base, two patches each. */
export function basesJson() {
  const base = (number, name, start, x) => ({
    number,
    name,
    start,
    depot: { x, y: 300 },
    minerals: [{ x: x + 160, y: 240 }, { x: x + 160, y: 304 }],
    geysers: [{ x, y: 100 }],
    races: [],
    workers: [2, 3],
    gas_workers: [2, 3, 4],
  })
  // The bindings list start locations first; the third is listed out of order to check sorting.
  return [
    base(1, "Start 1 (12 o'clock)", 1, 2000),
    base(2, "Start 2 (6 o'clock)", 2, 1000),
    base(3, 'Base 3 (center)', null, 500),
  ]
}

export const info = () => ({ widthTiles: 128, heightTiles: 96, bases: basesJson() })

/** A patch object from trip frames (plain, Return Cargo, both); minerals a minute follow. */
export function patch(plain, ret = null, both = null) {
  const rate = frames => ({ trips: 10, frames_per_trip: frames, per_minute: (8 * 60000) / 42 / frames })
  return { plain: rate(plain), return_cargo: ret && rate(ret), both: both && rate(both) }
}

export const income = (workers, per_minute) => ({ workers, per_minute })

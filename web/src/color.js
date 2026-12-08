// The patch coloring: a single-hue sequential blue scale, light to dark for more in light mode
// and anchored the other way on the dark surface, so "less" always recedes toward the surface.

/** The blue ramp's steps, 100 to 700. */
const BLUE = [
  '#cce3fd', '#b6d5f8', '#9dc8f7', '#84b9f3', '#6aabf1', '#519ced', '#338ced',
  '#257de0', '#2370cd', '#1b64be', '#1757ac', '#0f4a96', '#0e3d7e',
]

/** The part of the ramp a scale spans: from step 150 to step 650, light to dark. */
const LIGHT_END = 1
const DARK_END = 11

const rgb = hex => [1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16))
const hexOf = channels => `#${channels.map(c => Math.round(c).toString(16).padStart(2, '0')).join('')}`

function mix(a, b, t) {
  const [x, y] = [rgb(a), rgb(b)]
  return hexOf(x.map((c, i) => c + (y[i] - c) * t))
}

/** The ramp's color at `t` (0 to 1) along its span, light to dark. */
function ramp(t) {
  const at = LIGHT_END + Math.min(Math.max(t, 0), 1) * (DARK_END - LIGHT_END)
  const i = Math.min(Math.floor(at), DARK_END - 1)
  return mix(BLUE[i], BLUE[i + 1], at - i)
}

/**
 * The fill for a value in `[low, high]`. In light mode more is darker; in dark mode more is
 * lighter.
 */
export function sequential(value, [low, high], mode = 'light') {
  const t = high > low ? (value - low) / (high - low) : 0.5
  return ramp(mode === 'dark' ? 1 - t : t)
}

/** The scale's two ends, for a legend: `[color at low, color at high]`. */
export const scaleEnds = (mode = 'light') => [sequential(0, [0, 1], mode), sequential(1, [0, 1], mode)]

/** The ramp's stops along a legend from low to high, as CSS gradient colors. */
export function legendStops(mode = 'light', count = 6) {
  return Array.from({ length: count }, (_, i) => sequential(i / (count - 1), [0, 1], mode))
}

/**
 * A scale's domain over `values`, widened to at least `minSpan` around its middle so a base
 * whose patches barely differ is not painted as if they differed a lot.
 */
export function domain(values, minSpan) {
  const finite = values.filter(Number.isFinite)
  if (finite.length === 0) return null
  let low = Math.min(...finite)
  let high = Math.max(...finite)
  if (high - low < minSpan) {
    const mid = (low + high) / 2
    low = mid - minSpan / 2
    high = mid + minSpan / 2
  }
  return [low, high]
}

function luminance(hex) {
  const [r, g, b] = rgb(hex).map(c => {
    const s = c / 255
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4
  })
  return 0.2126 * r + 0.7152 * g + 0.0722 * b
}

const contrast = (a, b) => {
  const [x, y] = [luminance(a), luminance(b)].sort((p, q) => q - p)
  return (x + 0.05) / (y + 0.05)
}

/** The label ink inside a fill: white or near black, whichever reads better on it. */
export const inkOn = fill => (contrast(fill, '#ffffff') >= contrast(fill, '#0b0b0b') ? '#ffffff' : '#0b0b0b')

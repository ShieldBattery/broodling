// The words and number formats the report uses, in one place so they stay consistent.

export const RACES = ['terran', 'protoss', 'zerg']
export const RACE_NAMES = { terran: 'Terran', protoss: 'Protoss', zerg: 'Zerg' }

/** Mineral boosting options: the bindings' `boost` value, its label and what it means. */
export const BOOSTS = [
  {
    value: 'none',
    label: 'Off',
    name: 'no boosting',
    help: 'Workers are sent once and left alone.',
  },
  {
    value: 'return',
    label: 'Return Cargo',
    name: 'Return Cargo',
    help: 'Also measures each patch with a Return Cargo on nearly every trip, each timed to the frame: a ceiling on what commands can gain, not a rate a player keeps up.',
  },
  {
    value: 'both',
    label: 'Return Cargo + re-click (slow)',
    name: 'Return Cargo + re-click',
    help: 'Adds a right click on the patch on the walk out. Takes several times longer to measure.',
  },
]

export const boostLabel = value => BOOSTS.find(b => b.value === value)?.label ?? value
/** The boost as it reads in a sentence: "With Return Cargo". */
export const boostName = value => BOOSTS.find(b => b.value === value)?.name ?? value

/** A whole number of minerals (or gas) a minute, or a dash when there is none. */
export function rate(value) {
  if (value == null || !Number.isFinite(value)) return '–'
  return Math.round(value).toLocaleString('en-US')
}

/** Frames a trip, to a tenth. */
export function frames(value) {
  if (value == null || !Number.isFinite(value)) return '–'
  return value.toFixed(1)
}

/** A percentage to a tenth: "4.2%". */
export function percent(value) {
  if (value == null || !Number.isFinite(value)) return '–'
  return `${value.toFixed(1)}%`
}

/** A signed percentage to a tenth: "+4.2%". */
export function signedPercent(value) {
  if (value == null || !Number.isFinite(value)) return '–'
  const text = Math.abs(value).toFixed(1)
  if (text === '0.0') return '0.0%'
  return `${value < 0 ? '−' : '+'}${text}%`
}

/** 1st, 2nd, 3rd, 4th, 11th, 12th, 21st. */
export function ordinal(n) {
  const tens = n % 100
  if (tens >= 11 && tens <= 13) return `${n}th`
  return `${n}${{ 1: 'st', 2: 'nd', 3: 'rd' }[n % 10] ?? 'th'}`
}

/** The tile a map pixel lies in. */
export const tile = px => Math.floor(px / 32)

/** "Start 1 (12 o'clock)" becomes "Start 1". */
export const shortName = name => name.split(' (')[0]

/** A map's file name without its extension, safe to start another file name with. */
export function fileStem(fileName) {
  const stem = fileName.replace(/\.(scx|scm)$/i, '')
  // Characters no Windows, macOS or Linux file name may hold.
  return stem.replace(/[<>:"/\\|?*\u0000-\u001f]/g, '_').trim() || 'map'
}

/**
 * The file name of a downloaded replay: `<map>-base1-terran-patch3.rep` for a patch,
 * `<map>-base1-terran-patch3-setup.rep` for its setup, `<map>-base1-terran-12workers.rep` for a
 * worker count. `base` and `patch` count from 0.
 */
export function replayFileName(fileName, { base, race, patch, workers, setup = false }) {
  const what = patch != null ? `patch${patch + 1}${setup ? '-setup' : ''}` : `${workers}workers`
  return `${fileStem(fileName)}-base${base + 1}-${race}-${what}.rep`
}

/**
 * A patch's speeds as the report lists them, fastest first: frames a trip and the share of the
 * points tried that settle into each, `['149.6 (80%)', '175.4 (20%)']`. `null` for a patch of
 * one speed, which has nothing to choose between.
 */
export function speeds(paths) {
  if (!paths || paths.length < 2) return null
  const points = paths.reduce((sum, p) => sum + p.points, 0)
  return paths.map(p => (points > 0
    ? `${frames(p.frames_per_trip)} (${Math.round((p.points * 100) / points)}%)`
    : frames(p.frames_per_trip)))
}

/**
 * What a setup's move costs at the start, against a plain right-click from where the survey's
 * worker starts, in words: how much later its first hand-in comes, and the hand-in from which
 * it is ahead. `null` for a setup with no move.
 */
export function costText(cost) {
  if (!cost) return null
  const count = n => `${n} ${n === 1 ? 'frame' : 'frames'}`
  const first = cost.late > 0 ? `${count(cost.late)} later than`
    : cost.late < 0 ? `${count(-cost.late)} sooner than`
      : 'on the same frame as'
  const ahead = cost.ahead_from == null ? 'not ahead within the frames measured'
    : `ahead from the ${ordinal(cost.ahead_from)} hand-in`
  return `First hand-in ${first} a plain right-click's; ${ahead}.`
}

/** A file size in kilobytes or megabytes. */
export function fileSize(bytes) {
  if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
}

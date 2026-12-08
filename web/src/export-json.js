// The report as the JSON `broodling-survey --json` writes: one line a base, the same members
// in the same order, a failed measurement left out (an income or gas point) or `null` (a patch)
// with its problem said.

import { RACES, RACE_NAMES } from './format.js'
import { isMeasured, problems } from './report.js'

const point = ({ x, y }) => ({ x, y })

function patch(value) {
  if (!isMeasured(value)) return null
  return {
    plain: value.plain,
    return_cargo: value.return_cargo ?? null,
    both: value.both ?? null,
    setup: value.setup ?? null,
  }
}

const curve = points => points.filter(isMeasured).map(p => ({ workers: p.workers, per_minute: p.per_minute }))

function base(b) {
  return {
    number: b.number,
    name: b.name,
    start: b.start,
    depot: point(b.depot),
    minerals: b.minerals.map(point),
    geysers: b.geysers.map(point),
    races: RACES.map(race => {
      const entry = b.byRace[race]
      return {
        race: RACE_NAMES[race],
        patches: entry.patches.map(patch),
        income: curve(entry.income),
        gas: entry.gas.map(curve),
        problems: problems(b, race),
      }
    }),
  }
}

/** The survey JSON text, ending in a newline; bases in the command line's order. */
export function surveyJson(report) {
  const bases = [...report.bases].sort((a, b) => a.number - b.number)
  const lines = bases.map(b => JSON.stringify(base(b)))
  return `{"width":${report.width},"height":${report.height},"bases":[\n${lines.join(',\n')}\n]}\n`
}

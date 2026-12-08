// Income by worker count at one base: a line a race on one axis, the measured worker counts as
// points, a crosshair that snaps to the nearest count and lists every race there, and direct
// labels at the line ends when they do not collide. The table beside it holds the same numbers.

import { RACES, RACE_NAMES, rate } from '../format.js'
import { linear, nearestIndex, niceTicks } from '../geometry.js'
import { isMeasured } from '../report.js'
import { h, put, s } from './dom.js'

const HEIGHT = 280
const MARGIN = { top: 14, right: 78, bottom: 44, left: 56 }
/** Direct labels closer than this, in pixels, are dropped for the legend and the tooltip. */
const LABEL_GAP = 15

/** Each race's measured points, in worker order: `{ race, points: [{ workers, per_minute }] }`. */
export function incomeSeries(base) {
  return RACES.map(race => ({
    race,
    points: base.byRace[race].income.map((p, i) => ({ workers: base.workers[i], value: p }))
      .filter(p => isMeasured(p.value)).map(p => ({ workers: p.workers, per_minute: p.value.per_minute })),
  }))
}

/** Whether direct labels at these heights would collide. */
export const labelsCollide = ys => ys.some((y, i) => ys.some((z, j) => j > i && Math.abs(y - z) < LABEL_GAP))

export function createIncomeChart(figure, { tooltip }) {
  const legend = h('div', { class: 'chart-legend', 'aria-hidden': 'true' },
    RACES.map((race, i) => h('span', {}, h('span', { class: `line-key series-${i + 1}` }), RACE_NAMES[race])))
  const svg = s('svg', { class: 'chart', tabindex: 0, role: 'img', height: HEIGHT })
  figure.prepend(legend, svg)
  let width = 560
  let current = null
  let focusIndex = null

  const observer = new ResizeObserver(([entry]) => {
    const next = Math.max(320, Math.floor(entry.contentRect.width))
    if (next !== width) {
      width = next
      if (current) render(current)
    }
  })
  observer.observe(figure)

  function readout(base, index) {
    const workers = base.workers[index]
    return [
      h('div', { class: 'tip-head', text: `${workers} workers` }),
      RACES.map((race, i) => {
        const p = base.byRace[race].income[index]
        const text = p === undefined ? 'measuring' : isMeasured(p) ? rate(p.per_minute) : 'not measured'
        return h('div', { class: 'tip-row' },
          h('span', { class: `line-key series-${i + 1}` }), h('strong', { text }), h('span', { class: 'quiet', text: ` ${RACE_NAMES[race]}` }))
      }),
    ]
  }

  function render(base) {
    current = base
    const series = incomeSeries(base)
    const counts = base.workers
    svg.setAttribute('width', width)
    svg.setAttribute('viewBox', `0 0 ${width} ${HEIGHT}`)
    svg.setAttribute('aria-label', `Income by worker count at ${base.name}, minerals a minute for each race. The table beside it has the same numbers.`)
    const plot = { x0: MARGIN.left, x1: width - MARGIN.right, y0: HEIGHT - MARGIN.bottom, y1: MARGIN.top }
    const max = Math.max(0, ...series.flatMap(sr => sr.points.map(p => p.per_minute)))
    const ticks = niceTicks(max || 1000, 5)
    const spanW = counts.length > 1 ? counts.at(-1) - counts[0] : 1
    const pad = spanW * 0.04
    const x = linear([counts[0] - pad, (counts.at(-1) ?? 1) + pad], [plot.x0, plot.x1])
    const y = linear([0, ticks.at(-1)], [plot.y0, plot.y1])

    const grid = ticks.map(t => s('g', { class: 'tick' },
      s('line', { x1: plot.x0, x2: plot.x1, y1: y(t), y2: y(t), class: t === 0 ? 'baseline' : 'gridline' }),
      s('text', { x: plot.x0 - 8, y: y(t), class: 'y-tick', text: t.toLocaleString('en-US') })))
    const xTicks = counts.map(c => s('text', { x: x(c), y: plot.y0 + 18, class: 'x-tick', text: String(c) }))
    const lines = series.map((sr, i) => sr.points.length > 1 && s('path', {
      class: `series-line series-${i + 1}`,
      d: sr.points.map((p, j) => `${j ? 'L' : 'M'}${x(p.workers).toFixed(1)},${y(p.per_minute).toFixed(1)}`).join(''),
    }))
    const dots = series.map((sr, i) => sr.points.map(p => s('circle', {
      class: `series-dot series-${i + 1}`, cx: x(p.workers), cy: y(p.per_minute), r: 4,
    })))
    const ends = series.filter(sr => sr.points.length > 0 && sr.points.at(-1).workers === counts.at(-1))
    const endYs = ends.map(sr => y(sr.points.at(-1).per_minute))
    const labels = ends.length === RACES.length && !labelsCollide(endYs)
      ? ends.map((sr, i) => s('text', { x: x(counts.at(-1)) + 10, y: endYs[i], class: 'end-label', text: RACE_NAMES[sr.race] }))
      : []
    const waiting = RACES.some(race => base.byRace[race].income.some(p => p === undefined))
    const empty = series.every(sr => sr.points.length === 0) && s('text', {
      x: (plot.x0 + plot.x1) / 2, y: (plot.y0 + plot.y1) / 2, class: 'chart-empty',
      text: waiting ? 'Measuring…' : 'Not measured: see the problems below.',
    })
    const crosshair = s('line', { class: 'crosshair', y1: plot.y1, y2: plot.y0, visibility: 'hidden' })
    const hit = s('rect', {
      x: plot.x0 - 20, y: plot.y1, width: plot.x1 - plot.x0 + 40, height: plot.y0 - plot.y1, class: 'hit',
      on: {
        pointermove: event => {
          const box = svg.getBoundingClientRect()
          const index = nearestIndex(counts.map(x), event.clientX - box.left)
          show(index, event.clientX, event.clientY)
        },
        pointerleave: () => hide(),
      },
    })

    function show(index, clientX, clientY) {
      crosshair.setAttribute('x1', x(counts[index]))
      crosshair.setAttribute('x2', x(counts[index]))
      crosshair.setAttribute('visibility', 'visible')
      tooltip.show(readout(base, index), clientX, clientY)
    }
    function hide() {
      crosshair.setAttribute('visibility', 'hidden')
      tooltip.hide()
    }
    svg.onkeydown = event => {
      if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) return
      event.preventDefault()
      const last = counts.length - 1
      focusIndex = event.key === 'Home' ? 0 : event.key === 'End' ? last
        : Math.min(Math.max((focusIndex ?? -1) + (event.key === 'ArrowRight' ? 1 : -1), 0), last)
      const box = svg.getBoundingClientRect()
      show(focusIndex, box.left + x(counts[focusIndex]), box.top + plot.y1 + 20)
    }
    svg.onfocus = () => {
      focusIndex ??= counts.length - 1
      const box = svg.getBoundingClientRect()
      if (counts.length) show(focusIndex, box.left + x(counts[focusIndex]), box.top + plot.y1 + 20)
    }
    svg.onblur = () => hide()

    put(svg,
      s('g', { class: 'axis' }, grid, xTicks,
        s('text', { x: (plot.x0 + plot.x1) / 2, y: HEIGHT - 6, class: 'axis-title', text: 'Workers' }),
        s('text', { x: 14, y: (plot.y0 + plot.y1) / 2, class: 'axis-title', transform: `rotate(-90 14 ${(plot.y0 + plot.y1) / 2})`, text: 'Minerals a minute' })),
      crosshair, lines, dots, labels, empty, hit,
    )
  }

  let signature = null
  return {
    /** Draws the base's curves; does nothing when none of its numbers changed. */
    update(base) {
      const next = `${base.index}|${RACES.map(race => base.byRace[race].income
        .map(p => (p === undefined ? '_' : isMeasured(p) ? p.per_minute : 'x')).join(',')).join(';')}`
      if (next === signature) return
      if (current?.index !== base.index) focusIndex = null
      signature = next
      render(base)
    },
  }
}

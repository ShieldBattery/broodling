// The selected base drawn to scale: the minimap's pixels, dimmed, behind the town hall, the
// geysers and the mineral fields, each patch colored by the chosen measure on a sequential scale.

import { boostedRate, patchGain } from '../aggregate.js'
import { domain, inkOn, legendStops, sequential } from '../color.js'
import { boostName, frames, percent, rate, signedPercent, tile } from '../format.js'
import { GEYSER, MINERAL, TOWN_HALL, baseRegion, centered } from '../geometry.js'
import { isMeasured } from '../report.js'
import { h, put, s, setText } from './dom.js'

/** The measures patches can be colored by. `boosted` ones need a boost to be measured. */
export const MEASURES = [
  { value: 'plain', label: 'Trip without commands', unit: 'frames a trip', minSpan: 12, boosted: false },
  { value: 'boosted', label: 'Trip with boosting', unit: 'frames a trip', minSpan: 12, boosted: true },
  { value: 'gain', label: 'Gain from boosting', unit: 'gain', minSpan: 10, boosted: true },
]

function measureValue(measure, patch, boost) {
  if (!isMeasured(patch)) return null
  if (measure === 'plain') return patch.plain.frames_per_trip
  if (measure === 'boosted') return boostedRate(patch, boost)?.frames_per_trip ?? null
  return patchGain(patch, boost)
}

const formatMeasure = (measure, value) => (measure === 'gain' ? percent(value) : frames(value))

/** The lines a patch's tooltip shows. */
export function patchLines(base, patch, i, boost) {
  const position = base.minerals[i]
  const lines = [h('strong', { text: `Patch ${i + 1}` }), h('span', { class: 'quiet', text: ` tile ${tile(position.x)}, ${tile(position.y)}` })]
  if (patch === undefined) return [h('div', {}, lines), h('div', { text: 'Measuring…' })]
  if (!isMeasured(patch)) return [h('div', {}, lines), h('div', { text: 'Not measured: see problems.' })]
  const boosted = boostedRate(patch, boost)
  const out = [h('div', {}, lines),
    h('div', {}, h('strong', { text: frames(patch.plain.frames_per_trip) }), ' frames a trip, ', h('strong', { text: rate(patch.plain.per_minute) }), ' minerals a minute without commands')]
  if (boosted) {
    out.push(h('div', {}, h('strong', { text: frames(boosted.frames_per_trip) }), ' frames, ', h('strong', { text: rate(boosted.per_minute) }), ` a minute with ${boostName(boost)} (${signedPercent(patchGain(patch, boost))})`))
  }
  return out
}

export function createBaseDrawing(figure, { onHover }) {
  const svg = s('svg', { class: 'base-drawing', role: 'img' })
  const scaleTitle = h('span', { class: 'legend-title' })
  const scaleBar = h('span', { class: 'legend-bar', 'aria-hidden': 'true' })
  const scaleLow = h('span', { class: 'legend-low' })
  const scaleHigh = h('span', { class: 'legend-high' })
  const pendingKey = h('span', { class: 'legend-key' }, h('span', { class: 'swatch pending', 'aria-hidden': 'true' }), 'measuring')
  const failedKey = h('span', { class: 'legend-key' }, h('span', { class: 'swatch failed', 'aria-hidden': 'true' }), 'not measured')
  const legend = h('div', { class: 'scale-legend' }, scaleTitle, h('span', { class: 'legend-scale' }, scaleLow, scaleBar, scaleHigh), pendingKey, failedKey)
  put(figure, svg, legend)
  let key = null
  let patches = []

  function build({ report, base, minimapUrl }) {
    const region = baseRegion(base, report)
    svg.setAttribute('viewBox', `${region.x} ${region.y} ${region.w} ${region.h}`)
    svg.setAttribute('aria-label', `Drawing of ${base.name}: the town hall, ${base.minerals.length} patches and ${base.geysers.length} geysers. The patch table below has the same numbers.`)
    const toRect = ({ x, y, w, h: height }) => ({ x, y, width: w, height })
    const box = (point, size, props) => s('rect', { ...toRect(centered(point, size)), ...props })
    const hall = toRect(centered(base.depot, TOWN_HALL))
    patches = base.minerals.map((m, i) => {
      const rect = box(m, MINERAL, { class: 'patch-box', rx: 4 })
      const label = s('text', { x: m.x, y: m.y, class: 'patch-label', text: String(i + 1) })
      const group = s('g', {
        class: 'patch',
        on: {
          pointerenter: event => onHover(i, event),
          pointermove: event => onHover(i, event),
          pointerleave: () => onHover(null),
        },
      }, rect, label)
      return { group, rect, label }
    })
    put(svg,
      s('image', {
        href: minimapUrl, x: 0, y: 0, width: report.width, height: report.height,
        preserveAspectRatio: 'none', class: 'terrain',
      }),
      s('rect', { x: region.x, y: region.y, width: region.w, height: region.h, class: 'dim' }),
      s('g', { class: 'hall' },
        s('rect', { ...hall, rx: 6 }),
        s('text', { x: base.depot.x, y: base.depot.y, text: 'Town hall' }),
      ),
      base.geysers.map((g, i) => s('g', { class: 'geyser' },
        box(g, GEYSER, { rx: 6 }),
        s('text', { x: g.x, y: g.y, text: base.geysers.length > 1 ? `Geyser ${i + 1}` : 'Geyser' }),
      )),
      patches.map(p => p.group),
    )
  }

  return {
    /** `hovered` is the patch index the pointer or the table points at, or `null`. */
    update({ report, base, race, measure, mode, minimapUrl, hovered }) {
      const nextKey = `${report.fileName}/${base.index}/${minimapUrl}`
      if (nextKey !== key) {
        key = nextKey
        build({ report, base, minimapUrl })
      }
      const entry = base.byRace[race]
      const info = MEASURES.find(m => m.value === measure)
      const values = entry.patches.map(p => measureValue(measure, p, report.boost))
      const range = domain(values, info.minSpan)
      const pending = entry.patches.map(p => p === undefined)
      patches.forEach(({ group, rect, label }, i) => {
        const value = values[i]
        const fill = value == null || !range ? null : sequential(value, range, mode)
        group.classList.toggle('pending', pending[i])
        group.classList.toggle('failed', fill === null && !pending[i])
        group.classList.toggle('hovered', hovered === i)
        if (fill) {
          rect.style.fill = fill
          label.style.fill = inkOn(fill)
        } else {
          rect.style.fill = ''
          label.style.fill = ''
        }
      })
      const title = info.boosted ? info.label.replace('boosting', boostName(report.boost)) : info.label
      setText(scaleTitle, title)
      scaleBar.style.background = `linear-gradient(to right, ${legendStops(mode).join(', ')})`
      legend.querySelector('.legend-scale').hidden = !range
      setText(scaleLow, range ? formatMeasure(measure, range[0]) : '')
      setText(scaleHigh, range ? `${formatMeasure(measure, range[1])}${measure === 'gain' ? '' : ' frames'}` : '')
      pendingKey.hidden = !pending.some(Boolean)
      failedKey.hidden = !values.some((v, i) => v == null && !pending[i])
    },
  }
}

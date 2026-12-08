// The selected base: race tabs, the drawing and the patch table for the race, then income and
// gas for every race, and any problems.

import { boostedRate, lastWorkerGain, patchGain, slowPatches } from '../aggregate.js'
import { RACES, RACE_NAMES, boostName, frames, ordinal, rate, signedPercent, tile } from '../format.js'
import { groupProblems, isFailed, isMeasured, problemItems } from '../report.js'
import { MEASURES, createBaseDrawing, patchLines } from './base-drawing.js'
import { h, put, setText } from './dom.js'
import { createIncomeChart } from './income-chart.js'

const cellText = (value, text) => (value === undefined ? '…' : isMeasured(value) ? text(value) : '–')

function setCell(cell, value, text) {
  setText(cell, cellText(value, text))
  cell.classList.toggle('pending', value === undefined)
  cell.classList.toggle('missing', value !== undefined && !isMeasured(value))
}

/** A button that makes a replay and reports a failure in `status`. */
function replayButton(label, status, make) {
  const button = h('button', { type: 'button', class: 'small', text: 'Replay', 'aria-label': label })
  button.addEventListener('click', async () => {
    button.disabled = true
    setText(button, 'Making…')
    setText(status, '')
    try {
      await make()
    } catch (error) {
      if (error?.name !== 'Cancelled') setText(status, `The replay could not be made: ${error.message}`)
    } finally {
      button.disabled = false
      setText(button, 'Replay')
    }
  })
  return button
}

export function createBaseView(section, { tooltip, onRace, onMeasure, onReplay }) {
  const title = h('h3')
  const tag = h('span', { class: 'tag', text: 'Start location' })
  const meta = h('p', { class: 'meta' })
  const tabs = RACES.map(race => h('button', {
    type: 'button', role: 'tab', id: `tab-${race}`, 'aria-controls': 'race-panel', text: RACE_NAMES[race],
    on: { click: () => onRace(race) },
  }))
  const tablist = h('div', { class: 'tabs', role: 'tablist', 'aria-label': 'Race' }, tabs)
  tablist.addEventListener('keydown', event => {
    const at = tabs.indexOf(document.activeElement)
    if (at < 0 || !['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) return
    event.preventDefault()
    const next = event.key === 'Home' ? 0 : event.key === 'End' ? tabs.length - 1
      : (at + (event.key === 'ArrowRight' ? 1 : tabs.length - 1)) % tabs.length
    tabs[next].focus()
    onRace(RACES[next])
  })

  const measureSelect = h('select', { id: 'measure', on: { change: event => onMeasure(event.target.value) } })
  const drawingFigure = h('figure', { class: 'drawing' })
  const drawing = createBaseDrawing(drawingFigure, { onHover: (i, event) => hover(i, event, 'drawing') })
  const patchTable = h('table', { class: 'data patches' })
  const patchStatus = h('p', { class: 'status', role: 'status' })
  const panel = h('div', { id: 'race-panel', role: 'tabpanel', class: 'race-panel' },
    h('div', { class: 'base-grid' },
      h('div', { class: 'drawing-column' },
        h('label', { class: 'measure' }, 'Color patches by ', measureSelect),
        drawingFigure),
      h('div', { class: 'table-column' },
        h('div', { class: 'scroll' }, patchTable),
        h('p', { class: 'note', text: 'A replay opens in StarCraft and shows the exact timing of each command.' }),
        patchStatus)))

  const chartFigure = h('figure', { class: 'income-chart' }, h('figcaption', {
    class: 'note',
    text: 'Workers are sent once, patch by patch, and left alone; each point is the mean of three runs.',
  }))
  const chart = createIncomeChart(chartFigure, { tooltip })
  const incomeTable = h('table', { class: 'data income' })
  const incomeStatus = h('p', { class: 'status', role: 'status' })
  const income = h('section', { class: 'income' },
    h('h4', { text: 'Income by worker count' }),
    h('div', { class: 'income-grid' }, chartFigure, h('div', { class: 'table-column' }, incomeTable, incomeStatus)))
  const gasBody = h('div', { class: 'gas-tables' })
  const gas = h('section', { class: 'gas' }, h('h4', { text: 'Gas' }), gasBody)
  const problemList = h('div')
  const problemSection = h('section', { class: 'problems' }, h('h4', { text: 'Problems' }), problemList)

  put(section,
    h('header', { class: 'base-head' }, h('div', { class: 'base-title' }, title, tag), meta),
    tablist, panel, income, gas, problemSection)

  let key = null
  let last = null
  let hovered = null
  let patchRows = []
  let incomeRows = []
  let gasCells = []
  let problemKey = null

  function hover(i, event, from) {
    if (i === hovered && from !== 'drawing') return
    hovered = i
    for (const [j, row] of patchRows.entries()) row.row.classList.toggle('hovered', j === i)
    if (last) drawing.update({ ...last, hovered })
    if (i == null || !last) return tooltip.hide()
    const lines = patchLines(last.base, last.base.byRace[last.race].patches[i], i, last.report.boost)
    if (from === 'drawing' && event) tooltip.show(lines, event.clientX, event.clientY)
    else tooltip.hide()
  }

  function buildPatchTable(report, base, race) {
    const boosted = report.boost !== 'none'
    const name = boostName(report.boost)
    const head = h('thead', {},
      h('tr', {},
        h('th', { scope: 'col', rowspan: 2, class: 'num', text: 'Patch' }),
        h('th', { scope: 'col', rowspan: 2, class: 'num', text: 'Tile' }),
        h('th', { scope: 'colgroup', colspan: boosted ? 2 : 1, class: 'group', text: 'Frames a trip' }),
        h('th', { scope: 'colgroup', colspan: boosted ? 3 : 1, class: 'group', text: 'Minerals a minute' }),
        h('th', { scope: 'col', rowspan: 2, text: 'Note' }),
        h('th', { scope: 'col', rowspan: 2, text: 'Replay' })),
      h('tr', {},
        h('th', { scope: 'col', class: 'num group-start', text: 'Plain' }),
        boosted && h('th', { scope: 'col', class: 'num', text: 'Boosted', title: name }),
        h('th', { scope: 'col', class: 'num group-start', text: 'Plain' }),
        boosted && h('th', { scope: 'col', class: 'num', text: 'Boosted', title: name }),
        boosted && h('th', { scope: 'col', class: 'num', text: 'Gain' })))
    patchRows = base.minerals.map((m, i) => {
      const c = {
        tripPlain: h('td', { class: 'num group-start' }),
        tripBoosted: boosted && h('td', { class: 'num' }),
        ratePlain: h('td', { class: 'num group-start' }),
        rateBoosted: boosted && h('td', { class: 'num' }),
        gain: boosted && h('td', { class: 'num' }),
        note: h('td'),
      }
      const row = h('tr', {
        on: { pointerenter: () => hover(i, null, 'table'), pointerleave: () => hover(null, null, 'table') },
      },
      h('th', { scope: 'row', class: 'num', text: String(i + 1) }),
      h('td', { class: 'num', text: `${tile(m.x)}, ${tile(m.y)}` }),
      c.tripPlain, c.tripBoosted, c.ratePlain, c.rateBoosted, c.gain, c.note,
      h('td', {}, replayButton(`Replay of patch ${i + 1}`, patchStatus, () => onReplay({ kind: 'patch', base: base.index, race, patch: i }))))
      row.addEventListener('focusin', () => hover(i, null, 'table'))
      row.addEventListener('focusout', () => hover(null, null, 'table'))
      return { row, c }
    })
    put(patchTable,
      h('caption', { text: `${RACE_NAMES[race]} patches, one worker alone. Slow: a trip over 10% longer than the base's median.` }),
      head, h('tbody', {}, patchRows.map(r => r.row)))
  }

  function buildIncomeTable(base, race) {
    incomeRows = base.workers.map(workers => {
      const cells = RACES.map(() => h('td', { class: 'num' }))
      const row = h('tr', {},
        h('th', { scope: 'row', class: 'num', text: String(workers) }), cells,
        h('td', {}, replayButton(`Replay of ${workers} ${RACE_NAMES[race]} workers`, incomeStatus,
          () => onReplay({ kind: 'workers', base: base.index, race, workers }))))
      return { row, cells }
    })
    put(incomeTable,
      h('caption', { text: 'Minerals a minute by worker count.' }),
      h('thead', {}, h('tr', {},
        h('th', { scope: 'col', class: 'num', text: 'Workers' }),
        RACES.map(r => h('th', { scope: 'col', class: 'num', text: RACE_NAMES[r] })),
        h('th', { scope: 'col', text: `Replay (${RACE_NAMES[race]})` }))),
      h('tbody', {}, incomeRows.map(r => r.row)))
  }

  function buildGas(base) {
    gas.hidden = base.geysers.length === 0
    gasCells = base.geysers.map((_, g) => {
      const rows = RACES.map(race => ({ race, cells: base.gas_workers.map(() => h('td', { class: 'num' })) }))
      const notes = h('ul', { class: 'gas-notes' })
      const table = h('table', { class: 'data gas-table' },
        h('caption', { text: base.geysers.length > 1 ? `Geyser ${g + 1}: gas a minute` : 'Gas a minute' }),
        h('thead', {}, h('tr', {}, h('th', { scope: 'col', text: 'Race' }),
          base.gas_workers.map(w => h('th', { scope: 'col', class: 'num', text: `${w} workers` })))),
        h('tbody', {}, rows.map(r => h('tr', {}, h('th', { scope: 'row', text: RACE_NAMES[r.race] }), r.cells))))
      return { rows, notes, element: h('div', { class: 'gas-block' }, table, notes) }
    })
    put(gasBody, ...gasCells.map(g => g.element))
  }

  function updateProblems(base) {
    const all = RACES.flatMap(race => problemItems(base, race).map(p => ({ ...p, what: `${RACE_NAMES[race]}, ${p.what}` })))
    const next = all.map(p => `${p.what}: ${p.message}`).join('\n')
    if (next === problemKey) return
    problemKey = next
    problemSection.hidden = all.length === 0
    const groups = groupProblems(all)
    put(problemList, h('ul', { class: 'problem-list' }, groups.map(({ message, items }) => (items.length === 1
      ? h('li', { text: `${items[0]}: ${message}` })
      : h('li', {}, `${message} (${items.length} measurements)`,
        h('details', {}, h('summary', { text: 'Which' }), h('p', { class: 'note', text: items.join('; ') })))))))
  }

  return {
    update(state) {
      const { report, base, race, measure } = state
      const nextKey = `${report.fileName}/${base.index}/${race}/${report.boost}`
      if (nextKey !== key) {
        key = nextKey
        hovered = null
        tooltip.hide()
        setText(title, base.name)
        tag.hidden = base.start == null
        const halls = `town hall at tile ${tile(base.depot.x)}, ${tile(base.depot.y)}`
        setText(meta, `${base.minerals.length} patches · ${base.geysers.length} ${base.geysers.length === 1 ? 'geyser' : 'geysers'} · ${halls}`)
        tabs.forEach((tab, i) => {
          const selected = RACES[i] === race
          tab.setAttribute('aria-selected', String(selected))
          tab.tabIndex = selected ? 0 : -1
        })
        panel.setAttribute('aria-labelledby', `tab-${race}`)
        const boosted = report.boost !== 'none'
        put(measureSelect, ...MEASURES.filter(m => boosted || !m.boosted).map(m => h('option', {
          value: m.value, text: m.boosted ? m.label.replace('boosting', boostName(report.boost)) : m.label,
        })))
        setText(patchStatus, '')
        setText(incomeStatus, '')
        buildPatchTable(report, base, race)
        buildIncomeTable(base, race)
        buildGas(base)
      }
      const valid = MEASURES.find(m => m.value === measure && (report.boost !== 'none' || !m.boosted))
      const shownMeasure = valid ? measure : 'plain'
      measureSelect.value = shownMeasure
      last = { ...state, measure: shownMeasure }
      drawing.update({ ...last, hovered })

      const entry = base.byRace[race]
      const slow = slowPatches(entry)
      patchRows.forEach(({ c }, i) => {
        const p = entry.patches[i]
        setCell(c.tripPlain, p, v => frames(v.plain.frames_per_trip))
        setCell(c.ratePlain, p, v => rate(v.plain.per_minute))
        if (c.tripBoosted) setCell(c.tripBoosted, p, v => frames(boostedRate(v, report.boost)?.frames_per_trip))
        if (c.rateBoosted) setCell(c.rateBoosted, p, v => rate(boostedRate(v, report.boost)?.per_minute))
        if (c.gain) setCell(c.gain, p, v => signedPercent(patchGain(v, report.boost)))
        const note = slow?.[i] ? 'slow' : p === null ? 'no two deposits' : isFailed(p) ? 'failed' : ''
        if (c.note.textContent !== note) put(c.note, note ? h('span', { class: `tag ${note === 'slow' ? 'slow' : 'warn'}`, text: note }) : '')
      })

      chart.update(base)
      incomeRows.forEach(({ cells }, i) => {
        RACES.forEach((r, j) => setCell(cells[j], base.byRace[r].income[i], v => rate(v.per_minute)))
      })

      gasCells.forEach(({ rows, notes }, g) => {
        const said = []
        for (const { race: r, cells } of rows) {
          const curve = base.byRace[r].gas[g]
          cells.forEach((cell, i) => setCell(cell, curve[i], v => rate(v.per_minute)))
          const gain = lastWorkerGain(curve)
          if (gain) said.push(`${RACE_NAMES[r]}: a ${ordinal(gain.workers)} worker adds ${Math.round(gain.percent)}% here.`)
        }
        const text = said.join('\n')
        if (notes.dataset.text !== text) {
          notes.dataset.text = text
          put(notes, ...said.map(line => h('li', { text: line })))
        }
      })
      updateProblems(base)
    },
  }
}

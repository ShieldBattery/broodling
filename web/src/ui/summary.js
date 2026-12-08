// The start locations card and the table of every base's summed rates.

import { baseSums, startSpread } from '../aggregate.js'
import { RACES, RACE_NAMES, boostName, percent, rate, shortName, signedPercent } from '../format.js'
import { h, put, setText } from './dom.js'

/**
 * One race's start location comparison in plain words, a sentence a line: without commands, then
 * from each patch's setup, then with the boost. `null` when there is none.
 */
export function spreadLines(report, race, boost) {
  const spread = startSpread(report, race, boost)
  if (!spread) return null
  const name = RACE_NAMES[race]
  if (spread.pending) return [`${name}: measuring…`]
  const range = ({ low, high }) => `${rate(low.value)} (${shortName(low.base.name)}) to ${rate(high.value)} (${shortName(high.base.name)})`
  const tie = s => s.low.value === s.high.value
  const lines = []
  const starts = report.bases.filter(b => b.start != null).length
  if (spread.plain && tie(spread.plain)) {
    lines.push(`${name}: ${rate(spread.plain.low.value)} minerals a minute at every start location.`)
  } else if (spread.plain) {
    lines.push(`${name}: ${range(spread.plain)} minerals a minute, ${percent(spread.plain.percent)} apart.`)
  } else if (spread.missing.length === starts) {
    return [`${name}: the start locations could not be measured; each base lists its problems.`]
  } else {
    lines.push(`${name}: too few start locations could be measured to compare.`)
  }
  const also = (label, s) => {
    if (s && tie(s)) lines.push(`${label}: ${rate(s.low.value)} at every start location.`)
    else if (s) lines.push(`${label}: ${range(s)}, ${percent(s.percent)} apart.`)
  }
  also('With setups', spread.setup)
  also(`With ${boostName(boost)}`, spread.boosted)
  if (spread.missing.length > 0) {
    lines.push(`Left out, not fully measured: ${spread.missing.map(b => shortName(b.name)).join(', ')}.`)
  }
  return lines
}

/** The same lines as one paragraph. */
export const spreadSentence = (report, race, boost) => spreadLines(report, race, boost)?.join(' ') ?? null

export function createStartsCard(section) {
  const intro = h('p', { class: 'note' })
  const list = h('ul', { class: 'spread' })
  put(section, h('h3', { text: 'Start locations' }), intro, list)
  const items = Object.fromEntries(RACES.map(race => [race, h('li')]))
  put(list, ...RACES.map(race => items[race]))

  return {
    update(report) {
      const starts = report.bases.filter(b => b.start != null).length
      section.hidden = starts === 0
      if (starts < 2) {
        setText(intro, 'This map has one start location, so there is nothing to compare.')
        list.hidden = true
        return
      }
      list.hidden = false
      setText(intro, 'Minerals a minute with one worker a patch, summed over each start location\'s patches: the lowest and the highest.')
      for (const race of RACES) {
        const lines = spreadLines(report, race, report.boost) ?? []
        const item = items[race]
        const text = lines.join('\n')
        if (item.dataset.text === text) continue
        item.dataset.text = text
        // A space between the lines keeps the item's text a readable paragraph when copied.
        put(item, lines.map((line, i) => h('span', { class: i === 0 ? 'spread-lead' : 'spread-more', text: i === 0 ? line : ` ${line}` })))
      }
    },
  }
}

export function createSummaryTable(container, { onSelect }) {
  let key = null
  let rows = new Map()
  const table = h('table', { class: 'summary data' })
  const caption = h('caption')
  put(container, table)

  function build(report) {
    const boosted = report.boost !== 'none'
    const span = boosted ? 4 : 2
    const setup = 'Setup: each worker first moved to the spot that puts it on its patch\'s fastest path.'
    setText(caption, boosted
      ? `Minerals a minute with one worker a patch, summed over each base's patches. Plain: workers left alone. ${setup} Boosted: with ${boostName(report.boost)}, a ceiling. Gain: what boosting adds.`
      : `Minerals a minute with one worker a patch, summed over each base's patches. Plain: workers left alone. ${setup}`)
    const head = h('thead', {},
      h('tr', {},
        h('th', { scope: 'col', rowspan: 2, class: 'num', text: '#' }),
        h('th', { scope: 'col', rowspan: 2, text: 'Base' }),
        h('th', { scope: 'col', rowspan: 2, class: 'num', text: 'Patches' }),
        RACES.map(race => h('th', { scope: 'colgroup', colspan: span, class: 'group', text: RACE_NAMES[race] })),
      ),
      h('tr', {}, RACES.map(() => [
        h('th', { scope: 'col', class: 'num group-start', text: 'Plain' }),
        h('th', { scope: 'col', class: 'num', text: 'Setup' }),
        boosted && h('th', { scope: 'col', class: 'num', text: 'Boosted' }),
        boosted && h('th', { scope: 'col', class: 'num', text: 'Gain' }),
      ])),
    )
    rows = new Map()
    const body = h('tbody', {}, report.bases.map(base => {
      const cells = RACES.map(() => ({
        plain: h('td', { class: 'num group-start' }),
        setup: h('td', { class: 'num' }),
        boosted: boosted ? h('td', { class: 'num' }) : null,
        gain: boosted ? h('td', { class: 'num' }) : null,
      }))
      const select = () => onSelect(base.index)
      const row = h('tr', { class: 'selectable', on: { click: select } },
        h('td', { class: 'num', text: String(base.number) }),
        h('th', { scope: 'row' },
          h('button', { type: 'button', class: 'link', text: base.name, on: { click: event => { event.stopPropagation(); select() } } }),
          base.start != null && h('span', { class: 'tag', text: 'start' }),
        ),
        h('td', { class: 'num', text: String(base.minerals.length) }),
        cells.map(c => [c.plain, c.setup, c.boosted, c.gain]),
      )
      rows.set(base.index, { row, cells, base })
      return row
    }))
    put(table, caption, head, body)
  }

  const fill = (cell, sums, text) => {
    if (!cell) return
    const pending = sums.state === 'pending'
    cell.classList.toggle('pending', pending)
    cell.classList.toggle('missing', sums.state === 'missing')
    setText(cell, pending ? '…' : sums.state === 'missing' ? '–' : text)
    cell.title = pending ? 'Measuring' : sums.state === 'missing' ? 'Not every patch could be measured: see the base\'s problems' : ''
  }

  return {
    update(report, selected) {
      const nextKey = `${report.fileName}/${report.boost}`
      if (nextKey !== key) {
        key = nextKey
        build(report)
      }
      for (const { row, cells, base } of rows.values()) {
        row.classList.toggle('selected', base.index === selected)
        if (base.index === selected) row.setAttribute('aria-current', 'true')
        else row.removeAttribute('aria-current')
        RACES.forEach((race, i) => {
          const sums = baseSums(base.byRace[race], report.boost)
          fill(cells[i].plain, sums, rate(sums.plain))
          fill(cells[i].setup, sums, rate(sums.setup))
          fill(cells[i].boosted, sums, rate(sums.boosted))
          fill(cells[i].gain, sums, signedPercent(sums.gain))
        })
      }
    },
  }
}

// The page: opening a map, the report's header and options, and handing state to the views.
// The measuring itself is behind a measurer (measure/pool.js); `?recorded=<url of a
// broodling-survey JSON file>` swaps in one that answers from that file, for development.

import './style.css'
import { surveyJson } from './export-json.js'
import { BOOSTS, fileSize, fileStem, replayFileName } from './format.js'
import { spawnWorker, wasmModule } from './measure/browser.js'
import { openMap } from './measure/open-map.js'
import { createPoolMeasurer } from './measure/pool.js'
import { createRecordedMeasurer } from './measure/recorded.js'
import { failures, progress } from './report.js'
import { createSession } from './session.js'
import { createBaseView } from './ui/base-view.js'
import { byId, colorMode, createTooltip, download, h, put, setText } from './ui/dom.js'
import { createOverview, grayUrl, minimapCanvas } from './ui/overview.js'
import { createStartsCard, createSummaryTable } from './ui/summary.js'

const recordedUrl = new URLSearchParams(location.search).get('recorded')

const state = {
  session: null,
  fileName: '',
  selected: 0,
  race: 'terran',
  measure: 'plain',
  boost: 'return',
  minimapUrl: '',
  started: 0,
  finished: false,
}

const tooltip = createTooltip()
const select = index => {
  state.selected = index
  state.session?.setFocus({ base: index, race: state.race })
  render()
}
const overview = createOverview(byId('minimap-figure'), { onSelect: select, tooltip })
const starts = createStartsCard(byId('starts'))
const summary = createSummaryTable(byId('summary'), { onSelect: select })
const baseView = createBaseView(byId('base'), {
  tooltip,
  onRace: race => {
    state.race = race
    state.session?.setFocus({ base: state.selected, race })
    render()
  },
  onMeasure: measure => {
    state.measure = measure
    render()
  },
  onReplay: makeReplay,
})

async function makeReplay({ kind, base, race, patch, workers }) {
  const session = state.session
  const bytes = kind === 'patch' ? await session.patchReplay(base, race, patch)
    : kind === 'setup' ? await session.setupReplay(base, race, patch)
      : await session.workersReplay(base, race, workers)
  download(bytes, replayFileName(state.fileName, { base, race, patch, workers, setup: kind === 'setup' }))
}

// --- Options ---------------------------------------------------------------------------------

const boostOptions = byId('boost-options')
for (const option of BOOSTS) {
  const input = h('input', {
    type: 'radio', name: 'boost', value: option.value, checked: option.value === state.boost,
    'aria-describedby': `boost-help-${option.value}`,
    on: { change: () => setBoost(option.value) },
  })
  boostOptions.append(h('label', { class: 'option' },
    h('span', { class: 'option-line' }, input, h('span', { text: option.label })),
    h('span', { class: 'help', id: `boost-help-${option.value}`, text: option.help })))
}

function setBoost(boost) {
  state.boost = boost
  if (!state.session) return
  state.finished = false
  state.started = performance.now()
  delete document.body.dataset.measured
  state.session.setBoost(boost)
  render()
}

// --- Rendering -------------------------------------------------------------------------------

let frame = 0
function render() {
  if (frame) return
  frame = requestAnimationFrame(() => {
    frame = 0
    draw()
  })
}

function draw() {
  const session = state.session
  if (!session) return
  const report = session.report
  const { done, total, complete } = progress(report)
  setText(byId('progress-text'), `Measuring… ${done} of ${total}`)
  const bar = byId('progress-bar')
  bar.max = Math.max(total, 1)
  bar.value = done
  byId('progress').hidden = complete
  byId('download').disabled = !complete
  if (complete && !state.finished) finish(session)

  const failed = failures(report)
  const banner = byId('banner')
  if (failed.count > 0 && !banner.dataset.openError) {
    banner.hidden = false
    setText(banner, `${failed.count} of ${total} measurements failed. The first said: ${failed.first}. Each base lists its problems.`)
  } else if (!banner.dataset.openError) {
    banner.hidden = true
  }

  const base = report.bases.find(b => b.index === state.selected) ?? report.bases[0]
  overview.select(base?.index)
  starts.update(report)
  summary.update(report, base?.index)
  if (base) {
    baseView.update({ report, base, race: state.race, measure: state.measure, mode: colorMode(), minimapUrl: state.minimapUrl })
  }
}

/** Marks the page measured, for whoever is watching: the console and the end-to-end test. */
function finish(session) {
  state.finished = true
  const seconds = (performance.now() - state.started) / 1000
  document.body.dataset.measured = 'done'
  document.body.dataset.seconds = seconds.toFixed(1)
  document.body.dataset.workers = String(session.workers)
  console.info(`measured in ${seconds.toFixed(1)} s with ${session.workers} workers`)
}

matchMedia('(prefers-color-scheme: dark)').addEventListener('change', render)

// --- Opening a map ---------------------------------------------------------------------------

function showOpenError(message, detail) {
  const report = !byId('report').hidden
  const target = report ? byId('banner') : byId('open-error')
  put(target, h('strong', { text: message }), detail ? h('span', { class: 'detail', text: ` ${detail}` }) : '')
  target.hidden = false
  if (report) target.dataset.openError = '1'
}

function clearOpenError() {
  byId('open-error').hidden = true
  delete byId('banner').dataset.openError
}

async function loadRecording() {
  if (!recordedUrl) return null
  const response = await fetch(recordedUrl)
  if (!response.ok) throw new Error(`the recording ${recordedUrl} could not be fetched (${response.status})`)
  return response.json()
}

async function openFile(file) {
  if (!file) return
  clearOpenError()
  const busy = byId('drop-busy')
  busy.hidden = false
  try {
    const bytes = new Uint8Array(await file.arrayBuffer())
    const module = await wasmModule()
    let info
    try {
      info = await openMap({ spawn: spawnWorker, bytes, module })
    } catch (error) {
      showOpenError(`“${file.name}” could not be read as a StarCraft map.`, `Pick a .scx or .scm map file. (${error.message})`)
      return
    }
    const recording = await loadRecording()
    start(file, bytes, info, module, recording)
  } catch (error) {
    showOpenError('Something went wrong opening the map.', error.message)
  } finally {
    busy.hidden = true
  }
}

function start(file, bytes, info, module, recording) {
  state.session?.dispose()
  delete document.body.dataset.measured
  const canvas = minimapCanvas(info.minimap, info.widthTiles, info.heightTiles)
  state.minimapUrl = grayUrl(minimapCanvas(info.terrain, info.widthTiles, info.heightTiles))
  state.fileName = file.name
  state.started = performance.now()
  state.finished = false
  const makeMeasurer = recording
    ? options => createRecordedMeasurer({ recording, ...options })
    : options => createPoolMeasurer({ spawn: spawnWorker, bytes: bytes.buffer, module, ...options })
  state.session = createSession({ info, fileName: file.name, boost: state.boost, makeMeasurer, onChange: render })
  const report = state.session.report
  state.selected = report.bases[0]?.index ?? 0
  state.race = 'terran'
  state.session.setFocus({ base: state.selected, race: state.race })

  setText(byId('map-name'), fileStem(file.name))
  const startCount = report.bases.filter(b => b.start != null).length
  setText(byId('map-meta'), [
    `${info.widthTiles} × ${info.heightTiles} tiles`,
    `${report.bases.length} bases`,
    `${startCount} start ${startCount === 1 ? 'location' : 'locations'}`,
    fileSize(file.size),
    recording ? 'answers from a recording' : null,
  ].filter(Boolean).join(' · '))
  document.title = `${fileStem(file.name)} · Map report`
  overview.build(report, canvas)
  byId('base').hidden = report.bases.length === 0
  byId('empty').hidden = true
  byId('report').hidden = false
  byId('banner').hidden = true
  draw()
}

byId('file').addEventListener('change', event => {
  openFile(event.target.files[0])
  event.target.value = ''
})
byId('open-another').addEventListener('click', () => byId('file').click())
byId('download').addEventListener('click', () => {
  const report = state.session?.report
  if (report) download(surveyJson(report), `${fileStem(state.fileName)}-survey.json`, 'application/json')
})

let dragDepth = 0
window.addEventListener('dragenter', event => {
  if (!event.dataTransfer?.types.includes('Files')) return
  dragDepth += 1
  document.body.classList.add('dragging')
})
window.addEventListener('dragleave', () => {
  dragDepth = Math.max(0, dragDepth - 1)
  if (dragDepth === 0) document.body.classList.remove('dragging')
})
window.addEventListener('dragover', event => event.preventDefault())
window.addEventListener('drop', event => {
  event.preventDefault()
  dragDepth = 0
  document.body.classList.remove('dragging')
  openFile(event.dataTransfer?.files[0])
})

// End-to-end check of the built site (`dist/`) in the installed Chrome, headless.
//
// The recorded measurer stands in for the wasm one: the native command line measures each map
// into a temporary folder, and the page answers its jobs from that file. Screenshots go to
// BROODLING_WEB_SHOTS (default: a folder in the system temp directory).
//
//   node e2e/run.mjs           the recorded flow on Fighting Spirit, Ashrigo and Circuit Breaker,
//                              with screenshots (Circuit Breaker's setups in a `setup` folder)
//   node e2e/run.mjs --real    also the real worker pool on Fighting Spirit, reported as it goes,
//                              and a setup's replay from Circuit Breaker
//
// BROODLING_WEB_RECORDINGS names a folder to keep the command line's files in between runs.
//
// Needs the Maps folder (BROODLING_MAPS, else the standard install); skips with a notice when the
// folder is missing (a failure under BROODLING_REQUIRE_MAPS=1) and fails when a map is not in it.

import assert from 'node:assert/strict'
import { execFileSync, spawn } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { chromium } from 'playwright-core'

const webDir = path.resolve(import.meta.dirname, '..')
const repoDir = path.resolve(webDir, '..')
const mapsDir = process.env.BROODLING_MAPS ?? 'C:/Program Files (x86)/StarCraft/Maps'
const shots = process.env.BROODLING_WEB_SHOTS ?? path.join(os.tmpdir(), 'broodling-web-shots')
const real = process.argv.includes('--real')
const exe = path.join(process.env.CARGO_TARGET_DIR ?? path.join(repoDir, 'target'), 'release',
  process.platform === 'win32' ? 'broodling-survey.exe' : 'broodling-survey')
const PORT = 4319

const MAPS = {
  fightingSpirit: { file: 'ladder/2024Season1/(4)Fighting_Spirit_1.3.scx', bases: 13 },
  ashrigo: { file: 'ladder/(4)Ashrigo.scm' },
  // Start 4 (2 o'clock), Zerg: patches 6 and 7 are faster from a setup than from a plain right click.
  circuitBreaker: { file: 'ladder/2019Season2/(4)CircuitBreakers1.0.scx', base: 4, race: 'zerg', moved: [6, 7] },
}
const mapPath = map => path.join(mapsDir, ...map.file.split('/'))

if (!fs.existsSync(mapsDir)) {
  console.error(`e2e skipped: no maps folder ${mapsDir}; set BROODLING_MAPS to the install's Maps folder`)
  process.exit(process.env.BROODLING_REQUIRE_MAPS === '1' ? 1 : 0)
}
const missing = Object.values(MAPS).filter(m => !fs.existsSync(mapPath(m)))
if (missing.length > 0) {
  console.error(`e2e failed: no ${missing.map(m => m.file).join(', ')} in ${mapsDir}`)
  process.exit(1)
}
if (!fs.existsSync(path.join(webDir, 'dist/index.html'))) {
  console.error('no built site: run "pnpm run build" first')
  process.exit(1)
}
if (!fs.existsSync(exe)) {
  execFileSync('cargo', ['build', '-j', '8', '--release', '-p', 'broodling-survey'], { cwd: repoDir, stdio: 'inherit' })
}
const setupShots = path.join(shots, 'setup')
fs.mkdirSync(setupShots, { recursive: true })
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'broodling-web-e2e-'))

const kept = process.env.BROODLING_WEB_RECORDINGS

function record(name, map) {
  const out = path.join(kept ?? tmp, `${name}.json`)
  if (kept && fs.existsSync(out)) return out
  console.log(`measuring ${map.file} with the command line…`)
  execFileSync(exe, [mapPath(map), '--boost', 'return', '--threads', '8', '--json', out], { stdio: ['ignore', 'ignore', 'inherit'] })
  return out
}

async function preview() {
  const vite = path.join(webDir, 'node_modules/vite/bin/vite.js')
  const child = spawn(process.execPath, [vite, 'preview', '--port', String(PORT), '--strictPort'], { cwd: webDir, stdio: 'pipe' })
  const url = `http://localhost:${PORT}/`
  for (let i = 0; i < 100; i++) {
    try {
      if ((await fetch(url)).ok) return { child, url }
    } catch {}
    await new Promise(resolve => setTimeout(resolve, 100))
  }
  child.kill()
  throw new Error('vite preview did not start')
}

/** A page that fails the run on a script error or on any request off the site. */
async function openPage(browser, url, scheme, recordings = {}) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 900 }, colorScheme: scheme, acceptDownloads: true })
  const page = await context.newPage()
  const problems = []
  page.on('pageerror', error => problems.push(`page error: ${error.message}`))
  page.on('request', request => {
    const u = request.url()
    if (!u.startsWith(url) && !u.startsWith('data:') && !u.startsWith('blob:')) problems.push(`request off the site: ${u}`)
  })
  for (const [name, file] of Object.entries(recordings)) {
    await page.route(`**/recorded/${name}.json`, route => route.fulfill({ path: file, contentType: 'application/json' }))
  }
  return { page, context, problems }
}

const shot = (page, name, options = {}) => page.screenshot({ path: path.join(shots, `${name}.png`), ...options })

async function measure(page, map, { timeout = 120_000, midway = null } = {}) {
  await page.locator('#file').setInputFiles(mapPath(map))
  await page.locator('#report').waitFor({ state: 'visible' })
  if (midway) await shot(page, midway)
  await page.locator('body[data-measured="done"]').waitFor({ state: 'attached', timeout })
}

async function recordedFlow(browser, url, scheme, recordings) {
  const { page, context, problems } = await openPage(browser, url, scheme, recordings)
  await page.goto(`${url}?recorded=recorded/fightingSpirit.json`)
  await shot(page, `${scheme}-empty`)

  await page.locator('#file').setInputFiles({ name: 'notes.scx', mimeType: 'application/octet-stream', buffer: Buffer.from('this is not a map') })
  await page.locator('#open-error').waitFor({ state: 'visible' })
  assert.match(await page.locator('#open-error').textContent(), /could not be read as a StarCraft map/)
  await shot(page, `${scheme}-error`)

  await measure(page, MAPS.fightingSpirit, { midway: `${scheme}-measuring` })
  const rows = page.locator('table.summary tbody tr')
  assert.equal(await rows.count(), MAPS.fightingSpirit.bases)
  const start1 = rows.first()
  assert.match(await start1.locator('th').textContent(), /^Start 1/)
  assert.equal(await start1.locator('td.group-start').first().textContent(), '595')
  assert.match(await page.locator('#starts').textContent(), /Terran: 584 \(Start 3\) to 595 \(Start 1\) minerals a minute, 1\.8% apart\./)
  assert.equal(await page.locator('#download').isDisabled(), false)
  await page.mouse.move(0, 0)
  await shot(page, `${scheme}-top`)
  await shot(page, `${scheme}-report`, { fullPage: true })

  // The downloaded JSON has the command line's numbers.
  const [download] = await Promise.all([page.waitForEvent('download'), page.locator('#download').click()])
  const json = JSON.parse(fs.readFileSync(await download.path(), 'utf8'))
  const expected = JSON.parse(fs.readFileSync(recordings.fightingSpirit, 'utf8'))
  assert.deepEqual(json.bases.map(b => b.races[0].patches), expected.bases.map(b => b.races[0].patches))
  assert.deepEqual(json.bases.map(b => b.races.map(r => r.income)), expected.bases.map(b => b.races.map(r => r.income)))

  // A base away from the start locations, picked on the map, with a patch hovered.
  await page.locator('.marker', { hasText: /^9$/ }).click()
  // The page draws on the next animation frame, so wait for the heading rather than read it.
  await page.locator('.base-head h3', { hasText: /^Base 9/ }).waitFor()
  await page.locator('#base').scrollIntoViewIfNeeded()
  await page.locator('table.patches tbody tr').nth(2).hover()
  await shot(page, `${scheme}-base9`, { fullPage: true })
  // A replay that cannot be made says so beside the table (a recording has no replays).
  await page.locator('table.patches tbody tr').first().getByRole('button', { name: /^Replay of patch \d+$/ }).click()
  await page.locator('.table-column .status', { hasText: 'The replay could not be made' }).first().waitFor()
  await page.locator('#tab-zerg').click()
  await page.locator('.base-drawing .patch').first().hover()
  await shot(page, `${scheme}-base9-zerg`, { fullPage: true })
  await page.locator('.chart .hit').hover()
  await page.locator('.income-chart').screenshot({ path: path.join(shots, `${scheme}-chart-hover.png`) })

  // Narrow windows stack the layout without overflowing it.
  await page.setViewportSize({ width: 900, height: 900 })
  await page.mouse.move(0, 0)
  await shot(page, `${scheme}-narrow`, { fullPage: true })
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)
  assert.ok(overflow <= 0, `the page is ${overflow} px wider than a 900 px window`)
  await page.setViewportSize({ width: 1280, height: 900 })

  // Turning boosting off re-measures the patches only, and the boosted columns go.
  await page.locator('input[name="boost"][value="none"]').check()
  await page.locator('body[data-measured="done"]').waitFor({ state: 'attached' })
  // Plain and setup for each race.
  assert.equal(await page.locator('table.summary thead tr').nth(1).locator('th').count(), 6)

  // Ashrigo: start locations further apart.
  await page.locator('input[name="boost"][value="return"]').check()
  await page.goto(`${url}?recorded=recorded/ashrigo.json`)
  await measure(page, MAPS.ashrigo)
  const starts = await page.locator('#starts').textContent()
  assert.match(starts, /Terran: \d+ \(Start \d\) to \d+ \(Start \d\) minerals a minute, \d+\.\d% apart\./)
  console.log(`Ashrigo (${scheme}): ${starts.match(/Terran:[^.]*\.\d%[^.]*\./)[0]}`)
  await page.mouse.move(0, 0)
  await shot(page, `${scheme}-ashrigo`, { fullPage: true })

  await setupFlow(page, url, scheme, recordings)
  assert.deepEqual(problems, [])
  await context.close()
}

/** Opens Circuit Breaker's start 4 for Zerg, whose patches 6 and 7 move the worker first. */
async function openSetupBase(page) {
  const map = MAPS.circuitBreaker
  await page.locator('.marker', { hasText: new RegExp(`^${map.base}$`) }).click()
  await page.locator('.base-head h3', { hasText: new RegExp(`^Start ${map.base}`) }).waitFor()
  await page.locator(`#tab-${map.race}`).click()
  await page.locator(`#tab-${map.race}[aria-selected="true"]`).waitFor()
}

const patchRow = (page, patch) => page.locator('table.patches tbody tr').nth(patch - 1)

/** Circuit Breaker from its recording: the setups in the summary, the table and the drawing. */
async function setupFlow(page, url, scheme, recordings) {
  const map = MAPS.circuitBreaker
  const expected = JSON.parse(fs.readFileSync(recordings.circuitBreaker, 'utf8'))
  const race = expected.bases[map.base - 1].races.find(r => r.race.toLowerCase() === map.race)
  await page.goto(`${url}?recorded=recorded/circuitBreaker.json`)
  await measure(page, map)
  const starts = await page.locator('#starts').textContent()
  assert.match(starts, /Zerg: \d+ \(Start \d\) to \d+ \(Start \d\) minerals a minute, \d+\.\d% apart\. With setups: \d+ \(Start \d\) to \d+ \(Start \d\), \d+\.\d% apart\./)
  console.log(`Circuit Breaker (${scheme}): ${starts.match(/Zerg:.*?With setups:[^.]*\.\d%[^.]*\./)[0]}`)
  await page.mouse.move(0, 0)
  await page.locator('.overview').screenshot({ path: path.join(setupShots, `${scheme}-overview.png`) })

  await openSetupBase(page)
  for (const n of map.moved) {
    const setup = race.patches[n - 1].setup
    assert.ok(setup.move_to, `patch ${n} has a point to move to`)
    const row = patchRow(page, n)
    const trip = row.locator('td.setup').first()
    assert.equal(await trip.textContent(), setup.frames_per_trip.toFixed(1))
    assert.match(await trip.getAttribute('class'), /\bmoved\b/)
    assert.equal(await trip.locator('.move-glyph').count(), 1)
    assert.equal(await row.getByRole('button', { name: /setup/ }).isVisible(), true)
    assert.equal(await page.locator(`.base-drawing .move-point[data-patch="${n}"]`).isVisible(), true)
  }
  // A patch without a point has no marker and no setup replay.
  const still = race.patches.findIndex(p => p && !p.setup.move_to) + 1
  assert.equal(await page.locator(`.base-drawing .move-point[data-patch="${still}"]`).isVisible(), false)
  assert.equal(await patchRow(page, still).getByRole('button', { name: /setup/ }).isVisible(), false)
  assert.equal(await page.locator('.base-drawing .move-point:not([hidden])').count(), race.patches.filter(p => p?.setup.move_to).length)

  await page.evaluate(() => document.querySelector('figure.drawing').scrollIntoView({ block: 'start' }))
  await page.locator(`.base-drawing .move-point[data-patch="${map.moved[0]}"]`).hover()
  assert.match(await page.locator('.tooltip').textContent(), /Move the worker here, then right-click the patch/)
  assert.match(await page.locator('.tooltip').textContent(), /First hand-in .* a plain right-click's; ahead from the \d+\w+ hand-in\./)
  // A clip of the page, not an element shot: that would scroll and lose the hover.
  const box = await page.locator('figure.drawing').boundingBox()
  await page.screenshot({
    path: path.join(setupShots, `${scheme}-start${map.base}-${map.race}-hover.png`),
    clip: { x: box.x, y: box.y, width: Math.min(box.width + 360, 1280 - box.x), height: box.height },
  })
  await page.mouse.move(0, 0)
  await page.locator('#base').screenshot({ path: path.join(setupShots, `${scheme}-start${map.base}-${map.race}.png`) })
  await page.locator('figure.drawing').screenshot({ path: path.join(setupShots, `${scheme}-start${map.base}-${map.race}-drawing.png`) })
  // A recording has no replays, the setup's included.
  await patchRow(page, map.moved[0]).getByRole('button', { name: /setup/ }).click()
  await page.locator('.table-column .status', { hasText: 'The replay could not be made' }).first().waitFor()
}

async function realFlow(browser, url, recordings) {
  const { page, context, problems } = await openPage(browser, url, 'light')
  const consoleErrors = []
  page.on('console', message => { if (message.type() === 'error') consoleErrors.push(message.text()) })
  await page.goto(url)
  const started = Date.now()
  await page.locator('#file').setInputFiles(mapPath(MAPS.fightingSpirit))
  await page.locator('#report').waitFor({ state: 'visible' })
  console.log(`real pool: report shown after ${((Date.now() - started) / 1000).toFixed(1)} s, ${await page.locator('.marker').count()} markers`)
  let last = ''
  const deadline = Date.now() + 15 * 60_000
  while (Date.now() < deadline) {
    if (await page.locator('body[data-measured="done"]').count()) break
    const text = await page.locator('#progress-text').textContent()
    if (text !== last) {
      last = text
      console.log(`real pool: ${((Date.now() - started) / 1000).toFixed(0)} s  ${text}`)
    }
    await page.waitForTimeout(2000)
  }
  const body = await page.evaluate(() => ({ ...document.body.dataset }))
  console.log(`real pool: finished=${body.measured === 'done'} seconds=${body.seconds} workers=${body.workers}`)
  const banner = page.locator('#banner')
  if (await banner.isVisible()) console.log(`real pool banner: ${await banner.textContent()}`)
  console.log(`real pool: problems listed for the selected base: ${await page.locator('.problem-list li').count()}`)
  console.log(`real pool: distinct console errors: ${[...new Set(consoleErrors)].slice(0, 5).join(' | ')}`)
  // The page still answers while and after measuring.
  const responsive = await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => resolve(true))))
  console.log(`real pool: page responsive: ${responsive}`)
  await page.mouse.move(0, 0)
  await shot(page, 'real-pool', { fullPage: true })

  // What the browser measured is what the command line measured, every number of it.
  assert.equal(body.measured, 'done')
  assert.equal(await banner.isVisible(), false)
  const [download] = await Promise.all([page.waitForEvent('download'), page.locator('#download').click()])
  const json = JSON.parse(fs.readFileSync(await download.path(), 'utf8'))
  const expected = JSON.parse(fs.readFileSync(recordings.fightingSpirit, 'utf8'))
  assert.deepEqual(json, expected)

  // A replay comes down as a file.
  const [replay] = await Promise.all([
    page.waitForEvent('download'),
    page.locator('table.patches tbody tr').first().getByRole('button', { name: /^Replay of patch \d+$/ }).click(),
  ])
  assert.match(replay.suggestedFilename(), /\.rep$/)
  assert.ok(fs.statSync(await replay.path()).size > 1000)
  console.log(`real pool: results equal the command line's; downloaded ${replay.suggestedFilename()}`)

  // A setup's replay, from a base whose patches move first: only that base and race need be in.
  const map = MAPS.circuitBreaker
  await page.locator('#open-another').waitFor()
  await page.locator('#file').setInputFiles(mapPath(map))
  await page.locator('#map-name', { hasText: '(4)CircuitBreakers1.0' }).waitFor()
  await openSetupBase(page)
  const button = patchRow(page, map.moved[0]).getByRole('button', { name: /setup/ })
  await button.waitFor({ state: 'visible', timeout: 5 * 60_000 })
  const recorded = JSON.parse(fs.readFileSync(recordings.circuitBreaker, 'utf8'))
  const setup = recorded.bases[map.base - 1].races.find(r => r.race.toLowerCase() === map.race).patches[map.moved[0] - 1].setup
  assert.equal(await patchRow(page, map.moved[0]).locator('td.setup').first().textContent(), setup.frames_per_trip.toFixed(1))
  const [setupReplay] = await Promise.all([page.waitForEvent('download'), button.click()])
  assert.equal(setupReplay.suggestedFilename(), `(4)CircuitBreakers1.0-base${map.base}-${map.race}-patch${map.moved[0]}-setup.rep`)
  const size = fs.statSync(await setupReplay.path()).size
  assert.ok(size > 1000, `the setup replay is ${size} bytes`)
  console.log(`real pool: downloaded ${setupReplay.suggestedFilename()} (${size} bytes)`)
  assert.deepEqual(problems, [])
  await context.close()
}

const recordings = {
  fightingSpirit: record('fightingSpirit', MAPS.fightingSpirit),
  ashrigo: record('ashrigo', MAPS.ashrigo),
  circuitBreaker: record('circuitBreaker', MAPS.circuitBreaker),
}
const server = await preview()
const browser = await chromium.launch({ channel: 'chrome', headless: true })
try {
  for (const scheme of ['light', 'dark']) await recordedFlow(browser, server.url, scheme, recordings)
  console.log(`e2e passed; screenshots in ${shots}`)
  if (real) await realFlow(browser, server.url, recordings)
} finally {
  await browser.close()
  server.child.kill()
  fs.rmSync(tmp, { recursive: true, force: true })
}

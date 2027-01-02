// What npm would publish. Run `pnpm run build` first.
import assert from 'node:assert/strict'
import { execSync } from 'node:child_process'
import { readdirSync, readFileSync } from 'node:fs'
import { homedir } from 'node:os'
import path from 'node:path'
import { test } from 'node:test'

const packageDir = path.resolve(import.meta.dirname, '..')

test('npm publishes one build, the Node entry and the licenses', () => {
  const [packed] = JSON.parse(
    execSync('npm pack --dry-run --ignore-scripts --json', { cwd: packageDir, encoding: 'utf8' }),
  )
  assert.deepEqual(packed.files.map(file => file.path).sort(), [
    'LICENSE-APACHE',
    'LICENSE-MIT',
    'README.md',
    'node-entry.js',
    'package.json',
    'pkg/broodling_wasm.d.ts',
    'pkg/broodling_wasm.js',
    'pkg/broodling_wasm_bg.wasm',
    'pkg/broodling_wasm_bg.wasm.d.ts',
  ])
})

test('the build holds no paths of the computer it was made on', () => {
  const buildDir = path.join(packageDir, 'pkg')
  for (const file of readdirSync(buildDir)) {
    const contents = readFileSync(path.join(buildDir, file), 'latin1')
    for (const folder of [homedir(), path.resolve(packageDir, '../..')]) {
      assert.ok(!contents.includes(folder), `${file} has a path in ${folder}`)
    }
  }
})

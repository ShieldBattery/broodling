// Builds the native module and puts what npm publishes in place: the module under `prebuilds/`, and
// copies of the licenses, which live at the repository's root, outside the package.
import { spawnSync } from 'node:child_process'
import { copyFileSync, mkdirSync } from 'node:fs'
import path from 'node:path'

const crateDir = path.resolve(import.meta.dirname, '..')
const repoDir = path.resolve(crateDir, '../..')

if (process.argv.includes('--publish') && `${process.platform}-${process.arch}` !== 'win32-x64') {
  // ShieldBattery's app is the package's one user, and only ships for 64-bit Windows
  throw new Error('the published module has to be built on 64-bit Windows')
}

const cargo = spawnSync(
  'cargo',
  ['build', '--release', '--locked', '--lib', '--message-format=json-render-diagnostics'],
  { cwd: crateDir, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024, stdio: ['ignore', 'pipe', 'inherit'] },
)
if (cargo.error) {
  throw cargo.error
}
if (cargo.status !== 0) {
  process.exit(cargo.status ?? 1)
}

// Cargo names the library differently on each platform, and its target directory can be anywhere.
const library = cargo.stdout
  .split('\n')
  .filter(line => line.startsWith('{'))
  .map(line => JSON.parse(line))
  .filter(m => m.reason === 'compiler-artifact' && m.target.name === 'broodling_replay_node')
  .flatMap(m => m.filenames)
  .find(file => /\.(dll|so|dylib)$/.test(file))
if (!library) {
  throw new Error('cargo built no dynamic library')
}

mkdirSync(path.join(crateDir, 'prebuilds'), { recursive: true })
copyFileSync(library, path.join(crateDir, 'prebuilds', 'x64.node'))
for (const license of ['LICENSE-APACHE', 'LICENSE-MIT']) {
  copyFileSync(path.join(repoDir, license), path.join(crateDir, license))
}

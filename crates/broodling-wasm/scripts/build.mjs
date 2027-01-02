// Builds the package. The compiler writes the path of every source file that can panic into what it
// builds, and those of the dependencies are in the home folder of whoever builds it, so they are
// written as if they were somewhere that is the same for everyone.
import { execSync } from 'node:child_process'
import { homedir } from 'node:os'
import path from 'node:path'

const packageDir = path.resolve(import.meta.dirname, '..')

const shortened = [
  [process.env.CARGO_HOME || path.join(homedir(), '.cargo'), '/cargo'],
  [process.env.RUSTUP_HOME || path.join(homedir(), '.rustup'), '/rustup'],
  [path.resolve(packageDir, '../..'), '/broodling'],
]

// Cargo reads only the first of these two that is set. The first one's flags may have spaces in
// them, as a path can.
const SEPARATOR = '\x1f'
const { CARGO_ENCODED_RUSTFLAGS: encodedFlags, RUSTFLAGS: plainFlags = '' } = process.env
const flags = encodedFlags?.split(SEPARATOR) ?? plainFlags.split(' ')

execSync('wasm-pack build --target web --no-pack', {
  cwd: packageDir,
  env: {
    ...process.env,
    CARGO_ENCODED_RUSTFLAGS: [
      ...flags.filter(flag => flag !== ''),
      ...shortened.map(([from, to]) => `--remap-path-prefix=${from}=${to}`),
    ].join(SEPARATOR),
  },
  stdio: 'inherit',
})

await import('./finalize-package.mjs')

// Turns wasm-pack's output into what npm publishes. Run by `pnpm run build`.
import { copyFileSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import path from 'node:path'

const packageDir = path.resolve(import.meta.dirname, '..')
const outputDir = path.join(packageDir, 'pkg')

// wasm-pack's own ignore file would make npm leave the build out of the published package. The
// package's .gitignore still covers it.
rmSync(path.join(outputDir, '.gitignore'), { force: true })

// The declarations use Symbol.dispose, whose type a project that targets an earlier ECMAScript
// version does not have.
const declarationsPath = path.join(outputDir, 'broodling_wasm.d.ts')
const declarations = readFileSync(declarationsPath, 'utf8')
const disposableTypes = '/// <reference lib="esnext.disposable" />\n'
if (!declarations.startsWith(disposableTypes)) {
  writeFileSync(declarationsPath, disposableTypes + declarations)
}

// The licenses are at the repository root; the published package carries copies.
for (const license of ['LICENSE-APACHE', 'LICENSE-MIT']) {
  copyFileSync(path.join(packageDir, '../..', license), path.join(packageDir, license))
}

// The package's Node entry: the web build, initialized synchronously from disk so it can be used
// as soon as it is imported. Calling the default init export again does nothing, so code shared
// with the browser can still `await init()`.
//
// Not named node.js: cmd.exe looks in the current directory before PATH and runs .js files, so a
// bare `node` in this package's scripts would open this file instead of running Node.
import { readFileSync } from 'node:fs'
import { initSync } from './pkg/broodling_wasm.js'

initSync({ module: readFileSync(new URL('./pkg/broodling_wasm_bg.wasm', import.meta.url)) })

export * from './pkg/broodling_wasm.js'
export { default } from './pkg/broodling_wasm.js'

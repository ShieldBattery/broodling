// What only a browser has: the worker script and the compiled wasm module, compiled once here
// and handed to every worker so none of them compiles it again.

import wasmUrl from '../../../crates/broodling-wasm/pkg/broodling_wasm_bg.wasm?url'

export const spawnWorker = () => new Worker(new URL('./worker.js', import.meta.url), { type: 'module' })

let compiled = null

/** The wasm module; `undefined` when it cannot be compiled here, for each worker to load it. */
export function wasmModule() {
  compiled ??= (async () => {
    try {
      return await WebAssembly.compileStreaming(fetch(wasmUrl))
    } catch {
      // A host that serves .wasm without its media type: compile from the bytes instead.
      try {
        const response = await fetch(wasmUrl)
        return await WebAssembly.compile(await response.arrayBuffer())
      } catch {
        return undefined
      }
    }
  })()
  return compiled
}

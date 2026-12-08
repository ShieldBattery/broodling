import fs from 'node:fs'
import path from 'node:path'
import { defineConfig } from 'vite'

const pkg = path.resolve(import.meta.dirname, '../crates/broodling-wasm/pkg/broodling_wasm.js')
if (!fs.existsSync(pkg)) {
  throw new Error(`no WebAssembly bindings at ${pkg}: run "pnpm run wasm" first`)
}

export default defineConfig({
  // Relative asset paths, so the built site works from any folder of any host.
  base: './',
  // wasm-pack's explicit async init needs no top-level-await transform.
  worker: { format: 'es' },
  build: { outDir: 'dist', emptyOutDir: true },
  server: {
    port: 3100,
    fs: { allow: ['..'] },
  },
  preview: { port: 3101 },
})

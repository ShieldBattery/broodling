// Reads a map in a worker: its size, its bases and its minimap. The page never parses a map on
// its own thread.

/**
 * Resolves to `{ widthTiles, heightTiles, bases, minimap, terrain }` (each image `{ width, height, rgba }`), or
 * rejects with the bindings' message when the file is not a readable map.
 */
export function openMap({ spawn, bytes, module }) {
  return new Promise((resolve, reject) => {
    const worker = spawn()
    const finish = (settle, value) => {
      worker.terminate()
      settle(value)
    }
    worker.onmessage = ({ data }) => {
      if (data.type === 'ready') finish(resolve, data.info)
      else if (data.type === 'failed') finish(reject, new Error(data.error))
    }
    worker.onerror = event => {
      event?.preventDefault?.()
      finish(reject, new Error(event?.message || 'the map reader stopped'))
    }
    worker.postMessage({ type: 'open', bytes, module, describe: true })
  })
}

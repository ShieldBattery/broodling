// The map: the minimap with a numbered marker at each base's town hall. Start locations are
// filled, other bases outlined; the selected base is ringed. Hover names a base, click picks it.

import { h, put, setText } from './dom.js'

/**
 * Draws the minimap's map area onto a canvas at its own resolution. The image may be padded
 * past the map, so only `widthTiles` by `heightTiles` tiles' worth of it is used.
 */
export function minimapCanvas(minimap, widthTiles, heightTiles) {
  const perTile = minimap.width / widthTiles
  const width = Math.max(1, Math.round(widthTiles * perTile))
  const height = Math.max(1, Math.round(heightTiles * perTile))
  const source = new OffscreenCanvas(minimap.width, minimap.height)
  source.getContext('2d').putImageData(new ImageData(new Uint8ClampedArray(minimap.rgba), minimap.width, minimap.height), 0, 0)
  const canvas = h('canvas', { width, height })
  canvas.getContext('2d').drawImage(source, 0, 0, width, height, 0, 0, width, height)
  return canvas
}

/**
 * The canvas in grays, as an image URL: the base drawing's background, kept out of the way of
 * the patches' blue scale.
 */
export function grayUrl(canvas) {
  const copy = h('canvas', { width: canvas.width, height: canvas.height })
  const context = copy.getContext('2d')
  context.drawImage(canvas, 0, 0)
  const image = context.getImageData(0, 0, copy.width, copy.height)
  const px = image.data
  for (let i = 0; i < px.length; i += 4) {
    const y = 0.2126 * px[i] + 0.7152 * px[i + 1] + 0.0722 * px[i + 2]
    px[i] = px[i + 1] = px[i + 2] = y
  }
  context.putImageData(image, 0, 0)
  return copy.toDataURL()
}

export function createOverview(figure, { onSelect, tooltip }) {
  const frame = h('div', { class: 'map-frame' })
  const markers = h('div', { class: 'markers' })
  const legend = h('figcaption', { class: 'map-legend' },
    h('span', {}, h('span', { class: 'marker-key start', 'aria-hidden': 'true' }), 'Start location'),
    h('span', {}, h('span', { class: 'marker-key', 'aria-hidden': 'true' }), 'Other base'),
  )
  put(figure, frame, legend)
  let buttons = new Map()

  return {
    build(report, canvas) {
      canvas.classList.add('minimap')
      canvas.setAttribute('role', 'img')
      canvas.setAttribute('aria-label', `Minimap of ${report.fileName}`)
      frame.style.aspectRatio = `${report.width} / ${report.height}`
      buttons = new Map()
      put(markers, ...report.bases.map(base => {
        const button = h('button', {
          type: 'button',
          class: base.start != null ? 'marker start' : 'marker',
          'aria-label': base.name,
          style: { left: `${(base.depot.x / report.width) * 100}%`, top: `${(base.depot.y / report.height) * 100}%` },
          on: {
            click: () => onSelect(base.index),
            pointerenter: event => tooltip.show(base.name, event.clientX, event.clientY),
            pointermove: event => tooltip.show(base.name, event.clientX, event.clientY),
            pointerleave: () => tooltip.hide(),
            focus: event => tooltip.showAt(base.name, event.currentTarget),
            blur: () => tooltip.hide(),
          },
        })
        setText(button, String(base.number))
        buttons.set(base.index, button)
        return button
      }))
      put(frame, canvas, markers)
    },

    select(index) {
      for (const [i, button] of buttons) {
        button.classList.toggle('selected', i === index)
        button.setAttribute('aria-pressed', String(i === index))
      }
    },
  }
}

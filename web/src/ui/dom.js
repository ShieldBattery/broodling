// A few DOM helpers. Text always goes in through `textContent`: base names come from map files.

const SVG = 'http://www.w3.org/2000/svg'

function apply(node, props) {
  for (const [key, value] of Object.entries(props)) {
    if (value == null || value === false) continue
    if (key === 'text') node.textContent = value
    else if (key === 'class') node.setAttribute('class', value)
    else if (key === 'on') for (const [event, fn] of Object.entries(value)) node.addEventListener(event, fn)
    else if (key === 'style') Object.assign(node.style, value)
    else if (key in node && !(node instanceof SVGElement) && typeof value !== 'string') node[key] = value
    else node.setAttribute(key, value === true ? '' : String(value))
  }
  return node
}

function append(node, children) {
  for (const child of children.flat(Infinity)) {
    if (child == null || child === false) continue
    node.append(child instanceof Node ? child : document.createTextNode(String(child)))
  }
  return node
}

/** An HTML element: `h('td', { class: 'num', text: '595' })`. */
export const h = (tag, props = {}, ...children) => append(apply(document.createElement(tag), props), children)

/** An SVG element. */
export const s = (tag, props = {}, ...children) => append(apply(document.createElementNS(SVG, tag), props), children)

export const byId = id => document.getElementById(id)

/** Replaces a node's children; arrays are flattened and `null` or `false` left out. */
export function put(node, ...children) {
  node.replaceChildren()
  return append(node, children)
}

export function setText(node, text) {
  if (node.textContent !== text) node.textContent = text
}

/** Saves bytes as a file. */
export function download(bytes, fileName, type = 'application/octet-stream') {
  const url = URL.createObjectURL(new Blob([bytes], { type }))
  const link = h('a', { href: url, download: fileName })
  document.body.append(link)
  link.click()
  link.remove()
  setTimeout(() => URL.revokeObjectURL(url), 10_000)
}

/** The page's color scheme right now. */
export const colorMode = () => (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light')

/** One tooltip for the page, placed beside the pointer or a focused element. */
export function createTooltip() {
  const tip = h('div', { class: 'tooltip', role: 'tooltip', hidden: true })
  document.body.append(tip)
  return {
    show(content, x, y) {
      put(tip, content)
      tip.hidden = false
      const { width, height } = tip.getBoundingClientRect()
      const left = Math.min(x + 14, window.innerWidth - width - 8)
      const top = y + 16 + height > window.innerHeight ? y - height - 12 : y + 16
      tip.style.left = `${Math.max(8, left) + window.scrollX}px`
      tip.style.top = `${Math.max(8, top) + window.scrollY}px`
    },
    /** Beside an element, for keyboard focus. */
    showAt(content, element) {
      const r = element.getBoundingClientRect()
      this.show(content, r.left + r.width / 2, r.bottom - 8)
    },
    hide() { tip.hidden = true },
  }
}

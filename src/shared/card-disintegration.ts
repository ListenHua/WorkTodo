import { createCardTexture } from './card-texture'
import {
  createParticleRenderer,
  type CardParticle,
  type ParticleCard,
} from './card-particle-renderer'

/** One overlay, one animation loop and 50 textured particles for every visible card. */
export function disintegrateCards(cards: HTMLElement[]): {
  finished: Promise<void>
  cancel: () => void
} {
  const prepared: ParticleCard[] = []
  let renderer: ReturnType<typeof createParticleRenderer> | undefined
  const hidden = new Map<HTMLElement, string>()
  const abort = new AbortController()
  const layer = document.createElement('canvas')
  layer.className = 'card-disintegration-layer'
  layer.setAttribute('aria-hidden', 'true')
  layer.inert = true
  Object.assign(layer.style, {
    position: 'fixed',
    inset: '0',
    width: '100%',
    height: '100%',
    pointerEvents: 'none',
    contain: 'strict',
  })
  let resolve!: () => void
  const finished = new Promise<void>((done) => (resolve = done))
  let timeout: ReturnType<typeof setTimeout> | undefined
  let frame = 0
  let ended = false
  function cancel() {
    if (ended) return
    ended = true
    clearTimeout(timeout)
    cancelAnimationFrame(frame)
    abort.abort()
    renderer?.dispose()
    renderer = undefined
    layer.remove()
    layer.width = layer.height = 0
    hidden.forEach((visibility, card) => (card.style.visibility = visibility))
    hidden.clear()
    prepared.forEach(({ texture }) => (texture.canvas.width = texture.canvas.height = 0))
    prepared.length = 0
    resolve()
  }
  async function prepare() {
    if (
      window.matchMedia('(prefers-reduced-motion: reduce)').matches ||
      document.visibilityState !== 'visible'
    ) {
      cancel()
      return
    }
    // Read layout before touching the DOM. Offscreen items need no visual particles.
    const visible = cards
      .map((card) => ({ card, bounds: card.getBoundingClientRect() }))
      .filter(
        ({ card, bounds }) =>
          card.isConnected &&
          bounds.width > 0 &&
          bounds.height > 0 &&
          bounds.bottom > 0 &&
          bounds.right > 0 &&
          bounds.top < window.innerHeight &&
          bounds.left < window.innerWidth &&
          getComputedStyle(card).visibility !== 'hidden',
      )
    if (!visible.length) {
      cancel()
      return
    }
    const width = window.innerWidth
    const height = window.innerHeight
    // Bound the overlay's pixel buffer on large/Retina displays without changing particle count.
    const scale = Math.min(window.devicePixelRatio || 1, 2, Math.sqrt(4_000_000 / (width * height)))
    layer.width = Math.ceil(width * scale)
    layer.height = Math.ceil(height * scale)
    let budgetStart = performance.now()
    for (const [index, { card, bounds }] of visible.entries()) {
      if (ended) return
      const texture = await createCardTexture(card, bounds, scale, abort.signal)
      if (ended) {
        texture.canvas.width = texture.canvas.height = 0
        return
      }
      const particles = texture.fragments.map((fragment): CardParticle => ({
        ...fragment,
        x: bounds.left + fragment.left + fragment.width / 2,
        y: bounds.top + fragment.top + fragment.height / 2,
        dx: ((fragment.left + fragment.width / 2) / bounds.width - 0.5) * (70 + Math.random() * 65),
        dy: 65 + Math.random() * 85,
        angle: (Math.random() - 0.5) * 1.15,
        // A bounded stagger keeps large batches from turning into a long animation queue.
        delay: (index % 4) * 28 + Math.random() * 25,
        duration: 540 + Math.random() * 60,
      }))
      prepared.push({ card, texture, particles })
      if (performance.now() - budgetStart > 5) {
        // Texture preparation yields between cards; no card is hidden before all are ready.
        await new Promise<void>((done) => setTimeout(done, 0))
        budgetStart = performance.now()
      }
    }
    if (ended) return
    renderer = createParticleRenderer(layer, prepared, width, height, scale)
    document.body.append(layer)
    let started: number | undefined
    function render(now: number) {
      if (ended) return
      try {
        started ??= now
        if (renderer!.draw(now - started)) frame = requestAnimationFrame(render)
        else cancel()
      } catch {
        cancel()
      }
    }
    // Commit the first frame before hiding originals, preventing a blank preparation frame.
    render(performance.now())
    if (ended) return
    for (const { card } of prepared) {
      hidden.set(card, card.style.visibility)
      card.style.visibility = 'hidden'
    }
    timeout = setTimeout(cancel, 1100)
  }
  // Rendering failures must never block an already successful deletion.
  void prepare().catch(cancel)
  return { finished, cancel }
}

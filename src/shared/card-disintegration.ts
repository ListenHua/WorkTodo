const maxAnimatedCards = 4
const columns = 5
const rows = 5

/** Copies are visual only; the source cards retain their layout until cleanup. */
export function disintegrateCards(cards: HTMLElement[]): {
  finished: Promise<void>
  cancel: () => void
} {
  const animations: Animation[] = []
  const hidden = new Map<HTMLElement, string>()
  const layer = document.createElement('div')
  layer.className = 'card-disintegration-layer'
  layer.setAttribute('aria-hidden', 'true')
  layer.inert = true
  Object.assign(layer.style, {
    position: 'fixed',
    inset: '0',
    overflow: 'hidden',
    pointerEvents: 'none',
  })
  let resolve!: () => void
  const finished = new Promise<void>((done) => (resolve = done))
  let timeout: ReturnType<typeof setTimeout> | undefined
  let ended = false
  function cancel() {
    if (ended) return
    ended = true
    clearTimeout(timeout)
    animations.forEach((animation) => animation.cancel())
    layer.remove()
    hidden.forEach((visibility, card) => (card.style.visibility = visibility))
    resolve()
  }
  try {
    const reduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches
    if (reduced || document.visibilityState !== 'visible') {
      cancel()
      return { finished, cancel }
    }
    const visible = cards.filter((card) => {
      const bounds = card.getBoundingClientRect()
      return (
        card.isConnected &&
        bounds.width > 0 &&
        bounds.height > 0 &&
        bounds.bottom > 0 &&
        bounds.right > 0 &&
        bounds.top < window.innerHeight &&
        bounds.left < window.innerWidth &&
        getComputedStyle(card).visibility !== 'hidden'
      )
    })
    document.body.append(layer)
    for (const [index, card] of visible.entries()) {
      // Bound clone count for large batches; additional visible cards use a light fade.
      if (index >= maxAnimatedCards) {
        const animation = card.animate([{ opacity: 1 }, { opacity: 0 }], {
          duration: 220,
          delay: 120,
          fill: 'both',
        })
        void animation.finished.catch(() => undefined)
        animations.push(animation)
        continue
      }
      const bounds = card.getBoundingClientRect()
      const snapshot = card.cloneNode(true) as HTMLElement
      snapshot.removeAttribute('id')
      snapshot.querySelectorAll('[id]').forEach((element) => element.removeAttribute('id'))
      const style = getComputedStyle(card)
      for (const property of style) {
        if (property.startsWith('--'))
          snapshot.style.setProperty(property, style.getPropertyValue(property))
      }
      Object.assign(snapshot.style, {
        position: 'absolute',
        width: `${bounds.width}px`,
        height: `${bounds.height}px`,
        maxWidth: 'none',
        margin: '0',
        transform: 'none',
        animation: 'none',
        transition: 'none',
        fontFamily: style.fontFamily,
        fontSize: style.fontSize,
        lineHeight: style.lineHeight,
        color: style.color,
      })
      const vertices = Array.from({ length: rows + 1 }, (_, row) =>
        Array.from({ length: columns + 1 }, (_, column) => ({
          x:
            ((column + (column > 0 && column < columns ? (Math.random() - 0.5) * 0.5 : 0)) /
              columns) *
            bounds.width,
          y:
            ((row + (row > 0 && row < rows ? (Math.random() - 0.5) * 0.5 : 0)) / rows) *
            bounds.height,
        })),
      )
      for (let row = 0; row < rows; row++) {
        for (let column = 0; column < columns; column++) {
          const polygon = [
            vertices[row]![column]!,
            vertices[row]![column + 1]!,
            vertices[row + 1]![column + 1]!,
            vertices[row + 1]![column]!,
          ]
          const left = Math.min(...polygon.map((point) => point.x))
          const top = Math.min(...polygon.map((point) => point.y))
          const width = Math.max(...polygon.map((point) => point.x)) - left
          const height = Math.max(...polygon.map((point) => point.y)) - top
          const fragment = document.createElement('div')
          fragment.className = 'card-disintegration-fragment'
          Object.assign(fragment.style, {
            position: 'absolute',
            left: `${bounds.left + left}px`,
            top: `${bounds.top + top}px`,
            width: `${width}px`,
            height: `${height}px`,
            clipPath: `polygon(${polygon.map((point) => `${point.x - left}px ${point.y - top}px`).join(',')})`,
            willChange: 'transform, opacity',
          })
          const content = snapshot.cloneNode(true) as HTMLElement
          content.style.left = `${-left}px`
          content.style.top = `${-top}px`
          fragment.append(content)
          layer.append(fragment)
          const x = ((column + 0.5) / columns - 0.5) * (70 + Math.random() * 65)
          const y = 65 + Math.random() * 85
          const angle = (Math.random() - 0.5) * 65
          const animation = fragment.animate(
            [
              { transform: 'translate3d(0, 0, 0) rotate(0deg)', opacity: 1, offset: 0 },
              {
                transform: `translate3d(${x * 0.4}px, ${-8 + Math.random() * 16}px, 0) rotate(${angle * 0.3}deg)`,
                opacity: 0.95,
                offset: 0.3,
              },
              {
                transform: `translate3d(${x}px, ${y}px, 0) rotate(${angle}deg) scale(0.65)`,
                opacity: 0,
                offset: 1,
              },
            ],
            {
              duration: 540 + Math.random() * 60,
              delay: index * 40 + Math.random() * 30,
              easing: 'ease-in',
              fill: 'both',
            },
          )
          // Attach rejection handlers immediately: cancellation must never leak a rejection.
          void animation.finished.catch(() => undefined)
          animations.push(animation)
        }
      }
      hidden.set(card, card.style.visibility)
      card.style.visibility = 'hidden'
    }
    if (!animations.length) cancel()
    else {
      timeout = setTimeout(cancel, 850)
      void Promise.allSettled(animations.map((animation) => animation.finished)).then(cancel)
    }
  } catch {
    // A visual effect must never prevent an already successful deletion from completing.
    cancel()
  }
  return { finished, cancel }
}

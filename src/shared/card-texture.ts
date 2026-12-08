const columns = 10
const rows = 5

interface Point {
  x: number
  y: number
}
export interface CardFragment {
  left: number
  top: number
  width: number
  height: number
  sourceX: number
  sourceY: number
  sourceWidth: number
  sourceHeight: number
}
export interface CardTexture {
  canvas: HTMLCanvasElement
  fragments: CardFragment[]
}

/** Rasterize each card once, and pack its 50 clipped pieces into one reusable texture. */
export async function createCardTexture(
  card: HTMLElement,
  bounds: DOMRect,
  scale: number,
  signal: AbortSignal,
): Promise<CardTexture> {
  const snapshot = card.cloneNode(true) as HTMLElement
  const originals = [card, ...card.querySelectorAll('*')]
  const copies = [snapshot, ...snapshot.querySelectorAll('*')]
  for (let index = 0; index < originals.length; index++) {
    const original = originals[index]!
    const copy = copies[index]! as HTMLElement | SVGElement
    const style = getComputedStyle(original)
    // Resolve inherited styles and CSS variables before the copy leaves its original tree.
    copy.style.cssText = Array.from(style)
      .filter((property) => !property.startsWith('--'))
      .map((property) => `${property}:${style.getPropertyValue(property)};`)
      .join('')
    copy.removeAttribute('id')
    copy.style.animation = 'none'
    copy.style.transition = 'none'
  }
  Object.assign(snapshot.style, {
    position: 'absolute',
    left: '0',
    top: '0',
    width: `${bounds.width}px`,
    height: `${bounds.height}px`,
    maxWidth: 'none',
    margin: '0',
    transform: 'none',
  })
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${bounds.width}" height="${bounds.height}"><foreignObject width="100%" height="100%">${new XMLSerializer().serializeToString(snapshot)}</foreignObject></svg>`
  const image = new Image()
  const abort = () => (image.src = '')
  signal.addEventListener('abort', abort, { once: true })
  let canvas: HTMLCanvasElement | undefined
  let raster: HTMLCanvasElement | undefined
  try {
    if (signal.aborted) throw new Error('Card animation cancelled')
    image.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`
    await image.decode()
    if (signal.aborted) throw new Error('Card animation cancelled')
    raster = document.createElement('canvas')
    raster.width = Math.ceil(bounds.width * scale)
    raster.height = Math.ceil(bounds.height * scale)
    const rasterContext = raster.getContext('2d')
    if (!rasterContext) throw new Error('Canvas unavailable')
    rasterContext.drawImage(image, 0, 0, raster.width, raster.height)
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
    const pieces: { polygon: Point[]; left: number; top: number; width: number; height: number }[] =
      []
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
        pieces.push({
          polygon,
          left,
          top,
          width: Math.max(...polygon.map((point) => point.x)) - left,
          height: Math.max(...polygon.map((point) => point.y)) - top,
        })
      }
    }
    // Padding avoids sampling the adjacent piece when a rotated fragment is interpolated.
    const tileWidth = Math.ceil(Math.max(...pieces.map((piece) => piece.width)) * scale) + 2
    const tileHeight = Math.ceil(Math.max(...pieces.map((piece) => piece.height)) * scale) + 2
    canvas = document.createElement('canvas')
    canvas.width = tileWidth * columns
    canvas.height = tileHeight * rows
    const context = canvas.getContext('2d')
    if (!context) throw new Error('Canvas unavailable')
    const fragments = pieces.map((piece, index): CardFragment => {
      const sourceX = (index % columns) * tileWidth + 1
      const sourceY = Math.floor(index / columns) * tileHeight + 1
      context.save()
      context.setTransform(
        scale,
        0,
        0,
        scale,
        sourceX - piece.left * scale,
        sourceY - piece.top * scale,
      )
      context.beginPath()
      piece.polygon.forEach((point, pointIndex) => {
        if (pointIndex === 0) context.moveTo(point.x, point.y)
        else context.lineTo(point.x, point.y)
      })
      context.closePath()
      context.clip()
      context.drawImage(raster!, 0, 0, bounds.width, bounds.height)
      context.restore()
      return {
        left: piece.left,
        top: piece.top,
        width: piece.width,
        height: piece.height,
        sourceX,
        sourceY,
        sourceWidth: piece.width * scale,
        sourceHeight: piece.height * scale,
      }
    })
    return { canvas, fragments }
  } catch (cause) {
    if (canvas) canvas.width = canvas.height = 0
    throw cause
  } finally {
    if (raster) raster.width = raster.height = 0
    signal.removeEventListener('abort', abort)
    image.src = ''
  }
}

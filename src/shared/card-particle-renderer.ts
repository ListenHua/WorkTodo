import type { CardFragment, CardTexture } from './card-texture'

export interface CardParticle extends CardFragment {
  x: number
  y: number
  dx: number
  dy: number
  angle: number
  delay: number
  duration: number
}
export interface ParticleCard {
  card: HTMLElement
  texture: CardTexture
  particles: CardParticle[]
}
interface ParticleRenderer {
  draw: (elapsed: number) => boolean
  dispose: () => void
}
const corners = [-1, -1, 1, -1, -1, 1, 1, -1, 1, 1, -1, 1]

/** All 50 quads for a card share one GPU texture and one draw call. */
export function createParticleRenderer(
  canvas: HTMLCanvasElement,
  cards: ParticleCard[],
  width: number,
  height: number,
  scale: number,
): ParticleRenderer {
  const gl = canvas.getContext('webgl', {
    alpha: true,
    premultipliedAlpha: true,
    antialias: false,
    depth: false,
    stencil: false,
  })
  if (!gl) return createCanvasRenderer(canvas, cards, scale)
  const shaders: WebGLShader[] = []
  const textures: WebGLTexture[] = []
  const program = gl.createProgram()
  const buffer = gl.createBuffer()
  function dispose() {
    textures.forEach((texture) => gl!.deleteTexture(texture))
    shaders.forEach((shader) => gl!.deleteShader(shader))
    gl!.deleteBuffer(buffer)
    gl!.deleteProgram(program)
    gl!.getExtension('WEBGL_lose_context')?.loseContext()
  }
  try {
    if (!program || !buffer) throw new Error('Particle renderer unavailable')
    for (const [type, source] of [
      [
        gl.VERTEX_SHADER,
        `attribute vec2 a_position;
         attribute vec2 a_uv;
         attribute float a_alpha;
         uniform vec2 u_viewport;
         varying vec2 v_uv;
         varying float v_alpha;
         void main() {
           gl_Position = vec4(a_position / u_viewport * vec2(2.0, -2.0) + vec2(-1.0, 1.0), 0.0, 1.0);
           v_uv = a_uv;
           v_alpha = a_alpha;
         }`,
      ],
      [
        gl.FRAGMENT_SHADER,
        `precision mediump float;
         uniform sampler2D u_texture;
         varying vec2 v_uv;
         varying float v_alpha;
         void main() { gl_FragColor = texture2D(u_texture, v_uv) * v_alpha; }`,
      ],
    ] as const) {
      const shader = gl.createShader(type)
      if (!shader) throw new Error('Particle shader unavailable')
      shaders.push(shader)
      gl.shaderSource(shader, source)
      gl.compileShader(shader)
      if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS))
        throw new Error('Particle shader compilation failed')
      gl.attachShader(program, shader)
    }
    gl.linkProgram(program)
    if (!gl.getProgramParameter(program, gl.LINK_STATUS))
      throw new Error('Particle shader linking failed')
    gl.useProgram(program)
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer)
    const maxParticles = Math.max(...cards.map(({ particles }) => particles.length))
    gl.bufferData(
      gl.ARRAY_BUFFER,
      maxParticles * 6 * 5 * Float32Array.BYTES_PER_ELEMENT,
      gl.DYNAMIC_DRAW,
    )
    const attributes = [
      ['a_position', 2, 0],
      ['a_uv', 2, 8],
      ['a_alpha', 1, 16],
    ] as const
    for (const [name, size, offset] of attributes) {
      const location = gl.getAttribLocation(program, name)
      gl.enableVertexAttribArray(location)
      gl.vertexAttribPointer(location, size, gl.FLOAT, false, 20, offset)
    }
    gl.uniform2f(gl.getUniformLocation(program, 'u_viewport'), width, height)
    gl.uniform1i(gl.getUniformLocation(program, 'u_texture'), 0)
    gl.activeTexture(gl.TEXTURE0)
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true)
    gl.enable(gl.BLEND)
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA)
    gl.viewport(0, 0, canvas.width, canvas.height)
    gl.clearColor(0, 0, 0, 0)
    const batches = cards.map(({ texture, particles }) => {
      const gpuTexture = gl.createTexture()
      if (!gpuTexture) throw new Error('Particle texture unavailable')
      textures.push(gpuTexture)
      gl.bindTexture(gl.TEXTURE_2D, gpuTexture)
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR)
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR)
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE)
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE)
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, texture.canvas)
      const vertices = new Float32Array(particles.length * 6 * 5)
      for (const [index, particle] of particles.entries()) {
        for (let corner = 0; corner < 6; corner++) {
          const offset = (index * 6 + corner) * 5
          vertices[offset + 2] =
            (particle.sourceX + (corners[corner * 2]! > 0 ? particle.sourceWidth : 0)) /
            texture.canvas.width
          vertices[offset + 3] =
            (particle.sourceY + (corners[corner * 2 + 1]! > 0 ? particle.sourceHeight : 0)) /
            texture.canvas.height
        }
      }
      // The GPU now owns the texture; release the temporary raster buffer.
      texture.canvas.width = texture.canvas.height = 0
      return { gpuTexture, particles, vertices }
    })
    return {
      draw(elapsed) {
        if (gl.isContextLost()) return false
        gl.clear(gl.COLOR_BUFFER_BIT)
        let active = false
        for (const { gpuTexture, particles, vertices } of batches) {
          let batchActive = false
          for (let index = 0; index < particles.length; index++) {
            const particle = particles[index]!
            const progress = Math.max(0, (elapsed - particle.delay) / particle.duration)
            const alpha = progress >= 1 ? 0 : 1 - progress * progress
            if (alpha > 0) batchActive = true
            const size = 1 - progress * progress * 0.35
            const cosine = Math.cos(particle.angle * progress) * size
            const sine = Math.sin(particle.angle * progress) * size
            const x = particle.x + particle.dx * progress
            const y =
              particle.y - Math.sin(progress * Math.PI) * 12 + particle.dy * progress * progress
            for (let corner = 0; corner < 6; corner++) {
              const offset = (index * 6 + corner) * 5
              const localX = (corners[corner * 2]! * particle.width) / 2
              const localY = (corners[corner * 2 + 1]! * particle.height) / 2
              vertices[offset] = x + cosine * localX - sine * localY
              vertices[offset + 1] = y + sine * localX + cosine * localY
              vertices[offset + 4] = alpha
            }
          }
          if (!batchActive) continue
          active = true
          gl.bindTexture(gl.TEXTURE_2D, gpuTexture)
          gl.bufferSubData(gl.ARRAY_BUFFER, 0, vertices)
          gl.drawArrays(gl.TRIANGLES, 0, particles.length * 6)
        }
        return active
      },
      dispose,
    }
  } catch (cause) {
    dispose()
    throw cause
  }
}

/** Older or GPU-disabled webviews retain the same 50 pieces using a 2D renderer. */
function createCanvasRenderer(
  canvas: HTMLCanvasElement,
  cards: ParticleCard[],
  scale: number,
): ParticleRenderer {
  const context = canvas.getContext('2d')
  if (!context) throw new Error('Canvas unavailable')
  return {
    draw(elapsed) {
      context.setTransform(1, 0, 0, 1, 0, 0)
      context.clearRect(0, 0, canvas.width, canvas.height)
      let active = false
      for (const { texture, particles } of cards) {
        for (const particle of particles) {
          const progress = Math.max(0, (elapsed - particle.delay) / particle.duration)
          if (progress >= 1) continue
          active = true
          const squared = progress * progress
          const size = scale * (1 - squared * 0.35)
          const cosine = Math.cos(particle.angle * progress) * size
          const sine = Math.sin(particle.angle * progress) * size
          context.setTransform(
            cosine,
            sine,
            -sine,
            cosine,
            (particle.x + particle.dx * progress) * scale,
            (particle.y - Math.sin(progress * Math.PI) * 12 + particle.dy * squared) * scale,
          )
          context.globalAlpha = 1 - squared
          context.drawImage(
            texture.canvas,
            particle.sourceX,
            particle.sourceY,
            particle.sourceWidth,
            particle.sourceHeight,
            -particle.width / 2,
            -particle.height / 2,
            particle.width,
            particle.height,
          )
        }
      }
      return active
    },
    dispose() {},
  }
}

import { nextTick } from 'vue'

type ThemeTransitionOptions = {
  duration?: number
  origin?: { x: number; y: number }
}

let revision = 0

// The update changes reactive state synchronously. Persistence must stay outside
// the view-transition callback so native disk I/O cannot delay the new snapshot.
export async function animateThemeChange(
  update: () => void,
  { duration = 400, origin }: ThemeTransitionOptions = {},
): Promise<void> {
  const current = ++revision
  const root = document.documentElement
  let updated = false
  const apply = async () => {
    if (updated || current !== revision) return
    updated = true
    update()
    await nextTick()
  }
  if (
    window.matchMedia('(prefers-reduced-motion: reduce)').matches ||
    document.visibilityState === 'hidden'
  ) {
    await apply()
    return
  }

  const fade = async () => {
    if (current !== revision || typeof root.animate !== 'function') return
    try {
      await root.animate([{ opacity: 0.65 }, { opacity: 1 }], {
        duration,
        easing: 'ease-out',
      }).finished
    } catch {
      // An interrupted animation must not undo the selected theme.
    }
  }
  if (typeof document.startViewTransition !== 'function') {
    await apply()
    await fade()
    return
  }

  const x = origin?.x ?? window.innerWidth / 2
  const y = origin?.y ?? window.innerHeight / 2
  const radius = Math.hypot(Math.max(x, window.innerWidth - x), Math.max(y, window.innerHeight - y))
  let transition: ViewTransition | undefined
  let finished: Promise<unknown> = Promise.resolve()
  try {
    transition = document.startViewTransition(apply)
    finished = transition.finished.catch(() => undefined)
    await transition.ready
    if (current !== revision) return
    await root.animate(
      {
        clipPath: [`circle(0px at ${x}px ${y}px)`, `circle(${radius}px at ${x}px ${y}px)`],
      },
      { duration, easing: 'ease-in-out', pseudoElement: '::view-transition-new(root)' },
    ).finished
  } catch {
    transition?.skipTransition()
    await transition?.updateCallbackDone.catch(() => undefined)
    await apply()
    await finished
    await fade()
  } finally {
    await finished
  }
}

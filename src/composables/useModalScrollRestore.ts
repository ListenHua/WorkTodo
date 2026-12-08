import { nextTick, onBeforeUnmount, watch, type Ref } from 'vue'
import { useRoute } from 'vue-router'

// Modal scroll locks and scrollbar compensation can reflow a masonry page. Restore the
// original viewport only after the lock is released, and never across navigation.
export function useModalScrollRestore(show: Ref<boolean>) {
  const route = useRoute()
  let snapshot: { x: number; y: number; path: string } | null = null
  let frame = 0
  let disposed = false
  watch(
    show,
    (open) => {
      if (!open) return
      cancelAnimationFrame(frame)
      snapshot = { x: window.scrollX, y: window.scrollY, path: route.fullPath }
    },
    { flush: 'sync' },
  )

  async function afterLeave() {
    const position = snapshot
    await nextTick()
    if (disposed || show.value || snapshot !== position || !position) return
    frame = requestAnimationFrame(() => {
      if (!disposed && !show.value && snapshot === position && route.fullPath === position.path) {
        window.scrollTo({ left: position.x, top: position.y, behavior: 'instant' })
        snapshot = null
      }
    })
  }
  onBeforeUnmount(() => {
    disposed = true
    cancelAnimationFrame(frame)
  })
  return { afterLeave }
}

import { onBeforeUnmount, onMounted, ref, type Ref } from 'vue'

export function useStickyToolbar(
  anchor: Ref<HTMLElement | null>,
  toolbar: Ref<HTMLElement | null>,
) {
  const backgroundOpacity = ref(0)
  let frame = 0
  let observer: ResizeObserver | undefined

  function update() {
    frame = 0
    if (!anchor.value || !toolbar.value) return
    const top = Number.parseFloat(getComputedStyle(toolbar.value).top) || 0
    const distance = top - anchor.value.getBoundingClientRect().top
    backgroundOpacity.value = Math.min(1, Math.max(0, distance / 48))
  }
  function scheduleUpdate() {
    if (!frame) frame = requestAnimationFrame(update)
  }
  onMounted(() => {
    update()
    window.addEventListener('scroll', scheduleUpdate, { passive: true })
    window.addEventListener('resize', scheduleUpdate)
    observer = new ResizeObserver(scheduleUpdate)
    if (toolbar.value) observer.observe(toolbar.value)
    const page = anchor.value?.closest('main')
    if (page) observer.observe(page)
  })
  onBeforeUnmount(() => {
    window.removeEventListener('scroll', scheduleUpdate)
    window.removeEventListener('resize', scheduleUpdate)
    observer?.disconnect()
    cancelAnimationFrame(frame)
  })

  return { backgroundOpacity }
}

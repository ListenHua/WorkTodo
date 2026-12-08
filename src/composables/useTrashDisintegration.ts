import { computed, shallowRef, type ComponentPublicInstance, type ComputedRef } from 'vue'
import { disintegrateCards } from '../shared/card-disintegration'
import type { TrashItem } from '../shared/trash'

export function useTrashDisintegration(source: ComputedRef<TrashItem[]>) {
  const held = shallowRef<TrashItem[] | null>(null)
  const cards = new Map<string, HTMLElement>()
  let effect: ReturnType<typeof disintegrateCards> | undefined
  let generation = 0
  const items = computed(() => held.value ?? source.value)

  function setCard(id: string, element: Element | ComponentPublicInstance | null) {
    if (element instanceof HTMLElement) cards.set(id, element)
    else cards.delete(id)
  }
  function cancel() {
    generation++
    effect?.cancel()
    effect = undefined
    held.value = null
    document.removeEventListener('scroll', cancel, true)
    window.removeEventListener('resize', cancel)
    document.removeEventListener('visibilitychange', cancel)
  }
  function hold() {
    cancel()
    held.value = [...source.value]
  }
  async function play(succeeded: Set<string>, focusFallback: () => void) {
    const current = generation
    const elements = [...cards].filter(([id]) => succeeded.has(id)).map(([, card]) => card)
    try {
      if (elements.some((card) => card.contains(document.activeElement))) focusFallback()
      effect = disintegrateCards(elements)
      document.addEventListener('scroll', cancel, true)
      window.addEventListener('resize', cancel)
      document.addEventListener('visibilitychange', cancel)
      await effect.finished
    } catch {
      // Focus restoration or animation support must not turn a saved deletion into a failure.
    } finally {
      if (current === generation) cancel()
    }
  }
  return { items, setCard, hold, play, cancel }
}

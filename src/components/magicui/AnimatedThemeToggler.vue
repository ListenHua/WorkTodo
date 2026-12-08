<script setup lang="ts">
import IconHint from '../IconHint.vue'
// Vue adaptation of Magic UI's AnimatedThemeToggler (MIT). See public/licenses/magic-ui.txt.
// https://github.com/magicuidesign/magicui/blob/main/apps/www/registry/magicui/animated-theme-toggler.tsx
import { computed, ref } from 'vue'
import { useThemeStore } from '../../stores/theme'
import AppIcon from '../AppIcon.vue'
import { animateThemeChange } from '../../shared/theme-transition'

const props = withDefaults(defineProps<{ duration?: number }>(), { duration: 400 })
const theme = useThemeStore()
const button = ref<HTMLButtonElement | null>(null)
const isAnimating = ref(false)
const label = computed(() => (theme.isDark ? '切换到浅色模式' : '切换到深色模式'))

async function toggleTheme() {
  if (!button.value || isAnimating.value) return
  const nextMode = theme.isDark ? 'light' : 'dark'
  isAnimating.value = true
  const { top, left, width, height } = button.value.getBoundingClientRect()
  try {
    await animateThemeChange(
      () => {
        void theme.setTheme(nextMode)
      },
      { duration: props.duration, origin: { x: left + width / 2, y: top + height / 2 } },
    )
  } finally {
    isAnimating.value = false
  }
}
</script>

<template>
  <IconHint :text="label"
    ><button
      ref="button"
      type="button"
      class="icon-button theme-toggler"
      :aria-label="label"
      :aria-pressed="theme.isDark"
      :aria-busy="isAnimating"
      :disabled="isAnimating"
      @click="toggleTheme"
    >
      <AppIcon :name="theme.isDark ? 'sun' : 'moon'" :size="19" /></button
  ></IconHint>
</template>

import { computed, onScopeDispose, ref, watch } from 'vue'
import { defineStore } from 'pinia'
import { appDarkTheme } from '../theme/naive'
import { preferences } from '../services/preferences'
import { api, desktop } from '../services/api'
import { listen } from '@tauri-apps/api/event'
import {
  applyThemeVariables,
  createThemeOverrides,
  DEFAULT_THEME_COLOR,
  normalizeThemeColor,
  readThemePreference,
  type ThemeMode,
} from '../theme'

type AppearanceKey = 'appearance' | 'theme_color'
export const useThemeStore = defineStore('theme', () => {
  const preference = ref<ThemeMode | 'system'>(readThemePreference())
  const color = ref(DEFAULT_THEME_COLOR)
  const previewColor = ref<string | null>(null)
  const media = window.matchMedia('(prefers-color-scheme: dark)')
  const systemDark = ref(media.matches)
  const loadError = ref('')
  const modeError = ref('')
  const colorError = ref('')
  const error = computed(() => colorError.value || modeError.value || loadError.value)
  const savingColor = ref(false)
  const bindingId = ref('unbound')
  const mode = computed<ThemeMode>(() =>
    preference.value === 'system' ? (systemDark.value ? 'dark' : 'light') : preference.value,
  )
  const isDark = computed(() => mode.value === 'dark')
  const activeColor = computed(() => previewColor.value ?? color.value)
  const naiveTheme = computed(() => (isDark.value ? appDarkTheme : null))
  const overrides = computed(() => createThemeOverrides(mode.value, activeColor.value))
  watch(
    [mode, activeColor],
    ([value, accent]) => {
      applyThemeVariables(value, accent)
      document
        .querySelector<HTMLLinkElement>('link[rel="icon"]')
        ?.setAttribute('href', value === 'dark' ? '/app-icon.svg' : '/app-icon-light.svg')
      document
        .querySelector('meta[name="theme-color"]')
        ?.setAttribute('content', value === 'dark' ? '#111111' : '#f8f8f8')
    },
    { immediate: true, flush: 'sync' },
  )
  const updateSystem = (event: MediaQueryListEvent) => {
    systemDark.value = event.matches
  }
  media.addEventListener('change', updateSystem)
  onScopeDispose(() => media.removeEventListener('change', updateSystem))

  let hydration = 0
  const revisions = { appearance: 0, theme_color: 0 }
  const pending = { appearance: 0, theme_color: 0 }
  async function hydrate() {
    const request = ++hydration
    const versions = { ...revisions }
    const writing = { ...pending }
    try {
      const before = await api.getStatus()
      const context = before.bindingId || 'unbound'
      const [savedMode, savedColor] = await Promise.all([
        preferences.get('appearance'),
        preferences.get('theme_color'),
      ])
      const after = await api.getStatus()
      if (request !== hydration || context !== (after.bindingId || 'unbound')) return
      const changedWorkspace = context !== bindingId.value
      if (changedWorkspace) {
        bindingId.value = context
        previewColor.value = null
        modeError.value = ''
        colorError.value = ''
      }
      // Own preference events can arrive before the latest queued write completes.
      // Keep optimistic local edits, and reject reads started before a newer edit.
      if (
        changedWorkspace ||
        (!writing.appearance &&
          !pending.appearance &&
          versions.appearance === revisions.appearance &&
          !modeError.value)
      )
        preference.value = savedMode === 'light' || savedMode === 'dark' ? savedMode : 'system'
      if (
        changedWorkspace ||
        (!writing.theme_color &&
          !pending.theme_color &&
          versions.theme_color === revisions.theme_color &&
          !colorError.value)
      )
        color.value = normalizeThemeColor(savedColor) ?? DEFAULT_THEME_COLOR
      loadError.value = ''
    } catch {
      if (request === hydration) loadError.value = '无法读取本地外观设置，请重试'
    }
  }

  let saveQueue: Promise<unknown> = Promise.resolve()
  async function save(key: AppearanceKey, value: string): Promise<boolean> {
    const revision = ++revisions[key]
    const context = bindingId.value
    const fieldError = key === 'appearance' ? modeError : colorError
    fieldError.value = ''
    pending[key]++
    if (key === 'theme_color') savingColor.value = true
    const write = saveQueue
      .catch(() => {})
      .then(async () => {
        if (context !== bindingId.value || revision !== revisions[key]) return false
        await preferences.set(key, value, context)
        return true
      })
    saveQueue = write
    try {
      const saved = await write
      return saved && context === bindingId.value && revision === revisions[key]
    } catch {
      if (context === bindingId.value && revision === revisions[key])
        fieldError.value =
          key === 'appearance'
            ? '明暗模式已切换，但未能保存到本地，请重试'
            : '主题色已切换，但未能保存到本地，请重试'
      return false
    } finally {
      pending[key]--
      if (key === 'theme_color') savingColor.value = pending[key] > 0
    }
  }
  async function setTheme(nextMode: ThemeMode | 'system') {
    preference.value = nextMode
    return save('appearance', nextMode)
  }
  async function setColor(value: string) {
    const normalized = normalizeThemeColor(value)
    if (!normalized) return false
    color.value = normalized
    previewColor.value = null
    return save('theme_color', normalized)
  }
  function preview(value: string | null) {
    previewColor.value = normalizeThemeColor(value)
  }
  async function retry() {
    if (colorError.value) await setColor(color.value)
    if (modeError.value) await setTheme(preference.value)
    if (loadError.value) await hydrate()
  }
  if (desktop) {
    let disposed = false
    let stop: (() => void) | undefined
    void listen<string>('preference-changed', ({ payload }) => {
      if (payload === 'appearance' || payload === 'theme_color') void hydrate()
    })
      .then((unlisten) => {
        if (disposed) unlisten()
        else stop = unlisten
      })
      .catch(() => {})
    onScopeDispose(() => {
      disposed = true
      stop?.()
    })
  } else {
    const sync = () => {
      void hydrate()
    }
    window.addEventListener('storage', sync)
    onScopeDispose(() => window.removeEventListener('storage', sync))
  }
  return {
    preference,
    mode,
    isDark,
    color,
    activeColor,
    bindingId,
    naiveTheme,
    overrides,
    error,
    colorError,
    savingColor,
    hydrate,
    setTheme,
    setColor,
    preview,
    retry,
  }
})

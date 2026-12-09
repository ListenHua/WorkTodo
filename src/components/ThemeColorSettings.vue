<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { NButton, NColorPicker, NInput } from 'naive-ui'
import AppIcon from './AppIcon.vue'
import { useThemeStore } from '../stores/theme'
import { DEFAULT_THEME_COLOR, normalizeThemeColor, themePresets } from '../theme'
import { createThemePalette } from '../theme/palette'
import { useAppMessage } from '../composables/useAppMessage'

const theme = useThemeStore()
const message = useAppMessage()
const controls = ref<HTMLElement>()
const open = ref(false)
const draft = ref(theme.color)
const hex = ref(theme.color)
const valid = computed(() => normalizeThemeColor(hex.value))
function setOpen(value: boolean) {
  open.value = value
  if (value) {
    draft.value = theme.color
    hex.value = theme.color
  } else theme.preview(null)
}
function cancel() {
  setOpen(false)
  controls.value?.querySelector<HTMLButtonElement>('[data-color-trigger]')?.focus()
}
function updateDraft(value: string | null) {
  const color = normalizeThemeColor(value)
  if (!color) return
  draft.value = color
  hex.value = color
  theme.preview(color)
}
function updateHex(value: string) {
  hex.value = value
  const color = normalizeThemeColor(value)
  if (color) {
    draft.value = color
    theme.preview(color)
  }
}
async function choose(value: string) {
  setOpen(false)
  if (value === theme.color && !theme.colorError) return
  if (await theme.setColor(value)) message.success('主题色已设置')
}
async function apply() {
  if (!valid.value) return
  await choose(valid.value)
}
function escape(event: KeyboardEvent) {
  if (open.value && event.key === 'Escape') {
    event.preventDefault()
    event.stopPropagation()
    cancel()
  }
}
watch(
  () => [theme.bindingId, theme.color],
  () => {
    if (open.value) setOpen(false)
  },
)
onMounted(() => window.addEventListener('keydown', escape, true))
onUnmounted(() => {
  theme.preview(null)
  window.removeEventListener('keydown', escape, true)
})
</script>

<template>
  <div class="theme-color-setting">
    <div class="setting-row theme-color-heading">
      <span id="theme-color-label">主题色</span>
      <NButton
        size="small"
        quaternary
        :disabled="theme.color === DEFAULT_THEME_COLOR && !open && !theme.colorError"
        @click="choose(DEFAULT_THEME_COLOR)"
        >恢复默认</NButton
      >
    </div>
    <div ref="controls" class="theme-color-controls">
      <div class="theme-presets" role="group" aria-labelledby="theme-color-label">
        <button
          v-for="preset in themePresets"
          :key="preset.color"
          type="button"
          class="theme-preset"
          :class="{ selected: theme.color === preset.color }"
          :aria-label="`设置主题色为${preset.name} ${preset.color}`"
          :aria-pressed="theme.color === preset.color"
          @click="choose(preset.color)"
        >
          <span
            class="theme-swatch"
            :style="{
              background: preset.color,
              color: createThemePalette(preset.color, 'light').contrast,
            }"
            aria-hidden="true"
            ><AppIcon v-if="theme.color === preset.color" name="check" :size="17"
          /></span>
          <span>{{ preset.name }}</span>
        </button>
      </div>
      <div class="theme-custom">
        <NColorPicker
          :value="draft"
          :show="open"
          :modes="['hex']"
          :show-alpha="false"
          :actions="[]"
          @update:show="setOpen"
          @update:value="updateDraft"
        >
          <template #trigger="{ onClick, ref: triggerRef }">
            <NButton
              :ref="triggerRef"
              data-color-trigger
              aria-label="自定义主题色"
              @click="onClick"
            >
              <span class="custom-swatch" :style="{ background: theme.color }" aria-hidden="true" />
              自定义
            </NButton>
          </template>
          <template #action>
            <div class="theme-color-editor">
              <label for="theme-color-hex">HEX 颜色</label>
              <NInput
                :value="hex"
                :status="valid ? undefined : 'error'"
                :input-props="{
                  id: 'theme-color-hex',
                  'aria-label': '主题色 HEX 值',
                  'aria-invalid': !valid,
                  'aria-describedby': valid ? undefined : 'theme-color-invalid',
                }"
                placeholder="#1677ff"
                :maxlength="7"
                @update:value="updateHex"
                @keydown.enter.prevent="apply"
              />
              <span v-if="!valid" id="theme-color-invalid" class="form-error" role="alert"
                >请输入有效的 HEX 颜色，例如 #1677ff</span
              >
              <div class="theme-color-actions">
                <NButton size="small" @click="cancel">取消</NButton>
                <NButton size="small" type="primary" :disabled="!valid" @click="apply"
                  >应用</NButton
                >
              </div>
            </div>
          </template>
        </NColorPicker>
        <span class="theme-color-value">{{ theme.color }}</span>
        <span v-if="theme.savingColor" class="theme-color-saving" role="status">保存中…</span>
      </div>
    </div>
    <p class="theme-color-help">主题色用于按钮、选中状态和强调背景，浅色与深色模式自动适配。</p>
    <div class="theme-color-preview" aria-label="主题色效果预览">
      <span class="theme-preview-primary">主色</span>
      <span class="theme-preview-soft">柔和背景</span>
      <span class="theme-preview-outline">主题文字与边框</span>
    </div>
  </div>
</template>

<style scoped>
.theme-color-setting {
  border-top: 1px solid var(--border);
  margin-top: 8px;
  padding-top: 8px;
}
.theme-color-heading {
  min-height: 44px;
}
.theme-color-controls {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 20px 24px;
  padding-top: 8px;
}
.theme-presets {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}
.theme-preset {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  padding: 6px;
  background: transparent;
  border: 0;
  border-radius: 7px;
  color: var(--muted);
  font: inherit;
  font-size: 12px;
  cursor: pointer;
}
.theme-swatch {
  display: flex;
  justify-content: center;
  align-items: center;
  width: 30px;
  height: 30px;
  border-radius: 50%;
  box-shadow: inset 0 0 0 1px #00000012;
}
.theme-preset.selected {
  color: var(--accent-text);
}
.theme-preset.selected .theme-swatch {
  outline: 2px solid var(--accent-focus);
  outline-offset: 3px;
}
.theme-preset:hover {
  background: var(--accent-soft-hover);
  color: var(--accent-text);
}
.theme-preset:focus-visible {
  outline: 2px solid var(--accent-focus);
  outline-offset: 2px;
}
.theme-custom {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px;
}
.custom-swatch {
  width: 14px;
  height: 14px;
  border: 1px solid var(--border);
  border-radius: 4px;
  margin-right: 8px;
}
.theme-color-value {
  font-family: ui-monospace, SFMono-Regular, Consolas, monospace;
  font-size: 12px;
  color: var(--muted);
}
.theme-color-help,
.theme-color-saving {
  font-size: 12px;
  color: var(--muted);
}
.theme-color-help {
  margin: 18px 0 14px;
  line-height: 1.7;
}
.theme-color-editor {
  display: flex;
  flex-direction: column;
  gap: 8px;
  width: 100%;
  min-width: 0;
}
.theme-color-editor label {
  font-size: 12px;
  color: var(--muted);
}
.theme-color-editor .form-error {
  font-size: 12px;
  white-space: normal;
}
.theme-color-actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  padding-top: 4px;
}
.theme-color-preview {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 12px;
  padding-bottom: 10px;
  font-size: 12px;
}
.theme-color-preview > span {
  padding: 6px 10px;
  border-radius: 6px;
  border: 1px solid transparent;
}
.theme-color-preview > .theme-preview-primary {
  background: var(--accent);
  color: var(--accent-contrast);
  border-color: var(--accent-focus);
}
.theme-preview-soft {
  background: var(--accent-soft);
  color: var(--accent-text);
}
.theme-preview-soft:hover {
  background: var(--accent-soft-hover);
}
.theme-color-preview > .theme-preview-outline {
  color: var(--accent-text);
  border-color: var(--accent-border);
}
</style>

<script setup lang="ts">
import { emit } from '@tauri-apps/api/event'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { NButton, NSwitch, NInputNumber, NPopconfirm, NSelect, NTabs, NTab } from 'naive-ui'
import { useWorkspaceStore } from '../stores/workspace'
import { useThemeStore } from '../stores/theme'
import { animateThemeChange } from '../shared/theme-transition'
import type { ThemeMode } from '../theme'
import { useRouter } from 'vue-router'
import { preferences } from '../services/preferences'
import {
  isMouseTrigger,
  mouseTriggerFromButton,
  captureTriggerLabel,
} from '../shared/capture-trigger'
import { useWorkspaceRebind } from '../composables/useWorkspaceRebind'
import { useAppMessage } from '../composables/useAppMessage'
import { desktopApi } from '../services/desktop'
import type { DesktopSettings, DesktopStatus, StorageInfo } from '../services/desktop'
import { errorMessage } from '../shared/domain'
import AppIcon from '../components/AppIcon.vue'
import IconHint from '../components/IconHint.vue'
import AboutSettings from '../components/AboutSettings.vue'
import ThemeColorSettings from '../components/ThemeColorSettings.vue'
import RecoveryDialog from '../components/RecoveryDialog.vue'
import { useReleaseStore } from '../stores/release'
import {
  shortcutFromKey,
  globalShortcutDefaults,
  globalShortcutConflict,
} from '../shared/global-shortcuts'
import ShortcutRecorder from '../components/ShortcutRecorder.vue'
const workspace = useWorkspaceStore()
const { rebinding, rebindWorkspace } = useWorkspaceRebind()
const router = useRouter()
const release = useReleaseStore()
const message = useAppMessage()
const theme = useThemeStore()
function setAppearance(value: ThemeMode | 'system') {
  return animateThemeChange(() => {
    void theme.setTheme(value)
  })
}
const storageInfo = ref<StorageInfo | null>(null)
const recoveryOpen = ref(false)
let stopRecoveryListener: (() => void) | undefined
const strictOffline = ref(false)
async function refreshStorage() {
  const [info, offline] = await Promise.allSettled([
    desktopApi.storage(),
    preferences.get('strict_offline'),
  ])
  if (info.status === 'fulfilled') storageInfo.value = info.value
  if (offline.status === 'fulfilled') strictOffline.value = offline.value === 'true'
}
watch(
  () => workspace.status.rootPath,
  () => {
    void refreshStorage()
  },
)
async function setStrictOffline(value: boolean) {
  await run(async () => {
    await preferences.set('strict_offline', String(value))
    strictOffline.value = value
  }, '已保存离线设置')
}
const settingsTabs = [
  { name: 'storage', label: '存储' },
  { name: 'capture', label: '快捷采集' },
  { name: 'desktop', label: '桌面与提醒' },
  { name: 'appearance', label: '外观' },
  { name: 'about', label: '关于' },
] as const
type SettingsTab = (typeof settingsTabs)[number]['name']
const settingsTab = ref<SettingsTab>('storage')
function selectSettingsTab(name: string | number) {
  if (!settingsTabs.some((tab) => tab.name === name)) return
  cancelRecording()
  settingsTab.value = name as SettingsTab
}
async function tabKeydown(event: KeyboardEvent, name: SettingsTab) {
  if (event.isComposing) return
  const index = settingsTabs.findIndex((tab) => tab.name === name)
  let target = index
  if (event.key === 'ArrowRight') target = (index + 1) % settingsTabs.length
  else if (event.key === 'ArrowLeft')
    target = (index + settingsTabs.length - 1) % settingsTabs.length
  else if (event.key === 'Home') target = 0
  else if (event.key === 'End') target = settingsTabs.length - 1
  else if (!['Enter', ' '].includes(event.key)) return
  event.preventDefault()
  const tab = settingsTabs[target]!
  selectSettingsTab(tab.name)
  await nextTick()
  document.getElementById(`settings-${tab.name}-tab`)?.focus()
}
const busy = ref(false)
const runtime = ref<DesktopStatus | null>(null)
const shortcutDefaults = computed(() => globalShortcutDefaults(runtime.value?.isMacos ?? false))
const appliedCapture = ref({ trigger: 'MouseMiddle', holdMs: 650 })
const recording = ref(false)
watch(recording, (active) => {
  if (workspace.desktop)
    void invoke('shortcut_recording', { active }).catch((cause) =>
      message.error(errorMessage(cause)),
    )
})
const usesKeyboard = computed(
  () => !!runtime.value && !isMouseTrigger(runtime.value.settings.captureTrigger),
)
// A completed mouse press can still emit click. Consume it before allowing another recording.
let suppressTriggerClick = false
function startRecording(event: MouseEvent) {
  if (suppressTriggerClick) {
    suppressTriggerClick = false
    return
  }
  if (!busy.value) {
    // WebKit does not consistently focus buttons on a mouse click.
    const button = event.currentTarget as HTMLButtonElement
    button.focus()
    recording.value = true
  }
}
function cancelRecording() {
  recording.value = false
  suppressTriggerClick = false
}
function recordMouse(event: PointerEvent) {
  if (!recording.value) {
    suppressTriggerClick = false
    return
  }
  if (busy.value || !runtime.value || event.pointerType !== 'mouse') return
  event.preventDefault()
  event.stopPropagation()
  const trigger = mouseTriggerFromButton(event.button)
  if (!trigger) return
  if (!runtime.value.isMacos && event.button > 4) {
    message.error('当前系统仅提供五个标准鼠标按键，请使用鼠标驱动映射后录入')
    return
  }
  recording.value = false
  suppressTriggerClick = event.button === 0
  void updateDesktopSetting('captureTrigger', trigger)
}
function recordShortcut(event: KeyboardEvent) {
  if (!recording.value || busy.value) return
  event.preventDefault()
  event.stopPropagation()
  if (event.code === 'Escape') {
    cancelRecording()
    return
  }
  const shortcut = shortcutFromKey(event)
  if (!shortcut || !runtime.value) return
  recording.value = false
  void updateDesktopSetting('captureTrigger', shortcut)
}
const middleState = computed(() => {
  if (!workspace.desktop) return '请在桌面端使用快捷采集'
  if (!runtime.value?.settings.middleCapture) return '未开启'
  if (
    runtime.value.settings.captureTrigger !== appliedCapture.value.trigger ||
    runtime.value.settings.middleHoldMs !== appliedCapture.value.holdMs
  )
    return '正在应用采集设置'
  if (!runtime.value.middlePermission) return '等待系统授权'
  return runtime.value.middleListening
    ? usesKeyboard.value
      ? '正在监听快捷键'
      : `正在监听${captureTriggerLabel(runtime.value.settings.captureTrigger).replace('鼠标', '')}`
    : '监听尚未启动'
})
let statusTimer: ReturnType<typeof setInterval> | undefined
let disposed = false
async function refreshMiddle(retry = false) {
  if (!workspace.desktop || busy.value || disposed) return
  try {
    if (retry) await desktopApi.retryMiddle()
    const status = await desktopApi.status()
    // Preserve settings that are still being edited while updating permission/health feedback.
    if (runtime.value && !disposed) {
      appliedCapture.value = {
        trigger: status.settings.captureTrigger || 'MouseMiddle',
        holdMs: status.settings.middleHoldMs,
      }
      Object.assign(runtime.value, {
        middlePermission: status.middlePermission,
        inputMonitoringPermission: status.inputMonitoringPermission,
        middleListening: status.middleListening,
        middleError: status.middleError,
      })
    }
  } catch (e) {
    if (retry && !disposed) message.error(errorMessage(e))
  }
}
const onFocus = () => {
  void refreshMiddle(true)
  if (!busy.value) {
    void refreshStorage()
    void workspace.refresh()
  }
}
function clampHoldInput(event: Event) {
  const input = event.target as HTMLInputElement | null
  if (!input) return
  const value = Number(input.value)
  if (input.value.trim() === '-' || value < 0) input.value = '0'
  else if (value > 9999) input.value = '9999'
}
async function updateDesktopSetting<K extends keyof DesktopSettings>(
  key: K,
  value: DesktopSettings[K],
) {
  if (!runtime.value || busy.value || runtime.value.settings[key] === value) return
  const previous = { ...runtime.value.settings }
  const settings = { ...previous, [key]: value }
  const conflict = globalShortcutConflict(settings, runtime.value.isMacos)
  if (conflict) {
    message.error(conflict)
    return
  }
  runtime.value.settings = settings
  await run(async () => {
    try {
      await desktopApi.save(settings)
    } catch (cause) {
      if (runtime.value) runtime.value.settings = previous
      throw cause
    }
  })
}
async function load() {
  const status = await desktopApi.status()
  status.settings.captureTrigger ||= 'MouseMiddle'
  status.settings.noteShortcut ??= globalShortcutDefaults(status.isMacos).noteShortcut
  status.settings.toggleShortcut ??= globalShortcutDefaults(status.isMacos).toggleShortcut
  appliedCapture.value = {
    trigger: status.settings.captureTrigger,
    holdMs: status.settings.middleHoldMs,
  }
  runtime.value = status
}
async function run(action: () => Promise<unknown>, success?: string, reload = true) {
  if (busy.value) return
  busy.value = true
  try {
    await action()
    await workspace.refresh()
    if (workspace.desktop) void emit('workspace-changed')
    if (reload) await load()
    if (success) message.success(success)
  } catch (e) {
    message.error(errorMessage(e))
  } finally {
    await refreshStorage()
    busy.value = false
  }
}
async function exportDiagnostic() {
  await run(async () => {
    const result = await desktopApi.recovery('diagnostic')
    if (result) message.success(`诊断副本已导出：${result}`)
  })
}
async function selectStorage() {
  if (busy.value) return
  busy.value = true
  let changed = false
  try {
    const previous = workspace.status.bindingId ?? workspace.status.rootPath
    const hadRoot = !!workspace.status.rootPath
    if (!(await workspace.selectRoot())) return
    await workspace.refresh()
    changed = (workspace.status.bindingId ?? workspace.status.rootPath) !== previous
    runtime.value = null
    await load()
    await refreshStorage()
    await theme.hydrate()
    if (changed) message.success(hadRoot ? '已更换存储目录' : '存储目录已设置')
  } catch (cause) {
    message.error(errorMessage(cause))
  } finally {
    busy.value = false
  }
  if (changed) await router.replace('/')
}
async function importProject() {
  await run(async () => {
    if (await desktopApi.data('import')) message.success('已导入项目副本')
  })
}
const storageState = computed(() => {
  if (!workspace.status.rootPath)
    return { icon: 'folder', text: '尚未选择存储位置', color: 'var(--muted)' }
  if (
    !workspace.status.available ||
    workspace.status.readOnly ||
    (storageInfo.value?.state &&
      storageInfo.value.state !== 'available' &&
      storageInfo.value.mode === 'portable')
  )
    return {
      icon: 'folder-warning',
      text: '当前目录无法访问，请检查或更换存储目录',
      color: 'var(--danger)',
    }
  return { icon: 'brand', text: workspace.desktop ? '目录可用' : '预览目录', color: '#18a058' }
})
onMounted(async () => {
  await load().catch((e) => message.error(errorMessage(e)))
  await refreshStorage()
  if (disposed || !workspace.desktop) return
  stopRecoveryListener = await listen('recovery-changed', () => {
    void refreshStorage()
  })
  if (disposed) {
    stopRecoveryListener()
    return
  }
  statusTimer = setInterval(() => {
    void refreshMiddle()
  }, 1500)
  window.addEventListener('focus', onFocus)
  window.addEventListener('blur', cancelRecording)
})
onUnmounted(() => {
  disposed = true
  stopRecoveryListener?.()
  if (statusTimer) clearInterval(statusTimer)
  if (recording.value && workspace.desktop)
    void invoke('shortcut_recording', { active: false }).catch((cause) =>
      message.error(errorMessage(cause)),
    )
  cancelRecording()
  window.removeEventListener('blur', cancelRecording)
  window.removeEventListener('focus', onFocus)
})
</script>
<template>
  <NTabs
    :value="settingsTab"
    type="line"
    class="settings-tabs"
    role="tablist"
    aria-label="设置分类"
    :theme-overrides="{ tabBorderColor: 'transparent', tabGapMediumLine: '20px' }"
    @update:value="selectSettingsTab"
  >
    <NTab
      v-for="tab in settingsTabs"
      :id="`settings-${tab.name}-tab`"
      :key="tab.name"
      :name="tab.name"
      role="tab"
      :tabindex="settingsTab === tab.name ? 0 : -1"
      :aria-selected="settingsTab === tab.name"
      :aria-controls="`settings-${tab.name}-panel`"
      @keydown="tabKeydown($event, tab.name)"
      >{{ tab.label
      }}<span
        v-if="tab.name === 'about' && release.unread"
        class="release-unread"
        aria-label="有未读更新日志"
      ></span
    ></NTab>
  </NTabs>
  <div class="settings-stack">
    <div
      v-show="settingsTab === 'storage'"
      id="settings-storage-panel"
      class="settings-group"
      role="tabpanel"
      aria-labelledby="settings-storage-tab"
    >
      <section id="storage-settings" class="panel settings-panel">
        <div class="panel-heading">
          <h2>项目存储位置</h2>
        </div>
        <div class="setting-row storage-setting">
          <span>当前存储位置</span>
          <div class="storage-path">
            <div class="storage-path-value">
              <IconHint :text="storageState.text">
                <span
                  class="storage-status-icon"
                  role="img"
                  :aria-label="storageState.text"
                  tabindex="0"
                >
                  <AppIcon :name="storageState.icon" :size="20" :color="storageState.color" />
                </span>
              </IconHint>
              <code>{{ workspace.status.rootPath || '尚未选择存储位置' }}</code>
            </div>
            <NButton
              v-if="workspace.desktop && storageInfo?.error"
              :disabled="busy"
              :loading="rebinding"
              @click="rebindWorkspace"
              >重新绑定目录</NButton
            >
            <NButton :disabled="busy" :loading="busy" @click="selectStorage">{{
              workspace.status.rootPath ? '更换存储目录' : '选择存储目录'
            }}</NButton>
          </div>
        </div>
        <div v-if="storageInfo?.error" class="setting-row storage-setting">
          <span>存储状态</span>
          <div class="storage-setting-content">
            <p class="form-error" role="alert">{{ storageInfo.error }}</p>
            <NButton
              v-if="storageInfo.state !== 'offline'"
              :disabled="busy"
              @click="exportDiagnostic"
              >导出诊断副本</NButton
            >
          </div>
        </div>
        <div
          v-if="workspace.desktop && storageInfo && storageInfo.recoveryCount > 0"
          class="setting-row storage-setting"
        >
          <span>未归档内容</span>
          <div class="storage-setting-content">
            <span class="form-error">有 {{ storageInfo.recoveryCount }} 项未归档内容</span>
            <NButton :disabled="busy" @click="recoveryOpen = true">处理</NButton>
          </div>
        </div>
      </section>
      <section class="panel settings-panel">
        <div class="panel-heading"><h2>数据管理</h2></div>
        <div class="setting-row storage-setting">
          <span>项目副本</span>
          <div class="storage-setting-content">
            <NButton
              :disabled="
                busy ||
                !workspace.desktop ||
                storageInfo?.mode !== 'portable' ||
                !workspace.status.available ||
                !!workspace.status.readOnly
              "
              @click="importProject"
              >导入项目副本</NButton
            >
          </div>
        </div>
        <div class="setting-row">
          <label>严格离线</label
          ><NSwitch
            :value="strictOffline"
            :disabled="busy"
            aria-label="严格离线"
            @update:value="setStrictOffline"
          />
        </div>
      </section>
    </div>
    <div
      v-show="settingsTab === 'capture'"
      id="settings-capture-panel"
      class="settings-group"
      role="tabpanel"
      aria-labelledby="settings-capture-tab"
    >
      <section id="capture-settings" v-if="runtime" class="panel settings-panel">
        <div class="panel-heading">
          <h2>快捷采集</h2>
          <NSwitch
            :value="runtime.settings.middleCapture"
            :disabled="!workspace.desktop || busy"
            aria-label="快捷采集"
            @update:value="(value) => updateDesktopSetting('middleCapture', value)"
          />
        </div>
        <div class="setting-row">
          <span>触发方式</span>
          <NButton
            id="capture-trigger"
            class="capture-trigger-button capture-setting-control"
            :disabled="busy"
            :type="recording ? 'primary' : 'default'"
            :aria-pressed="recording"
            aria-label="采集触发方式"
            @click="startRecording"
            @pointerdown="recordMouse"
            @keydown="recordShortcut"
            @blur="cancelRecording"
            @contextmenu.prevent
            @auxclick.prevent
          >
            {{
              recording
                ? '请按下鼠标键或快捷键'
                : captureTriggerLabel(runtime.settings.captureTrigger)
            }}
          </NButton>
        </div>
        <div class="setting-row">
          <label>长按时间</label
          ><NInputNumber
            class="capture-setting-control capture-hold-input"
            :show-button="false"
            :value="runtime.settings.middleHoldMs"
            :disabled="busy"
            :update-value-on-input="false"
            @update:value="(value) => value !== null && updateDesktopSetting('middleHoldMs', value)"
            :min="0"
            :max="9999"
            :step="50"
            :precision="0"
            :input-props="{
              'aria-label': '长按时间',
              inputmode: 'numeric',
              onInput: clampHoldInput,
            }"
          >
            <template #suffix><span class="muted capture-hold-unit">ms</span></template>
          </NInputNumber>
        </div>
        <p v-if="runtime.settings.middleCapture" class="setting-help" role="status">
          {{ middleState }}
        </p>
        <template v-if="workspace.desktop && runtime.settings.middleCapture">
          <p v-if="runtime.isMacos && !runtime.middlePermission" class="form-error">
            请在“系统设置 → 隐私与安全性 → 辅助功能”中允许 WorkTodo，然后重新检测。
          </p>
          <div class="dialog-footer">
            <NButton
              v-if="runtime.isMacos && !runtime.middlePermission"
              :disabled="busy"
              @click="run(() => desktopApi.middlePermission('accessibility'), undefined, false)"
              >允许辅助功能</NButton
            >
            <NButton :disabled="busy" @click="refreshMiddle(true)">重新检测</NButton>
          </div>
          <p v-if="runtime.middleError" class="form-error">{{ runtime.middleError }}</p>
        </template>
      </section>
    </div>
    <div
      v-show="settingsTab === 'desktop'"
      id="settings-desktop-panel"
      class="settings-group"
      role="tabpanel"
      aria-labelledby="settings-desktop-tab"
    >
      <section id="desktop-settings" v-if="runtime" class="panel settings-panel">
        <div class="panel-heading"><h2>桌面与提醒</h2></div>
        <div class="setting-row">
          <span>关闭主窗口后常驻托盘</span
          ><NSwitch
            :value="runtime.settings.closeToTray"
            :disabled="busy"
            @update:value="(value) => updateDesktopSetting('closeToTray', value)"
            aria-label="关闭主窗口后常驻托盘"
          />
        </div>
        <div class="setting-row">
          <span>后台提醒</span
          ><NSwitch
            :value="runtime.settings.notifications"
            :disabled="busy"
            aria-label="后台提醒"
            @update:value="(value) => updateDesktopSetting('notifications', value)"
          />
        </div>
        <div class="setting-row">
          <span>开机启动</span
          ><NSwitch
            :value="runtime.autostart"
            :disabled="busy || !workspace.desktop"
            aria-label="开机启动"
            @update:value="(value) => run(() => desktopApi.autostart(value))"
          />
        </div>
        <ShortcutRecorder
          id="global-shortcut"
          :model-value="runtime.settings.shortcut"
          @update:model-value="(value) => updateDesktopSetting('shortcut', value)"
          label="快捷添加待办"
          :default-value="shortcutDefaults.shortcut"
          :is-macos="runtime.isMacos"
          :disabled="busy"
        />
        <ShortcutRecorder
          id="note-shortcut"
          :model-value="runtime.settings.noteShortcut"
          @update:model-value="(value) => updateDesktopSetting('noteShortcut', value)"
          label="快捷添加笔记"
          :default-value="shortcutDefaults.noteShortcut"
          :is-macos="runtime.isMacos"
          :disabled="busy"
        />
        <ShortcutRecorder
          id="toggle-shortcut"
          :model-value="runtime.settings.toggleShortcut"
          @update:model-value="(value) => updateDesktopSetting('toggleShortcut', value)"
          label="显示/隐藏窗口"
          :default-value="shortcutDefaults.toggleShortcut"
          :is-macos="runtime.isMacos"
          :disabled="busy"
        />
        <p v-if="runtime.shortcutError" class="form-error" role="alert">
          {{ runtime.shortcutError }}
        </p>
        <div class="dialog-footer">
          <NButton
            :disabled="busy || !workspace.desktop"
            @click="
              run(() => desktopApi.notificationTest(), '已提交测试通知，请检查系统通知与勿扰设置')
            "
            >测试通知</NButton
          >
        </div>
      </section>
    </div>
    <div
      v-show="settingsTab === 'appearance'"
      id="settings-appearance-panel"
      class="settings-group"
      role="tabpanel"
      aria-labelledby="settings-appearance-tab"
    >
      <section id="appearance-settings" class="panel settings-panel">
        <div class="panel-heading"><h2>外观</h2></div>
        <div class="setting-row">
          <label>明暗模式</label>
          <NSelect
            :value="theme.preference"
            :options="[
              { label: '跟随系统', value: 'system' },
              { label: '浅色', value: 'light' },
              { label: '深色', value: 'dark' },
            ]"
            aria-label="明暗模式偏好"
            style="width: 214px"
            @update:value="setAppearance"
          >
            <template #arrow><AppIcon name="down" :size="16" /></template>
          </NSelect>
        </div>
        <ThemeColorSettings v-if="settingsTab === 'appearance'" />
        <div v-if="theme.error" class="theme-settings-error" role="alert">
          <p class="form-error">{{ theme.error }}</p>
          <NButton size="small" @click="theme.retry">重试保存或读取</NButton>
        </div>
      </section>
    </div>
    <div
      v-show="settingsTab === 'about'"
      id="settings-about-panel"
      class="settings-group"
      role="tabpanel"
      aria-labelledby="settings-about-tab"
    >
      <AboutSettings />
    </div>
    <RecoveryDialog v-model:show="recoveryOpen" @changed="refreshStorage" />
  </div>
</template>

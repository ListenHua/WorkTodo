<script setup lang="ts">
import IconHint from '../components/IconHint.vue'
import AppIcon from '../components/AppIcon.vue'
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { NButton, NSelect, NSwitch, NTabs, NTab, NModal, NPopconfirm } from 'naive-ui'
import ReminderDialog from '../components/ReminderDialog.vue'
import { customReminders } from '../services/custom-reminders'
import { reminderSummary, type CustomReminder } from '../shared/custom-reminders'
import { desktopApi, reminders, type NotificationStatus } from '../services/desktop'
import type { Reminder } from '../services/desktop'
import { useWorkspaceStore } from '../stores/workspace'
import { useUiStore } from '../stores/ui'
import { useAppMessage } from '../composables/useAppMessage'
import { errorMessage } from '../shared/domain'
import { desktop } from '../services/api'
import { listen } from '@tauri-apps/api/event'
import EmptyState from '../components/EmptyState.vue'
const workspace = useWorkspaceStore()
const ui = useUiStore()
const message = useAppMessage()
const items = ref<Reminder[]>([])
const filter = ref('all')
const tab = ref('custom')
const rules = ref<CustomReminder[]>([])
const showRule = ref(false)
const ruleTarget = ref<CustomReminder | null>(null)
const deleteTarget = ref<CustomReminder | null>(null)
const showDelete = ref(false)
const busyRule = ref('')
const canWrite = computed(() => workspace.status.available && !workspace.status.readOnly)
const binding = computed(() => workspace.status.bindingId || '')
const visibleRules = computed(() =>
  rules.value.filter((rule) =>
    rule.title.toLocaleLowerCase().includes(ui.search.trim().toLocaleLowerCase()),
  ),
)
function ruleSaved() {
  tab.value = 'custom'
  void load()
}
function editRule(rule: CustomReminder | null = null) {
  ruleTarget.value = rule
  showRule.value = true
}
async function ruleAction(rule: CustomReminder, action: 'pause' | 'resume' | 'delete') {
  if (busyRule.value || !canWrite.value) return
  const scope = binding.value
  busyRule.value = rule.id
  try {
    await customReminders.action(scope, rule.id, action)
    if (scope === binding.value && !gone) {
      if (action === 'delete') {
        showDelete.value = false
        message.success('提醒已删除')
      }
      await load()
    }
  } catch (cause) {
    if (scope === binding.value && !gone) message.error(errorMessage(cause))
  } finally {
    busyRule.value = ''
  }
}
function confirmDelete(rule: CustomReminder) {
  deleteTarget.value = rule
  showDelete.value = true
}
watch(binding, () => {
  showRule.value = false
  showDelete.value = false
  rules.value = []
  items.value = []
  void load()
})
const hasFilters = computed(
  () => !!ui.search.trim() || (tab.value === 'records' && filter.value !== 'all'),
)
function handleEmptyAction() {
  if (hasFilters.value) {
    ui.search = ''
    filter.value = 'all'
  } else {
    if (tab.value === 'custom') editRule()
    else ui.newTask()
  }
}
const notificationStatus = ref<NotificationStatus | null>(null)
const notificationError = ref('')
const notificationBusy = ref(false)
const notificationMessage = computed(() => {
  if (notificationError.value) return notificationError.value
  const status = notificationStatus.value
  if (!status) return '正在检查系统通知…'
  if (!status.enabled) return '后台提醒已关闭'
  if (status.permission === 'notDetermined') return '开启系统通知后，待办与自定义提醒会在电脑上通知'
  if (status.permission === 'denied') return '系统通知未开启，请在系统设置中允许WorkTodo发送通知'
  return status.error || '系统通知已开启'
})
async function loadNotificationStatus() {
  if (!desktop) return
  try {
    notificationStatus.value = await desktopApi.notificationStatus()
    notificationError.value = ''
  } catch (cause) {
    notificationError.value = errorMessage(cause)
  }
}
async function notificationAction(action: 'enable' | 'settings' | 'test') {
  if (notificationBusy.value) return
  notificationBusy.value = true
  try {
    if (action === 'settings') await desktopApi.notificationSettings()
    if (action === 'enable') {
      const status = await desktopApi.status()
      if (!status.settings.notifications)
        await desktopApi.save({ ...status.settings, notifications: true })
      await desktopApi.notificationRequest()
    }
    if (action === 'test') {
      await desktopApi.notificationTest()
      message.success('已提交测试通知，请查看系统通知中心')
    }
    await loadNotificationStatus()
  } catch (cause) {
    notificationError.value = errorMessage(cause)
  } finally {
    notificationBusy.value = false
  }
}
const visibleItems = computed(() => {
  const query = ui.search.trim().toLocaleLowerCase()
  return items.value.filter(
    (item) =>
      (filter.value === 'all' || item.state === filter.value) &&
      item.title.toLocaleLowerCase().includes(query),
  )
})
let unlisten: (() => void) | undefined
let gone = false
let loadRevision = 0
async function load() {
  const revision = ++loadRevision,
    scope = binding.value
  const results = await Promise.allSettled([
    reminders.list(),
    customReminders.list(scope),
    loadNotificationStatus(),
  ])
  if (gone || revision !== loadRevision || scope !== binding.value) return
  if (results[0].status === 'fulfilled') items.value = results[0].value
  if (results[1].status === 'fulfilled') rules.value = results[1].value
  for (const result of results)
    if (result.status === 'rejected') message.error(errorMessage(result.reason))
}
const busyItem = ref('')
async function action(id: string, action: 'read' | 'dismiss' | 'snooze' | 'retry' | 'delete') {
  if (busyItem.value || !canWrite.value) return
  const scope = binding.value
  busyItem.value = id
  try {
    await reminders.action(id, action, scope)
    if (scope !== binding.value || gone) return
    await load()
    if (action === 'delete') message.success('提醒消息已删除')
  } catch (e) {
    if (scope === binding.value && !gone) message.error(errorMessage(e))
  } finally {
    busyItem.value = ''
  }
}
async function open(item: Reminder) {
  await workspace.refresh()
  const task = workspace.tasks.find((t) => t.id === item.taskId)
  if (task) ui.editTask(task)
  await action(item.id, 'read')
}
onMounted(async () => {
  window.addEventListener('focus', load)
  await load()
  if (desktop) {
    const off = await listen('reminders-changed', load)
    if (gone) off()
    else unlisten = off
  }
})
onUnmounted(() => {
  gone = true
  window.removeEventListener('focus', load)
  unlisten?.()
})
</script>
<template>
  <section class="panel">
    <div class="list-toolbar reminder-toolbar">
      <NTabs v-model:value="tab" type="segment" style="width: 240px" aria-label="提醒类型">
        <NTab name="custom">提醒</NTab><NTab name="records">待办提醒</NTab>
      </NTabs>
      <NButton type="primary" :disabled="!canWrite" @click="editRule()"
        ><template #icon><AppIcon name="plus" :size="18" /></template>新增</NButton
      >
    </div>
    <div v-if="tab === 'records'" class="list-toolbar">
      <IconHint text="刷新提醒"
        ><NButton text aria-label="刷新提醒" @click="load"
          ><AppIcon name="refresh" :size="18" /></NButton
      ></IconHint>
      <NSelect
        v-model:value="filter"
        :options="[
          { label: '全部提醒', value: 'all' },
          { label: '待提醒', value: 'pending' },
          { label: '已发送', value: 'sent' },
          { label: '已取消', value: 'dismissed' },
        ]"
        aria-label="提醒筛选"
        style="width: 180px"
        ><template #arrow><AppIcon name="down" :size="16" /></template
      ></NSelect>
    </div>
    <div v-if="workspace.desktop" class="reminder-notification-status" aria-label="系统通知状态">
      <p class="muted" role="status">{{ notificationMessage }}</p>
      <NButton
        v-if="
          notificationStatus &&
          (!notificationStatus.enabled || notificationStatus.permission === 'notDetermined')
        "
        size="small"
        :loading="notificationBusy"
        @click="notificationAction('enable')"
        >开启系统通知</NButton
      >
      <NButton
        v-if="notificationStatus?.permission === 'denied'"
        size="small"
        :disabled="notificationBusy"
        @click="notificationAction('settings')"
        >打开系统通知设置</NButton
      >
      <NButton
        v-if="notificationStatus?.permission === 'granted'"
        size="small"
        :loading="notificationBusy"
        @click="notificationAction('test')"
        >测试通知</NButton
      >
      <NButton
        v-if="notificationError"
        size="small"
        :disabled="notificationBusy"
        @click="loadNotificationStatus"
        >重试</NButton
      >
    </div>
    <p v-if="!workspace.desktop" class="muted">预览可设置提醒；系统通知在桌面端运行。</p>
    <template v-if="tab === 'custom'">
      <div
        v-for="rule in visibleRules"
        :key="rule.id"
        class="reminder-row custom-reminder-row"
        :class="{ 'is-paused': !rule.enabled }"
      >
        <div class="reminder-info">
          <button class="text-button" :disabled="!canWrite" @click="editRule(rule)">
            {{ rule.title }}
          </button>
          <p class="muted">{{ reminderSummary(rule) }}</p>
          <p class="muted">
            {{
              rule.enabled && rule.nextAt
                ? rule.mode === 'once'
                  ? '待提醒'
                  : `下次提醒：${new Date(rule.nextAt).toLocaleString('zh-CN')}`
                : rule.mode === 'once' && rule.lastSentAt
                  ? '已提醒'
                  : '已暂停'
            }}<span v-if="rule.lastSentAt">
              · 最近提醒：{{ new Date(rule.lastSentAt).toLocaleString('zh-CN') }}</span
            >
          </p>
        </div>
        <div class="repeat-actions">
          <NSwitch
            v-if="!(rule.mode === 'once' && !rule.enabled && rule.lastSentAt)"
            :value="rule.enabled"
            :loading="busyRule === rule.id"
            :disabled="!canWrite || !!busyRule"
            :aria-label="`${rule.enabled ? '暂停' : '启用'}${rule.title}`"
            @update:value="ruleAction(rule, $event ? 'resume' : 'pause')"
          />
          <NButton
            text
            :disabled="!canWrite || !!busyRule"
            :aria-label="`编辑${rule.title}`"
            @click="editRule(rule)"
            ><AppIcon name="edit" :size="18"
          /></NButton>
          <NButton
            text
            type="error"
            :disabled="!canWrite || !!busyRule"
            :aria-label="`删除${rule.title}`"
            @click="confirmDelete(rule)"
            ><AppIcon name="delete" :size="18"
          /></NButton>
        </div>
      </div>
      <EmptyState
        v-if="!visibleRules.length"
        :kind="hasFilters ? 'search' : 'reminders'"
        :title="hasFilters ? '没有匹配的提醒' : '暂无提醒'"
        :action-label="hasFilters ? '点击清除筛选' : '点击新增'"
        :disabled="!hasFilters && !canWrite"
        @action="handleEmptyAction"
      />
    </template>
    <template v-else>
      <div v-for="item in visibleItems" :key="item.id" class="reminder-row">
        <div class="reminder-info">
          <button class="text-button" @click="open(item)">{{ item.title }}</button>
          <p class="muted">
            {{ new Date(item.remindAt).toLocaleString('zh-CN') }} ·
            {{
              item.state === 'pending'
                ? '待提醒'
                : item.state === 'sent'
                  ? '已提交系统通知'
                  : '已取消'
            }}{{ item.readAt ? ' · 已读' : '' }}
          </p>
        </div>
        <NButton
          v-if="item.state === 'sent' && workspace.pending.some((task) => task.id === item.taskId)"
          size="small"
          :disabled="!canWrite || !!busyItem"
          @click="action(item.id, 'retry')"
          >再次提醒</NButton
        >
        <NButton
          v-if="item.state === 'sent'"
          :disabled="!canWrite || !!busyItem"
          size="small"
          @click="action(item.id, 'snooze')"
          >延后 10 分钟</NButton
        ><NButton
          v-if="item.state === 'pending'"
          :disabled="!canWrite || !!busyItem"
          size="small"
          @click="action(item.id, 'dismiss')"
          >取消提醒</NButton
        ><NButton
          v-if="!item.readAt"
          text
          :disabled="!canWrite || !!busyItem"
          @click="action(item.id, 'read')"
          >标记已读</NButton
        >
        <NPopconfirm
          :show-icon="false"
          :disabled="!canWrite || !!busyItem"
          :positive-button-props="{ type: 'error' }"
          @positive-click="action(item.id, 'delete')"
        >
          <template #trigger
            ><NButton
              text
              type="error"
              :disabled="!canWrite || !!busyItem"
              :loading="busyItem === item.id"
              :aria-label="`删除提醒消息 ${item.title}`"
              ><AppIcon name="delete" :size="18" /></NButton
          ></template>
          确定删除这条提醒消息？待发送的提醒也将停止。
        </NPopconfirm>
      </div>
      <EmptyState
        v-if="!visibleItems.length"
        :kind="hasFilters ? 'search' : 'reminders'"
        :title="hasFilters ? '没有匹配的提醒' : '暂无提醒'"
        :action-label="hasFilters ? '点击清除筛选' : '点击新增'"
        :disabled="!hasFilters && !!workspace.status.readOnly"
        @action="handleEmptyAction"
      />
    </template>
    <ReminderDialog v-model="showRule" :target="ruleTarget" @saved="ruleSaved" />
    <NModal
      :show="showDelete"
      preset="card"
      title="删除提醒"
      aria-label="删除提醒"
      :bordered="false"
      :closable="false"
      :mask-closable="!busyRule"
      :close-on-esc="!busyRule"
      style="width: min(440px, calc(100vw - 32px))"
      @update:show="!busyRule && (showDelete = $event)"
      @after-leave="!showDelete && (deleteTarget = null)"
    >
      <p>确定删除“{{ deleteTarget?.title }}”？后续将不再提醒。</p>
      <template #footer
        ><div class="dialog-footer">
          <NButton :disabled="!!busyRule" @click="showDelete = false">取消</NButton
          ><NButton
            type="error"
            :loading="!!busyRule"
            :disabled="!canWrite"
            @click="deleteTarget && ruleAction(deleteTarget, 'delete')"
            >删除</NButton
          >
        </div></template
      >
    </NModal>
  </section>
</template>
<style scoped>
.reminder-toolbar {
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 12px;
}
.custom-reminder-row {
  gap: 20px;
}
.custom-reminder-row .reminder-info {
  min-width: 0;
}
.custom-reminder-row .text-button {
  overflow-wrap: anywhere;
  text-align: left;
}
.custom-reminder-row .reminder-info p {
  font-size: 12px;
  line-height: 1.7;
  margin: 5px 0 0;
}
.repeat-actions {
  display: flex;
  align-items: center;
  gap: 18px;
  flex-shrink: 0;
}
.is-paused .reminder-info {
  opacity: 0.65;
}
@media (max-width: 640px) {
  .custom-reminder-row {
    flex-wrap: wrap;
  }
  .repeat-actions {
    margin-left: auto;
  }
}
</style>

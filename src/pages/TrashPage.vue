<script setup lang="ts">
import { menuItemProps } from '../shared/menu'
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from 'vue'
import { NButton, NCheckbox, NDropdown, NModal, NSelect, NSkeleton } from 'naive-ui'
import { useWorkspaceStore } from '../stores/workspace'
import { useUiStore } from '../stores/ui'
import { useAppMessage } from '../composables/useAppMessage'
import { useModalState } from '../composables/useModalState'
import { useTrashDisintegration } from '../composables/useTrashDisintegration'
import { errorMessage, localDate } from '../shared/domain'
import type { TrashRequest } from '../shared/types'
import { collectTrashItems, createTrashRequests, type TrashItem } from '../shared/trash'
import AppIcon from '../components/AppIcon.vue'
import EmptyState from '../components/EmptyState.vue'
import TaskMasonry from '../components/TaskMasonry.vue'

const workspace = useWorkspaceStore()
const ui = useUiStore()
const message = useAppMessage()
const filters = reactive({ kind: '', project: '', date: 'all', sort: 'newest' })
const trash = computed(() => collectTrashItems(workspace.tasks, workspace.notes))
const hasFilters = computed(
  () => !!ui.search.trim() || !!filters.kind || !!filters.project || filters.date !== 'all',
)
const filtered = computed(() => {
  const today = new Date(`${workspace.currentDay}T00:00:00`)
  const cutoff = new Date(today)
  cutoff.setDate(
    cutoff.getDate() - (filters.date === 'week' ? 6 : filters.date === 'month' ? 29 : 0),
  )
  const tomorrow = new Date(today)
  tomorrow.setDate(tomorrow.getDate() + 1)
  const query = ui.search.trim().toLocaleLowerCase()
  return trash.value
    .filter((task) => {
      if (filters.kind && task.kind !== filters.kind) return false
      if (
        filters.project === 'none'
          ? !!task.projectId
          : filters.project && task.projectId !== filters.project
      )
        return false
      const deleted = new Date(task.deletedAt!).getTime()
      if (filters.date !== 'all' && !(deleted >= cutoff.getTime() && deleted < tomorrow.getTime()))
        return false
      return `${task.title} ${task.description || ''} ${projectName(task)}`
        .toLocaleLowerCase()
        .includes(query)
    })
    .sort((a, b) => {
      if (filters.sort === 'title')
        return a.title.localeCompare(b.title, 'zh-CN') || a.id.localeCompare(b.id)
      const time = new Date(b.deletedAt!).getTime() - new Date(a.deletedAt!).getTime()
      return (filters.sort === 'oldest' ? -time : time) || a.id.localeCompare(b.id)
    })
})
const disintegration = useTrashDisintegration(filtered)
const displayed = disintegration.items
const page = ref<HTMLElement | null>(null)
const initialLoading = computed(() => workspace.loading && !displayed.value.length)
const readonly = computed(() => !!workspace.status.readOnly || !workspace.status.available)
const selecting = ref(false)
const selected = ref(new Set<string>())
const allSelected = computed(
  () => !!filtered.value.length && filtered.value.every((task) => selected.value.has(task.id)),
)
const selectedTasks = computed(() => filtered.value.filter((task) => selected.value.has(task.id)))
const busy = ref(false)
type TrashBatch = { action: TrashRequest['action']; bindingId: string; requests: TrashRequest[] }
const {
  show: confirmationVisible,
  data: confirmation,
  open: openConfirmation,
  close: closeConfirmation,
  afterLeave: clearConfirmation,
} = useModalState<(TrashBatch & { title: string; description: string; button: string }) | null>(
  () => null,
)
let operationVersion = 0
let finishConfirmationLeave: (() => void) | undefined
function afterConfirmationLeave() {
  clearConfirmation()
  finishConfirmationLeave?.()
}
function waitForConfirmationLeave() {
  if (!confirmation.value) return Promise.resolve()
  return new Promise<void>((resolve) => {
    // The timeout also covers interrupted overlay transitions (e.g. a hidden window).
    const timeout = setTimeout(done, 700)
    function done() {
      clearTimeout(timeout)
      finishConfirmationLeave = undefined
      resolve()
    }
    finishConfirmationLeave = done
  })
}
function cancelOperation() {
  operationVersion++
  finishConfirmationLeave?.()
  disintegration.cancel()
  busy.value = false
}
const operationError = ref('')
const failures = ref<{ title: string; message: string }[]>([])
const failureSummary = ref('')
const context = ref<{ show: boolean; x: number; y: number; task: TrashItem | null }>({
  show: false,
  x: 0,
  y: 0,
  task: null,
})
const contextOptions = computed(() => [
  { label: '恢复', key: 'restore', disabled: readonly.value || busy.value },
  { label: '彻底删除', key: 'purge', disabled: readonly.value || busy.value },
])

function projectName(task: TrashItem) {
  return workspace.projects.find((project) => project.id === task.projectId)?.name || '无所属项目'
}
function deletedLabel(task: TrashItem) {
  const date = new Date(task.deletedAt!)
  if (!Number.isFinite(date.getTime())) return '删除时间未知'
  return `${localDate(date)} ${String(date.getHours()).padStart(2, '0')}:${String(date.getMinutes()).padStart(2, '0')}`
}
function needsInbox(task: TrashItem) {
  return (
    task.kind === 'task' &&
    !!task.projectId &&
    ['todo', 'doing'].includes(task.status || '') &&
    workspace.projects.some(
      (project) => project.id === task.projectId && project.status !== 'active',
    )
  )
}
function resetFilters() {
  ui.search = ''
  Object.assign(filters, { kind: '', project: '', date: 'all', sort: 'newest' })
}
function toggleSelection(id: string) {
  if (busy.value || readonly.value) return
  const next = new Set(selected.value)
  if (next.has(id)) next.delete(id)
  else next.add(id)
  selected.value = next
}
function selectAll(checked: boolean) {
  selected.value = checked ? new Set(filtered.value.map((task) => task.id)) : new Set()
}
function exitSelection() {
  if (busy.value) return
  selecting.value = false
  selected.value = new Set()
}
function closeContext() {
  context.value.show = false
}
async function showContext(event: MouseEvent | KeyboardEvent, task: TrashItem) {
  event.preventDefault()
  event.stopPropagation()
  if (selecting.value || busy.value) return
  closeContext()
  const bounds = (event.currentTarget as HTMLElement).getBoundingClientRect()
  const x = event instanceof MouseEvent && event.button === 2 ? event.clientX : bounds.left + 24
  const y = event instanceof MouseEvent && event.button === 2 ? event.clientY : bounds.top + 24
  await nextTick()
  context.value = { show: true, x, y, task }
}
function contextAction(key: string) {
  const task = trash.value.find((task) => task.id === context.value.task?.id)
  closeContext()
  if (task && (key === 'restore' || key === 'purge')) requestAction(key, [task])
}
function requestAction(action: TrashRequest['action'], items: TrashItem[], clear = false) {
  if (!items.length || busy.value || readonly.value) return
  closeContext()
  operationError.value = ''
  const rehome = action === 'restore' ? items.filter(needsInbox).length : 0
  const bindingId = workspace.status.bindingId || 'unbound'
  const input: TrashBatch = {
    action,
    bindingId,
    requests: createTrashRequests(items, action, bindingId, rehome > 0),
  }
  if (action === 'restore' && !rehome) {
    void execute(input)
    return
  }
  const kinds = new Set(items.map((item) => item.kind))
  const label = kinds.size > 1 ? '内容' : kinds.has('note') ? '笔记' : '待办'
  const attachmentMessage = kinds.has('task') ? '本地附件文件将保留。' : ''
  openConfirmation({
    ...input,
    title: action === 'restore' ? `恢复${label}` : clear ? '清空回收站' : `彻底删除${label}`,
    button: action === 'restore' ? '恢复' : clear ? '清空回收站' : '彻底删除',
    description:
      action === 'restore'
        ? `将恢复 ${items.length} 项${label}，其中 ${rehome} 项待办的原项目已归档或结束，将恢复为无所属项目。待办附件将复制，原文件保留。`
        : clear
          ? `清空回收站中的全部 ${items.length} 项内容？${hasFilters.value ? '此操作包含当前筛选之外的内容。' : ''}删除后无法恢复。${attachmentMessage}`
          : items.length === 1
            ? `彻底删除“${items[0]!.title}”？删除后无法恢复。${attachmentMessage}`
            : `彻底删除选中的 ${items.length} 项${label}？删除后无法恢复。${attachmentMessage}`,
  })
}
async function execute(input: TrashBatch) {
  if (busy.value || readonly.value || (workspace.status.bindingId || 'unbound') !== input.bindingId)
    return
  busy.value = true
  const version = ++operationVersion
  const isCurrent = () =>
    version === operationVersion && (workspace.status.bindingId || 'unbound') === input.bindingId
  if (input.action === 'purge') disintegration.hold()
  const succeededIds = new Set<string>()
  operationError.value = ''
  failures.value = []
  failureSummary.value = ''
  const names = new Map(trash.value.map((item) => [item.id, item.title]))
  let succeeded = 0
  const failed: { title: string; message: string }[] = []
  try {
    for (const request of input.requests) {
      if (!isCurrent()) return
      try {
        const result = await workspace.manageTrash(request)
        if (!isCurrent()) return
        succeeded += result.succeededIds.length
        result.succeededIds.forEach((id) => succeededIds.add(`${request.kind || 'task'}:${id}`))
        failed.push(
          ...result.failed.map((failure) => ({
            title:
              names.get(`${request.kind}:${failure.id}`) ||
              (request.kind === 'note' ? '笔记' : '待办'),
            message: failure.message,
          })),
        )
      } catch (cause) {
        failed.push(
          ...request.ids.map((id) => ({
            title:
              names.get(`${request.kind}:${id}`) || (request.kind === 'note' ? '笔记' : '待办'),
            message: errorMessage(cause),
          })),
        )
      }
    }
    if (!isCurrent()) return
    // Register before closing, including when the modal transition completes synchronously.
    const confirmationLeft =
      input.action === 'purge' && succeeded ? waitForConfirmationLeave() : Promise.resolve()
    closeConfirmation()
    if (input.action === 'purge' && succeeded) {
      await confirmationLeft
      if (!isCurrent()) return
      await disintegration.play(succeededIds, () => page.value?.focus({ preventScroll: true }))
      if (!isCurrent()) return
    }
    const verb = input.action === 'restore' ? '恢复' : '彻底删除'
    const kinds = new Set(input.requests.map((request) => request.kind))
    const label = kinds.size > 1 ? '内容' : kinds.has('note') ? '笔记' : '待办'
    if (failed.length) {
      failures.value = failed
      failureSummary.value = `已${verb} ${succeeded} 项，${failed.length} 项未处理。`
    }
    if (succeeded) message.success(`已${verb} ${succeeded} 项${label}`)
    if (!trash.value.length) {
      selecting.value = false
      selected.value = new Set()
    }
  } finally {
    if (version === operationVersion) {
      disintegration.cancel()
      busy.value = false
    }
  }
}
watch(displayed, (tasks) => {
  const visible = new Set(tasks.map((task) => task.id))
  selected.value = new Set([...selected.value].filter((id) => visible.has(id)))
  closeContext()
})
watch(
  () => workspace.status.bindingId,
  () => {
    cancelOperation()
    closeConfirmation()
    selecting.value = false
    selected.value = new Set()
    operationError.value = ''
    failures.value = []
    failureSummary.value = ''
    closeContext()
  },
)
watch(readonly, (value) => {
  if (value && !busy.value) {
    closeConfirmation()
    exitSelection()
  }
})
onMounted(() => {
  document.addEventListener('scroll', closeContext, true)
  window.addEventListener('resize', closeContext)
  window.addEventListener('blur', closeContext)
})
onBeforeUnmount(() => {
  cancelOperation()
  document.removeEventListener('scroll', closeContext, true)
  window.removeEventListener('resize', closeContext)
  window.removeEventListener('blur', closeContext)
})
</script>

<template>
  <section ref="page" class="trash-page" aria-label="回收站" :aria-busy="busy" tabindex="-1">
    <div class="trash-heading">
      <span class="muted" role="status">{{
        hasFilters ? `当前 ${filtered.length} 项，共 ${trash.length} 项` : `共 ${trash.length} 项`
      }}</span>
      <div class="trash-heading-actions">
        <div
          class="trash-actions"
          :class="{ 'is-hidden': selecting }"
          :inert="selecting"
          :aria-hidden="selecting || undefined"
        >
          <NButton :disabled="readonly || busy || !trash.length" @click="selecting = true"
            >批量管理</NButton
          >
          <NButton
            type="error"
            :disabled="readonly || busy || !trash.length"
            @click="requestAction('purge', trash, true)"
            >清空回收站</NButton
          >
        </div>
        <div
          class="trash-actions"
          :class="{ 'is-hidden': !selecting }"
          :inert="!selecting"
          :aria-hidden="!selecting || undefined"
          role="region"
          aria-label="回收站批量管理"
        >
          <NCheckbox
            :checked="allSelected"
            :indeterminate="!!selected.size && !allSelected"
            :disabled="busy || readonly || !filtered.length"
            @update:checked="selectAll"
            >全选当前结果</NCheckbox
          >
          <span class="muted" role="status">已选 {{ selected.size }} 项</span>
          <NButton
            type="success"
            :disabled="busy || readonly || !selected.size"
            @click="requestAction('restore', selectedTasks)"
            >恢复</NButton
          >
          <NButton
            type="error"
            :disabled="busy || readonly || !selected.size"
            @click="requestAction('purge', selectedTasks)"
            >彻底删除</NButton
          >
          <NButton :disabled="busy" @click="exitSelection">退出</NButton>
        </div>
      </div>
    </div>
    <div class="list-toolbar trash-filters">
      <NSelect
        v-model:value="filters.kind"
        aria-label="内容类型筛选"
        :disabled="busy"
        :options="[
          { label: '全部类型', value: '' },
          { label: '待办', value: 'task' },
          { label: '笔记', value: 'note' },
        ]"
      >
        <template #arrow><AppIcon name="down" :size="16" /></template>
      </NSelect>
      <NSelect
        v-model:value="filters.project"
        aria-label="项目筛选"
        :disabled="busy"
        :options="[
          { label: '全部项目', value: '' },
          { label: '无所属项目', value: 'none' },
          ...workspace.projects.map((project) => ({ label: project.name, value: project.id })),
        ]"
      >
        <template #arrow><AppIcon name="down" :size="16" /></template>
      </NSelect>
      <NSelect
        v-model:value="filters.date"
        aria-label="删除时间筛选"
        :disabled="busy"
        :options="[
          { label: '全部删除时间', value: 'all' },
          { label: '今天删除', value: 'today' },
          { label: '最近 7 天', value: 'week' },
          { label: '最近 30 天', value: 'month' },
        ]"
      >
        <template #arrow><AppIcon name="down" :size="16" /></template>
      </NSelect>
      <NSelect
        v-model:value="filters.sort"
        aria-label="回收站排序"
        :disabled="busy"
        :options="[
          { label: '最近删除', value: 'newest' },
          { label: '最早删除', value: 'oldest' },
          { label: '标题', value: 'title' },
        ]"
      >
        <template #arrow><AppIcon name="down" :size="16" /></template>
      </NSelect>
      <NButton v-if="hasFilters" text :disabled="busy" @click="resetFilters">重置</NButton>
    </div>
    <p v-if="operationError && !confirmation" class="form-error" role="alert">
      {{ operationError }}
    </p>
    <div v-if="failures.length" class="trash-failures" role="alert">
      <p>{{ failureSummary }}</p>
      <ul>
        <li v-for="(failure, index) in failures" :key="index">
          {{ failure.title }}：{{ failure.message }}
        </li>
      </ul>
    </div>
    <div v-if="initialLoading" class="list-skeleton" aria-label="正在加载回收站">
      <NSkeleton v-for="n in 4" :key="n" text :height="44" />
    </div>
    <TaskMasonry v-else-if="displayed.length" :tasks="displayed" v-slot="{ task }">
      <article
        :ref="(element) => disintegration.setCard(task.id, element)"
        class="task-card task-row trash-card"
        :class="{ 'is-selected': selected.has(task.id), 'is-selecting': selecting }"
        :aria-label="task.title"
        tabindex="0"
        @click="selecting && toggleSelection(task.id)"
        @mousedown.right.prevent
        @contextmenu="showContext($event, task)"
        @keydown.shift.f10.prevent.stop="showContext($event, task)"
        @keydown="$event.code === 'ContextMenu' && showContext($event, task)"
      >
        <div class="task-card-header">
          <h3 class="trash-title">{{ task.title }}</h3>
          <div class="trash-card-control">
            <NCheckbox
              v-if="selecting"
              :checked="selected.has(task.id)"
              :disabled="busy || readonly"
              :aria-label="`选择 ${task.title}`"
              @click.stop
              @update:checked="toggleSelection(task.id)"
            />
            <NDropdown
              :node-props="menuItemProps"
              v-else
              trigger="click"
              :options="contextOptions"
              @select="(key) => requestAction(key as 'restore' | 'purge', [task])"
            >
              <button
                type="button"
                class="icon-button task-more"
                :aria-label="`更多操作 ${task.title}`"
                :disabled="busy || readonly"
              >
                <AppIcon name="more" :size="20" />
              </button>
            </NDropdown>
          </div>
        </div>
        <p v-if="task.description?.trim()" class="task-card-description trash-description">
          {{ task.description }}
        </p>
        <div class="task-metadata">
          <span
            ><AppIcon :name="task.kind === 'note' ? 'edit' : 'list'" :size="13" />{{
              task.kind === 'note' ? '笔记' : '待办'
            }}</span
          >
          <span><AppIcon name="folder" :size="13" />{{ projectName(task) }}</span>
          <span><AppIcon name="clock" :size="13" />删除于 {{ deletedLabel(task) }}</span>
        </div>
        <div class="trash-card-actions" :inert="selecting || undefined">
          <NButton
            size="small"
            type="success"
            :disabled="busy || readonly"
            @click="requestAction('restore', [task])"
            >恢复</NButton
          >
          <NButton
            size="small"
            type="error"
            :disabled="busy || readonly"
            @click="requestAction('purge', [task])"
            >彻底删除</NButton
          >
        </div>
      </article>
    </TaskMasonry>
    <EmptyState
      v-else
      :kind="hasFilters ? 'search' : 'tasks'"
      :title="hasFilters ? '没有匹配的回收站内容' : '回收站为空'"
      :action-label="hasFilters ? '点击清除筛选' : '点击查看待办'"
      :action-to="hasFilters ? undefined : '/tasks'"
      @action="resetFilters"
    />
    <NDropdown
      trigger="manual"
      :show="context.show"
      :x="context.x"
      :y="context.y"
      :options="contextOptions"
      :menu-props="() => ({ role: 'menu', 'aria-label': '回收站内容操作' })"
      :node-props="menuItemProps"
      placement="bottom-start"
      @select="contextAction"
      @clickoutside="closeContext"
      @update:show="context.show = $event"
    />
    <NModal
      :show="confirmationVisible"
      @after-leave="afterConfirmationLeave"
      preset="card"
      :title="confirmation?.title"
      style="width: min(440px, calc(100vw - 32px))"
      :closable="!busy"
      :mask-closable="!busy"
      :close-on-esc="!busy"
      @update:show="
        (show) => {
          if (!show && !busy) closeConfirmation()
        }
      "
    >
      <p class="trash-confirmation">{{ confirmation?.description }}</p>
      <p v-if="operationError" class="form-error" role="alert">{{ operationError }}</p>
      <template #footer>
        <div class="dialog-footer">
          <NButton :disabled="busy" @click="closeConfirmation">取消</NButton>
          <NButton
            :type="confirmation?.action === 'restore' ? 'success' : 'error'"
            :loading="busy"
            :disabled="readonly"
            @click="confirmationVisible && confirmation && execute(confirmation)"
            >{{ confirmation?.button }}</NButton
          >
        </div>
      </template>
    </NModal>
  </section>
</template>

<style scoped>
.trash-page:focus {
  outline: none;
}
.trash-heading,
.trash-actions {
  display: flex;
  align-items: center;
  gap: 12px;
}
.trash-heading {
  justify-content: space-between;
  margin-bottom: 20px;
  font-size: 12px;
}
.trash-heading > [role='status'] {
  flex-shrink: 0;
}
.trash-heading-actions {
  display: grid;
  grid-template-columns: minmax(0, 1fr);
  flex: 1;
  min-width: 0;
}
.trash-actions {
  grid-area: 1 / 1;
  flex-wrap: wrap;
  justify-content: flex-end;
}
.trash-actions > [role='status'] {
  white-space: nowrap;
}
/* Both action groups reserve the same space, including when narrow windows wrap. */
.trash-actions.is-hidden {
  visibility: hidden;
  pointer-events: none;
}
.trash-filters {
  flex-wrap: wrap;
  gap: 12px;
  padding: 0 0 24px;
}
.trash-filters > :deep(.n-select) {
  width: 150px;
}
.trash-card.is-selecting {
  cursor: pointer;
}
.trash-card-control {
  display: flex;
  align-items: center;
  justify-content: center;
  flex: 0 0 26px;
  height: 26px;
  margin: -3px -5px 0 0;
}
.trash-card.is-selecting .trash-card-actions {
  visibility: hidden;
}
.trash-card.is-selected {
  box-shadow: inset 0 0 0 2px var(--accent);
}
.trash-title {
  flex: 1;
  min-width: 0;
  margin: 0;
  color: var(--text);
  font-size: 14px;
  font-weight: 500;
  line-height: 1.65;
  overflow-wrap: anywhere;
}
.trash-description {
  display: -webkit-box;
  overflow: hidden;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
}
.trash-card .task-metadata > span {
  display: flex;
  align-items: center;
  gap: 6px;
  color: var(--muted);
  overflow-wrap: anywhere;
}
.trash-card-actions {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 14px;
}
.trash-confirmation {
  line-height: 1.8;
  overflow-wrap: anywhere;
}
.trash-failures {
  margin-bottom: 20px;
  padding: 14px 16px;
  border-radius: 8px;
  color: var(--error-text);
  background: var(--error-soft);
  line-height: 1.7;
}
.trash-failures ul {
  max-height: 180px;
  overflow: auto;
  margin: 8px 0 0;
  padding-left: 18px;
  font-size: 12px;
}
@media (max-width: 560px) {
  .trash-heading {
    flex-wrap: wrap;
  }
  .trash-heading-actions {
    flex-basis: 100%;
  }
  .trash-filters > :deep(.n-select) {
    width: min(150px, 100%);
  }
}
</style>

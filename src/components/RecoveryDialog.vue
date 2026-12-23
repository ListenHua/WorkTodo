<script setup lang="ts">
import { computed, onBeforeUnmount, ref, toRef, watch } from 'vue'
import { NButton, NCheckbox, NInput, NModal, NPopconfirm, NSelect } from 'naive-ui'
import {
  recoveryApi,
  recoveryIcons,
  recoveryLabels,
  type RecoveryEntry,
  type RecoveryKind,
  type RecoveryResolution,
} from '../services/recovery'
import { desktopApi } from '../services/desktop'
import { filesApi } from '../services/files'
import { useWorkspaceStore } from '../stores/workspace'
import { useAppMessage } from '../composables/useAppMessage'
import { useModalScrollRestore } from '../composables/useModalScrollRestore'
import { taskFormInput, taskFormValue } from '../shared/task-form'
import { errorMessage } from '../shared/domain'
import { validateWorkNote } from '../shared/work-notes'
import type { Task } from '../shared/types'
import TaskForm from './TaskForm.vue'
import NoteForm, { type NoteFormValue } from './NoteForm.vue'
import AppIcon from './AppIcon.vue'
const props = defineProps<{ show: boolean }>()
const emit = defineEmits<{ 'update:show': [boolean]; changed: [] }>()
const { afterLeave } = useModalScrollRestore(toRef(props, 'show'))
const workspace = useWorkspaceStore()
const message = useAppMessage()
const entries = ref<RecoveryEntry[]>([])
const filter = ref('all')
const selectedId = ref('')
const loading = ref(false)
const busy = ref(false)
const error = ref('')
const editing = ref(false)
const targetKind = ref<RecoveryKind>('task')
const saveMode = ref<'create' | 'update'>('create')
const task = ref(taskFormValue())
const note = ref<NoteFormValue>({ title: '', content: '', projectId: null })
const projectId = ref<string | null>(null)
const directory = ref('')
const directories = ref<string[]>([])
const folderName = ref('')
const chosenPath = ref('')
const copyExternal = ref(false)
const previews = ref<{ url: string; name: string }[]>([])
const previewError = ref('')
const list = computed(() =>
  entries.value.filter((entry) => filter.value === 'all' || entry.kind === filter.value),
)
const selected = computed(() => entries.value.find((entry) => entry.id === selectedId.value))
const writable = computed(
  () => workspace.status.available && !workspace.status.readOnly && !!workspace.status.bindingId,
)
const originalChanged = computed(() => {
  const entry = selected.value
  return (
    !!entry?.original &&
    !!entry.current &&
    [
      'title',
      'content',
      'description',
      'projectId',
      'priority',
      'status',
      'planDate',
      'dueAt',
    ].some((key) => (entry.original?.[key] ?? null) !== (entry.current?.[key] ?? null))
  )
})
const canUpdate = computed(
  () =>
    !!selected.value?.current &&
    selected.value.bindingId === (workspace.status.bindingId || null) &&
    selected.value.kind === targetKind.value,
)
const noteProjects = computed(() =>
  workspace.orderedProjects.map((p) => ({ label: p.name, value: p.id })),
)
const projects = computed(() =>
  workspace.orderedProjects
    .filter((p) => p.status === 'active')
    .map((p) => ({ label: p.name, value: p.id })),
)
const directoryOptions = computed(() => [
  { label: '项目文件根目录', value: '' },
  ...directories.value.map((path) => ({ label: path, value: path })),
])
const filters = [
  { label: '全部类型', value: 'all' },
  ...Object.entries(recoveryLabels).map(([value, label]) => ({ value, label })),
]
const submitLabel = computed(() =>
  saveMode.value === 'update'
    ? `更新原${recoveryLabels[targetKind.value]}`
    : `恢复添加${recoveryLabels[targetKind.value]}`,
)
let loadVersion = 0
let previewVersion = 0
let folderVersion = 0
let editTimer: ReturnType<typeof setTimeout> | undefined
let editRevision = 0
let dirtyEdit: {
  id: string
  kind: RecoveryKind
  payload: Record<string, unknown>
  revision: number
} | null = null
let editChain: Promise<unknown> = Promise.resolve()
function rawPayload() {
  if (targetKind.value === 'note')
    return { ...note.value, attachments: note.value.attachments?.map((a) => ({ ...a })) }
  const iso = (value: string) =>
    value && Number.isFinite(new Date(value).getTime()) ? new Date(value).toISOString() : null
  return {
    ...task.value,
    projectId: task.value.projectId || null,
    planDate: task.value.planDate || null,
    dueAt: iso(task.value.dueAt),
    reminderAt: iso(task.value.reminderAt),
  }
}
function queueEdit() {
  if (editTimer) clearTimeout(editTimer)
  editTimer = undefined
  const input = dirtyEdit
  if (!input) return editChain
  dirtyEdit = null
  editChain = editChain
    .catch(() => {})
    .then(async () => {
      try {
        await recoveryApi.edit(input.id, input.kind, input.payload)
        const entry = entries.value.find((entry) => entry.id === input.id)
        if (entry) {
          entry.payload = input.payload
          entry.kind = input.kind
        }
      } catch (cause) {
        if (!dirtyEdit && input.revision === editRevision) dirtyEdit = input
        throw cause
      }
    })
  return editChain
}
watch(
  () => JSON.stringify({ kind: targetKind.value, task: task.value, note: note.value }),
  () => {
    if (!editing.value || !selected.value) return
    dirtyEdit = {
      id: selected.value.id,
      kind: targetKind.value,
      payload: rawPayload(),
      revision: ++editRevision,
    }
    if (editTimer) clearTimeout(editTimer)
    editTimer = setTimeout(() => {
      void queueEdit().catch((cause) => {
        error.value = `修改暂存失败：${errorMessage(cause)}`
      })
    }, 250)
  },
  { flush: 'sync' },
)
function clearPreviews() {
  for (const preview of previews.value) URL.revokeObjectURL(preview.url)
  previews.value = []
}
async function preview(entry: RecoveryEntry) {
  const version = ++previewVersion
  clearPreviews()
  previewError.value = ''
  for (let index = 0; index < entry.resources.length; index++) {
    const resource = entry.resources[index]!
    if (!resource.image || resource.error) continue
    try {
      const bytes = await recoveryApi.preview(entry.id, index)
      if (version !== previewVersion || !props.show) return
      previews.value.push({ url: URL.createObjectURL(new Blob([bytes])), name: resource.name })
    } catch (cause) {
      if (version === previewVersion) previewError.value = errorMessage(cause)
    }
  }
}
function initialize(entry: RecoveryEntry) {
  editing.value = false
  error.value = ''
  targetKind.value = entry.kind
  saveMode.value = 'create'
  task.value = taskFormValue({ ...entry.payload } as unknown as Task)
  task.value.title = String(entry.payload.title || '')
  task.value.description = String(entry.payload.description || '')
  const reminder = entry.payload.reminderAt
  if (typeof reminder === 'string' && Number.isFinite(new Date(reminder).getTime())) {
    const time = new Date(reminder)
    task.value.reminderAt = new Date(time.getTime() - time.getTimezoneOffset() * 60000)
      .toISOString()
      .slice(0, 16)
  }
  const sameWorkspace = entry.bindingId === (workspace.status.bindingId || null)
  const originalProject =
    sameWorkspace && projects.value.some((p) => p.value === entry.projectId)
      ? entry.projectId
      : null
  task.value.projectId = originalProject || ''
  note.value = {
    title: String(entry.payload.title || ''),
    content: String(entry.payload.content ?? entry.payload.description ?? ''),
    draftId: typeof entry.payload.draftId === 'string' ? entry.payload.draftId : undefined,
    format: entry.payload.format === 'markdown' ? 'markdown' : 'text',
    attachments: Array.isArray(entry.payload.attachments) ? entry.payload.attachments : [],
    projectId:
      sameWorkspace && noteProjects.value.some((p) => p.value === entry.projectId)
        ? entry.projectId
        : null,
  }
  projectId.value = originalProject
  directory.value = String(entry.payload.directory || '')
  chosenPath.value = ''
  copyExternal.value = false
  folderName.value = ''
  void preview(entry)
}
async function choose(entry: RecoveryEntry) {
  if (busy.value) return
  busy.value = true
  try {
    await queueEdit()
    selectedId.value = entry.id
    initialize(entry)
  } catch (cause) {
    error.value = errorMessage(cause)
  } finally {
    busy.value = false
  }
}
async function load() {
  const version = ++loadVersion
  loading.value = true
  error.value = ''
  try {
    await queueEdit()
    const next = await recoveryApi.list()
    if (version !== loadVersion) return
    // Older native processes may still return archived, discarded entries.
    entries.value = next.filter((entry) => entry.status === 'pending')
    const entry = list.value.find((entry) => entry.id === selectedId.value) || list.value[0]
    selectedId.value = entry?.id || ''
    if (entry) initialize(entry)
    else {
      clearPreviews()
      ++previewVersion
    }
  } catch (cause) {
    if (version === loadVersion) error.value = errorMessage(cause)
  } finally {
    if (version === loadVersion) loading.value = false
  }
}
watch(
  () => props.show,
  (show) => {
    if (show) {
      filter.value = 'all'
      void load()
    } else {
      ++previewVersion
      clearPreviews()
    }
  },
)
watch(filter, async () => {
  if (!props.show) return
  const entry = list.value[0]
  if (entry) await choose(entry)
  else {
    selectedId.value = ''
    clearPreviews()
  }
})
watch(
  () => workspace.status.bindingId,
  () => {
    if (props.show) void load()
  },
)
watch(projectId, async (project) => {
  const version = ++folderVersion
  directories.value = []
  if (!project) {
    directory.value = ''
    return
  }
  try {
    const next = await filesApi.directories(project)
    if (version === folderVersion) {
      directories.value = next
      if (!next.includes(directory.value)) directory.value = ''
    }
  } catch (cause) {
    if (version === folderVersion) error.value = errorMessage(cause)
  }
})
function switchKind(kind: RecoveryKind) {
  if (kind === 'note')
    note.value = {
      title: task.value.title,
      content: task.value.description || task.value.title,
      projectId: task.value.projectId || null,
    }
  else {
    task.value.title = note.value.title
    task.value.description = note.value.content
    task.value.projectId = note.value.projectId || ''
  }
  targetKind.value = kind
  saveMode.value = 'create'
}
async function close() {
  if (busy.value) return
  busy.value = true
  try {
    await queueEdit()
    editing.value = false
    emit('update:show', false)
  } catch (cause) {
    error.value = `修改暂存失败，请保留当前内容：${errorMessage(cause)}`
  } finally {
    busy.value = false
  }
}
async function abandonPendingEdits() {
  if (editTimer) clearTimeout(editTimer)
  editTimer = undefined
  dirtyEdit = null
  ++editRevision
  // Finish an in-flight write before deletion, but never retry edits the user discarded.
  editChain = editChain.catch(() => {})
  await editChain
}
async function process(action: RecoveryResolution['action']) {
  const entry = selected.value
  if (!entry || busy.value) return
  busy.value = true
  error.value = ''
  try {
    if (action === 'discard') await abandonPendingEdits()
    else await queueEdit()
    let payload: Record<string, unknown> | undefined
    if (action === 'create' || action === 'update') {
      if (targetKind.value === 'task')
        payload = { ...taskFormInput(task.value, entry.resources.length > 0) }
      else {
        const validation = validateWorkNote(note.value)
        if (validation) throw new Error(validation)
        payload = rawPayload()
      }
    }
    const result = await recoveryApi.resolve({
      id: entry.id,
      action,
      kind: targetKind.value,
      payload,
      projectId: projectId.value,
      directory: directory.value,
      bindingId: workspace.status.bindingId || null,
      currentVersion: entry.currentVersion,
    })
    message.success(result)
    editing.value = false
    await workspace.refresh()
    await load()
    emit('changed')
  } catch (cause) {
    const missing =
      (typeof cause === 'object' &&
        cause !== null &&
        'code' in cause &&
        cause.code === 'RECOVERY_ITEM_NOT_FOUND') ||
      errorMessage(cause) === '恢复项已处理或不存在，请刷新'
    if (action === 'discard' && missing) {
      // Compatible with an older native process: remove stale rows by reloading its list.
      editing.value = false
      await load()
      emit('changed')
      if (!error.value) message.info('该项已处理，列表已更新')
    } else error.value = errorMessage(cause)
  } finally {
    busy.value = false
  }
}
async function createFolder() {
  if (!projectId.value || busy.value || !folderName.value.trim()) return
  busy.value = true
  try {
    const path = await filesApi.createDirectory(
      projectId.value,
      directory.value,
      folderName.value.trim(),
      workspace.status.bindingId || null,
    )
    directories.value = await filesApi.directories(projectId.value)
    directory.value = path
    folderName.value = ''
    message.success('文件夹已创建')
  } catch (cause) {
    error.value = errorMessage(cause)
  } finally {
    busy.value = false
  }
}
async function chooseProjectPath() {
  if (busy.value) return
  busy.value = true
  try {
    const path = await recoveryApi.pickProject()
    if (path) chosenPath.value = path
  } catch (cause) {
    error.value = errorMessage(cause)
  } finally {
    busy.value = false
  }
}
async function rebind() {
  const entry = selected.value
  if (!entry || busy.value) return
  busy.value = true
  error.value = ''
  try {
    if (entry.projectId) {
      if (!chosenPath.value) throw new Error('请先选择原项目目录')
      await recoveryApi.bindProject(
        entry.projectId,
        workspace.status.bindingId || '',
        chosenPath.value,
        copyExternal.value,
      )
    } else if (!(await desktopApi.rebindRoot())) return
    message.success(entry.projectId ? '项目目录已重新绑定' : '工作目录已重新绑定')
    await workspace.refresh()
    await load()
    emit('changed')
  } catch (cause) {
    error.value = errorMessage(cause)
  } finally {
    busy.value = false
  }
}
function projectName(entry: RecoveryEntry) {
  return (
    workspace.projects.find((p) => p.id === entry.projectId)?.name ||
    (entry.projectId ? '原项目' : '无所属项目')
  )
}
function date(value: string) {
  return value ? new Date(value).toLocaleString('zh-CN', { hour12: false }) : ''
}
function content(value: Record<string, unknown> | null) {
  return value ? String(value.content ?? value.description ?? '') : ''
}
function size(bytes: number) {
  return bytes > 1024 * 1024
    ? `${(bytes / 1024 / 1024).toFixed(1)} MB`
    : `${Math.ceil(bytes / 1024)} KB`
}
onBeforeUnmount(() => {
  ++loadVersion
  ++previewVersion
  clearPreviews()
  void queueEdit().catch(() => {})
  if (editTimer) clearTimeout(editTimer)
})
</script>
<template>
  <NModal
    :show="show"
    @update:show="!$event && close()"
    @after-leave="afterLeave"
    preset="card"
    class="form-modal recovery-modal"
    title="处理未归档内容"
    aria-label="处理未归档内容"
    :bordered="false"
    :closable="false"
    :mask-closable="false"
    :close-on-esc="!busy"
  >
    <template #header-extra
      ><button
        type="button"
        class="icon-button"
        aria-label="关闭未归档内容"
        :disabled="busy"
        @click="close"
      >
        <AppIcon name="close" /></button
    ></template>
    <div class="recovery-toolbar">
      <NSelect
        v-model:value="filter"
        :options="filters"
        :disabled="busy"
        aria-label="筛选恢复内容类型"
      />
      <NButton
        quaternary
        :loading="loading"
        :disabled="busy"
        aria-label="刷新未归档内容"
        @click="load"
        ><template #icon><AppIcon name="refresh" /></template
      ></NButton>
    </div>
    <div class="recovery-layout">
      <div class="recovery-list" role="list" aria-label="未归档内容列表" :aria-busy="loading">
        <button
          v-for="entry in list"
          :key="entry.id"
          type="button"
          class="recovery-item"
          :class="{ selected: entry.id === selectedId }"
          :disabled="busy"
          :aria-pressed="entry.id === selectedId"
          @click="choose(entry)"
        >
          <AppIcon :name="recoveryIcons[entry.kind]" :size="22" />
          <span class="recovery-item-body"
            ><span class="recovery-item-meta"
              >{{
                entry.source === 'capture' && entry.kind === 'task'
                  ? '待办 · 快捷采集'
                  : recoveryLabels[entry.kind]
              }}
              · {{ projectName(entry) }}</span
            ><strong>{{ entry.title || '未命名内容' }}</strong
            ><small v-if="entry.savedAt">{{ date(entry.savedAt) }}</small></span
          >
        </button>
        <p v-if="!list.length && !loading" class="recovery-empty">暂无需要处理的内容</p>
      </div>
      <div class="recovery-detail">
        <template v-if="selected">
          <div class="recovery-detail-heading">
            <span class="recovery-type">{{ recoveryLabels[selected.kind] }}</span>
            <h3>{{ selected.title || '未命名内容' }}</h3>
            <p class="muted">{{ selected.reason }}</p>
            <p
              v-if="selected.bindingId && selected.bindingId !== workspace.status.bindingId"
              class="muted"
            >
              来自其他工作目录；恢复添加会保存到当前工作目录。
            </p>
          </div>
          <p v-if="selected.error" class="form-error" role="alert">{{ selected.error }}</p>
          <div v-if="selected.source === 'binding'" class="recovery-directory">
            <p class="recovery-path">原位置：{{ selected.payload.path }}</p>
            <template v-if="selected.projectId"
              ><NButton :disabled="busy" @click="chooseProjectPath">选择原项目目录</NButton>
              <p v-if="chosenPath" class="recovery-path">所选位置：{{ chosenPath }}</p>
              <NCheckbox v-model:checked="copyExternal" :disabled="busy"
                >目录在工作目录之外时，复制到工作目录后重新绑定，保留原目录</NCheckbox
              ></template
            >
          </div>
          <template v-else-if="selected.source === 'operation'"
            ><p class="recovery-path">{{ selected.payload.path }}</p>
            <p>确认后会核对磁盘状态并完成原操作。</p></template
          >
          <template v-else>
            <div
              v-if="selected.source === 'capture' && !selected.resources.length"
              class="recovery-field"
            >
              <label>保存为</label
              ><NSelect
                :value="targetKind"
                :options="[
                  { label: '待办', value: 'task' },
                  { label: '笔记', value: 'note' },
                ]"
                :disabled="busy"
                @update:value="switchKind"
              />
            </div>
            <div v-if="canUpdate" class="recovery-conflict">
              <label>恢复方式</label
              ><NSelect
                v-model:value="saveMode"
                :disabled="busy"
                :options="[
                  { label: '另存为新记录', value: 'create' },
                  { label: '更新原记录', value: 'update' },
                ]"
              />
              <details>
                <summary>查看原记录当前内容</summary>
                <h4>{{ selected.current?.title }}</h4>
                <p class="recovery-text">{{ content(selected.current) || '无正文' }}</p>
              </details>
              <p class="muted">更新前会再次核对，避免覆盖其他新修改。</p>
            </div>
            <template v-if="editing">
              <TaskForm
                v-if="targetKind === 'task'"
                v-model="task"
                :busy="busy"
                :disabled="!writable"
                :editing="saveMode === 'update'"
                :submit-label="submitLabel"
                :show-footer="false"
                @submit="process(saveMode)"
                @cancel="editing = false"
              />
              <NoteForm
                v-else-if="targetKind === 'note'"
                v-model="note"
                :busy="busy"
                :disabled="!writable"
                :submit-label="submitLabel"
                :show-footer="false"
                @submit="process(saveMode)"
                @cancel="editing = false"
              />
            </template>
            <template v-else-if="targetKind === 'task' || targetKind === 'note'"
              ><h4>{{ targetKind === 'task' ? task.title : note.title }}</h4>
              <p class="recovery-text">
                {{ targetKind === 'task' ? task.description : note.content }}
              </p>
              <div class="recovery-field">
                <label>所属项目</label
                ><NSelect
                  v-if="targetKind === 'task'"
                  v-model:value="task.projectId"
                  :options="[{ label: '无所属项目', value: '' }, ...projects]"
                  :disabled="busy"
                /><NSelect
                  v-else
                  :value="note.projectId || ''"
                  :options="[{ label: '无所属项目', value: '' }, ...noteProjects]"
                  :disabled="busy"
                  @update:value="note.projectId = $event || null"
                /></div
            ></template>
            <div v-if="selected.resources.length" class="recovery-resources">
              <div
                v-for="(resource, index) in selected.resources"
                :key="index"
                class="recovery-resource"
              >
                <AppIcon :name="resource.image ? 'image' : 'file'" /><span>{{ resource.name }}</span
                ><small class="muted">{{ size(resource.size) }}</small
                ><span v-if="resource.error" class="form-error">{{ resource.error }}</span>
              </div>
              <img
                v-for="image in previews"
                :key="image.url"
                class="recovery-preview"
                :src="image.url"
                :alt="image.name"
              />
              <p v-if="previewError" class="muted">{{ previewError }}</p>
            </div>
            <div v-if="selected.kind === 'file'" class="recovery-file-target">
              <label>归入项目</label
              ><NSelect
                v-model:value="projectId"
                :options="projects"
                placeholder="选择目标项目"
                filterable
                :disabled="busy || !writable"
              /><label>项目内位置</label
              ><NSelect
                v-model:value="directory"
                :options="directoryOptions"
                :disabled="busy || !projectId || !writable"
                filterable
              />
              <div class="recovery-new-folder">
                <NInput
                  v-model:value="folderName"
                  placeholder="新文件夹名称"
                  aria-label="新文件夹名称"
                  :disabled="busy || !projectId || !writable"
                  @keydown.enter.prevent="createFolder"
                /><NButton
                  quaternary
                  aria-label="新建目标文件夹"
                  :disabled="busy || !projectId || !folderName.trim() || !writable"
                  @click="createFolder"
                  ><template #icon><AppIcon name="new-folder-line" /></template
                ></NButton>
              </div>
              <p class="muted">同名文件会保留两份；暂存原件在处理成功后归档。</p>
            </div>
          </template>
          <p v-if="!writable && selected.source !== 'binding'" class="muted">
            当前工作目录不可写，请先在设置中选择或重新绑定工作目录。
          </p>
        </template>
        <p v-else class="recovery-empty">
          {{ loading ? '正在读取未归档内容…' : '选择一项内容进行查看和处理' }}
        </p>
      </div>
    </div>
    <p v-if="error" class="form-error recovery-error" role="alert">{{ error }}</p>
    <div class="dialog-footer recovery-footer">
      <NPopconfirm
        v-if="selected && !['binding', 'operation'].includes(selected.source)"
        :show-icon="false"
        placement="top-start"
        positive-text="放弃恢复"
        :positive-button-props="{ type: 'error' }"
        @positive-click="process('discard')"
        ><template #trigger
          ><NButton type="error" quaternary :disabled="busy">放弃恢复</NButton></template
        >确定放弃恢复？该项暂存内容及附件将永久清除，无法恢复。</NPopconfirm
      >
      <span class="recovery-footer-space" />
      <NButton :disabled="busy" @click="close">稍后处理</NButton>
      <template v-if="selected">
        <NButton
          v-if="selected.source === 'binding'"
          type="primary"
          :loading="busy"
          :disabled="!!selected.projectId && !chosenPath"
          @click="rebind"
          >{{ copyExternal ? '复制并重新绑定' : '重新绑定' }}</NButton
        >
        <NButton
          v-else-if="selected.source === 'operation'"
          type="primary"
          :loading="busy"
          :disabled="!writable"
          @click="process('completeOperation')"
          >完成原操作</NButton
        >
        <NButton
          v-else-if="selected.kind === 'file'"
          type="primary"
          :loading="busy"
          :disabled="!writable || !projectId || !!selected.error"
          @click="process('file')"
          >归入项目</NButton
        >
        <template v-else-if="['task', 'note'].includes(targetKind)"
          ><NButton :disabled="busy || !!selected.error" @click="editing = !editing">{{
            editing ? '返回预览' : targetKind === 'note' ? '继续编辑' : '编辑后保存'
          }}</NButton
          ><NButton
            type="primary"
            :loading="busy"
            :disabled="!writable || !!selected.error"
            @click="process(saveMode)"
            >{{ submitLabel }}</NButton
          ></template
        >
      </template>
    </div>
  </NModal>
</template>
<style scoped>
.recovery-toolbar,
.recovery-footer,
.recovery-error {
  flex-shrink: 0;
}
.recovery-toolbar {
  display: grid;
  grid-template-columns: minmax(180px, 260px) auto;
  justify-content: space-between;
  gap: 12px;
  align-items: center;
  padding-bottom: 16px;
}
.recovery-layout {
  display: grid;
  grid-template-columns: 280px minmax(0, 1fr);
  height: min(60vh, 600px);
  flex: 1 1 auto;
  min-height: 240px;
  border: 1px solid var(--border);
  border-radius: 10px;
  overflow: hidden;
}
.recovery-list {
  min-height: 0;
  overflow-y: auto;
  border-right: 1px solid var(--border);
  padding: 8px;
}
.recovery-item {
  display: flex;
  gap: 10px;
  width: 100%;
  padding: 12px 10px;
  border: 0;
  border-radius: 8px;
  background: transparent;
  color: inherit;
  text-align: left;
  cursor: pointer;
}
.recovery-item.selected {
  background: var(--info-soft);
}
.recovery-item:hover {
  background: var(--surface-subtle);
}
.recovery-item-body {
  display: flex;
  flex-direction: column;
  gap: 5px;
  min-width: 0;
}
.recovery-item-body strong {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.recovery-item-meta,
.recovery-item small {
  color: var(--muted);
  font-size: 12px;
}
.recovery-detail {
  min-width: 0;
  min-height: 0;
  overflow: auto;
  padding: 22px;
}
.recovery-detail-heading {
  margin-bottom: 20px;
}
.recovery-detail-heading h3 {
  margin: 8px 0;
  overflow-wrap: anywhere;
}
.recovery-detail-heading p {
  margin: 6px 0;
  font-size: 13px;
}
.recovery-type {
  font-size: 12px;
  color: var(--muted);
}
.recovery-text {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}
.recovery-field,
.recovery-file-target {
  display: grid;
  gap: 10px;
  margin: 18px 0;
}
.recovery-conflict {
  display: grid;
  gap: 10px;
  padding: 14px;
  background: var(--surface-subtle);
  border-radius: 8px;
  margin-bottom: 18px;
}
.recovery-conflict p {
  margin: 0;
  font-size: 12px;
}
.recovery-conflict details {
  font-size: 13px;
}
.recovery-conflict summary {
  cursor: pointer;
}
.recovery-resources {
  display: grid;
  gap: 12px;
  margin: 18px 0;
}
.recovery-resource {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  overflow-wrap: anywhere;
}
.recovery-resource span {
  min-width: 0;
}
.recovery-preview {
  display: block;
  max-width: 100%;
  max-height: 280px;
  object-fit: contain;
  border-radius: 6px;
}
.recovery-path {
  overflow-wrap: anywhere;
  font-size: 13px;
}
.recovery-directory {
  display: grid;
  gap: 14px;
}
.recovery-new-folder {
  display: flex;
  align-items: center;
  gap: 8px;
}
.recovery-empty {
  padding: 24px 10px;
  color: var(--muted);
  text-align: center;
}
.recovery-error {
  margin: 12px 0 0;
}
.recovery-footer {
  flex-wrap: wrap;
  margin-top: 18px;
}
.recovery-footer-space {
  flex: 1;
}

@media (max-width: 760px) {
  .recovery-layout {
    grid-template-columns: 210px minmax(0, 1fr);
  }
  .recovery-detail {
    padding: 16px;
  }
}
</style>
<style>
.recovery-modal > .n-card__content {
  display: flex;
  flex-direction: column;
  min-height: 0;
  overflow: hidden;
}
.recovery-modal.n-card {
  width: min(1040px, calc(100vw - 48px));
  max-height: calc(100dvh - 48px);
  overflow: visible;
}
</style>

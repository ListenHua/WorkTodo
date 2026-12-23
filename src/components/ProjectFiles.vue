<script setup lang="ts">
import { menuItemProps } from '../shared/menu'
import IconHint from './IconHint.vue'
import { computed, h, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { NButton, NCheckbox, NDropdown, NInput, NModal, NProgress, NSelect } from 'naive-ui'
import type { UnlistenFn } from '@tauri-apps/api/event'
import { emit } from '@tauri-apps/api/event'
import { useAppMessage } from '../composables/useAppMessage'
import { useModalState } from '../composables/useModalState'
import { desktop } from '../services/api'
import { filesApi } from '../services/files'
import { listenFileDrop } from '../services/file-drop'
import { errorMessage } from '../shared/domain'
import { canPreviewFile, formatFileSize, sourceName } from '../shared/files'
import type { FileSource, ProjectFile, ProjectDirectory, ProjectFileEntry } from '../shared/files'
import { useUiStore } from '../stores/ui'
import { useWorkspaceStore } from '../stores/workspace'
import AppIcon from './AppIcon.vue'
import EmptyState from './EmptyState.vue'

const props = defineProps<{ projectId: string }>()
const workspace = useWorkspaceStore()
const ui = useUiStore()
const message = useAppMessage()
const files = ref<ProjectFile[]>([])
const directories = ref<string[]>([])
const currentDirectory = ref('')
const folderModal = ref(false)
const folderName = ref('')
const folderError = ref('')
const creatingFolder = ref(false)
const breadcrumbs = computed(() =>
  currentDirectory.value
    .split('/')
    .filter(Boolean)
    .map((name, index, parts) => ({ name, path: parts.slice(0, index + 1).join('/') })),
)
function openDirectory(path: string) {
  if (busy.value || selecting.value) return
  currentDirectory.value = path
  search.value = ''
  page.value = 1
  selectedIds.value = new Set()
  closeContextMenu()
}
function matchesDirectory(path: string) {
  return (path.includes('/') ? path.slice(0, path.lastIndexOf('/')) : '') === currentDirectory.value
}
function newDirectory() {
  folderName.value = ''
  folderError.value = ''
  folderModal.value = true
}
async function createDirectory() {
  if (creatingFolder.value || !folderName.value.trim()) return
  const projectId = props.projectId
  const bindingId = workspace.status.bindingId ?? null
  creatingFolder.value = true
  folderError.value = ''
  try {
    await filesApi.createDirectory(
      projectId,
      currentDirectory.value,
      folderName.value.trim(),
      bindingId,
    )
    if (
      disposed ||
      projectId !== props.projectId ||
      bindingId !== (workspace.status.bindingId ?? null)
    )
      return
    message.success('文件夹已创建')
    folderModal.value = false
    await refresh()
  } catch (cause) {
    folderError.value = errorMessage(cause)
  } finally {
    creatingFolder.value = false
  }
}
const loading = ref(false)
const error = ref('')
const search = ref('')
const searchQuery = computed(() => search.value.trim().toLocaleLowerCase())
const filter = ref('all')
function resetFilters() {
  search.value = ''
  filter.value = 'all'
}
const page = ref(1)
const pageSize = 50
const dropArea = ref<HTMLElement>()
const fileInput = ref<HTMLInputElement>()
const dragging = ref(false)
const dragDropError = ref('')
const initializingDrop = ref(false)
const picking = ref(false)
const working = ref(false)
const stopped = ref(false)
let disposed = false
let unlisten: UnlistenFn | undefined
const filters = [
  { label: '全部文件', value: 'all' },
  { label: '图片', value: 'image' },
  { label: '文档', value: 'document' },
  { label: '其他', value: 'other' },
]
const visibleFiles = computed(() =>
  files.value.filter(
    (file) =>
      file.status === 'available' &&
      (filter.value === 'all' || file.kind === filter.value) &&
      (!!searchQuery.value || matchesDirectory(file.relativePath)) &&
      file.name.toLocaleLowerCase().includes(searchQuery.value),
  ),
)
const visibleDirectories = computed<ProjectDirectory[]>(() =>
  filter.value !== 'all'
    ? []
    : directories.value
        .filter(
          (path) =>
            (!!searchQuery.value || matchesDirectory(path)) &&
            (path.split('/').pop() || path).toLocaleLowerCase().includes(searchQuery.value),
        )
        .map((path) => ({
          id: `directory:${path}`,
          projectId: props.projectId,
          name: path.split('/').pop() || path,
          relativePath: path,
          kind: 'directory',
          status: 'available',
        })),
)
const visibleEntries = computed<ProjectFileEntry[]>(() => [
  ...visibleDirectories.value,
  ...visibleFiles.value,
])
const pageCount = computed(() => Math.max(1, Math.ceil(visibleEntries.value.length / pageSize)))
const pagedEntries = computed(() =>
  visibleEntries.value.slice((page.value - 1) * pageSize, page.value * pageSize),
)
const pagedFiles = computed(() =>
  pagedEntries.value.filter((entry): entry is ProjectFile => entry.kind !== 'directory'),
)
const selecting = ref(false)
const selectedIds = ref(new Set<string>())
const selectedFiles = computed(() => files.value.filter((file) => selectedIds.value.has(file.id)))
const selectedOnPage = computed(
  () => pagedFiles.value.filter((file) => selectedIds.value.has(file.id)).length,
)
const pageSelected = computed(
  () => !!pagedFiles.value.length && selectedOnPage.value === pagedFiles.value.length,
)
const pageIndeterminate = computed(() => selectedOnPage.value > 0 && !pageSelected.value)
function selectFile(id: string, checked: boolean) {
  if (!selecting.value || busy.value) return
  const next = new Set(selectedIds.value)
  if (checked) next.add(id)
  else next.delete(id)
  selectedIds.value = next
}
function selectPage(checked: boolean) {
  if (!selecting.value || busy.value) return
  const next = new Set(selectedIds.value)
  for (const file of pagedFiles.value) {
    if (checked) next.add(file.id)
    else next.delete(file.id)
  }
  selectedIds.value = next
}
watch(files, (current) => {
  if (!current.length) selecting.value = false
  const ids = new Set(current.map((file) => file.id))
  selectedIds.value = new Set([...selectedIds.value].filter((id) => ids.has(id)))
})
watch([search, filter], () => {
  page.value = 1
  selectedIds.value = new Set()
})
watch(pageCount, (count) => {
  page.value = Math.min(page.value, count)
})

const contextVisible = ref(false)
const contextVersion = ref(0)
const contextFile = ref<ProjectFileEntry>()
let contextRow: HTMLElement | undefined
const contextPosition = ref({ x: 0, y: 0 })
const {
  show: deleteVisible,
  data: deleteTargets,
  open: openDelete,
  close: closeDelete,
  afterLeave: clearDeleteTargets,
} = useModalState<ProjectFile[]>(() => [])
const deleteMode = ref<'single' | 'batch'>('single')
const deleteFailures = ref<{ file: ProjectFile; error: string }[]>([])
const deleteProgress = ref(0)
const deleting = ref(false)
const busy = computed(
  () => working.value || deleting.value || loading.value || creatingFolder.value,
)
const deleteTitle = computed(() => (deleteMode.value === 'batch' ? '批量删除文件' : '删除文件'))
const deleteFile = computed(() => deleteTargets.value[0])
function beginSelection() {
  if (busy.value || !files.value.length) return
  closeContextMenu()
  selecting.value = true
}
function endSelection() {
  if (deleting.value) return
  selecting.value = false
  selectedIds.value = new Set()
}
function requestDelete(targets: ProjectFile[], mode: 'single' | 'batch') {
  if (busy.value || !targets.length) return
  closeContextMenu()
  deleteMode.value = mode
  openDelete([...targets])
  deleteFailures.value = []
  deleteProgress.value = 0
}
function dismissDelete() {
  if (deleting.value) return
  closeDelete()
}
function afterDeleteLeave() {
  if (deleteVisible.value) return
  clearDeleteTargets()
  deleteFailures.value = []
  deleteProgress.value = 0
}
const menuIcon = (name: string) => () => h(AppIcon, { name, size: 18 })
const contextOptions = computed(() => {
  const file = contextFile.value
  if (file?.kind === 'directory')
    return [
      { label: '打开文件夹所在位置', key: 'reveal', icon: menuIcon('folder'), disabled: !desktop },
    ]
  const unavailable = !file || file.status === 'missing'
  return [
    {
      label: '打开',
      key: 'open',
      icon: menuIcon('external'),
      disabled: !desktop || unavailable || file?.kind === 'other',
    },
    {
      label: '打开文件所在位置',
      key: 'reveal',
      icon: menuIcon('folder'),
      disabled: !desktop || unavailable,
    },
    ...(file && canPreviewFile(file)
      ? [{ label: '预览', key: 'preview', icon: menuIcon('eye') }]
      : []),
    { type: 'divider', key: 'divider' },
    {
      label: '删除',
      key: 'delete',
      icon: menuIcon('delete'),
      disabled: !file || busy.value,
    },
  ]
})
async function showContextMenu(event: MouseEvent | KeyboardEvent, file: ProjectFileEntry) {
  if (deleting.value) return
  event.preventDefault()
  event.stopPropagation()
  const row = event.currentTarget as HTMLElement
  contextRow = row
  row.focus({ preventScroll: true })
  const rect = row.getBoundingClientRect()
  contextVisible.value = false
  // Recreate the manual popup so an earlier closing transition cannot consume
  // the mouse release that belongs to this new context-menu request.
  contextVersion.value++
  contextFile.value = file
  contextPosition.value =
    event instanceof MouseEvent && event.button === 2
      ? { x: event.clientX, y: event.clientY }
      : { x: rect.left + 24, y: rect.top + rect.height / 2 }
  await nextTick()
  if (!disposed) contextVisible.value = true
}
function selectContextAction(key: string) {
  const file = contextFile.value
  contextVisible.value = false
  if (!file) return
  if (file.kind === 'directory') {
    if (key === 'reveal') void revealDirectory(file)
    return
  }
  if (key === 'open') void open(file)
  if (key === 'reveal') void open(file, true)
  if (key === 'preview') void preview(file)
  if (key === 'delete') requestDelete([file], 'single')
}
async function confirmDelete() {
  if (!deleteVisible.value || !deleteTargets.value.length || busy.value) return
  const targets = [...deleteTargets.value]
  const removed = new Set<string>()
  const failures: { file: ProjectFile; error: string }[] = []
  let recycled = 0
  deleting.value = true
  deleteProgress.value = 0
  deleteFailures.value = []
  error.value = ''
  try {
    for (const file of targets) {
      if (disposed) break
      try {
        const result = await filesApi.remove(file.projectId, file.id)
        removed.add(file.id)
        if (result === 'recycled') recycled++
      } catch (cause) {
        failures.push({ file, error: errorMessage(cause) })
      }
      deleteProgress.value++
    }
    if (removed.size && desktop) void emit('workspace-changed')
    if (disposed) return
    files.value = files.value.filter((file) => !removed.has(file.id))
    if (previewFile.value && removed.has(previewFile.value.id)) previewVisible.value = false
    if (failures.length) {
      deleteTargets.value = failures.map(({ file }) => file)
      deleteFailures.value = failures
    } else closeDelete()
    if (deleteMode.value === 'batch' && !failures.length) {
      selecting.value = false
      selectedIds.value = new Set()
    }
    if (removed.size) {
      message.success(
        deleteMode.value === 'batch'
          ? `已删除 ${removed.size} 个文件`
          : recycled
            ? '文件已移到存储目录的 _回收站'
            : '文件记录已删除',
      )
    }
    if (failures.length) {
      message.error(
        deleteMode.value === 'batch'
          ? `${failures.length} 个文件删除失败，请重试`
          : failures[0]!.error,
      )
    }
  } finally {
    deleting.value = false
    if (!disposed && jobs.value.some((job) => job.status === 'queued')) void processQueue()
  }
}
function closeContextMenu() {
  contextVisible.value = false
}
function onContextScroll(event: Event) {
  const target = event.target
  if (
    target === document ||
    (target instanceof Element && contextRow && target.contains(contextRow))
  )
    closeContextMenu()
}
watch([search, filter, page], closeContextMenu)

interface ImportJob {
  directory: string
  id: string
  source: FileSource
  name: string
  status: 'queued' | 'copying' | 'done' | 'error' | 'canceled'
  percent: number
  error: string
}
const jobs = ref<ImportJob[]>([])
const pendingJobs = computed(() =>
  jobs.value.filter((job) => job.status === 'queued' || job.status === 'copying'),
)
const activeJob = computed(() => jobs.value.find((job) => job.status === 'copying'))
const previewVisible = ref(false)
const previewFile = ref<ProjectFile>()
const previewUrl = ref('')
const previewLoading = ref(false)
const previewError = ref('')
let previewRequest = 0

async function refresh(scan = true) {
  if (disposed) return
  loading.value = true
  error.value = ''
  try {
    // Show the saved index even if the following scan cannot access the folder.
    const cached = await filesApi.list(props.projectId)
    if (!disposed) files.value = cached
    if (scan) {
      const latest = await filesApi.scan(props.projectId)
      if (!disposed) files.value = latest
    }
    const folders = await filesApi.directories(props.projectId)
    if (!disposed) {
      directories.value = folders
      if (currentDirectory.value && !folders.includes(currentDirectory.value))
        currentDirectory.value = ''
    }
  } catch (cause) {
    if (!disposed) error.value = errorMessage(cause)
  } finally {
    if (!disposed) loading.value = false
  }
}
async function choose() {
  if (!desktop) {
    fileInput.value?.click()
    return
  }
  picking.value = true
  try {
    const paths = await filesApi.pick()
    if (!disposed) enqueue(paths.map((path) => ({ kind: 'native', path })))
  } catch (cause) {
    error.value = errorMessage(cause)
  } finally {
    picking.value = false
  }
}
function selected(event: Event) {
  const input = event.target as HTMLInputElement
  enqueue([...(input.files || [])].map((file) => ({ kind: 'browser', file })))
  input.value = ''
}
function enqueue(sources: FileSource[]) {
  if (disposed || !sources.length) return
  jobs.value.push(
    ...sources.map((source): ImportJob => ({
      id: crypto.randomUUID(),
      directory: currentDirectory.value,
      source,
      name: sourceName(source),
      status: 'queued',
      percent: 0,
      error: '',
    })),
  )
  void processQueue()
}
async function processQueue() {
  if (working.value || deleting.value || disposed) return
  working.value = true
  stopped.value = false
  let imported = 0
  const attempted: ImportJob[] = []
  try {
    let job: ImportJob | undefined
    while (
      !stopped.value &&
      !disposed &&
      (job = jobs.value.find((entry) => entry.status === 'queued'))
    ) {
      const current = job
      attempted.push(current)
      current.status = 'copying'
      let cancelSent = false
      try {
        await filesApi.importFile(
          props.projectId,
          current.source,
          current.id,
          ({ copied, total }) => {
            current.percent = total ? Math.min(100, Math.round((copied / total) * 100)) : 0
            // The first progress event also confirms that native cancellation is registered.
            if ((stopped.value || disposed) && !cancelSent) {
              cancelSent = true
              void filesApi.cancel(current.id).catch(() => {})
            }
          },
          current.directory,
        )
        current.status = 'done'
        current.percent = 100
        imported++
      } catch (cause) {
        const canceled =
          typeof cause === 'object' &&
          cause !== null &&
          'code' in cause &&
          cause.code === 'IMPORT_CANCELED'
        current.status = canceled ? 'canceled' : 'error'
        current.error = canceled ? '' : errorMessage(cause)
      }
    }
    for (const entry of jobs.value)
      if (entry.status === 'queued') {
        entry.status = 'canceled'
        attempted.push(entry)
      }
    if (!disposed) {
      if (imported) message.success(`已添加 ${imported} 个文件`)
      const failed = attempted.filter((job) => job.status === 'error' || job.status === 'canceled')
      if (failed.length) {
        const notify = failed.some((job) => job.status === 'error') ? message.error : message.info
        const notice = notify(
          () =>
            h('div', { class: 'file-import-notice' }, [
              h('strong', `${failed.length} 个文件未添加`),
              ...failed
                .slice(0, 3)
                .map((job) => h('div', [h('span', job.name), h('p', job.error || '已取消')])),
              h(
                NButton,
                {
                  text: true,
                  size: 'small',
                  disabled: working.value || deleting.value,
                  onClick: () => {
                    if (working.value || deleting.value) return
                    notice.destroy()
                    if (disposed) return
                    for (const job of failed) {
                      job.id = crypto.randomUUID()
                      job.status = 'queued'
                      job.error = ''
                      job.percent = 0
                    }
                    void processQueue()
                  },
                },
                () => '重试',
              ),
            ]),
          { duration: 0, closable: true },
        )
      }
      jobs.value = jobs.value.filter((job) => job.status === 'error' || job.status === 'canceled')
      await refresh(false)
      await workspace.refresh()
    }
  } finally {
    working.value = false
    if (!disposed && jobs.value.some((job) => job.status === 'queued')) void processQueue()
  }
}
async function cancel() {
  stopped.value = true
  const current = activeJob.value
  if (current) {
    try {
      await filesApi.cancel(current.id)
    } catch (cause) {
      if (!disposed) error.value = errorMessage(cause)
    }
  }
}
function browserDrag(event: DragEvent) {
  if (!desktop && event.dataTransfer?.types.includes('Files')) dragging.value = true
}
function browserDrop(event: DragEvent) {
  dragging.value = false
  if (!desktop)
    enqueue([...(event.dataTransfer?.files || [])].map((file) => ({ kind: 'browser', file })))
}
function clearPreviewUrl() {
  if (previewUrl.value) URL.revokeObjectURL(previewUrl.value)
  previewUrl.value = ''
}
watch(previewVisible, (show) => {
  if (!show) previewRequest++
})
function afterPreviewLeave() {
  if (previewVisible.value) return
  clearPreviewUrl()
  previewFile.value = undefined
  previewLoading.value = false
  previewError.value = ''
}
async function preview(file: ProjectFile) {
  const request = ++previewRequest
  clearPreviewUrl()
  previewFile.value = file
  previewVisible.value = true
  previewLoading.value = true
  previewError.value = ''
  try {
    const blob = await filesApi.preview(props.projectId, file)
    if (!disposed && previewVisible.value && request === previewRequest)
      previewUrl.value = URL.createObjectURL(blob)
  } catch (cause) {
    if (!disposed && previewVisible.value && request === previewRequest)
      previewError.value = errorMessage(cause)
  } finally {
    if (request === previewRequest && previewVisible.value) previewLoading.value = false
  }
}
async function revealDirectory(directory: ProjectDirectory) {
  try {
    await filesApi.revealDirectory(directory.projectId, directory.relativePath)
  } catch (cause) {
    if (!disposed) error.value = errorMessage(cause)
  }
}
async function open(file: ProjectFile, reveal = false) {
  try {
    await filesApi.open(props.projectId, file.id, reveal)
  } catch (cause) {
    error.value = errorMessage(cause)
  }
}
function modifiedAt(value: string) {
  return new Date(value).toLocaleString('zh-CN', {
    year: 'numeric',
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
  })
}
function refreshOnFocus() {
  if (!busy.value) void refresh()
}
async function initializeFileDrop() {
  if (!desktop || disposed || initializingDrop.value || unlisten) return
  initializingDrop.value = true
  try {
    const stop = await listenFileDrop((payload) => {
      if (disposed) return
      if (ui.noteDialog || payload.type === 'leave') {
        dragging.value = false
        return
      }
      const area = dropArea.value?.getBoundingClientRect()
      const x = payload.position.x / window.devicePixelRatio
      const y = payload.position.y / window.devicePixelRatio
      const inside =
        !!area && x >= area.left && x <= area.right && y >= area.top && y <= area.bottom
      dragging.value = inside
      if (payload.type === 'drop') {
        dragging.value = false
        if (inside) enqueue(payload.paths.map((path) => ({ kind: 'native', path })))
      }
    })
    if (disposed) stop()
    else {
      unlisten = stop
      dragDropError.value = ''
    }
  } catch (cause) {
    console.error('[WorkTodo] 项目文件拖拽初始化失败', cause)
    if (!disposed) {
      dragging.value = false
      dragDropError.value = errorMessage(cause)
    }
  } finally {
    if (!disposed) initializingDrop.value = false
  }
}
onMounted(() => {
  void refresh()
  window.addEventListener('focus', refreshOnFocus)
  window.addEventListener('scroll', onContextScroll, true)
  window.addEventListener('resize', closeContextMenu)
  window.addEventListener('blur', closeContextMenu)
  void initializeFileDrop()
})
onBeforeUnmount(() => {
  disposed = true
  window.removeEventListener('focus', refreshOnFocus)
  window.removeEventListener('scroll', onContextScroll, true)
  window.removeEventListener('resize', closeContextMenu)
  window.removeEventListener('blur', closeContextMenu)
  void cancel()
  unlisten?.()
  previewRequest++
  clearPreviewUrl()
})
</script>

<template>
  <section
    ref="dropArea"
    class="panel project-files"
    :class="{ 'files-dragging': dragging }"
    aria-label="项目文件"
    @dragover.prevent="browserDrag"
    @dragleave.self="dragging = false"
    @drop.prevent.stop="browserDrop"
  >
    <div class="files-toolbar">
      <div class="file-filters">
        <NInput
          v-model:value="search"
          placeholder="搜索整个项目目录…"
          aria-label="搜索整个项目目录的文件"
          :disabled="deleting"
          clearable
          class="file-search"
        >
          <template #prefix><AppIcon name="search" :size="16" /></template>
          <template #clear-icon><AppIcon name="clear" :size="16" /></template>
        </NInput>
        <NSelect
          v-model:value="filter"
          :disabled="deleting"
          :options="filters"
          aria-label="文件类型"
          class="file-filter"
        >
          <template #arrow><AppIcon name="down" :size="16" /></template>
        </NSelect>
      </div>
      <div class="file-actions">
        <div
          class="file-action-group"
          :class="{ 'is-hidden': selecting }"
          :inert="selecting"
          :aria-hidden="selecting || undefined"
          role="group"
          aria-label="文件操作"
        >
          <IconHint text="刷新" :disabled="selecting">
            <NButton
              quaternary
              circle
              aria-label="刷新"
              :disabled="busy"
              :loading="loading"
              @click="refresh()"
            >
              <template #icon><AppIcon name="refresh" :size="19" /></template>
            </NButton>
          </IconHint>
          <IconHint text="批量删除" :disabled="selecting">
            <NButton
              quaternary
              circle
              type="error"
              aria-label="批量删除"
              :disabled="busy || !files.length || !!workspace.status.readOnly"
              @click="beginSelection"
              ><AppIcon name="delete" :size="19" />
            </NButton>
          </IconHint>
          <IconHint text="新建文件夹" :disabled="selecting">
            <NButton
              quaternary
              circle
              aria-label="新建文件夹"
              :disabled="busy || !!workspace.status.readOnly"
              @click="newDirectory"
              ><AppIcon name="new-folder-line" :size="19" />
            </NButton>
          </IconHint>
          <IconHint text="添加文件" :disabled="selecting">
            <NButton
              quaternary
              circle
              aria-label="添加文件"
              :disabled="loading || deleting || creatingFolder || !!workspace.status.readOnly"
              :loading="picking"
              @click="choose"
            >
              <template #icon><AppIcon name="file-new-line" :size="19" /></template>
            </NButton>
          </IconHint>
        </div>
        <div
          class="file-action-group"
          :class="{ 'is-hidden': !selecting }"
          :inert="!selecting"
          :aria-hidden="!selecting || undefined"
          role="group"
          aria-label="文件批量删除"
        >
          <NCheckbox
            :checked="pageSelected"
            :indeterminate="pageIndeterminate"
            :disabled="busy || !pagedFiles.length"
            aria-label="全选当前页"
            @update:checked="selectPage"
            >全选当前页</NCheckbox
          >
          <span class="file-selection-count" role="status" aria-label="已选文件数量"
            >已选 {{ selectedFiles.length }} 项</span
          >
          <NButton
            type="error"
            secondary
            :disabled="busy || !selectedFiles.length || !!workspace.status.readOnly"
            @click="requestDelete(selectedFiles, 'batch')"
            ><AppIcon name="delete" :size="17" />删除所选</NButton
          >
          <NButton :disabled="deleting" aria-label="取消批量删除" @click="endSelection"
            >取消</NButton
          >
        </div>
      </div>
    </div>
    <input
      ref="fileInput"
      type="file"
      multiple
      hidden
      aria-label="选择项目文件"
      @change="selected"
    />
    <p v-if="error" class="form-error files-error" role="alert">{{ error }}</p>
    <div v-if="dragDropError" class="file-drop-warning" role="alert">
      <div class="file-drop-warning-heading">
        <span>拖入文件未启用，可重试或通过“添加文件”导入。</span>
        <NButton
          size="small"
          :loading="initializingDrop"
          :disabled="initializingDrop"
          @click="initializeFileDrop"
          >重试拖入</NButton
        >
      </div>
      <details>
        <summary>查看错误详情</summary>
        <pre>{{ dragDropError }}</pre>
      </details>
    </div>
    <p v-if="workspace.status.pendingOperations" class="form-error files-error">
      有未完成的文件操作，请检查项目目录；未完成的副本不会进入文件列表。
    </p>
    <div v-if="working && pendingJobs.length" class="import-queue" aria-label="文件添加进度">
      <div class="import-queue-heading">
        <span>正在添加</span
        ><NButton size="small" :disabled="stopped" @click="cancel">取消添加</NButton>
      </div>
      <div v-for="job in pendingJobs" :key="job.id" class="import-job">
        <div class="import-job-line">
          <span class="import-job-name">{{ job.name }}</span><span>{{
            job.status === 'queued' ? '等待中' : `${job.percent}%`
          }}</span>
        </div>
        <NProgress
          v-if="job.status === 'copying'"
          type="line"
          :percentage="job.percent"
          :show-indicator="false"
        />
      </div>
    </div>
    <nav class="file-breadcrumbs" aria-label="文件路径">
      <button type="button" :disabled="busy || selecting" @click="openDirectory('')">
        全部文件
      </button>
      <template v-for="crumb in breadcrumbs" :key="crumb.path">
        <span>/</span>
        <button
          type="button"
          :disabled="busy || selecting"
          :aria-current="crumb.path === currentDirectory ? 'location' : undefined"
          @click="openDirectory(crumb.path)"
        >
          {{ crumb.name }}
        </button>
      </template>
    </nav>
    <EmptyState
      v-if="
        !visibleFiles.length &&
        !visibleDirectories.length &&
        !loading &&
        !error &&
        !search.trim() &&
        filter === 'all'
      "
      class="file-drop-empty"
      kind="files"
      title="暂无文件"
      action-label="点击添加"
      :disabled="picking || working || deleting || !!workspace.status.readOnly"
      @action="choose"
    />
    <template v-else-if="visibleEntries.length">
      <div class="file-list" role="list" aria-label="文件列表">
        <article
          v-for="file in pagedEntries"
          :key="file.id"
          class="file-row"
          :class="{
            'file-missing': file.status === 'missing',
            'file-selected': selectedIds.has(file.id),
            'file-directory-row': file.kind === 'directory' && !busy && !selecting,
          }"
          role="listitem"
          tabindex="0"
          aria-haspopup="menu"
          :aria-label="file.name"
          @click="file.kind === 'directory' && openDirectory(file.relativePath)"
          @keydown.enter.self.prevent="
            file.kind === 'directory' && openDirectory(file.relativePath)
          "
          @contextmenu="showContextMenu($event, file)"
          @keydown.shift.f10.prevent.stop="showContextMenu($event, file)"
          @keydown="$event.code === 'ContextMenu' && showContextMenu($event, file)"
        >
          <NCheckbox
            v-if="selecting && file.kind !== 'directory'"
            class="file-checkbox"
            :checked="selectedIds.has(file.id)"
            :disabled="busy"
            :aria-label="`选择 ${file.name}`"
            @update:checked="(checked) => selectFile(file.id, checked)"
            @click.stop
            @keydown.stop
          />
          <span v-else-if="selecting" class="file-checkbox-placeholder" aria-hidden="true" />
          <span class="file-type-icon"
            ><AppIcon
              :name="
                file.kind === 'directory' ? 'folder' : file.kind === 'image' ? 'image' : 'file'
              "
              :size="25"
          /></span>
          <div class="file-info">
            <button
              v-if="file.kind === 'directory'"
              class="file-name"
              :title="file.relativePath"
              :disabled="busy || selecting"
              :aria-label="`打开文件夹 ${file.name}`"
              @click.stop="openDirectory(file.relativePath)"
            >
              {{ file.name }}
            </button>
            <button
              v-else-if="canPreviewFile(file)"
              class="file-name"
              :title="file.relativePath"
              @click="preview(file)"
            >
              {{ file.name }}
            </button>
            <span v-else class="file-name" :title="file.relativePath">{{ file.name }}</span>
            <p class="file-meta">
              <span v-if="file.kind === 'directory'">文件夹</span>
              <template v-else>
                <span>{{ formatFileSize(file.size) }}</span><span>{{
                  modifiedAt(file.modifiedAt)
                }}</span>
              </template>
              <span v-if="file.relativePath !== file.name">{{ file.relativePath }}</span>
            </p>
          </div>
          <span v-if="file.status === 'missing'" class="file-missing-label">文件缺失</span>
          <div v-else-if="file.kind === 'directory'" class="file-row-actions">
            <button
              v-if="desktop"
              class="icon-button"
              :aria-label="`打开文件夹所在位置 ${file.name}`"
              @click.stop="revealDirectory(file)"
            >
              <AppIcon name="folder" :size="18" />
            </button>
          </div>
          <div v-else class="file-row-actions">
            <IconHint text="预览" v-if="canPreviewFile(file)"
              ><button class="icon-button" :aria-label="`预览 ${file.name}`" @click="preview(file)">
                <AppIcon name="eye" :size="18" /></button
            ></IconHint>
            <template v-if="desktop">
              <IconHint text="使用系统程序打开" v-if="file.kind !== 'other'"
                ><button class="icon-button" :aria-label="`打开 ${file.name}`" @click="open(file)">
                  <AppIcon name="external" :size="18" /></button
              ></IconHint>
              <IconHint text="在文件夹中显示"
                ><button
                  class="icon-button"
                  :aria-label="`定位 ${file.name}`"
                  @click="open(file, true)"
                >
                  <AppIcon name="folder" :size="18" /></button
              ></IconHint>
            </template>
          </div>
        </article>
      </div>
      <div v-if="pageCount > 1" class="files-pagination">
        <div class="file-pagination-actions">
          <NButton size="small" :disabled="deleting || page === 1" @click="page--">上一页</NButton>
          <span class="file-meta">{{ page }} / {{ pageCount }}</span>
          <NButton size="small" :disabled="deleting || page === pageCount" @click="page++"
            >下一页</NButton
          >
        </div>
      </div>
    </template>
    <EmptyState
      v-else-if="
        !visibleDirectories.length && !loading && !error && (search.trim() || filter !== 'all')
      "
      kind="search"
      title="没有找到匹配的文件"
      action-label="点击清除筛选"
      @action="resetFilters"
    />
    <p v-if="dragging" class="file-drop-overlay">
      <AppIcon name="upload" :size="30" />松开即可添加
    </p>
  </section>
  <NModal
    v-model:show="folderModal"
    preset="card"
    title="新建文件夹"
    style="width: min(420px, calc(100vw - 32px))"
    :mask-closable="!creatingFolder"
    :closable="!creatingFolder"
    :close-on-esc="!creatingFolder"
  >
    <form @submit.prevent="createDirectory">
      <label for="new-folder-name">文件夹名称</label>
      <NInput
        id="new-folder-name"
        v-model:value="folderName"
        :disabled="creatingFolder"
        placeholder="输入文件夹名称"
        autofocus
        maxlength="255"
        style="margin-top: 8px"
      />
      <p v-if="folderError" class="form-error" role="alert">{{ folderError }}</p>
      <div class="dialog-footer">
        <NButton :disabled="creatingFolder" @click="folderModal = false">取消</NButton
        ><NButton
          type="primary"
          attr-type="submit"
          :loading="creatingFolder"
          :disabled="!folderName.trim()"
          >创建文件夹</NButton
        >
      </div>
    </form>
  </NModal>
  <NDropdown
    :key="contextVersion"
    trigger="manual"
    :show="contextVisible"
    :x="contextPosition.x"
    :y="contextPosition.y"
    :options="contextOptions"
    :menu-props="() => ({ role: 'menu', 'aria-label': '文件操作' })"
    :node-props="menuItemProps"
    placement="bottom-start"
    @select="selectContextAction"
    @clickoutside="closeContextMenu"
    @update:show="contextVisible = $event"
  />
  <NModal
    :show="deleteVisible"
    @after-leave="afterDeleteLeave"
    preset="dialog"
    :title="deleteTitle"
    :aria-label="deleteTitle"
    :show-icon="false"
    :closable="false"
    :mask-closable="!deleting"
    :close-on-esc="!deleting"
    @update:show="
      (show) => {
        if (!show) dismissDelete()
      }
    "
  >
    <p v-if="deleteMode === 'batch'">
      删除选中的 {{ deleteTargets.length }} 个文件及其待办附件关联？{{
        desktop ? '实际文件将移到存储目录的 _回收站，缺失文件仅清理记录。' : ''
      }}
    </p>
    <ul
      v-if="deleteMode === 'batch' && !deleteFailures.length"
      class="file-delete-list"
      aria-label="待删除文件"
    >
      <li v-for="file in deleteTargets" :key="file.id">
        {{ file.name }}{{ file.status === 'missing' ? '（文件缺失）' : '' }}
      </li>
    </ul>
    <p v-if="deleteMode === 'single'">
      {{
        desktop
          ? deleteFile?.status === 'missing'
            ? `删除“${deleteFile.name}”的缺失记录及所有待办附件关联？如果文件已重新出现，将移到存储目录的 _回收站。`
            : `将“${deleteFile?.name}”移到存储目录的 _回收站，并解除所有待办附件关联。可在文件管理器中找回，项目目录之外的原文件不受影响。`
          : `删除“${deleteFile?.name}”及其待办附件关联？`
      }}
    </p>
    <ul
      v-if="deleteFailures.length"
      class="file-delete-list form-error"
      aria-label="删除失败的文件"
    >
      <li v-for="failure in deleteFailures" :key="failure.file.id">
        {{ failure.file.name }}：{{ failure.error }}
      </li>
    </ul>
    <p v-if="deleting && deleteMode === 'batch'" class="muted" role="status">
      已处理 {{ deleteProgress }} / {{ deleteTargets.length }} 项
    </p>
    <template #action>
      <div class="dialog-footer">
        <NButton :disabled="deleting" @click="dismissDelete">取消</NButton>
        <NButton
          type="error"
          :loading="deleting"
          :disabled="working || loading"
          @click="confirmDelete"
          >{{ deleteMode === 'batch' && deleteFailures.length ? '重试删除' : '删除' }}</NButton
        >
      </div>
    </template>
  </NModal>
  <NModal
    v-model:show="previewVisible"
    @after-leave="afterPreviewLeave"
    preset="card"
    :title="previewFile?.name"
    :bordered="false"
    :closable="false"
    class="image-preview-modal"
    aria-label="图片预览"
  >
    <template #header-extra
      ><button class="icon-button" aria-label="关闭图片预览" @click="previewVisible = false">
        <AppIcon name="close" :size="20" /></button
    ></template>
    <div class="image-preview-body">
      <p v-if="previewLoading" role="status">正在加载…</p>
      <p v-else-if="previewError" class="form-error" role="alert">{{ previewError }}</p>
      <img
        v-else-if="previewUrl"
        :src="previewUrl"
        :alt="previewFile?.name"
        @error="previewError = '图片无法解码，请使用系统程序打开'"
      />
    </div>
  </NModal>
</template>

<style scoped>
.file-drop-warning {
  margin-bottom: 16px;
  padding: 12px;
  border-radius: 8px;
  color: var(--warning-text);
  background: var(--warning-soft);
  font-size: 12px;
}
.file-drop-warning-heading {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 12px;
}
.file-drop-warning details {
  margin-top: 8px;
}
.file-drop-warning summary {
  cursor: pointer;
}
.file-drop-warning pre {
  margin: 8px 0 0;
  font: inherit;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

.file-breadcrumbs {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
  margin: 16px 0;
  color: var(--muted);
}
.file-breadcrumbs button {
  border: 0;
  background: transparent;
  color: var(--text);
  padding: 4px 0;
}
.file-directory-row {
  cursor: pointer;
}
.file-checkbox-placeholder {
  flex: 0 0 16px;
  width: 16px;
  height: 16px;
}
</style>

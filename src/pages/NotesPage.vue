<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { noteSummary, attachmentCounts } from '../shared/markdown'
import { menuItemProps } from '../shared/menu'
import { NButton, NDropdown, NModal, NSelect, NSkeleton } from 'naive-ui'
import { useWorkspaceStore } from '../stores/workspace'
import { useUiStore } from '../stores/ui'
import { useAppMessage } from '../composables/useAppMessage'
import { useModalState } from '../composables/useModalState'
import { errorMessage } from '../shared/domain'
import type { WorkNote } from '../shared/types'
import AppIcon from '../components/AppIcon.vue'
import EmptyState from '../components/EmptyState.vue'

const props = defineProps<{ projectId?: string }>()
const workspace = useWorkspaceStore()
const ui = useUiStore()
const message = useAppMessage()
const projectFilter = ref('')
const canWrite = computed(() => workspace.status.available && !workspace.status.readOnly)
const projectOptions = computed(() => [
  { label: '全部项目', value: '' },
  { label: '无所属项目', value: 'none' },
  ...workspace.orderedProjects.map((project) => ({ label: project.name, value: project.id })),
])
const filtered = computed(() => {
  const query = ui.search.trim().toLocaleLowerCase()
  const project = props.projectId || projectFilter.value
  return workspace.activeNotes.filter(
    (note) =>
      (!project || (project === 'none' ? !note.projectId : note.projectId === project)) &&
      `${note.title} ${note.content}`.toLocaleLowerCase().includes(query),
  )
})
const cards = computed(() =>
  filtered.value.map((note) => ({
    note,
    summary: noteSummary(note),
    counts: attachmentCounts(note),
  })),
)
const hasFilters = computed(() => !!ui.search.trim() || (!props.projectId && !!projectFilter.value))
const {
  show: showDelete,
  data: deleteTarget,
  open: openDelete,
  close: closeDelete,
  afterLeave,
} = useModalState<WorkNote | null>(() => null)
const deleting = ref(false)
let deleteBinding: string | null = null
function action(note: WorkNote, key: string) {
  if (
    !canWrite.value ||
    deleting.value ||
    !workspace.activeNotes.some((item) => item.id === note.id)
  )
    return
  if (key === 'edit') ui.editNote(note)
  if (key === 'delete') {
    deleteBinding = workspace.status.bindingId || null
    openDelete(note)
  }
}
async function remove() {
  if (!deleteTarget.value || deleting.value || !canWrite.value) return
  deleting.value = true
  try {
    await workspace.deleteNote(deleteTarget.value.id, deleteBinding)
    closeDelete()
    message.success('笔记已移至回收站')
  } catch (cause) {
    message.error(errorMessage(cause))
  } finally {
    deleting.value = false
  }
}
const route = useRoute()
const contextVisible = ref(false)
const contextVersion = ref(0)
const contextPosition = ref({ x: 0, y: 0 })
const contextNoteId = ref('')
const noteActions = computed(() => [
  { label: '编辑笔记', key: 'edit', disabled: !canWrite.value || deleting.value },
  { label: '删除笔记', key: 'delete', disabled: !canWrite.value || deleting.value },
])
let contextTrigger: HTMLElement | null = null
let contextBinding: string | null = null
let mounted = true
function closeContextMenu() {
  contextVisible.value = false
  contextVersion.value++
}
async function showContextMenu(event: MouseEvent | KeyboardEvent, note: WorkNote) {
  event.preventDefault()
  event.stopPropagation()
  closeContextMenu()
  if (deleting.value) return
  contextNoteId.value = note.id
  contextBinding = workspace.status.bindingId || null
  const card = event.currentTarget as HTMLElement
  contextTrigger = (event.target as HTMLElement).closest<HTMLElement>('button') ?? card
  const bounds = contextTrigger.getBoundingClientRect()
  contextPosition.value =
    event instanceof MouseEvent && event.button === 2
      ? { x: event.clientX, y: event.clientY }
      : { x: bounds.left, y: bounds.bottom }
  const version = contextVersion.value
  await nextTick()
  if (mounted && version === contextVersion.value) contextVisible.value = true
}
function selectContextAction(key: string) {
  const note = filtered.value.find((item) => item.id === contextNoteId.value)
  closeContextMenu()
  if (note && contextBinding === (workspace.status.bindingId || null)) action(note, key)
}
function contextKeydown(event: KeyboardEvent) {
  if (event.key !== 'Escape' || !contextVisible.value) return
  event.preventDefault()
  event.stopImmediatePropagation()
  closeContextMenu()
  contextTrigger?.focus({ preventScroll: true })
}
function closeContextMenuOnScroll() {
  if (contextVisible.value) closeContextMenu()
}
watch(
  [
    () => route.fullPath,
    () => ui.noteDialog,
    () => workspace.status.bindingId,
    filtered,
    showDelete,
  ],
  closeContextMenu,
)
onMounted(() => {
  document.addEventListener('contextmenu', closeContextMenu, true)
  document.addEventListener('scroll', closeContextMenuOnScroll, true)
  document.addEventListener('keydown', contextKeydown, true)
  window.addEventListener('resize', closeContextMenu)
  window.addEventListener('blur', closeContextMenu)
})
onBeforeUnmount(() => {
  mounted = false
  closeContextMenu()
  document.removeEventListener('contextmenu', closeContextMenu, true)
  document.removeEventListener('scroll', closeContextMenuOnScroll, true)
  document.removeEventListener('keydown', contextKeydown, true)
  window.removeEventListener('resize', closeContextMenu)
  window.removeEventListener('blur', closeContextMenu)
})
function emptyAction() {
  if (hasFilters.value) {
    ui.search = ''
    projectFilter.value = ''
  } else ui.newNote(props.projectId || null)
}
</script>
<template>
  <section class="notes-page panel" aria-label="笔记">
    <div class="list-toolbar notes-toolbar">
      <NSelect
        v-if="!projectId"
        v-model:value="projectFilter"
        filterable
        :options="projectOptions"
        class="notes-project-filter"
        :input-props="{ 'aria-label': '笔记项目筛选' }"
      >
        <template #arrow><AppIcon name="down" :size="16" /></template>
      </NSelect>
      <NButton type="primary" :disabled="!canWrite" @click="ui.newNote(projectId || null)"
        ><template #icon><AppIcon name="plus" :size="18" /></template>新建笔记</NButton
      >
    </div>
    <div
      v-if="workspace.loading && !workspace.activeNotes.length"
      class="list-skeleton"
      aria-label="正在加载笔记"
    >
      <NSkeleton v-for="n in 3" :key="n" text :height="80" />
    </div>
    <div v-else-if="filtered.length" class="notes-grid">
      <article
        v-for="{ note, summary, counts } in cards"
        :key="note.id"
        class="note-card"
        :data-note-id="note.id"
        @click="ui.viewNote(note)"
        :aria-label="`笔记 ${note.title}`"
        @contextmenu="showContextMenu($event, note)"
        @keydown.shift.f10="showContextMenu($event, note)"
        @keydown.context-menu="showContextMenu($event, note)"
      >
        <div class="note-card-heading">
          <button
            type="button"
            class="text-button note-title"
            :aria-label="`查看笔记 ${note.title}`"
            @click.stop="ui.viewNote(note)"
          >
            {{ note.title }}
          </button>
          <button
            type="button"
            class="icon-button"
            :aria-label="`更多操作 ${note.title}`"
            :disabled="!canWrite || deleting"
            @click.stop="showContextMenu($event, note)"
          >
            <AppIcon name="more" :size="20" />
          </button>
        </div>
        <div v-if="summary" class="note-content">{{ summary }}</div>
        <div v-if="counts.length" class="note-counts muted">
          <span v-for="item in counts" :key="item.kind" :aria-label="`${item.label} ${item.count}`"
            ><AppIcon :name="item.kind === 'file' ? 'attachment' : item.kind" :size="15" />{{
              item.count
            }}</span
          >
        </div>
        <div class="note-metadata muted">
          <span v-if="note.projectId"
            ><AppIcon name="folder" :size="14" /><span>{{
              workspace.projects.find((p) => p.id === note.projectId)?.name
            }}</span></span
          ><time :datetime="note.updatedAt">{{
            new Date(note.updatedAt).toLocaleString('zh-CN')
          }}</time>
        </div>
      </article>
    </div>
    <EmptyState
      v-else
      :kind="hasFilters ? 'search' : 'tasks'"
      :title="hasFilters ? '没有匹配的笔记' : '暂无笔记'"
      :action-label="hasFilters ? '点击清除筛选' : '点击新增'"
      :disabled="!hasFilters && !canWrite"
      @action="emptyAction"
    />
    <NDropdown
      :key="contextVersion"
      trigger="manual"
      :show="contextVisible"
      :x="contextPosition.x"
      :y="contextPosition.y"
      :options="noteActions"
      :node-props="menuItemProps"
      :menu-props="() => ({ role: 'menu', 'aria-label': '笔记操作' })"
      placement="bottom-start"
      @select="selectContextAction"
      @clickoutside="closeContextMenu"
      @update:show="contextVisible = $event"
    />
    <NModal
      :show="showDelete"
      preset="card"
      title="删除笔记"
      aria-label="删除笔记"
      :bordered="false"
      :closable="false"
      :mask-closable="!deleting"
      :close-on-esc="!deleting"
      style="width: min(440px, calc(100vw - 32px))"
      @update:show="!deleting && (showDelete = $event)"
      @after-leave="afterLeave"
    >
      <p>确定删除“{{ deleteTarget?.title }}”？删除后可在回收站恢复。</p>
      <template #footer
        ><div class="dialog-footer">
          <NButton :disabled="deleting" @click="closeDelete">取消</NButton
          ><NButton type="error" :loading="deleting" :disabled="!canWrite" @click="remove"
            >删除</NButton
          >
        </div></template
      >
    </NModal>
  </section>
</template>
<style scoped>
.notes-toolbar {
  flex-wrap: wrap;
  gap: 12px;
}
.notes-toolbar > .n-button {
  margin-left: auto;
}
.notes-project-filter {
  width: 200px;
}
.notes-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(min(100%, 300px), 1fr));
  gap: 16px;
  align-items: start;
}
.note-card {
  display: flex;
  flex-direction: column;
  max-height: 260px;
  box-sizing: border-box;
  cursor: pointer;
  gap: 10px;
  padding: 16px 18px;
  transition: box-shadow 0.15s;
  &:hover {
    box-shadow: inset 0 0 0 1px var(--accent-border);
  }
  border-radius: 10px;
  background: var(--surface);
  min-width: 0;
}
.note-card-heading {
  display: flex;
  align-items: start;
  gap: 12px;
}
.note-title {
  display: -webkit-box;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
  overflow: hidden;
  line-height: 1.45;
  flex: 1;
  min-width: 0;
  font-weight: 600;
  text-align: left;
  overflow-wrap: anywhere;
}
.note-card-heading > .icon-button {
  flex-shrink: 0;
}
.note-content {
  display: -webkit-box;
  -webkit-line-clamp: 5;
  font-size: 14px;
  -webkit-box-orient: vertical;
  overflow: hidden;
  border: 0;
  padding: 0;
  background: transparent;
  color: var(--text);

  white-space: pre-wrap;
  text-align: left;
  line-height: 1.55;
  overflow-wrap: anywhere;
}
.note-metadata,
.note-counts {
  display: flex;
  gap: 12px;
  align-items: center;
  white-space: nowrap;
  font-size: 12px;
  flex-shrink: 0;
}
.note-metadata > span,
.note-counts > span {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  min-width: 0;
}
.note-metadata > span > span {
  overflow: hidden;
  text-overflow: ellipsis;
}
.note-metadata time {
  margin-left: auto;
}
</style>

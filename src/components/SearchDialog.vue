<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { NInput, NModal, type InputInst } from 'naive-ui'
import { useWorkspaceStore } from '../stores/workspace'
import { useUiStore } from '../stores/ui'
import type { Project, Task, WorkNote } from '../shared/types'
import AppIcon from './AppIcon.vue'
import EmptyState from './EmptyState.vue'

const show = defineModel<boolean>({ required: true })
const workspace = useWorkspaceStore()
const ui = useUiStore()
const router = useRouter()
const input = ref<InputInst | null>(null)
const query = ref('')
const active = ref(0)
type SearchResult =
  | { kind: '项目'; icon: 'folder'; value: Project }
  | { kind: '待办'; icon: 'list'; value: Task }
  | { kind: '笔记'; icon: 'edit'; value: WorkNote }
const results = computed<SearchResult[]>(() => {
  const text = query.value.trim().toLocaleLowerCase()
  if (!text) return []
  const projects: SearchResult[] = workspace.orderedProjects
    .filter((project) =>
      `${project.name} ${project.description} ${(project.tags || []).map((tag) => tag.name).join(' ')}`
        .toLocaleLowerCase()
        .includes(text),
    )
    .slice(0, 8)
    .map((value) => ({ kind: '项目', icon: 'folder', value }))
  const tasks: SearchResult[] = workspace.tasks
    .filter(
      (task) =>
        !task.deletedAt &&
        `${task.title} ${task.description || ''}`.toLocaleLowerCase().includes(text),
    )
    .slice(0, 8)
    .map((value) => ({ kind: '待办', icon: 'list', value }))
  const notes: SearchResult[] = workspace.activeNotes
    .filter((note) => `${note.title} ${note.content}`.toLocaleLowerCase().includes(text))
    .slice(0, 8)
    .map((value) => ({ kind: '笔记', icon: 'edit', value }))
  return [...projects, ...tasks, ...notes]
})
watch(show, (open) => {
  if (open) {
    query.value = ''
    active.value = 0
  }
})
watch(query, () => {
  active.value = 0
})
function focus() {
  input.value?.focus()
}
function clearSearch() {
  query.value = ''
  focus()
}
function choose(index: number) {
  const result = results.value[index]
  if (!result) return
  show.value = false
  ui.taskDialog = false
  ui.noteDialog = false
  ui.projectDialog = false
  if (result.kind === '待办') ui.editTask(result.value)
  else if (result.kind === '笔记') ui.editNote(result.value)
  else void router.push({ path: '/projects', query: { project: result.value.id } })
}
function keyboard(event: KeyboardEvent) {
  if (event.isComposing) return
  if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
    event.preventDefault()
    const length = results.value.length
    if (length) {
      active.value = (active.value + (event.key === 'ArrowDown' ? 1 : -1) + length) % length
      document.getElementById(`dialog-search-${active.value}`)?.scrollIntoView({ block: 'nearest' })
    }
  } else if (event.key === 'Enter') {
    event.preventDefault()
    choose(active.value)
  }
}
</script>
<template>
  <NModal
    v-model:show="show"
    preset="card"
    title="搜索"
    aria-label="搜索项目、待办和笔记"
    class="search-modal"
    :bordered="false"
    :closable="false"
    @after-enter="focus"
  >
    <template #header-extra
      ><button type="button" class="icon-button" aria-label="关闭搜索" @click="show = false">
        <AppIcon name="close" :size="20" /></button
    ></template>
    <NInput
      ref="input"
      v-model:value="query"
      clearable
      placeholder="搜索项目、待办或笔记…"
      :input-props="{
        role: 'combobox',
        'aria-label': '搜索内容',
        'aria-expanded': !!results.length,
        'aria-controls': results.length ? 'dialog-search-results' : undefined,
        'aria-activedescendant': results.length ? `dialog-search-${active}` : undefined,
        autocomplete: 'off',
      }"
      @keydown="keyboard"
    >
      <template #prefix><AppIcon name="search" :size="18" /></template>
      <template #clear-icon><AppIcon name="clear" :size="16" /></template>
    </NInput>
    <div
      v-if="results.length"
      id="dialog-search-results"
      class="dialog-search-results"
      role="listbox"
      aria-label="搜索结果"
    >
      <button
        v-for="(result, index) in results"
        :id="`dialog-search-${index}`"
        :key="`${result.kind}-${result.value.id}`"
        type="button"
        role="option"
        :aria-selected="index === active"
        :class="{ active: index === active }"
        @pointerdown.prevent
        @pointermove="active = index"
        @click="choose(index)"
      >
        <AppIcon :name="result.icon" :size="18" /><span>{{
          result.kind === '项目' ? result.value.name : result.value.title
        }}</span
        ><small class="muted">{{ result.kind }}</small>
      </button>
    </div>
    <EmptyState
      v-else-if="query.trim()"
      compact
      kind="search"
      title="没有搜索结果"
      action-label="点击清除搜索"
      @action="clearSearch"
    />
    <p v-else class="search-help muted">输入关键词搜索项目、待办标题与描述、笔记标题与正文。</p>
  </NModal>
</template>
<style>
.search-modal {
  width: min(640px, calc(100vw - 32px));
}
</style>
<style scoped>
.dialog-search-results {
  display: grid;
  gap: 4px;
  max-height: min(55vh, 480px);
  overflow-y: auto;
  margin-top: 16px;
}
.dialog-search-results > button {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 12px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--text);
  text-align: left;
}
.dialog-search-results > button.active {
  background: var(--accent-soft);
}
.dialog-search-results > button > span {
  flex: 1;
  min-width: 0;
  overflow-wrap: anywhere;
}
.dialog-search-results small {
  flex-shrink: 0;
}
.search-help {
  padding: 24px 0 8px;
  font-size: 13px;
}
</style>

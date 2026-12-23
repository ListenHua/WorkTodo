<script setup lang="ts">
import { computed } from 'vue'
import { NButton, NFormItem, NInput, NSelect } from 'naive-ui'
import { useWorkspaceStore } from '../stores/workspace'
import AppIcon from './AppIcon.vue'
import type { NoteBody } from '../shared/types'
import MarkdownEditor from './MarkdownEditor.vue'
export interface NoteFormValue extends NoteBody {
  draftId?: string
  title: string
  content: string
  projectId: string | null
}
withDefaults(
  defineProps<{
    draftId?: string
    busy?: boolean
    disabled?: boolean
    editing?: boolean
    error?: string
    showFooter?: boolean
    submitLabel?: string
  }>(),
  { busy: false, disabled: false, editing: false, error: '', showFooter: true },
)
const uploading = defineModel<boolean>('uploading', { default: false })
const preview = defineModel<boolean>('preview', { default: false })
const form = defineModel<NoteFormValue>({ required: true })
const emit = defineEmits<{ submit: []; cancel: [] }>()
const workspace = useWorkspaceStore()
const projects = computed(() => [
  { label: '无所属项目', value: '' },
  ...workspace.orderedProjects.map((project) => ({ label: project.name, value: project.id })),
])
function shortcut(event: KeyboardEvent) {
  if ((event.ctrlKey || event.metaKey) && event.key === 'Enter' && !event.isComposing) {
    event.preventDefault()
    emit('submit')
  }
}
</script>
<template>
  <form class="dialog-form note-form" @submit.prevent="emit('submit')" @keydown="shortcut">
    <div class="note-properties">
      <NFormItem label="标题" :show-feedback="false"
        ><NInput
          v-model:value="form.title"
          placeholder="记录工作中的想法与进展"
          :disabled="busy || disabled || uploading"
          :input-props="{ 'aria-label': '笔记标题' }"
      /></NFormItem>
      <NFormItem label="所属项目" :show-feedback="false"
        ><NSelect
          :value="form.projectId || ''"
          :options="projects"
          filterable
          :disabled="busy || disabled || uploading"
          :input-props="{ 'aria-label': '笔记所属项目' }"
          @update:value="form.projectId = $event || null"
          ><template #arrow><AppIcon name="down" :size="16" /></template></NSelect
      ></NFormItem>
    </div>
    <MarkdownEditor
      v-model="form"
      v-model:uploading="uploading"
      v-model:preview="preview"
      :draft-id="draftId"
      :disabled="busy || disabled"
    />
    <slot />
    <p v-if="error" class="form-error" role="alert">{{ error }}</p>
    <div v-if="showFooter" class="dialog-footer">
      <span class="muted note-save-hint">Ctrl / ⌘ + Enter 保存</span
      ><NButton :disabled="busy || uploading" @click="emit('cancel')">取消</NButton
      ><NButton
        type="primary"
        attr-type="submit"
        :loading="busy"
        :disabled="disabled || uploading"
        >{{ submitLabel || (editing ? '保存' : '添加') }}</NButton
      >
    </div>
  </form>
</template>
<style scoped>
.note-form {
  min-width: 0;
  max-width: 100%;
  gap: 16px;
}
.note-properties {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(160px, 32%);
  gap: 16px;
}
.note-properties :deep(label) {
  margin: 0;
}
.note-properties :deep(.n-form-item) {
  min-width: 0;
  flex-shrink: 0;
}
.note-form :deep(.n-form-item-blank),
.note-form :deep(.n-input-wrapper),
.note-form :deep(.n-input__textarea) {
  min-width: 0;
}
.note-form .dialog-footer {
  position: sticky;
  bottom: 0;
  background: var(--surface);
  margin-top: 0;
  padding: 4px 0 0;
}
.note-save-hint {
  flex: 1 1 160px;
  min-width: 0;
  margin-right: auto;
  font-size: 12px;
}
</style>

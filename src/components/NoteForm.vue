<script setup lang="ts">
import { computed } from 'vue'
import { NButton, NFormItem, NInput, NSelect } from 'naive-ui'
import { useWorkspaceStore } from '../stores/workspace'
import AppIcon from './AppIcon.vue'
export interface NoteFormValue {
  title: string
  content: string
  projectId: string | null
}
withDefaults(
  defineProps<{
    busy?: boolean
    disabled?: boolean
    editing?: boolean
    error?: string
    showFooter?: boolean
    submitLabel?: string
  }>(),
  { busy: false, disabled: false, editing: false, error: '', showFooter: true },
)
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
    <NFormItem label="标题" :show-feedback="false"
      ><NInput
        v-model:value="form.title"
        placeholder="记录工作中的想法与进展"
        :disabled="busy || disabled"
        :input-props="{ 'aria-label': '笔记标题' }"
    /></NFormItem>
    <NFormItem label="所属项目" :show-feedback="false"
      ><NSelect
        :value="form.projectId || ''"
        :options="projects"
        filterable
        :disabled="busy || disabled"
        :input-props="{ 'aria-label': '笔记所属项目' }"
        @update:value="form.projectId = $event || null"
        ><template #arrow><AppIcon name="down" :size="16" /></template></NSelect
    ></NFormItem>
    <NFormItem label="正文" :show-feedback="false"
      ><NInput
        v-model:value="form.content"
        type="textarea"
        class="note-content-input"
        :rows="10"
        :resizable="false"
        placeholder="写下笔记…"
        :disabled="busy || disabled"
        :input-props="{ 'aria-label': '笔记正文' }"
    /></NFormItem>
    <slot />
    <p v-if="error" class="form-error" role="alert">{{ error }}</p>
    <div v-if="showFooter" class="dialog-footer">
      <span class="muted note-save-hint">Ctrl / ⌘ + Enter 保存</span
      ><NButton :disabled="busy" @click="emit('cancel')">取消</NButton
      ><NButton type="primary" attr-type="submit" :loading="busy" :disabled="disabled">{{
        submitLabel || (editing ? '保存' : '添加')
      }}</NButton>
    </div>
  </form>
</template>
<style scoped>
.note-form {
  min-width: 0;
  max-width: 100%;
}
.note-form > :deep(.n-form-item) {
  min-width: 0;
  flex-shrink: 0;
}
.note-form :deep(.n-form-item-blank),
.note-form :deep(.n-input-wrapper),
.note-form :deep(.n-input__textarea) {
  min-width: 0;
}
.note-content-input {
  width: 100%;
  min-width: 0;
  height: clamp(160px, 40dvh, 420px);
}
.note-content-input :deep(.n-input__textarea-el) {
  overflow-wrap: anywhere;
  word-break: normal;
}
.note-save-hint {
  flex: 1 1 160px;
  min-width: 0;
  margin-right: auto;
  font-size: 12px;
}
</style>

<script setup lang="ts">
import { computed, ref, toRef, watch } from 'vue'
import { NModal } from 'naive-ui'
import { useUiStore } from '../stores/ui'
import { useWorkspaceStore } from '../stores/workspace'
import { useAppMessage } from '../composables/useAppMessage'
import { useRecoveryDraft } from '../composables/useRecoveryDraft'
import { errorMessage } from '../shared/domain'
import { validateWorkNote } from '../shared/work-notes'
import AppIcon from './AppIcon.vue'
import NoteForm, { type NoteFormValue } from './NoteForm.vue'
import { useModalScrollRestore } from '../composables/useModalScrollRestore'
const ui = useUiStore()
const { afterLeave } = useModalScrollRestore(toRef(ui, 'noteDialog'))
const workspace = useWorkspaceStore()
const message = useAppMessage()
const form = ref<NoteFormValue>({ title: '', content: '', projectId: null })
const draft = useRecoveryDraft('note', () => ({ ...form.value }))
const editingId = ref<string | undefined>()
const bindingId = ref<string | null>(null)
const busy = ref(false)
const error = ref('')
const canWrite = computed(() => workspace.status.available && !workspace.status.readOnly)
watch(
  () => ui.noteDialog,
  (show) => {
    if (!show) return
    const note = ui.editingNote
    editingId.value = note?.id
    form.value = {
      title: note?.title || '',
      content: note?.content || '',
      projectId: note?.projectId || ui.defaultNoteProjectId || null,
    }
    bindingId.value = workspace.status.bindingId || null
    error.value = ''
    draft.start(bindingId.value, note?.id || null, note ? { ...note } : null)
  },
)
async function cancel() {
  if (busy.value) return
  busy.value = true
  try {
    const saved = await draft.close()
    ui.noteDialog = false
    if (saved) message.info('未保存的笔记已暂存，可在设置中处理')
  } catch (cause) {
    error.value = `暂存失败，请先保存或保留当前内容：${errorMessage(cause)}`
  } finally {
    busy.value = false
  }
}
async function save() {
  if (busy.value || !canWrite.value) return
  const input = { ...form.value, id: editingId.value }
  error.value = validateWorkNote(input)
  if (error.value) return
  busy.value = true
  const scope = bindingId.value
  try {
    await workspace.saveNote(input, scope)
    await draft.complete()
    if ((workspace.status.bindingId || null) !== scope) return
    ui.noteDialog = false
    message.success(editingId.value ? '笔记已保存' : '笔记已添加')
  } catch (cause) {
    if ((workspace.status.bindingId || null) === scope) error.value = errorMessage(cause)
  } finally {
    busy.value = false
  }
}
</script>
<template>
  <NModal
    :show="ui.noteDialog"
    @update:show="!$event && cancel()"
    @after-leave="afterLeave"
    preset="card"
    class="form-modal note-modal"
    :title="editingId ? '编辑笔记' : '新建笔记'"
    :aria-label="editingId ? '编辑笔记' : '新建笔记'"
    :bordered="false"
    :closable="false"
    :mask-closable="false"
    :close-on-esc="!busy"
  >
    <template #header-extra
      ><button
        type="button"
        class="icon-button"
        aria-label="关闭笔记"
        :disabled="busy"
        @click="cancel"
      >
        <AppIcon name="close" :size="20" /></button
    ></template>
    <NoteForm
      v-model="form"
      :busy="busy"
      :editing="!!editingId"
      :disabled="!canWrite"
      :error="error"
      @submit="save"
      @cancel="cancel"
    />
  </NModal>
</template>

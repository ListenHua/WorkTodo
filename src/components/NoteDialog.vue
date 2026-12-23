<script setup lang="ts">
import { computed, defineAsyncComponent, ref, toRef, watch } from 'vue'
import { NModal, NButton } from 'naive-ui'
import { useUiStore } from '../stores/ui'
import { useWorkspaceStore } from '../stores/workspace'
import { useAppMessage } from '../composables/useAppMessage'
import { useRecoveryDraft } from '../composables/useRecoveryDraft'
import { useModalScrollRestore } from '../composables/useModalScrollRestore'
import { errorMessage } from '../shared/domain'
import { validateWorkNote } from '../shared/work-notes'
import { releasePreview } from '../services/note-files'
import AppIcon from './AppIcon.vue'
import NoteForm, { type NoteFormValue } from './NoteForm.vue'
const MarkdownRenderer = defineAsyncComponent(() => import('./MarkdownRenderer.vue'))
const ui = useUiStore()
const { afterLeave } = useModalScrollRestore(toRef(ui, 'noteDialog'))
const workspace = useWorkspaceStore()
const message = useAppMessage()
const form = ref<NoteFormValue>({ title: '', content: '', projectId: null })
const draftId = ref('')
const draft = useRecoveryDraft('note', () => ({ ...form.value }))
const bindingId = ref<string | null>(null)
const busy = ref(false)
const uploading = ref(false)
const preview = ref(false)
const confirming = ref(false)
const error = ref('')
const locked = computed(() => busy.value || uploading.value)
const canWrite = computed(
  () =>
    workspace.status.available &&
    !workspace.status.readOnly &&
    bindingId.value === (workspace.status.bindingId || null),
)
const note = computed(
  () => workspace.activeNotes.find((n) => n.id === ui.editingNote?.id) || ui.editingNote,
)
const title = computed(() => (ui.viewingNote ? '笔记详情' : note.value ? '编辑笔记' : '新建笔记'))
const project = computed(() => workspace.projects.find((p) => p.id === note.value?.projectId))
function edit() {
  const original = note.value
  form.value = {
    title: original?.title || '',
    content: original?.content || '',
    projectId: original?.projectId || ui.defaultNoteProjectId || null,
    format: original ? original.format || 'text' : 'markdown',
    attachments: original?.attachments?.map((a) => ({ ...a })) || [],
  }
  preview.value = false
  error.value = ''
  draftId.value = draft.start(
    bindingId.value,
    original?.id || null,
    original ? { ...original } : null,
  )
  ui.viewingNote = false
}
watch(
  () => ui.noteDialog,
  (show) => {
    if (!show) {
      if (draftId.value && !ui.viewingNote && !busy.value) {
        // Tray navigation can close the dialog without going through its buttons.
        void draft.close().catch((e) => message.error(errorMessage(e)))
        releasePreview(draftId.value)
      }
      return
    }
    bindingId.value = workspace.status.bindingId || null
    confirming.value = false
    error.value = ''
    if (!ui.viewingNote) edit()
  },
)
async function cancel(close = false) {
  if (locked.value) return
  if (ui.viewingNote) {
    ui.noteDialog = false
    return
  }
  busy.value = true
  try {
    const saved = await draft.close()
    releasePreview(draftId.value)
    draftId.value = ''
    if (saved) message.info('未保存的笔记已暂存，可在设置中处理')
    if (close || !note.value) ui.noteDialog = false
    else ui.viewingNote = true
    error.value = ''
  } catch (cause) {
    error.value = `暂存失败，请先保存或保留当前内容：${errorMessage(cause)}`
  } finally {
    busy.value = false
  }
}
function escape() {
  if (preview.value && !ui.viewingNote) preview.value = false
  else void cancel()
}
async function save() {
  if (locked.value || !canWrite.value) return
  const original = note.value
  const input = {
    ...form.value,
    id: original?.id,
    draftId: draftId.value,
    attachments: form.value.attachments?.filter((a) =>
      form.value.content.includes(`attachment://${a.id}`),
    ),
  }
  error.value = validateWorkNote(input)
  if (error.value) return
  busy.value = true
  const scope = bindingId.value
  try {
    await draft.flush()
    const saved = await workspace.saveNote(input, scope)
    await draft.complete()
    releasePreview(draftId.value)
    draftId.value = ''
    if ((workspace.status.bindingId || null) !== scope) return
    const added =
      saved.attachments?.filter((a) => !original?.attachments?.some((prev) => prev.id === a.id))
        .length || 0
    message.success(
      (original ? '笔记已保存' : '笔记已添加') + (added ? `，已添加 ${added} 个附件` : ''),
    )
    if (original) {
      ui.editingNote = saved
      ui.viewingNote = true
    } else ui.noteDialog = false
  } catch (cause) {
    if ((workspace.status.bindingId || null) === scope) error.value = errorMessage(cause)
  } finally {
    busy.value = false
  }
}
async function remove() {
  if (!note.value || locked.value || !canWrite.value) return
  busy.value = true
  try {
    await workspace.deleteNote(note.value.id, bindingId.value)
    message.success('笔记已移至回收站')
    confirming.value = false
    ui.noteDialog = false
  } catch (e) {
    message.error(errorMessage(e))
  } finally {
    busy.value = false
  }
}
</script>
<template>
  <NModal
    :show="ui.noteDialog"
    @update:show="!$event && escape()"
    @after-leave="afterLeave"
    preset="card"
    class="form-modal note-modal"
    :title="title"
    :aria-label="title"
    :bordered="false"
    :closable="false"
    :mask-closable="ui.viewingNote && !locked"
    :close-on-esc="!locked && !confirming"
  >
    <template #header-extra>
      <div class="note-actions">
        <template v-if="ui.viewingNote && canWrite">
          <button
            type="button"
            class="icon-button"
            aria-label="编辑笔记"
            :disabled="locked"
            @click="edit"
          >
            <AppIcon name="edit" />
          </button>
          <button
            type="button"
            class="icon-button delete-note"
            aria-label="删除笔记"
            :disabled="locked"
            @click="confirming = true"
          >
            <AppIcon name="delete" />
          </button>
        </template>
        <button
          type="button"
          class="icon-button"
          aria-label="关闭笔记"
          :disabled="locked"
          @click="cancel(true)"
        >
          <AppIcon name="close" />
        </button>
      </div>
    </template>
    <article v-if="ui.viewingNote && note" class="note-detail">
      <h2>{{ note.title }}</h2>
      <div class="details muted">
        <span v-if="project"><AppIcon name="folder" :size="15" />{{ project.name }}</span
        ><time :datetime="note.updatedAt"
          >更新于 {{ new Date(note.updatedAt).toLocaleString('zh-CN') }}</time
        >
      </div>
      <MarkdownRenderer
        v-if="note.format === 'markdown'"
        :content="note.content"
        :attachments="note.attachments"
      />
      <div v-else class="plain-text">{{ note.content }}</div>
    </article>
    <NoteForm
      v-else
      v-model="form"
      v-model:uploading="uploading"
      v-model:preview="preview"
      :draft-id="draftId"
      :busy="busy"
      :editing="!!note"
      :disabled="!canWrite"
      :error="error"
      @submit="save"
      @cancel="cancel()"
    />
    <NModal
      v-model:show="confirming"
      preset="card"
      class="form-modal"
      title="删除笔记"
      aria-label="删除笔记"
      :bordered="false"
      :closable="false"
      :mask-closable="!locked"
      :close-on-esc="!locked"
    >
      <p>确定删除“{{ note?.title }}”？删除后可在回收站恢复。</p>
      <template #footer
        ><div class="dialog-footer">
          <NButton :disabled="locked" @click="confirming = false">取消</NButton
          ><NButton type="error" :loading="busy" :disabled="!canWrite" @click="remove"
            >删除</NButton
          >
        </div></template
      >
    </NModal>
  </NModal>
</template>
<style scoped>
.note-actions,
.details,
.details span {
  display: flex;
  align-items: center;
  gap: 8px;
}
.note-actions .delete-note {
  color: var(--danger);
}
.note-detail {
  overflow-wrap: anywhere;
  padding: 4px 4px 12px;
}
.note-detail h2 {
  margin: 0 0 10px;
  font-size: 23px;
  line-height: 1.45;
  font-weight: 600;
}
.details {
  flex-wrap: wrap;
  gap: 8px 18px;
  font-size: 12px;
  padding-bottom: 18px;
  border-bottom: 1px solid var(--border);
  margin-bottom: 20px;
}
.plain-text {
  white-space: pre-wrap;
  font-size: 15px;
  line-height: 1.8;
}
</style>

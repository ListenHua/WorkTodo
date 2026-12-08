<script setup lang="ts">
import { ref, toRef, watch } from 'vue'
import { NModal } from 'naive-ui'
import { desktopApi } from '../services/desktop'
import TaskForm from './TaskForm.vue'
import { useRecoveryDraft } from '../composables/useRecoveryDraft'
import { useModalScrollRestore } from '../composables/useModalScrollRestore'
import TaskAttachments from './TaskAttachments.vue'
import AppIcon from './AppIcon.vue'
import { useAppMessage } from '../composables/useAppMessage'
import { useUiStore } from '../stores/ui'
import { useWorkspaceStore } from '../stores/workspace'
import { errorMessage } from '../shared/domain'
import { taskFormInput, taskFormValue } from '../shared/task-form'
const ui = useUiStore()
const { afterLeave } = useModalScrollRestore(toRef(ui, 'taskDialog'))
const workspace = useWorkspaceStore()
const message = useAppMessage()
const form = ref(taskFormValue())
function draftPayload() {
  const value = form.value
  const iso = (date: string) =>
    date && Number.isFinite(new Date(date).getTime()) ? new Date(date).toISOString() : null
  return {
    ...value,
    projectId: value.projectId || null,
    planDate: value.planDate || null,
    dueAt: iso(value.dueAt),
    reminderAt: iso(value.reminderAt),
  }
}
const draft = useRecoveryDraft('task', draftPayload)
const busy = ref(false)
const error = ref('')
const bindingId = ref<string | null>(null)
watch(
  () => [ui.taskDialog, ui.editingTask?.id] as const,
  ([open]) => {
    if (!open) return
    form.value = taskFormValue(ui.editingTask, ui.defaultProjectId)
    if (!ui.editingTask) form.value.title = ui.captureText
    error.value = ''
    bindingId.value = workspace.status.bindingId || null
    draft.start(
      workspace.status.bindingId || null,
      ui.editingTask?.id || null,
      ui.editingTask ? { ...ui.editingTask } : null,
    )
  },
)
async function save() {
  if (busy.value) return
  busy.value = true
  error.value = ''
  try {
    const input = taskFormInput(form.value)
    if (ui.editingTask) await workspace.updateTask(ui.editingTask.id, input, bindingId.value)
    else await workspace.createFullTask(input, bindingId.value)
    await draft.complete()
    ui.taskDialog = false
    message.success(ui.editingTask ? '待办已保存' : '待办已添加')
    if (input.reminderAt && workspace.desktop) {
      try {
        const permission = await desktopApi.notificationRequest()
        if (permission !== 'granted') message.info('待办已保存，请前往“提醒”开启系统通知')
      } catch (cause) {
        message.error(errorMessage(cause))
      }
    }
  } catch (cause) {
    error.value = errorMessage(cause)
  } finally {
    busy.value = false
  }
}
async function cancel() {
  if (busy.value) return
  busy.value = true
  try {
    const saved = await draft.close()
    ui.taskDialog = false
    if (saved) message.info('未保存的待办已暂存，可在设置中处理')
  } catch (cause) {
    error.value = `暂存失败，请先保存或保留当前内容：${errorMessage(cause)}`
  } finally {
    busy.value = false
  }
}
</script>
<template>
  <NModal
    :show="ui.taskDialog"
    @update:show="!$event && cancel()"
    @after-leave="afterLeave"
    :title="ui.editingTask ? '编辑待办' : '新建待办'"
    preset="card"
    class="form-modal task-modal"
    :aria-label="ui.editingTask ? '编辑待办' : '新建待办'"
    :bordered="false"
    :mask-closable="false"
    :close-on-esc="!busy"
    :closable="false"
  >
    <template #header-extra>
      <button
        type="button"
        class="icon-button"
        aria-label="关闭弹窗"
        :disabled="busy"
        @click="cancel"
      >
        <AppIcon name="close" :size="20" />
      </button>
    </template>
    <TaskForm
      v-model="form"
      :busy="busy"
      :editing="!!ui.editingTask"
      :original-project-id="ui.editingTask?.projectId"
      :error="error"
      @submit="save"
      @cancel="cancel"
    >
      <template #advanced>
        <TaskAttachments
          v-if="ui.editingTask && form.projectId === (ui.editingTask.projectId || '')"
          :key="ui.editingTask.id"
          :task-id="ui.editingTask.id"
          :project-id="ui.editingTask.projectId"
        />
        <p v-else-if="ui.editingTask" class="muted">附件将复制到目标项目，原文件保留。</p>
      </template>
    </TaskForm>
  </NModal>
</template>

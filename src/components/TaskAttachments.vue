<script setup lang="ts">
import AppIcon from './AppIcon.vue'
import EmptyState from './EmptyState.vue'
import { computed, onUnmounted, ref, watch } from 'vue'
import { NButton, NSelect, NModal } from 'naive-ui'
import { attachments } from '../services/attachments'
import { filesApi } from '../services/files'
import { desktop } from '../services/api'
import { errorMessage } from '../shared/domain'
import { canPreviewFile, formatFileSize, sourceName } from '../shared/files'
import type { ProjectFile, FileSource } from '../shared/files'
import { useAppMessage } from '../composables/useAppMessage'
const props = defineProps<{ taskId: string; projectId: string | null }>()
const message = useAppMessage()
const files = ref<ProjectFile[]>([])
const available = ref<ProjectFile[]>([])
const picked = ref<string | null>(null)
const input = ref<HTMLInputElement>()
const busy = ref(false)
let gone = false
const previewVisible = ref(false)
let previewRequest = 0
const preview = ref('')
const previewName = ref('')
const options = computed(() =>
  available.value
    .filter((f) => !files.value.some((a) => a.id === f.id) && f.status === 'available')
    .map((f) => ({ label: f.name, value: f.id })),
)
async function load() {
  const taskId = props.taskId
  const projectId = props.projectId || '__inbox__'
  const scanned = await filesApi.scan(projectId)
  const linked = await attachments.list(taskId)
  if (gone || taskId !== props.taskId || projectId !== (props.projectId || '__inbox__')) return
  available.value = scanned
  files.value = linked
}
watch(
  () => props.taskId,
  () => void load().catch((e) => message.error(errorMessage(e))),
  { immediate: true },
)
async function run(action: () => Promise<unknown>, success = '') {
  if (busy.value) return
  busy.value = true
  try {
    await action()
    if (success) message.success(success)
    await load()
  } catch (e) {
    message.error(errorMessage(e))
  } finally {
    busy.value = false
  }
}
async function importAttachments(sources: FileSource[]) {
  if (busy.value || !sources.length) return
  const taskId = props.taskId
  busy.value = true
  let imported = 0
  const failures: string[] = []
  try {
    for (const source of sources) {
      if (gone || props.taskId !== taskId) break
      try {
        await attachments.import(taskId, source)
        imported++
      } catch (cause) {
        failures.push(`${sourceName(source)}：${errorMessage(cause)}`)
      }
    }
    if (gone || props.taskId !== taskId) return
    if (imported) message.success(`已添加 ${imported} 个附件`)
    if (failures.length) message.error(`${failures.length} 个附件添加失败：${failures.join('；')}`)
    await load()
  } catch (cause) {
    if (!gone) message.error(errorMessage(cause))
  } finally {
    busy.value = false
  }
}
async function pick() {
  if (busy.value) return
  if (!desktop) {
    input.value?.click()
    return
  }
  try {
    const paths = await filesApi.pick()
    if (!gone) await importAttachments(paths.map((path) => ({ kind: 'native', path })))
  } catch (cause) {
    if (!gone) message.error(errorMessage(cause))
  }
}
async function upload(event: Event) {
  const el = event.target as HTMLInputElement
  const chosen = Array.from(el.files || [])
  el.value = ''
  await importAttachments(chosen.map((file) => ({ kind: 'browser', file })))
}
watch(previewVisible, (show) => {
  if (!show) previewRequest++
})
function afterPreviewLeave() {
  if (previewVisible.value) return
  clearPreview()
  previewName.value = ''
}
function clearPreview() {
  if (preview.value) URL.revokeObjectURL(preview.value)
  preview.value = ''
}
async function open(file: ProjectFile) {
  try {
    if (canPreviewFile(file)) {
      const request = ++previewRequest
      const blob = await filesApi.preview(file.projectId, file)
      if (gone || request !== previewRequest) return
      clearPreview()
      preview.value = URL.createObjectURL(blob)
      previewName.value = file.name
      previewVisible.value = true
    } else {
      await filesApi.open(file.projectId, file.id, false)
    }
  } catch (e) {
    message.error(errorMessage(e))
  }
}
onUnmounted(() => {
  gone = true
  previewRequest++
  clearPreview()
})
</script>
<template>
  <div class="attachment-section">
    <div class="panel-heading">
      <h3>附件</h3>
      <NButton size="small" :loading="busy" @click="pick">添加附件</NButton>
    </div>
    <input ref="input" hidden type="file" multiple @change="upload" />
    <div v-if="options.length" class="attachment-link">
      <NSelect
        v-model:value="picked"
        :options="options"
        placeholder="关联项目已有文件"
        aria-label="关联项目已有文件"
        ><template #arrow><AppIcon name="down" :size="16" /></template></NSelect
      ><NButton
        :disabled="!picked || busy"
        @click="
          run(async () => {
            await attachments.link(taskId, picked!)
            picked = null
          }, '附件已关联')
        "
        >关联</NButton
      >
    </div>
    <ul class="attachment-list">
      <li v-for="file in files" :key="file.id">
        <button type="button" class="text-button" @click="open(file)">
          {{ file.name }}</button><small>{{ formatFileSize(file.size) }}</small
        ><NButton
          text
          type="error"
          :disabled="busy"
          @click="run(() => attachments.link(taskId, file.id, true), '附件关联已移除')"
          >解除关联</NButton
        >
      </li>
    </ul>
    <EmptyState
      v-if="!files.length"
      compact
      kind="files"
      title="暂无附件"
      action-label="点击添加"
      :disabled="busy"
      @action="pick"
    />
  </div>
  <NModal
    v-model:show="previewVisible"
    @after-leave="afterPreviewLeave"
    preset="card"
    :title="previewName"
    :bordered="false"
    :closable="false"
    class="form-modal"
    ><template #header-extra
      ><button
        type="button"
        class="icon-button"
        aria-label="关闭预览"
        @click="previewVisible = false"
      >
        <AppIcon name="close" :size="20" /></button></template
    ><img
      :src="preview"
      :alt="previewName"
      style="max-width: 100%; max-height: 60vh; display: block; margin: auto"
  /></NModal>
</template>

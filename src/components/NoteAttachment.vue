<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { NDropdown, NImage } from 'naive-ui'
import AppIcon from './AppIcon.vue'
import type { NoteAttachment } from '../shared/types'
import { formatFileSize, fileKind, type ProjectFile } from '../shared/files'
import { filesApi } from '../services/files'
import { desktop } from '../services/api'
import { mediaUrl, copyNotePath } from '../services/note-files'
import { useWorkspaceStore } from '../stores/workspace'
import { useAppMessage } from '../composables/useAppMessage'
import { errorMessage } from '../shared/domain'
const props = defineProps<{
  item: NoteAttachment
  file?: ProjectFile
  missing?: boolean
  draftId?: string
  replaceFile?: (id: string) => void
}>()
const workspace = useWorkspaceStore()
const message = useAppMessage()
const url = ref('')
const failed = ref(false)
const name = computed(() => props.file?.name || props.item.name)
const canOpen = computed(() => fileKind(name.value) !== 'other')
const options = computed(() => [
  ...(desktop && props.item.fileId && !props.missing
    ? [
        ...(canOpen.value ? [{ label: '打开文件', key: 'open' }] : []),
        { label: '在文件管理器中显示', key: 'reveal' },
        { label: '复制文件路径', key: 'copy' },
      ]
    : []),
  ...(props.replaceFile ? [{ label: '重新关联', key: 'replace' }] : []),
])
watch(
  () => [props.item, props.draftId, workspace.status.bindingId],
  async (_, __, cleanup) => {
    let active = true,
      src = ''
    cleanup(() => {
      active = false
      if (src.startsWith('blob:')) URL.revokeObjectURL(src)
    })
    url.value = ''
    failed.value = false
    if (props.item.kind === 'file') return
    try {
      src = await mediaUrl(props.item, workspace.status.bindingId || null, props.draftId)
      if (active) url.value = src
      else if (src.startsWith('blob:')) URL.revokeObjectURL(src)
    } catch {
      failed.value = true
    }
  },
  { immediate: true },
)
async function action(key: string) {
  const a = props.item
  if (key === 'replace') {
    props.replaceFile?.(a.id)
    return
  }
  if (!a.fileId || !a.projectId) return
  try {
    if (key === 'copy') {
      await copyNotePath(a, workspace.status.bindingId || null)
      message.success('文件路径已复制')
    } else await filesApi.open(a.projectId, a.fileId, key === 'reveal')
  } catch (cause) {
    message.error(errorMessage(cause))
    failed.value = true
  }
}
</script>
<template>
  <span class="note-asset">
    <template v-if="url && !failed && !missing">
      <NImage
        v-if="item.kind === 'image'"
        :src="url"
        :alt="name"
        :img-props="{ loading: 'lazy' }"
        @error="failed = true"
      />
      <video
        v-else-if="item.kind === 'video'"
        :aria-label="name"
        :src="url"
        controls
        preload="metadata"
        @error="failed = true"
      />
      <audio
        v-else-if="item.kind === 'audio'"
        :aria-label="name"
        :src="url"
        controls
        preload="metadata"
        @error="failed = true"
      />
    </template>
    <span v-if="item.kind === 'file' || failed || replaceFile || missing" class="asset-row">
      <button
        type="button"
        class="asset-open"
        :disabled="!item.fileId || !desktop || missing"
        @click="action(canOpen ? 'open' : 'reveal')"
      >
        <AppIcon :name="item.kind" :size="22" />
        <span
          >{{ name
          }}<small class="muted"
            >{{ formatFileSize(file?.size ?? item.size)
            }}{{ missing ? ' · 文件不存在' : failed ? ' · 无法预览' : '' }}</small
          ></span
        >
      </button>
      <NDropdown v-if="options.length" trigger="click" :options="options" @select="action"
        ><button class="icon-button" type="button" :aria-label="`附件操作 ${name}`">
          <AppIcon name="more" /></button
      ></NDropdown>
    </span>
  </span>
</template>
<style scoped>
.note-asset {
  display: block;
  max-width: 100%;
  margin: 12px 0;
  line-height: 1.45;
}
.note-asset :deep(img),
video,
audio {
  display: block;
  max-width: 100%;
  max-height: 52vh;
  object-fit: contain;
  border-radius: 7px;
}
.note-asset :deep(.n-image) {
  max-width: 100%;
}
.asset-row {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 14px;
  border: 1px solid var(--border);
  border-radius: 8px;
  background: var(--surface-subtle);
}
.asset-open {
  display: flex;
  align-items: center;
  gap: 12px;
  flex: 1;
  min-width: 0;
  background: none;
  border: 0;
  text-align: left;
  color: var(--text);
  font: inherit;
  overflow-wrap: anywhere;
  padding: 0;
}
.asset-open:disabled {
  cursor: default;
}
.asset-open small {
  display: block;
  margin-top: 3px;
}
</style>

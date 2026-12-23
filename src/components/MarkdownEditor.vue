<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, onBeforeUnmount, onMounted, ref } from 'vue'
import { NButton, NDropdown, NModal, NSelect } from 'naive-ui'
import Heading from '@mingcute/vue/core-regular/heading'
import Bold from '@mingcute/vue/core-regular/bold'
import Italic from '@mingcute/vue/core-regular/italic'
import Strike from '@mingcute/vue/core-regular/strikethrough'
import Quote from '@mingcute/vue/core-regular/blockquote'
import Ordered from '@mingcute/vue/core-regular/list-ordered'
import List from '@mingcute/vue/core-regular/list-check'
import Task from '@mingcute/vue/core-regular/list-todo'
import Code from '@mingcute/vue/core-regular/code'
import Link from '@mingcute/vue/core-regular/link'
import Table from '@mingcute/vue/core-regular/table'
import { useWorkspaceStore } from '../stores/workspace'
import { useAppMessage } from '../composables/useAppMessage'
import { desktop } from '../services/api'
import { filesApi } from '../services/files'
import { listenFileDrop } from '../services/file-drop'
import { existingFile, stageFile } from '../services/note-files'
import type { NoteAttachment } from '../shared/types'
import type { FileSource, ProjectFile } from '../shared/files'
import { errorMessage } from '../shared/domain'
import type { NoteFormValue } from './NoteForm.vue'
import AppIcon from './AppIcon.vue'
const MarkdownRenderer = defineAsyncComponent(() => import('./MarkdownRenderer.vue'))
const props = defineProps<{ disabled: boolean; draftId?: string }>()
const form = defineModel<NoteFormValue>({ required: true })
const uploading = defineModel<boolean>('uploading', { default: false })
const preview = defineModel<boolean>('preview', { default: false })
const workspace = useWorkspaceStore()
const message = useAppMessage()
const editor = ref<HTMLTextAreaElement>()
const area = ref<HTMLElement>()
const picker = ref<HTMLInputElement>()
const dragging = ref(false)
const count = computed(() => Array.from(form.value.content).length)
const legacy = computed(() => form.value.format === 'text')
const locked = computed(() => props.disabled || uploading.value)
const headings = Array.from({ length: 6 }, (_, index) => ({
  label: `H${index + 1} 标题`,
  key: '#'.repeat(index + 1) + ' ',
}))
const tools = [
  ['加粗', Bold, '**', '**'],
  ['斜体', Italic, '*', '*'],
  ['删除线', Strike, '~~', '~~'],
  ['无序列表', List, '- ', ''],
  ['有序列表', Ordered, '1. ', ''],
  ['任务列表', Task, '- [ ] ', ''],
  ['引用', Quote, '> ', ''],
  ['行内代码', Code, '`', '`'],
  ['代码块', null, '```\n', '\n```'],
  ['表格', Table, '| 列一 | 列二 |\n| --- | --- |\n| 内容 | 内容 |', ''],
  ['链接', Link, '[', '](https://)'],
] as const
function selectHeading(key: string) {
  void insert(key)
}
async function insert(prefix: string, suffix = '', literal = false) {
  const el = editor.value
  if (!el || props.disabled) return
  const { selectionStart: start, selectionEnd: end, value } = el
  const selected = literal ? '' : value.slice(start, end)
  const block = !literal && (!suffix || prefix === '```\n')
  const sep = block && start > 0 && value[start - 1] !== '\n' ? '\n' : ''
  const body = block && !suffix ? selected.replaceAll('\n', '\n' + prefix) : selected
  const text = sep + prefix + body + suffix
  form.value.content = value.slice(0, start) + text + value.slice(end)
  await nextTick()
  el.focus()
  const pos = start + sep.length + prefix.length
  el.setSelectionRange(pos, pos + body.length)
}
function keyboard(event: KeyboardEvent) {
  if (event.isComposing || !(event.ctrlKey || event.metaKey) || legacy.value || locked.value) return
  const shortcut = ({ b: '加粗', i: '斜体', k: '链接' } as Record<string, string>)[
    event.key.toLowerCase()
  ]
  const tool = tools.find((t) => t[0] === shortcut)
  if (tool) {
    event.preventDefault()
    void insert(tool[2], tool[3])
  }
}
function attach(items: NoteAttachment[]) {
  form.value.attachments = [...(form.value.attachments || []), ...items]
  const refs = items.map(
    (a) =>
      `${a.kind === 'image' ? '!' : ''}[${a.name.replace(/[\\[\]]/g, '\\$&')}](attachment://${a.id})`,
  )
  void insert(refs.join('\n') + '\n', '', true)
}
let disposed = false
async function add(sources: FileSource[]) {
  if (!props.draftId || !sources.length || locked.value || preview.value || legacy.value) return
  const binding = workspace.status.bindingId || null
  uploading.value = true
  const items: NoteAttachment[] = []
  const errors: string[] = []
  try {
    for (const source of sources) {
      if (disposed) break
      try {
        items.push(await stageFile(source, props.draftId, binding))
      } catch (e) {
        errors.push(errorMessage(e))
      }
    }
    if (disposed) return
    if (items.length) attach(items)
    if (errors.length) message.error(`${errors.length} 个附件插入失败：${errors[0]}`)
  } finally {
    uploading.value = false
  }
}
async function pick(accept: string) {
  if (!desktop && picker.value) {
    picker.value.accept = accept
    picker.value.click()
    return
  }
  try {
    await add((await filesApi.pick(accept)).map((path) => ({ kind: 'native', path })))
  } catch (e) {
    message.error(errorMessage(e))
  }
}
function picked() {
  if (!picker.value) return
  browse(picker.value.files)
  picker.value.value = ''
}
function browse(files: FileList | null) {
  if (files?.length) void add(Array.from(files, (file) => ({ kind: 'browser', file })))
}
function paste(e: ClipboardEvent) {
  if (!props.draftId || legacy.value || !e.clipboardData?.files.length) return
  e.preventDefault()
  browse(e.clipboardData.files)
}
const showFiles = ref(false)
const projectFiles = ref<ProjectFile[]>([])
const chosen = ref<string | null>(null)
const replaceId = ref<string>()
async function chooseFile(id?: string) {
  if (locked.value) return
  const project = form.value.projectId || '__inbox__'
  try {
    projectFiles.value = (await filesApi.scan(project)).filter((f) => f.status === 'available')
    chosen.value = null
    replaceId.value = id
    showFiles.value = true
  } catch (e) {
    message.error(errorMessage(e))
  }
}
function confirmFile() {
  const file = projectFiles.value.find((f) => f.id === chosen.value)
  if (!file || locked.value) return
  const item = existingFile(file)
  if (replaceId.value)
    form.value.attachments = form.value.attachments?.map((a) =>
      a.id === replaceId.value ? { ...item, id: a.id } : a,
    )
  else attach([item])
  showFiles.value = false
}
let unlisten: (() => void) | undefined
onMounted(async () => {
  if (!desktop || !props.draftId) return
  try {
    const stop = await listenFileDrop((e) => {
      if (
        e.type === 'leave' ||
        !area.value ||
        legacy.value ||
        preview.value ||
        locked.value ||
        showFiles.value
      ) {
        dragging.value = false
        return
      }
      const rect = area.value.getBoundingClientRect(),
        x = e.position.x / devicePixelRatio,
        y = e.position.y / devicePixelRatio
      const inside = x >= rect.left && x <= rect.right && y >= rect.top && y <= rect.bottom
      dragging.value = inside && e.type !== 'drop'
      if (e.type === 'drop' && inside) void add(e.paths.map((path) => ({ kind: 'native', path })))
    })
    if (disposed) stop()
    else unlisten = stop
  } catch (e) {
    message.error(errorMessage(e))
  }
})
onBeforeUnmount(() => {
  disposed = true
  unlisten?.()
})
</script>
<template>
  <section
    ref="area"
    class="md-editor"
    :class="{ dragging }"
    @dragover.prevent
    @drop.prevent="!desktop && browse($event.dataTransfer?.files || null)"
  >
    <div class="md-tools">
      <template v-if="legacy">
        <span class="muted">纯文本笔记</span
        ><NButton size="tiny" :disabled="locked" @click="form.format = 'markdown'"
          >转换为 Markdown</NButton
        >
      </template>
      <template v-else>
        <template v-if="!preview">
          <NDropdown trigger="click" :options="headings" @select="selectHeading"
            ><button class="icon-button" type="button" aria-label="标题级别" :disabled="locked">
              <Heading :size="17" /></button
          ></NDropdown>
          <button
            v-for="[label, icon, prefix, suffix] in tools"
            :key="label"
            type="button"
            class="icon-button"
            :aria-label="label"
            :disabled="locked"
            @mousedown.prevent
            @click="insert(prefix, suffix)"
          >
            <component :is="icon" v-if="icon" :size="17" /><span v-else class="code-symbol"
              >{ }</span
            >
          </button>
          <template v-if="draftId">
            <span class="divider" />
            <button
              v-for="item in [
                { name: 'image', label: '插入图片', accept: 'image/*' },
                { name: 'video', label: '插入视频或音频', accept: 'video/*,audio/*' },
                { name: 'attachment', label: '插入文件', accept: '' },
              ]"
              :key="item.name"
              type="button"
              class="icon-button"
              :aria-label="item.label"
              :disabled="locked"
              @click="pick(item.accept)"
            >
              <AppIcon :name="item.name" :size="17" />
            </button>
            <button
              type="button"
              class="icon-button"
              aria-label="插入已有项目文件"
              :disabled="locked"
              @click="chooseFile()"
            >
              <AppIcon name="folder" :size="17" />
            </button>
            <input ref="picker" hidden multiple type="file" @change="picked" />
          </template>
        </template>
        <span v-else class="muted">Markdown 预览</span>
        <button
          class="icon-button toggle"
          type="button"
          :disabled="locked"
          @click="preview = !preview"
        >
          <AppIcon :name="preview ? 'edit' : 'eye'" :size="16" />{{ preview ? '编辑' : '预览' }}
        </button>
      </template>
    </div>
    <textarea
      v-show="!preview"
      ref="editor"
      v-model="form.content"
      :readonly="locked"
      aria-label="笔记正文"
      :placeholder="legacy ? '写下笔记…' : '用 Markdown 记录想法与进展…'"
      @keydown="keyboard"
      @paste="paste"
    />
    <div v-if="preview" class="preview">
      <MarkdownRenderer
        :content="form.content"
        :attachments="form.attachments"
        :draft-id="draftId || form.draftId"
        :replace-file="draftId ? chooseFile : undefined"
      />
    </div>
    <div class="md-status muted">
      <span
        >{{
          uploading
            ? '正在暂存附件…'
            : dragging
              ? '松开以插入附件'
              : legacy
                ? '纯文本'
                : 'Markdown'
        }}{{ !legacy && !uploading && !dragging && draftId ? ' · 可拖入文件或粘贴图片' : '' }}</span
      ><span>{{ count }} 字</span>
    </div>
    <NModal
      v-model:show="showFiles"
      preset="card"
      class="form-modal"
      :title="replaceId ? '重新关联附件' : '插入已有项目文件'"
      :bordered="false"
    >
      <NSelect
        v-model:value="chosen"
        filterable
        placeholder="选择当前项目中的文件"
        :options="projectFiles.map((f) => ({ label: f.relativePath, value: f.id }))"
        empty="当前项目暂无可用文件"
      />
      <template #footer
        ><div class="dialog-footer">
          <NButton @click="showFiles = false">取消</NButton
          ><NButton type="primary" :disabled="!chosen" @click="confirmFile">{{
            replaceId ? '关联' : '插入'
          }}</NButton>
        </div></template
      >
    </NModal>
  </section>
</template>
<style scoped>
.md-editor {
  width: 100%;
  min-width: 0;
  display: flex;
  flex-direction: column;
  border: 1px solid var(--border);
  border-radius: 8px;
}
.md-editor:focus-within,
.md-editor.dragging {
  border-color: var(--accent-focus);
}
.md-editor.dragging {
  background: var(--accent-soft);
}
.md-tools,
.md-status {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 3px;
  padding: 6px 9px;
  font-size: 12px;
}
.md-tools {
  background: var(--surface-subtle);
  border-radius: 8px 8px 0 0;
  border-bottom: 1px solid var(--border);
}
.md-tools .icon-button {
  min-width: 29px;
  height: 29px;
  color: var(--text);
}
.md-tools .icon-button:hover {
  background: var(--accent-soft);
  color: var(--accent-text);
}
.md-tools .toggle {
  margin-left: auto;
  gap: 5px;
  font-size: 13px;
}
.code-symbol {
  font: bold 13px monospace;
}
.divider {
  height: 16px;
  width: 1px;
  background: var(--border);
  margin: 0 5px;
}
.md-status {
  justify-content: space-between;
  padding: 6px 13px;
}
textarea,
.preview {
  height: clamp(168px, calc(85dvh - 334px), 500px);
  width: 100%;
  overflow: auto;
  padding: 13px 16px;
  resize: none;
  box-sizing: border-box;
  background: transparent;
  outline: 0;
  border: none;
  color: var(--text);
  font:
    14px/1.8 ui-monospace,
    monospace;
  overflow-wrap: anywhere;
}
textarea::placeholder {
  color: var(--muted);
}
.preview {
  font-family: inherit;
}
</style>

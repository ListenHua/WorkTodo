<script setup lang="ts">
import { computed, h, shallowRef, watch, type VNodeChild } from 'vue'
import type { Token } from 'markdown-it/browser'
import hljs from 'highlight.js/lib/common'
import 'highlight.js/styles/github-dark.css'
import { markdown, attachmentId } from '../shared/markdown'
import { filesApi } from '../services/files'
import type { ProjectFile } from '../shared/files'
import { openProjectLink } from '../services/project-links'
import { useAppMessage } from '../composables/useAppMessage'
import { errorMessage } from '../shared/domain'
import type { NoteBody } from '../shared/types'
import NoteAttachment from './NoteAttachment.vue'
const props = defineProps<
  NoteBody & { content: string; draftId?: string; replaceFile?: (id: string) => void }
>()
const message = useAppMessage()
const tokens = computed(() => markdown.parse(props.content, {}))
const assets = computed(() => new Map(props.attachments?.map((a) => [a.id, a])))
// Only inspect the file index when opening a reader, never for list cards.
const files = shallowRef(new Map<string, ProjectFile>())
const loaded = shallowRef(new Set<string>())
watch(
  () => props.attachments,
  async (items, _, cleanup) => {
    let current = true
    cleanup(() => {
      current = false
    })
    const owners = new Set(items?.flatMap((a) => (a.projectId ? [a.projectId] : [])))
    const next = new Map<string, ProjectFile>()
    for (const owner of owners) {
      try {
        for (const file of await filesApi.list(owner)) next.set(file.id, file)
      } catch {
        /* unavailable project */
      }
      if (!current) return
    }
    files.value = next
    loaded.value = owners
  },
  { immediate: true },
)
// Never inject Markdown as HTML or bind arbitrary token attributes. Only the
// highlighter's escaped output is HTML; unrecognised languages remain text.
function render(tokens: Token[]): VNodeChild[] {
  let i = 0
  function walk(): VNodeChild[] {
    const out: VNodeChild[] = []
    while (i < tokens.length) {
      const t = tokens[i++]!
      if (t.nesting === -1) return out
      const children = t.nesting === 1 ? walk() : []
      if (t.hidden) {
        out.push(...children)
        continue
      }
      if (t.type === 'inline') {
        const inner = render(t.children || [])
        if (typeof inner[0] === 'string' && /^\[[ xX]\] /.test(inner[0])) {
          const checked = inner[0][1] !== ' '
          inner[0] = inner[0].slice(4)
          inner.unshift(h('input', { type: 'checkbox', disabled: true, checked }))
        }
        out.push(...inner)
      } else if (t.type === 'link_open' || t.type === 'image') {
        const id = attachmentId(t)
        const item = id && assets.value.get(id)
        const href = String(t.attrGet('href') || '')
        if (item) {
          const file = item.fileId ? files.value.get(item.fileId) : undefined
          const missing =
            !!item.projectId && loaded.value.has(item.projectId) && file?.status !== 'available'
          out.push(
            h(NoteAttachment, {
              item,
              file,
              missing,
              draftId: props.draftId,
              replaceFile: props.replaceFile,
            }),
          )
        } else if (id) out.push(h('span', { class: 'muted' }, '附件不存在'))
        else if (/^https?:\/\//i.test(href))
          out.push(
            h(
              'a',
              {
                href,
                onClick: (event: MouseEvent) => {
                  event.preventDefault()
                  void openProjectLink(href).catch((e) => message.error(errorMessage(e)))
                },
              },
              children,
            ),
          )
        else if (t.type === 'image') out.push(t.content || '外部图片')
        else out.push(...children)
      } else if (t.type === 'fence' || t.type === 'code_block') {
        const lang = t.info.trim().split(/\s/)[0]
        const code =
          lang && hljs.getLanguage(lang) && t.content.length < 50000
            ? h('code', {
                class: 'hljs',
                innerHTML: hljs.highlight(t.content, { language: lang, ignoreIllegals: true })
                  .value,
              })
            : h('code', t.content)
        out.push(h('pre', [code]))
      } else if (t.type === 'code_inline') out.push(h('code', t.content))
      else if (t.type === 'softbreak' || t.type === 'hardbreak') out.push(h('br'))
      else if (t.type === 'hr') out.push(h('hr'))
      else if (t.nesting === 1)
        out.push(h(t.tag, t.tag === 'ol' ? { start: t.attrGet('start') } : null, children))
      else out.push(t.content)
    }
    return out
  }
  return walk()
}
const Body = () => render(tokens.value)
</script>
<template>
  <div class="note-markdown"><Body /></div>
</template>
<style scoped>
.note-markdown {
  font-size: 15px;
  line-height: 1.85;
  overflow-wrap: anywhere;
  color: var(--text);
  min-width: 0;
}
.note-markdown :deep(:is(p, blockquote, pre, ol, ul, table)) {
  margin: 0 0 14px;
}
.note-markdown :deep(:is(h1, h2, h3, h4, h5, h6)) {
  margin: 1.1em 0 0.55em;
  line-height: 1.4;
  font-weight: 600;
}
.note-markdown :deep(h1) {
  font-size: 1.55em;
}
.note-markdown :deep(h2) {
  font-size: 1.32em;
}
.note-markdown :deep(h3) {
  font-size: 1.14em;
}
.note-markdown :deep(> :first-child) {
  margin-top: 0;
}
.note-markdown :deep(:is(ul, ol)) {
  padding-left: 1.6em;
}
.note-markdown :deep(li:has(> input[type='checkbox'])) {
  list-style: none;
  margin-left: -1.3em;
}
.note-markdown :deep(input) {
  margin-right: 8px;
}
.note-markdown :deep(a) {
  color: var(--accent-text);
  text-decoration: underline;
}
.note-markdown :deep(blockquote) {
  padding: 4px 14px;
  color: var(--muted);
  border-left: 3px solid var(--accent-border);
  background: var(--surface-subtle);
}
.note-markdown :deep(blockquote p:last-child) {
  margin-bottom: 0;
}
.note-markdown :deep(code:not(.hljs)) {
  background: var(--surface-subtle);
  padding: 2px 5px;
  border-radius: 4px;
}
.note-markdown :deep(pre code) {
  display: block;
  overflow: auto;
  border-radius: 8px;
  font-size: 13px;
}
.note-markdown :deep(pre code:not(.hljs)) {
  padding: 14px;
}
.note-markdown :deep(table) {
  border-collapse: collapse;
  display: block;
  overflow: auto;
}
.note-markdown :deep(:is(th, td)) {
  padding: 6px 10px;
  border: 1px solid var(--border);
}
.note-markdown :deep(th) {
  background: var(--surface-subtle);
}
.note-markdown :deep(hr) {
  border: 0;
  border-top: 1px solid var(--border);
}
</style>

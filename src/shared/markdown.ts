import MarkdownIt, { type Token } from 'markdown-it/browser'
import type { WorkNote } from './types'

// Both the reader and card summaries use the same parser. Raw HTML stays text.
export const markdown = new MarkdownIt({ html: false, breaks: true })
export function attachmentId(t: Token) {
  const url = t.attrGet(t.type === 'image' ? 'src' : 'href') || ''
  return /^attachment:\/\/([\da-f-]{36})$/i.exec(String(url))?.[1]
}
function plain(tokens: Token[]): string {
  return tokens
    .map((t) => {
      if (t.type === 'inline') return plain(t.children || []) + '\n'
      if (t.type === 'softbreak' || t.type === 'hardbreak') return '\n'
      if (t.type === 'image') return ''
      return t.content
    })
    .join('')
}
export function noteSummary(note: WorkNote) {
  if (note.format !== 'markdown') return note.content
  return plain(markdown.parse(note.content.slice(0, 4096), {}))
    .replace(/^\[[ xX]\]\s+/gm, '')
    .trim()
}
export function attachmentCounts(note: WorkNote) {
  const counts = { image: 0, video: 0, audio: 0, file: 0 }
  for (const item of note.attachments || []) counts[item.kind]++
  return Object.entries(counts)
    .filter(([, count]) => count > 0)
    .map(([kind, count]) => ({
      kind,
      count,
      label: (
        { image: '图片', video: '视频', audio: '音频', file: '文件' } as Record<string, string>
      )[kind],
    }))
}

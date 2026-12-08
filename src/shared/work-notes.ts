import type { WorkNoteInput } from './types'

export function validateWorkNote(input: WorkNoteInput) {
  if (!input.title.trim() || [...input.title.trim()].length > 200) return '笔记标题需为 1–200 字'
  if ([...input.content].length > 100000) return '笔记正文不能超过 100000 字'
  return ''
}

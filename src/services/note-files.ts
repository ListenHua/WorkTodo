import { convertFileSrc, invoke } from '@tauri-apps/api/core'
import { desktop } from './api'
import { filesApi } from './files'
import {
  fileLimit,
  imageLimit,
  imageMime,
  validateFileName,
  type FileSource,
  type ProjectFile,
} from '../shared/files'
import type { NoteAttachment, WorkNote } from '../shared/types'

const staged = new Map<string, { draft: string; file: File }>()
function kind(name: string): NoteAttachment['kind'] {
  if (imageMime(name)) return 'image'
  if (/\.(mp4|m4v|webm|mov|ogv|mkv|avi)$/i.test(name)) return 'video'
  if (/\.(mp3|wav|m4a|ogg|flac|aac)$/i.test(name)) return 'audio'
  return 'file'
}
export function existingFile(file: ProjectFile): NoteAttachment {
  return {
    id: crypto.randomUUID(),
    fileId: file.id,
    projectId: file.projectId,
    name: file.name,
    size: file.size,
    kind: kind(file.name),
  }
}
export async function stageFile(
  source: FileSource,
  draftId: string,
  bindingId: string | null,
): Promise<NoteAttachment> {
  if (source.kind === 'native')
    return invoke('notes_stage', { draftId, bindingId, source: source.path })
  const file = source.file
  const error = validateFileName(file.name)
  if (error) throw new Error(error)
  const type = kind(file.name)
  if (file.size > (type === 'image' ? imageLimit : fileLimit))
    throw new Error('图片不能超过 20 MB，其他文件不能超过 200 MB')
  if (desktop) {
    const ext = file.type.split('/')[1]
    if (!imageMime(`image.${ext}`)) throw new Error('请使用文件选择器或拖拽插入非图片附件')
    return invoke('notes_paste', await file.arrayBuffer(), {
      headers: { 'x-binding': bindingId || '', 'x-draft': draftId, 'x-image': ext },
    })
  }
  const id = crypto.randomUUID()
  staged.set(id, { draft: draftId, file })
  return { id, kind: type, name: file.name, size: file.size }
}
export function releasePreview(draft: string) {
  for (const [id, item] of staged) if (item.draft === draft) staged.delete(id)
}
export async function commitPreview(note: WorkNote) {
  const project = note.projectId || '__inbox__'
  const result: NoteAttachment[] = []
  const folders = new Set(await filesApi.directories(project))
  for (const a of note.attachments || []) {
    if (!note.content.includes(`attachment://${a.id}`)) continue
    if (a.fileId && a.projectId === project) {
      result.push(a)
      continue
    }
    const file = a.fileId ? await filesApi.media?.(a.projectId!, a.fileId) : staged.get(a.id)?.file
    if (!file) throw new Error('附件不存在')
    let directory = ''
    for (const part of [
      'Notes',
      note.id,
      { image: 'Images', audio: 'Audios', video: 'Videos', file: 'Files' }[a.kind],
    ]) {
      const next = directory ? `${directory}/${part}` : part
      if (!folders.has(next)) {
        await filesApi.createDirectory(project, directory, part, null)
        folders.add(next)
      }
      directory = next
    }
    const saved = await filesApi.importFile(
      project,
      { kind: 'browser', file },
      crypto.randomUUID(),
      () => {},
      directory,
    )
    result.push({ ...existingFile(saved), id: a.id })
  }
  return result
}
export async function mediaUrl(a: NoteAttachment, bindingId: string | null, draftId?: string) {
  if (desktop) {
    const key = a.fileId ? `${a.projectId}~${a.fileId}` : `draft~${draftId}~${a.id}`
    return convertFileSrc(`${bindingId}~${key}`, 'note-media')
  }
  const file = a.fileId ? await filesApi.media?.(a.projectId!, a.fileId) : staged.get(a.id)?.file
  if (!file) throw new Error('附件不存在')
  return URL.createObjectURL(file)
}
export async function copyNotePath(a: NoteAttachment, bindingId: string | null) {
  const path = await invoke<string>('notes_file_path', {
    bindingId,
    projectId: a.projectId,
    id: a.fileId,
  })
  await navigator.clipboard.writeText(path)
}

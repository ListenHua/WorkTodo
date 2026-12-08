import { invoke } from '@tauri-apps/api/core'
import { desktop } from './api'
export type RecoveryKind = 'task' | 'note' | 'file' | 'directory'
export interface RecoveryResource {
  name: string
  size: number
  image: boolean
  error: string | null
}
export interface RecoveryEntry {
  id: string
  kind: RecoveryKind
  source: string
  status: 'pending'
  title: string
  savedAt: string
  reason: string
  bindingId: string | null
  projectId: string | null
  recordId: string | null
  payload: Record<string, unknown>
  original: Record<string, unknown> | null
  current: Record<string, unknown> | null
  currentVersion: string | null
  resources: RecoveryResource[]
  error: string | null
}
export interface RecoveryDraftInput {
  id: string
  kind: 'task' | 'note'
  bindingId: string | null
  projectId: string | null
  recordId: string | null
  payload: Record<string, unknown>
  original: Record<string, unknown> | null
}
export interface RecoveryResolution {
  id: string
  action: 'create' | 'update' | 'file' | 'discard' | 'completeOperation'
  bindingId?: string | null
  kind?: RecoveryKind
  payload?: Record<string, unknown>
  projectId?: string | null
  directory?: string
  currentVersion?: string | null
}
export const recoveryApi = {
  list: (): Promise<RecoveryEntry[]> => (desktop ? invoke('recovery_list') : Promise.resolve([])),
  edit: (id: string, kind: RecoveryKind, payload: Record<string, unknown>): Promise<void> =>
    invoke('recovery_edit', { id, kind, payload }),
  saveDraft: (input: RecoveryDraftInput): Promise<string | null> =>
    desktop ? invoke('recovery_save_draft', { input }) : Promise.resolve(null),
  finishDraft: (id: string): Promise<void> =>
    desktop ? invoke('recovery_finish_draft', { id }) : Promise.resolve(),
  resolve: (input: RecoveryResolution): Promise<string> => invoke('recovery_resolve', { input }),
  preview: (id: string, index: number): Promise<ArrayBuffer> =>
    invoke('recovery_preview', { id, index }),
  pickProject: (): Promise<string | null> => invoke('recovery_pick_project'),
  bindProject: (
    projectId: string,
    bindingId: string,
    path: string,
    copyExternal: boolean,
  ): Promise<void> => invoke('recovery_bind_project', { projectId, bindingId, path, copyExternal }),
}
export const recoveryLabels: Record<RecoveryKind, string> = {
  task: '待办',
  note: '笔记',
  file: '文件',
  directory: '目录',
}
export const recoveryIcons: Record<RecoveryKind, string> = {
  task: 'check',
  note: 'edit',
  file: 'file',
  directory: 'folder',
}

import { invoke, isTauri } from '@tauri-apps/api/core'
import type { WorkspaceApi } from '../shared/types'
import { createPreviewApi } from './preview'

export const desktop = isTauri()
const nativeApi: WorkspaceApi = {
  listNotes: () => invoke('notes_list'),
  saveNote: (input, bindingId) => invoke('notes_save', { input, bindingId: bindingId || '' }),
  deleteNote: (id, bindingId) => invoke('notes_delete', { id, bindingId: bindingId || '' }),
  createFullTask: (input, bindingId) =>
    invoke('tasks_create_full', { input, bindingId: bindingId ?? '' }),
  updateTask: (id, input, bindingId) =>
    invoke('tasks_update', { id, input, bindingId: bindingId ?? '' }),
  trashTask: (id, restore, toInbox = false) => invoke('tasks_trash', { id, restore, toInbox }),
  manageTrash: (request) =>
    invoke(request.kind === 'note' ? 'notes_manage_trash' : 'tasks_manage_trash', {
      input: request,
    }),
  deleteProject: (id, deleteFiles = false) => invoke('projects_delete', { id, deleteFiles }),
  updateProject: (id, input) => invoke('projects_update', { id, input }),
  setProjectPinned: (id, pinned) => invoke('projects_set_pinned', { id, pinned }),
  setProjectStatus: (id, status, policy = 'inbox') =>
    invoke('projects_set_status', { id, status, policy }),
  getStatus: () => invoke('workspace_status'),
  selectRoot: () => invoke('workspace_select_root'),
  listProjects: () => invoke('projects_list'),
  createProject: (input) => invoke('projects_create', { input }),
  listTasks: () => invoke('tasks_list'),
  createTask: (input) => invoke('tasks_create', { input }),
  setTaskCompleted: (id, completed) => invoke('tasks_set_completed', { id, completed }),
  openProjectFolder: (id) => invoke('projects_open_folder', { id }),
}
export const api: WorkspaceApi = desktop ? nativeApi : createPreviewApi()

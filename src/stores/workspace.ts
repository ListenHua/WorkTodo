import { normalizePriority } from '../shared/task-priority'
import { preferences } from '../services/preferences'
import { readProjectSort, sortProjects, type ProjectSort } from '../shared/project-sort'
import { reminders } from '../services/desktop'
import { emit } from '@tauri-apps/api/event'
import { computed, ref } from 'vue'
import { defineStore } from 'pinia'
import { attachments } from '../services/attachments'
import { api, desktop } from '../services/api'
import { errorMessage, isPending, isTaskForDay, localDate } from '../shared/domain'
import type {
  CreateProject,
  CreateTask,
  UpdateTask,
  WorkNote,
  WorkNoteInput,
  Project,
  Task,
  WorkspaceStatus,
  TrashRequest,
} from '../shared/types'

export const useWorkspaceStore = defineStore('workspace', () => {
  const status = ref<WorkspaceStatus>({ rootPath: null, available: false, pendingOperations: 0 })
  const projects = ref<Project[]>([])
  const projectSort = ref<ProjectSort>(readProjectSort(null))
  const orderedProjects = computed(() => sortProjects(projects.value, projectSort.value))
  const sortingProjects = ref(false)
  const tasks = ref<Task[]>([])
  const notes = ref<WorkNote[]>([])
  const activeNotes = computed(() => notes.value.filter((note) => !note.deletedAt))
  const loading = ref(true)
  const error = ref('')
  const currentDay = ref(localDate())
  const now = ref(Date.now())
  function syncClock() {
    now.value = Date.now()
    currentDay.value = localDate()
  }
  const pending = computed(() =>
    tasks.value.filter(
      (t) =>
        !t.deletedAt &&
        isPending(t) &&
        (!t.projectId || projects.value.some((p) => p.id === t.projectId && p.status === 'active')),
    ),
  )
  const today = computed(() => pending.value.filter((t) => isTaskForDay(t, currentDay.value)))
  const completed = computed(() => tasks.value.filter((t) => !t.deletedAt && t.status === 'done'))

  let refreshVersion = 0
  async function refresh() {
    const version = ++refreshVersion
    loading.value = true
    error.value = ''
    syncClock()
    try {
      const [nextStatus, nextProjects, nextTasks, nextSort, nextNotes] = await Promise.allSettled([
        api.getStatus(),
        api.listProjects(),
        api.listTasks(),
        preferences.get('project_sort'),
        api.listNotes(),
      ])
      if (version !== refreshVersion) return
      if (nextStatus.status === 'rejected') throw nextStatus.reason
      status.value = nextStatus.value
      projects.value = nextProjects.status === 'fulfilled' ? nextProjects.value : []
      projectSort.value = readProjectSort(nextSort.status === 'fulfilled' ? nextSort.value : null)
      tasks.value = (nextTasks.status === 'fulfilled' ? nextTasks.value : []).map((task) => ({
        ...task,
        priority: normalizePriority(task.priority),
      }))
      notes.value = nextNotes.status === 'fulfilled' ? nextNotes.value : []
      const failure = [nextProjects, nextTasks, nextSort, nextNotes].find(
        (result) => result.status === 'rejected',
      )
      if (failure?.status === 'rejected') error.value = errorMessage(failure.reason)
    } catch (cause) {
      if (version === refreshVersion) error.value = errorMessage(cause)
    } finally {
      if (version === refreshVersion) loading.value = false
    }
  }
  async function saveNote(input: WorkNoteInput, bindingId: string | null) {
    const note = await api.saveNote(input, bindingId)
    await refresh()
    if (desktop) void emit('workspace-changed')
    return note
  }
  async function deleteNote(id: string, bindingId: string | null) {
    await api.deleteNote(id, bindingId)
    await refresh()
    if (desktop) void emit('workspace-changed')
  }
  async function selectRoot() {
    const next = await api.selectRoot()
    if (!next) return false
    status.value = next
    return true
  }
  async function createProject(input: CreateProject) {
    await api.createProject(input)
    await refresh()
    if (desktop) void emit('workspace-changed')
  }
  async function createTask(input: CreateTask) {
    const task = await api.createTask(input)
    await refresh()
    if (desktop) void emit('workspace-changed')
    return task
  }
  async function createFullTask(input: UpdateTask, bindingId = status.value.bindingId || null) {
    const task = await api.createFullTask(input, bindingId)
    if (!desktop && input.reminderAt) await reminders.schedule(task.id, input.reminderAt)
    await refresh()
    if (desktop) void emit('workspace-changed')
    return task
  }
  async function updateTask(
    id: string,
    input: UpdateTask,
    bindingId = status.value.bindingId || null,
  ) {
    const old = tasks.value.find((t) => t.id === id)
    await api.updateTask(id, input, bindingId)
    try {
      if (!desktop && old && old.projectId !== input.projectId)
        await attachments.movePreview(id, input.projectId)
      if (!desktop && input.reminderAt) await reminders.schedule(id, input.reminderAt)
    } catch (error) {
      if (!desktop && old)
        await api.updateTask(id, {
          title: old.title,
          projectId: old.projectId,
          priority: old.priority,
          planDate: old.planDate,
          status: old.status,
          description: old.description || '',
          dueAt: old.dueAt || null,
        })
      throw error
    }
    await refresh()
    if (desktop) void emit('workspace-changed')
  }
  async function trashTask(id: string, restore = false, toInbox = false) {
    if (!desktop && restore && toInbox) await attachments.movePreview(id, null)
    await api.trashTask(id, restore, toInbox)
    await refresh()
    if (desktop) void emit('workspace-changed')
  }
  async function manageTrash(request: TrashRequest) {
    const result = await api.manageTrash(request)
    await refresh()
    if (desktop) void emit('workspace-changed')
    return result
  }
  async function updateProject(id: string, input: CreateProject) {
    const old = projects.value.find((p) => p.id === id)
    if (
      !desktop &&
      old &&
      input.status &&
      input.status !== old.status &&
      input.status !== 'active' &&
      (input.pendingPolicy ?? 'inbox') === 'inbox'
    ) {
      for (const task of tasks.value.filter(
        (t) => t.projectId === id && !t.deletedAt && isPending(t),
      ))
        await attachments.movePreview(task.id, null)
    }
    await api.updateProject(id, input)
    await refresh()
    if (desktop) void emit('workspace-changed')
  }
  async function deleteProject(id: string, deleteFiles = false) {
    const projectTasks = tasks.value.filter((task) => task.projectId === id)
    await api.deleteProject(id, deleteFiles)
    if (!desktop) for (const task of projectTasks) attachments.forgetPreview(task.id)
    if (!desktop && (await preferences.get('capture_project')) === id)
      await preferences.set('capture_project', '')
    await refresh()
    if (desktop) void emit('workspace-changed')
  }
  async function saveProjectSort(input: ProjectSort) {
    if (sortingProjects.value) throw new Error('正在保存项目顺序，请稍后再试')
    const bindingId = status.value.bindingId
    const next: ProjectSort = {
      mode: input.mode,
      order: sortProjects(projects.value, input).map((project) => project.id),
    }
    sortingProjects.value = true
    try {
      await preferences.set('project_sort', JSON.stringify(next), bindingId)
      if (status.value.bindingId === bindingId) {
        projectSort.value = next
        await refresh()
      }
      if (desktop) void emit('workspace-changed')
    } finally {
      sortingProjects.value = false
    }
  }
  async function setProjectPinned(id: string, pinned: boolean) {
    await api.setProjectPinned(id, pinned)
    await refresh()
    if (desktop) void emit('workspace-changed')
  }
  async function setProjectStatus(
    id: string,
    status: Project['status'],
    policy: 'inbox' | 'complete' | 'cancel' = 'inbox',
  ) {
    if (!desktop && status !== 'active' && policy === 'inbox')
      for (const task of tasks.value.filter(
        (t) => t.projectId === id && !t.deletedAt && isPending(t),
      ))
        await attachments.movePreview(task.id, null)
    await api.setProjectStatus(id, status, policy)
    await refresh()
    if (desktop) void emit('workspace-changed')
  }
  async function toggleTask(task: Task) {
    await api.setTaskCompleted(task.id, task.status !== 'done')
    await refresh()
    if (desktop) void emit('workspace-changed')
  }
  return {
    desktop,
    status,
    projects,
    projectSort,
    orderedProjects,
    sortingProjects,
    saveProjectSort,
    tasks,
    notes,
    activeNotes,
    saveNote,
    deleteNote,
    loading,
    error,
    currentDay,
    now,
    syncClock,
    pending,
    today,
    completed,
    refresh,
    selectRoot,
    createProject,
    createTask,
    createFullTask,
    toggleTask,
    updateTask,
    trashTask,
    manageTrash,
    updateProject,
    deleteProject,
    setProjectStatus,
    setProjectPinned,
  }
})

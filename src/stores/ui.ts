import { defineStore } from 'pinia'
import { ref } from 'vue'
import type { Task, Project, WorkNote } from '../shared/types'
export const useUiStore = defineStore('ui', () => {
  const editingTask = ref<Task | null>(null)
  const editingProject = ref<Project | null>(null)
  const editingNote = ref<WorkNote | null>(null)
  const noteDialog = ref(false)
  const defaultNoteProjectId = ref<string | null>(null)
  const viewingNote = ref(false)
  function viewNote(note: WorkNote) {
    editNote(note)
    viewingNote.value = true
  }
  function newNote(projectId: string | null = null) {
    viewingNote.value = false
    editingNote.value = null
    defaultNoteProjectId.value = projectId
    noteDialog.value = true
  }
  function editNote(note: WorkNote) {
    viewingNote.value = false
    editingNote.value = note
    defaultNoteProjectId.value = null
    noteDialog.value = true
  }
  const captureText = ref('')
  const search = ref('')
  const projectDialog = ref(false)
  const folderProjectsDialog = ref(false)
  const taskDialog = ref(false)
  const defaultProjectId = ref<string | null>(null)
  function newTask(projectId: string | null = null) {
    editingTask.value = null
    captureText.value = ''
    defaultProjectId.value = projectId
    taskDialog.value = true
  }
  function editTask(task: Task) {
    defaultProjectId.value = null
    editingTask.value = task
    taskDialog.value = true
  }
  function editProject(project: Project) {
    editingProject.value = project
    projectDialog.value = true
  }
  function newProject() {
    editingProject.value = null
    projectDialog.value = true
  }
  return {
    search,
    editingNote,
    noteDialog,
    defaultNoteProjectId,
    newNote,
    editNote,
    viewNote,
    viewingNote,
    projectDialog,
    folderProjectsDialog,
    taskDialog,
    defaultProjectId,
    newTask,
    editingTask,
    editingProject,
    editTask,
    editProject,
    newProject,
    captureText,
  }
})

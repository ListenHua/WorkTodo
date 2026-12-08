import type { Task, TrashRequest, WorkNote } from './types'

export interface TrashItem {
  id: string
  sourceId: string
  kind: 'task' | 'note'
  projectId: string | null
  title: string
  description: string
  deletedAt: string
  status?: Task['status']
}

export function collectTrashItems(tasks: Task[], notes: WorkNote[]): TrashItem[] {
  return [
    ...tasks
      .filter((task) => !!task.deletedAt)
      .map((task): TrashItem => ({
        id: `task:${task.id}`,
        sourceId: task.id,
        kind: 'task',
        projectId: task.projectId,
        title: task.title,
        description: task.description || '',
        deletedAt: task.deletedAt!,
        status: task.status,
      })),
    ...notes
      .filter((note) => !!note.deletedAt)
      .map((note): TrashItem => ({
        id: `note:${note.id}`,
        sourceId: note.id,
        kind: 'note',
        projectId: note.projectId,
        title: note.title,
        description: note.content,
        deletedAt: note.deletedAt!,
      })),
  ]
}

export function createTrashRequests(
  items: TrashItem[],
  action: TrashRequest['action'],
  bindingId: string,
  restoreToInbox: boolean,
): TrashRequest[] {
  return (['task', 'note'] as const).flatMap((kind) => {
    const ids = [
      ...new Set(items.filter((item) => item.kind === kind).map((item) => item.sourceId)),
    ]
    return ids.length
      ? [{ kind, ids, action, bindingId, restoreToInbox: kind === 'task' && restoreToInbox }]
      : []
  })
}

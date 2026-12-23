import { onBeforeUnmount, watch } from 'vue'
import { desktop } from '../services/api'
import { recoveryApi, type RecoveryDraftInput } from '../services/recovery'
import { useAppMessage } from './useAppMessage'
import { errorMessage } from '../shared/domain'

// Capture the editor's scope at opening time; a later workspace switch must never
// redirect unsaved content to the newly selected project or workspace.
export function useRecoveryDraft(kind: 'task' | 'note', payload: () => Record<string, unknown>) {
  const message = useAppMessage()
  let session: Omit<RecoveryDraftInput, 'payload'> | null = null
  let baseline = ''
  let next: RecoveryDraftInput | null = null
  let timer: ReturnType<typeof setTimeout> | undefined
  let chain: Promise<unknown> = Promise.resolve()
  let persisted = false
  let failure: unknown = null
  function start(
    bindingId: string | null,
    recordId: string | null,
    original: Record<string, unknown> | null,
  ) {
    session = {
      id: crypto.randomUUID(),
      kind,
      bindingId,
      projectId: null,
      recordId,
      original: original ? JSON.parse(JSON.stringify(original)) : null,
    }
    baseline = JSON.stringify(payload())
    next = null
    persisted = false
    failure = null
    return session.id
  }
  function enqueue() {
    if (timer) clearTimeout(timer)
    timer = undefined
    const input = next
    next = null
    if (!input || !desktop) return chain
    // Serial requests prevent a slow older write from replacing a newer draft.
    chain = chain
      .catch(() => {})
      .then(async () => {
        try {
          await recoveryApi.saveDraft(input)
          persisted = true
          failure = null
        } catch (error) {
          failure = error
          throw error
        }
      })
    return chain
  }
  watch(
    () => JSON.stringify(payload()),
    (value) => {
      if (!session || !desktop) return
      const data = JSON.parse(value) as Record<string, unknown>
      const hasContent = ['title', 'description', 'content'].some(
        (key) => typeof data[key] === 'string' && (data[key] as string).trim(),
      )
      const hasAttachments =
        kind === 'note' && Array.isArray(data.attachments) && data.attachments.length > 0
      if (value === baseline || (!hasContent && !hasAttachments)) {
        next = null
        if (timer) clearTimeout(timer)
        const id = session.id
        chain = chain
          .catch(() => {})
          .then(() => recoveryApi.finishDraft(id))
          .then(() => {
            persisted = false
            failure = null
          })
        return
      }
      next = {
        ...session,
        projectId: typeof data.projectId === 'string' ? data.projectId : null,
        payload: data,
      }
      if (timer) clearTimeout(timer)
      timer = setTimeout(() => {
        void enqueue().catch(() => {})
      }, 250)
    },
    { flush: 'sync' },
  )
  async function flush() {
    if (failure && session && !next) {
      const data = JSON.parse(JSON.stringify(payload())) as Record<string, unknown>
      next = {
        ...session,
        projectId: typeof data.projectId === 'string' ? data.projectId : null,
        payload: data,
      }
    }
    await enqueue()
    if (failure) throw failure
    return persisted
  }
  async function close() {
    const saved = await flush()
    session = null
    return saved
  }
  async function complete() {
    const id = session?.id
    session = null
    next = null
    if (timer) clearTimeout(timer)
    await chain.catch(() => {})
    if (id) {
      try {
        await recoveryApi.finishDraft(id)
      } catch (cause) {
        message.error(`内容已保存，暂存记录清理失败：${errorMessage(cause)}`)
      }
    }
    persisted = false
  }
  onBeforeUnmount(() => {
    void close().catch((cause) => message.error(`未保存内容暂存失败：${errorMessage(cause)}`))
  })
  return { start, flush, close, complete }
}

import { PhysicalPosition } from '@tauri-apps/api/dpi'
import { TauriEvent } from '@tauri-apps/api/event'
import type { UnlistenFn } from '@tauri-apps/api/event'
import { getCurrentWebview } from '@tauri-apps/api/webview'
import type { DragDropEvent } from '@tauri-apps/api/webview'
import { errorMessage } from '../shared/domain'

export class FileDropSetupError extends Error {
  constructor(stage: string, cause: unknown) {
    let detail = errorMessage(cause)
    if (typeof cause === 'object' && cause !== null && !('message' in cause)) {
      try {
        detail = JSON.stringify(cause)
      } catch {
        // Keep the fallback message for an unserializable native error.
      }
    }
    super(`${stage}失败：${detail}`, { cause })
    this.name = 'FileDropSetupError'
  }
}

type NativeDropPayload = { paths: string[]; position: { x: number; y: number } }

async function release(listeners: UnlistenFn[]) {
  const results = await Promise.allSettled(listeners.map((stop) => Promise.resolve().then(stop)))
  for (const result of results) {
    if (result.status === 'rejected')
      console.error('[WorkTodo] 清理文件拖拽监听失败', result.reason)
  }
}

// Register each event separately so a failed setup can release earlier listeners before retrying.
export async function listenFileDrop(handler: (event: DragDropEvent) => void): Promise<UnlistenFn> {
  const listeners: UnlistenFn[] = []
  let active = false
  let stage = '获取当前文件窗口'
  try {
    const webview = getCurrentWebview()
    for (const [event, type, label] of [
      [TauriEvent.DRAG_ENTER, 'enter', '进入'],
      [TauriEvent.DRAG_OVER, 'over', '移动'],
      [TauriEvent.DRAG_DROP, 'drop', '放下'],
      [TauriEvent.DRAG_LEAVE, 'leave', '离开'],
    ] as const) {
      stage = `注册文件拖拽${label}事件（${event}）`
      listeners.push(
        await webview.listen<NativeDropPayload>(event, ({ payload }) => {
          if (!active) return
          if (type === 'leave') handler({ type })
          else if (type === 'over')
            handler({ type, position: new PhysicalPosition(payload.position) })
          else
            handler({
              type,
              paths: payload.paths,
              position: new PhysicalPosition(payload.position),
            })
        }),
      )
    }
    active = true
    return () => {
      if (!active) return
      active = false
      void release(listeners)
    }
  } catch (cause) {
    active = false
    await release(listeners)
    throw new FileDropSetupError(stage, cause)
  }
}

import { ref } from 'vue'
import { desktopApi } from '../services/desktop'
import { useWorkspaceStore } from '../stores/workspace'
import { useAppMessage } from './useAppMessage'
import { errorMessage } from '../shared/domain'

export function useWorkspaceRebind() {
  const workspace = useWorkspaceStore()
  const message = useAppMessage()
  const rebinding = ref(false)
  async function rebindWorkspace() {
    if (rebinding.value) return
    rebinding.value = true
    try {
      if (!(await desktopApi.rebindRoot())) return
      await workspace.refresh()
      message.success('工作目录已重新绑定')
    } catch (cause) {
      message.error(errorMessage(cause))
    } finally {
      rebinding.value = false
    }
  }
  return { rebinding, rebindWorkspace }
}

import { computed, ref } from 'vue'
import { defineStore } from 'pinia'
import { desktop } from '../services/api'
import { preferences } from '../services/preferences'
import { updatesApi, type UpdateRelease } from '../services/updates'
import { errorMessage } from '../shared/domain'

type Phase = 'idle' | 'checking' | 'downloading' | 'verifying' | 'opening'
function failureCode(failure: unknown) {
  return typeof failure === 'object' && failure !== null && 'code' in failure
    ? failure.code
    : undefined
}
export const useUpdateStore = defineStore('update', () => {
  const latest = ref<UpdateRelease | null>(null)
  const phase = ref<Phase>('idle')
  const checked = ref(false)
  const noPublishedRelease = ref(false)
  const offline = ref(false)
  const error = ref('')
  const downloaded = ref(false)
  const opened = ref(false)
  const received = ref(0)
  const total = ref(0)
  const canceling = ref(false)
  const dialogOpen = ref(false)
  const dismissedVersion = ref('')
  const busy = computed(() => phase.value !== 'idle')
  const transferring = computed(() => ['downloading', 'verifying'].includes(phase.value))
  const showBanner = computed(
    () => !!latest.value && latest.value.version !== dismissedVersion.value,
  )
  const percent = computed(() =>
    total.value > 0 ? Math.min(100, Math.round((received.value / total.value) * 100)) : 0,
  )
  let timer: ReturnType<typeof setInterval> | undefined
  let transferSequence = 0

  async function check(manual = false) {
    if (!desktop || busy.value) return null
    phase.value = 'checking'
    error.value = ''
    try {
      // Complete migration of older browser preferences before any native request.
      if ((await preferences.get('strict_offline')) === 'true') {
        offline.value = true
        if (manual) error.value = '严格离线已开启，请关闭后再检查或下载更新'
        return 'failed'
      }
      const result = await updatesApi.check(manual)
      const sameInstaller =
        latest.value?.installer?.url === result.update?.installer?.url &&
        latest.value?.installer?.sha256 === result.update?.installer?.sha256
      if (!sameInstaller || !result.update) {
        downloaded.value = false
        opened.value = false
        received.value = 0
        total.value = 0
      }
      latest.value = result.update
      offline.value = false
      checked.value = true
      noPublishedRelease.value = result.latestVersion === null
      if (manual && result.update) dialogOpen.value = true
      return result.update ? 'available' : result.latestVersion ? 'current' : 'unpublished'
    } catch (failure) {
      offline.value = failureCode(failure) === 'OFFLINE_MODE'
      if (manual) error.value = errorMessage(failure)
      return 'failed'
    } finally {
      phase.value = 'idle'
    }
  }
  async function download() {
    if (!desktop || busy.value || !latest.value?.installer) return false
    const sequence = ++transferSequence
    phase.value = 'downloading'
    error.value = ''
    downloaded.value = false
    opened.value = false
    canceling.value = false
    received.value = 0
    total.value = latest.value.installer.size
    try {
      await updatesApi.download((progress) => {
        if (sequence !== transferSequence || !transferring.value) return
        phase.value = progress.phase
        received.value = progress.downloaded
        total.value = progress.total
      })
      downloaded.value = true
      received.value = total.value
      return true
    } catch (failure) {
      offline.value = failureCode(failure) === 'OFFLINE_MODE'
      if (failureCode(failure) !== 'UPDATE_CANCELED') error.value = errorMessage(failure)
      return false
    } finally {
      transferSequence++
      phase.value = 'idle'
      canceling.value = false
    }
  }
  async function cancel() {
    if (!transferring.value || canceling.value) return
    canceling.value = true
    try {
      await updatesApi.cancel()
    } catch (failure) {
      canceling.value = false
      error.value = errorMessage(failure)
    }
  }
  async function openInstaller() {
    if (!desktop || busy.value || !downloaded.value) return false
    phase.value = 'opening'
    error.value = ''
    try {
      await updatesApi.openInstaller()
      opened.value = true
      return true
    } catch (failure) {
      error.value = errorMessage(failure)
      if (['UPDATE_CHECKSUM', 'FILESYSTEM_ERROR'].includes(String(failureCode(failure)))) {
        downloaded.value = false
      }
      return false
    } finally {
      phase.value = 'idle'
    }
  }
  async function openRelease() {
    try {
      await updatesApi.openRelease()
    } catch (failure) {
      error.value = errorMessage(failure)
    }
  }
  async function openBrowserDownload() {
    if (!desktop || busy.value || !latest.value?.installer) return false
    try {
      await updatesApi.openBrowserDownload()
      return true
    } catch (failure) {
      error.value = errorMessage(failure)
      return false
    }
  }
  function dismiss() {
    dismissedVersion.value = latest.value?.version ?? ''
  }
  function initialize() {
    if (!desktop || timer) return
    void check()
    timer = setInterval(() => void check(), 24 * 60 * 60 * 1000)
  }
  function dispose() {
    if (timer) clearInterval(timer)
    timer = undefined
  }
  return {
    latest,
    phase,
    checked,
    noPublishedRelease,
    offline,
    error,
    downloaded,
    opened,
    received,
    total,
    canceling,
    dialogOpen,
    busy,
    transferring,
    showBanner,
    percent,
    check,
    download,
    cancel,
    openInstaller,
    openRelease,
    openBrowserDownload,
    dismiss,
    initialize,
    dispose,
  }
})

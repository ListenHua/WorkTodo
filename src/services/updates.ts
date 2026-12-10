import { Channel, invoke } from '@tauri-apps/api/core'

export type UpdateRelease = {
  version: string
  notes: string
  publishedAt: string | null
  installer: { name: string; size: number; url: string; sha256: string } | null
  unavailableReason: string | null
}
export type UpdateCheck = { latestVersion: string | null; update: UpdateRelease | null }
export type DownloadProgress = {
  phase: 'downloading' | 'verifying'
  downloaded: number
  total: number
}
export const updatesApi = {
  check: (manual: boolean) => invoke<UpdateCheck>('updates_check', { manual }),
  download(onProgress: (progress: DownloadProgress) => void) {
    const channel = new Channel<DownloadProgress>()
    channel.onmessage = onProgress
    return invoke<void>('updates_download', { onProgress: channel })
  },
  cancel: () => invoke<void>('updates_cancel'),
  openInstaller: () => invoke<void>('updates_open_installer'),
  openRelease: () => invoke<void>('updates_open_release'),
  openBrowserDownload: () => invoke<void>('updates_open_browser_download'),
}

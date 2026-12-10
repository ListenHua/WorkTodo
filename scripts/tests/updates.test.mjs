import assert from 'node:assert/strict'
import { after, before, beforeEach, test } from 'node:test'
import { createServer } from 'vite'
import { createPinia, setActivePinia } from 'pinia'

let server, useUpdateStore, updatesApi, preferences
const originalTauri = globalThis.isTauri
const latest = () => ({
  version: '0.0.9',
  notes: '测试更新说明',
  publishedAt: '2026-12-09T00:00:00Z',
  installer: {
    name: 'WorkTodo_0.0.9_macos_aarch64.dmg',
    size: 1024,
    url: 'https://github.com/installer',
    sha256: 'ab'.repeat(32),
  },
  unavailableReason: null,
})
before(async () => {
  globalThis.isTauri = true
  server = await createServer({
    server: { middlewareMode: true, hmr: false, watch: null },
    logLevel: 'silent',
  })
  ;({ useUpdateStore } = await server.ssrLoadModule('/src/stores/update.ts'))
  ;({ updatesApi } = await server.ssrLoadModule('/src/services/updates.ts'))
  ;({ preferences } = await server.ssrLoadModule('/src/services/preferences.ts'))
})
after(async () => {
  await server?.close()
  if (originalTauri === undefined) delete globalThis.isTauri
  else globalThis.isTauri = originalTauri
})
beforeEach(() => {
  setActivePinia(createPinia())
  preferences.get = async () => null
  updatesApi.check = async () => ({ latestVersion: '0.0.9', update: latest() })
  updatesApi.download = async () => {}
  updatesApi.cancel = async () => {}
  updatesApi.openInstaller = async () => {}
  updatesApi.openRelease = async () => {}
  updatesApi.openBrowserDownload = async () => {}
})

test('manual check opens release details and an up-to-date result clears stale downloads', async () => {
  const store = useUpdateStore()
  assert.equal(await store.check(true), 'available')
  assert.equal(store.dialogOpen, true)
  assert.equal(store.latest.version, '0.0.9')
  store.downloaded = true
  updatesApi.check = async () => ({ latestVersion: '0.0.8', update: null })
  assert.equal(await store.check(true), 'current')
  assert.equal(store.latest, null)
  assert.equal(store.downloaded, false)
  assert.equal(store.phase, 'idle')
})

test('strict offline migration prevents any native network check', async () => {
  const store = useUpdateStore()
  preferences.get = async (key) => {
    assert.equal(key, 'strict_offline')
    return 'true'
  }
  updatesApi.check = async () => {
    throw new Error('Network must not be called')
  }
  assert.equal(await store.check(true), 'failed')
  assert.equal(store.offline, true)
  assert.match(store.error, /严格离线/)
})

test('automatic failures remain quiet; manual failures retain actionable feedback', async () => {
  const store = useUpdateStore()
  updatesApi.check = async () => {
    throw { code: 'UPDATE_RATE_LIMIT', message: '请稍后重试' }
  }
  assert.equal(await store.check(), 'failed')
  assert.equal(store.error, '')
  assert.equal(store.dialogOpen, false)
  assert.equal(await store.check(true), 'failed')
  assert.equal(store.error, '请稍后重试')
  assert.equal(store.phase, 'idle')
})

test('cancellation stops a pending transfer without reporting a completed download', async () => {
  const store = useUpdateStore()
  store.latest = latest()
  let rejectDownload, progress
  updatesApi.download = (callback) => {
    progress = callback
    return new Promise((_, reject) => {
      rejectDownload = reject
    })
  }
  updatesApi.cancel = async () => rejectDownload({ code: 'UPDATE_CANCELED', message: '下载已取消' })
  const pending = store.download()
  progress({ phase: 'downloading', downloaded: 512, total: 1024 })
  assert.equal(store.percent, 50)
  assert.equal(await store.check(true), null)
  await store.cancel()
  assert.equal(await pending, false)
  assert.equal(store.downloaded, false)
  assert.equal(store.error, '')
  assert.equal(store.phase, 'idle')
  assert.equal(store.canceling, false)
  progress({ phase: 'verifying', downloaded: 1024, total: 1024 })
  assert.equal(store.phase, 'idle')
  let finishNext
  updatesApi.download = () =>
    new Promise((resolve) => {
      finishNext = resolve
    })
  const nextDownload = store.download()
  progress({ phase: 'verifying', downloaded: 1024, total: 1024 })
  assert.equal(store.phase, 'downloading')
  assert.equal(store.percent, 0)
  finishNext()
  await nextDownload
})

test('checksum failures never expose an installation action', async () => {
  const store = useUpdateStore()
  store.latest = latest()
  updatesApi.download = async () => {
    throw { code: 'UPDATE_CHECKSUM', message: '安装包校验失败' }
  }
  assert.equal(await store.download(), false)
  assert.equal(store.downloaded, false)
  assert.equal(await store.openInstaller(), false)
  assert.equal(store.error, '安装包校验失败')
})

test('verified downloads are retained for unchanged releases and can open the installer', async () => {
  const store = useUpdateStore()
  await store.check(true)
  assert.equal(await store.download(), true)
  assert.equal(store.downloaded, true)
  assert.equal(store.percent, 100)
  await store.check(true)
  assert.equal(store.downloaded, true)
  assert.equal(await store.openInstaller(), true)
  assert.equal(store.opened, true)
  assert.equal(store.phase, 'idle')
})

test('a failed second checksum requires downloading again', async () => {
  const store = useUpdateStore()
  store.latest = latest()
  store.downloaded = true
  updatesApi.openInstaller = async () => {
    throw { code: 'UPDATE_CHECKSUM', message: '安装包已发生变化' }
  }
  assert.equal(await store.openInstaller(), false)
  assert.equal(store.downloaded, false)
  assert.equal(store.opened, false)
  assert.equal(store.error, '安装包已发生变化')
})

test('dismissing a release only hides its banner until a different release appears', () => {
  const store = useUpdateStore()
  store.latest = latest()
  assert.equal(store.showBanner, true)
  store.dismiss()
  assert.equal(store.showBanner, false)
  store.latest = { ...latest(), version: '0.0.10' }
  assert.equal(store.showBanner, true)
})

test('browser fallback remains available after network failure and never marks a download as verified', async () => {
  const store = useUpdateStore()
  store.latest = latest()
  updatesApi.download = async () => {
    throw { code: 'UPDATE_PROXY', message: '请检查系统代理' }
  }
  assert.equal(await store.download(), false)
  let opened = 0
  updatesApi.openBrowserDownload = async () => {
    opened++
  }
  assert.equal(await store.openBrowserDownload(), true)
  assert.equal(opened, 1)
  assert.equal(store.downloaded, false)
  assert.equal(store.opened, false)
  assert.equal(store.error, '请检查系统代理')
  assert.equal(await store.openInstaller(), false)
})

test('browser download requires an available installer and reports opener failures', async () => {
  const store = useUpdateStore()
  let calls = 0
  updatesApi.openBrowserDownload = async () => {
    calls++
    throw { code: 'UPDATE_OPEN', message: '无法打开下载链接' }
  }
  assert.equal(await store.openBrowserDownload(), false)
  assert.equal(calls, 0)
  store.latest = latest()
  store.phase = 'checking'
  assert.equal(await store.openBrowserDownload(), false)
  assert.equal(calls, 0)
  store.phase = 'idle'
  assert.equal(await store.openBrowserDownload(), false)
  assert.equal(calls, 1)
  assert.equal(store.error, '无法打开下载链接')
  assert.equal(store.downloaded, false)
})

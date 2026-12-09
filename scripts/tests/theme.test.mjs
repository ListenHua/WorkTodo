import assert from 'node:assert/strict'
import { after, before, beforeEach, test } from 'node:test'
import { createServer } from 'vite'
import { createPinia, setActivePinia } from 'pinia'

let server, palette, useThemeStore, preferences, api, store
let values, variables, context, handlers
const originals = Object.fromEntries(
  ['window', 'document', 'isTauri'].map((key) => [key, globalThis[key]]),
)
const deferred = () => {
  let resolve
  const promise = new Promise((done) => {
    resolve = done
  })
  return { promise, resolve }
}
before(async () => {
  globalThis.isTauri = true
  server = await createServer({
    server: { middlewareMode: true, hmr: false, watch: null },
    logLevel: 'silent',
  })
  palette = await server.ssrLoadModule('/src/theme/palette.ts')
  ;({ useThemeStore } = await server.ssrLoadModule('/src/stores/theme.ts'))
  ;({ preferences } = await server.ssrLoadModule('/src/services/preferences.ts'))
  ;({ api } = await server.ssrLoadModule('/src/services/api.ts'))
})
after(async () => {
  store?.$dispose()
  await server?.close()
  for (const [key, value] of Object.entries(originals)) {
    if (value === undefined) delete globalThis[key]
    else globalThis[key] = value
  }
})
beforeEach(() => {
  store?.$dispose()
  setActivePinia(createPinia())
  values = new Map()
  variables = new Map()
  context = 'workspace-a'
  handlers = new Map()
  globalThis.window = {
    localStorage: { getItem: () => null },
    matchMedia: () => ({
      matches: false,
      addEventListener: (name, callback) => handlers.set(name, callback),
      removeEventListener() {},
    }),
  }
  globalThis.document = {
    documentElement: {
      classList: { toggle() {} },
      dataset: {},
      style: { setProperty: (key, value) => variables.set(key, value) },
    },
    querySelector: () => null,
  }
  api.getStatus = async () => ({ bindingId: context, available: true })
  preferences.get = async (key) => values.get(key) ?? null
  preferences.set = async (key, value, bindingId) => {
    assert.equal(bindingId, context, 'saves must carry the workspace identity')
    values.set(key, value)
  }
  store = useThemeStore()
})

test('normalizes HEX input and rejects alpha, arbitrary CSS, and malformed colors', () => {
  assert.equal(palette.normalizeThemeColor(' #A3F '), '#aa33ff')
  assert.equal(palette.normalizeThemeColor('#1677FF'), '#1677ff')
  for (const input of [
    null,
    42,
    'blue',
    '1677ff',
    '#12345678',
    '#12',
    '#gggggg',
    'var(--accent)',
    '#fff; color:red',
  ])
    assert.equal(palette.normalizeThemeColor(input), null)
})

test('generates readable text, solid controls, and focus colors for both modes and extreme colors', () => {
  const colors = new Set([
    ...palette.themePresets.map((preset) => preset.color),
    '#000000',
    '#ffffff',
    '#ffff00',
    '#ff0000',
    '#00ff00',
    '#0000ff',
  ])
  for (const r of ['00', '55', 'aa', 'ff'])
    for (const g of ['00', '55', 'aa', 'ff'])
      for (const b of ['00', '55', 'aa', 'ff']) colors.add(`#${r}${g}${b}`)
  for (const mode of ['light', 'dark']) {
    const surface = mode === 'light' ? '#ffffff' : '#1a1a1a'
    const background = mode === 'light' ? '#f8f8f8' : '#101010'
    for (const color of colors) {
      const result = palette.createThemePalette(color, mode)
      for (const token of Object.values(result)) assert.match(token, /^#[a-f\d]{6}$/)
      for (const bg of [surface, background, result.soft, result.softHover])
        assert.ok(palette.contrastRatio(result.text, bg) >= 4.5, `${mode} ${color}: text on ${bg}`)
      for (const bg of [result.primary, result.hover, result.pressed])
        assert.ok(
          palette.contrastRatio(result.contrast, bg) >= (result.contrast === '#ffffff' ? 3 : 7),
          `${mode} ${color}: foreground on ${bg}`,
        )
      for (const bg of [surface, background])
        assert.ok(palette.contrastRatio(result.focus, bg) >= 3, `${mode} ${color}: focus on ${bg}`)
      if (mode === 'light') assert.equal(result.primary, color)
    }
  }
  assert.equal(palette.createThemePalette('#1677ff', 'light').soft, '#e8f1ff')
  assert.deepEqual(
    palette.createThemePalette('invalid', 'light'),
    palette.createThemePalette(palette.DEFAULT_THEME_COLOR, 'light'),
  )
})

test('dark fills use white foregrounds and light fills use black in either appearance mode', () => {
  for (const mode of ['light', 'dark']) {
    for (const color of ['#1677ff', '#722ed1', '#262626', '#000000'])
      assert.equal(palette.createThemePalette(color, mode).contrast, '#ffffff', `${mode} ${color}`)
    for (const color of ['#ffffff', '#ffff00', '#e6f4ff', '#aabbcc'])
      assert.equal(palette.createThemePalette(color, mode).contrast, '#000000', `${mode} ${color}`)
  }
})

test('CSS variables and Naive UI use the same palette, including teleported controls', async () => {
  await store.hydrate()
  for (const color of ['#1677ff', '#722ed1', '#ffff00', '#e6f4ff']) {
    await store.setColor(color)
    for (const mode of ['light', 'dark']) {
      await store.setTheme(mode)
      const expected = palette.createThemePalette(color, mode)
      assert.equal(variables.get('--accent'), expected.primary)
      assert.equal(variables.get('--accent-soft'), expected.soft)
      assert.equal(variables.get('--accent-soft-hover'), expected.softHover)
      assert.equal(variables.get('--accent-text'), expected.text)
      assert.equal(variables.get('--accent-contrast'), expected.contrast)
      assert.equal(variables.get('--nav-active'), expected.text)
      assert.equal(store.overrides.common.primaryColor, expected.primary)
      for (const state of ['', 'Hover', 'Pressed', 'Focus', 'Disabled'])
        assert.equal(store.overrides.Button[`textColor${state}Primary`], expected.contrast)
      assert.equal(store.overrides.Checkbox.checkMarkColor, expected.contrast)
      assert.equal(store.overrides.Switch.textColor, expected.contrast)
      assert.equal(store.overrides.DatePicker.itemTextColorActive, expected.contrast)
      assert.equal(store.overrides.InternalSelectMenu.optionColorActive, expected.soft)
      assert.equal(store.overrides.InternalSelectMenu.optionTextColorActive, expected.text)
    }
  }
})

test('missing and invalid saved colors default to blue; existing appearance is retained', async () => {
  values.set('appearance', 'dark')
  await store.hydrate()
  assert.equal(store.color, '#1677ff')
  assert.equal(store.preference, 'dark')
  values.set('theme_color', 'invalid')
  await store.hydrate()
  assert.equal(store.color, '#1677ff')
  values.set('theme_color', '#722ED1')
  await store.hydrate()
  assert.equal(store.color, '#722ed1')
  handlers.get('change')({ matches: false })
  assert.equal(store.mode, 'dark')
  await store.setTheme('system')
  handlers.get('change')({ matches: true })
  assert.equal(store.mode, 'dark')
  assert.equal(store.color, '#722ed1')
})

test('preview and cancellation never write to preferences; a confirmed color persists', async () => {
  await store.hydrate()
  store.preview('#722ed1')
  assert.equal(store.activeColor, '#722ed1')
  assert.equal(store.color, '#1677ff')
  assert.equal(values.has('theme_color'), false)
  store.preview(null)
  assert.equal(store.activeColor, '#1677ff')
  assert.equal(await store.setColor('#ABC'), true)
  assert.equal(values.get('theme_color'), '#aabbcc')
  assert.equal(await store.setColor('invalid'), false)
  assert.equal(store.color, '#aabbcc')
})

test('a delayed own preference read cannot overwrite the latest queued color', async () => {
  await store.hydrate()
  const writing = deferred()
  const normalWrite = preferences.set
  preferences.set = async (...args) => {
    await writing.promise
    await normalWrite(...args)
  }
  const first = store.setColor('#722ed1')
  await Promise.resolve()
  const second = store.setColor('#08979c')
  const staleRead = deferred()
  preferences.get = async (key) => (key === 'theme_color' ? staleRead.promise : null)
  const hydration = store.hydrate()
  await Promise.resolve()
  writing.resolve()
  await Promise.all([first, second])
  staleRead.resolve('#722ed1')
  await hydration
  assert.equal(store.color, '#08979c')
  assert.equal(values.get('theme_color'), '#08979c')
  assert.equal(store.savingColor, false)
})

test('save errors preserve the selected color and support retry', async () => {
  await store.hydrate()
  const normalWrite = preferences.set
  preferences.set = async () => {
    throw new Error('read-only workspace')
  }
  assert.equal(await store.setColor('#722ed1'), false)
  assert.equal(store.color, '#722ed1')
  assert.match(store.error, /未能保存/)
  await store.hydrate()
  assert.equal(store.color, '#722ed1')
  preferences.set = normalWrite
  await store.retry()
  assert.equal(store.error, '')
  assert.equal(values.get('theme_color'), '#722ed1')
})

test('workspace changes cancel previews and discard queued writes from the former workspace', async () => {
  await store.hydrate()
  const firstGate = deferred()
  const writes = []
  preferences.set = async (key, value, bindingId) => {
    writes.push({ key, value, bindingId })
    await firstGate.promise
    if (bindingId !== context) throw new Error('workspace changed')
  }
  const first = store.setColor('#722ed1')
  await Promise.resolve()
  await Promise.resolve()
  const second = store.setColor('#08979c')
  store.preview('#ffff00')
  context = 'workspace-b'
  values.set('theme_color', '#389e0d')
  values.set('appearance', 'dark')
  await store.hydrate()
  firstGate.resolve()
  await Promise.all([first, second])
  assert.equal(store.bindingId, 'workspace-b')
  assert.equal(store.activeColor, '#389e0d')
  assert.equal(store.mode, 'dark')
  assert.equal(store.error, '')
  assert.equal(writes.length, 1)
  assert.equal(writes[0].bindingId, 'workspace-a')
})

test('reads spanning a workspace change never apply a mixed set of preferences', async () => {
  await store.hydrate()
  const gate = deferred()
  preferences.get = async () => gate.promise
  const loading = store.hydrate()
  await Promise.resolve()
  context = 'workspace-b'
  gate.resolve('#722ed1')
  await loading
  assert.equal(store.color, '#1677ff')
  preferences.get = async (key) => (key === 'theme_color' ? '#389e0d' : 'light')
  await store.hydrate()
  assert.equal(store.color, '#389e0d')
})

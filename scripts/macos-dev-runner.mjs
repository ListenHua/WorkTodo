import { spawn, spawnSync } from 'node:child_process'
import {
  constants,
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  renameSync,
  rmSync,
} from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const projectRoot = fileURLToPath(new URL('../', import.meta.url))

function macOSTool(command, args, message, input) {
  const result = spawnSync(command, args, { input, encoding: 'utf8' })
  if (result.error) throw new Error(`${message}：${result.error.message}`, { cause: result.error })
  if (result.status !== 0) {
    throw new Error(`${message}：${result.stderr?.trim() || result.signal || result.status}`)
  }
  return result.stdout
}

// NSOpenPanel needs a real main bundle to pick the app's language. Build that
// bundle on fresh inodes, then sign all metadata and resources before publishing
// it. Overwriting a previously launched Mach-O can leave stale signature caches.
export function prepareMacOSDevBundle(binaryPath, root = projectRoot) {
  const config = JSON.parse(readFileSync(join(root, 'src-tauri/tauri.conf.json'), 'utf8'))
  const plist = macOSTool(
    '/usr/bin/plutil',
    ['-convert', 'json', '-o', '-', join(root, 'src-tauri/Info.plist')],
    '无法读取原生语言配置',
  )
  const parent = join(dirname(resolve(binaryPath)), 'worktodo-dev')
  mkdirSync(parent, { recursive: true })
  const staging = mkdtempSync(join(parent, '.prepare-'))
  const bundle = join(staging, `${config.productName}.app`)
  const destination = join(parent, `${config.productName}.app`)
  const previous = join(staging, 'previous.app')
  const contents = join(bundle, 'Contents')
  let replacing = false
  let published = false
  try {
    const executable = join(contents, 'MacOS', config.productName)
    mkdirSync(dirname(executable), { recursive: true })
    mkdirSync(join(contents, 'Resources'), { recursive: true })
    copyFileSync(binaryPath, executable, constants.COPYFILE_FICLONE)
    copyFileSync(join(root, 'src-tauri/icons/icon.icns'), join(contents, 'Resources/icon.icns'))

    const info = {
      ...JSON.parse(plist),
      CFBundleExecutable: config.productName,
      CFBundleIdentifier: config.identifier,
      CFBundleName: config.productName,
      CFBundleDisplayName: config.productName,
      CFBundlePackageType: 'APPL',
      CFBundleShortVersionString: config.version,
      CFBundleVersion: config.version,
      CFBundleIconFile: 'icon.icns',
      LSMinimumSystemVersion: config.bundle.macOS.minimumSystemVersion,
      NSHighResolutionCapable: true,
    }
    macOSTool(
      '/usr/bin/plutil',
      ['-convert', 'xml1', '-o', join(contents, 'Info.plist'), '-'],
      '无法生成 macOS 开发应用配置',
      JSON.stringify(info),
    )
    // A linker signature covers the standalone executable only. Seal the final
    // .app too; ad-hoc signing needs no developer certificate or account.
    macOSTool(
      '/usr/bin/codesign',
      ['--force', '--sign', '-', '--timestamp=none', bundle],
      'macOS 开发应用签名失败',
    )
    macOSTool(
      '/usr/bin/codesign',
      ['--verify', '--deep', '--strict', bundle],
      'macOS 开发应用签名校验失败',
    )
    if (existsSync(destination)) {
      renameSync(destination, previous)
      replacing = true
    }
    try {
      renameSync(bundle, destination)
      published = true
    } catch (error) {
      if (replacing) {
        renameSync(previous, destination)
        replacing = false
      }
      throw error
    }
    return join(destination, 'Contents/MacOS', config.productName)
  } finally {
    // If rollback itself failed, keep the previous bundle for manual recovery.
    if (!replacing || published) rmSync(staging, { recursive: true, force: true })
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    const [binaryPath, ...args] = process.argv.slice(2)
    if (!binaryPath) throw new Error('缺少 macOS 开发程序路径')
    const executable = prepareMacOSDevBundle(binaryPath)
    const child = spawn(executable, args, { stdio: 'inherit' })
    // Keep Cargo/Tauri's hot reload and Ctrl+C lifecycle attached to the app.
    for (const signal of ['SIGINT', 'SIGTERM', 'SIGHUP']) {
      process.on(signal, () => child.kill(signal))
    }
    child.on('error', (error) => {
      console.error(error.message)
      process.exit(1)
    })
    child.on('exit', (code, signal) => {
      if (signal) {
        process.removeAllListeners(signal)
        process.kill(process.pid, signal)
      } else {
        process.exit(code ?? 1)
      }
    })
  } catch (error) {
    console.error(error.message)
    process.exit(1)
  }
}

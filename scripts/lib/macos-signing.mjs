import { execFileSync, spawnSync } from 'node:child_process'

const notaryVariables = [
  'APPLE_ID',
  'APPLE_PASSWORD',
  'APPLE_TEAM_ID',
  'APPLE_API_KEY',
  'APPLE_API_ISSUER',
  'APPLE_API_KEY_PATH',
]

export function prepareMacSigning(env, { required = false, disabled = false } = {}) {
  if (required && disabled) throw new Error('需要 Apple 公证的构建不能使用 --no-sign')
  if (disabled) {
    env.APPLE_SIGNING_IDENTITY = '-'
    for (const name of [...notaryVariables, 'APPLE_CERTIFICATE', 'APPLE_CERTIFICATE_PASSWORD'])
      delete env[name]
    return false
  }
  for (const name of notaryVariables) {
    if (!env[name]?.trim()) delete env[name]
  }
  env.APPLE_SIGNING_IDENTITY = env.APPLE_SIGNING_IDENTITY?.trim() || '-'
  const developerId = env.APPLE_SIGNING_IDENTITY.startsWith('Developer ID Application:')
  const hasNotaryCredentials = notaryVariables.some((name) => !!env[name]?.trim())
  if (required && !developerId)
    throw new Error(
      '请配置 APPLE_SIGNING_IDENTITY 为 Developer ID Application 证书名称；临时签名仍需手动信任',
    )
  if (hasNotaryCredentials && !developerId)
    throw new Error(
      'Apple 公证需要 Developer ID Application 签名，请配置 APPLE_SIGNING_IDENTITY，或使用 --no-sign 构建内部测试包',
    )
  if (required || hasNotaryCredentials) {
    const appleId = ['APPLE_ID', 'APPLE_PASSWORD', 'APPLE_TEAM_ID']
    const apiKey = ['APPLE_API_KEY', 'APPLE_API_ISSUER', 'APPLE_API_KEY_PATH']
    const complete = (names) => names.every((name) => !!env[name]?.trim())
    const names = complete(appleId)
      ? appleId
      : complete(apiKey)
        ? apiKey
        : env.APPLE_ID
          ? appleId
          : apiKey
    const missing = names.filter((name) => !env[name]?.trim())
    if (missing.length)
      throw new Error(
        `缺少 Apple 公证凭据：${missing.join('、')}；请配置 Apple ID 专用密码与 Team ID，或完整的 App Store Connect API 密钥`,
      )
    // Pass exactly one complete set; Tauri treats even empty inherited values as credentials.
    for (const name of names === appleId ? apiKey : appleId) delete env[name]
    return true
  }
  return false
}

export function verifyMacApplication(
  app,
  { requireDeveloperId = false, requireNotarization = false } = {},
) {
  try {
    execFileSync('codesign', ['--verify', '--deep', '--strict', app], { stdio: 'pipe' })
  } catch (error) {
    throw new Error(`Mac 应用完整性校验失败：${app}\n${error.stderr?.toString() ?? error.message}`)
  }
  const inspection = spawnSync('codesign', ['-d', '--verbose=4', app], { encoding: 'utf8' })
  if (inspection.error || inspection.status !== 0) throw new Error('无法读取 Mac 应用签名')
  const signature = inspection.stderr
  if (signature.includes('Authority=Developer ID Application:')) {
    if (requireNotarization) {
      try {
        execFileSync('xcrun', ['stapler', 'validate', app], { stdio: 'pipe' })
        execFileSync('spctl', ['--assess', '--type', 'execute', '--verbose=4', app], {
          stdio: 'pipe',
        })
      } catch (error) {
        throw new Error(
          `Mac 应用尚未通过公证票据或 Gatekeeper 校验，不能作为免手动信任的安装包：${app}\n${error.stderr?.toString() ?? error.message}`,
        )
      }
    }
    return 'verified'
  }
  if (requireDeveloperId || requireNotarization)
    throw new Error('正式 Mac 构建必须使用 Developer ID 签名')
  if (signature.includes('Signature=adhoc') && !signature.includes('linker-signed')) return 'adhoc'
  throw new Error('Mac 应用需要完整的 ad-hoc 或 Developer ID 签名')
}

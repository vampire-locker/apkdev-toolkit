// Packaging-only helpers. Certificate material stays in the OS stores.
import { createHash } from 'node:crypto'
import { copyFileSync, existsSync, readFileSync, writeFileSync } from 'node:fs'
import { basename, join } from 'node:path'
import { releasePaths, root } from './toolchain.mjs'

export function checkLocalPaths(file, vars) {
  const data = readFileSync(file)
  for (const [path] of releasePaths(vars)) {
    for (const spelling of new Set([path, path.replaceAll('\\', '/')])) {
      if (data.includes(spelling) || data.includes(Buffer.from(spelling, 'utf16le'))) {
        throw new Error(basename(file) + ' 中仍含构建机绝对路径，请排查后再发布。')
      }
    }
  }
}

export function copyNotices(destination, source = root) {
  const notices = 'THIRD_PARTY_NOTICES.txt'
  if (!existsSync(join(source, notices))) throw new Error('缺少第三方许可文件 ' + notices)
  copyFileSync(join(source, notices), join(destination, notices))
  const names = [notices]
  if (existsSync(join(source, 'LICENSE'))) {
    copyFileSync(join(source, 'LICENSE'), join(destination, 'LICENSE.txt'))
    names.push('LICENSE.txt')
  }
  return names
}

export function writeChecksums(stage, names) {
  const lines = names.filter(name => /\.(zip|exe)$/i.test(name)).sort().map(name => {
    const digest = createHash('sha256').update(readFileSync(join(stage, name))).digest('hex')
    return digest + '  ' + name
  })
  writeFileSync(join(stage, 'SHA256SUMS'), lines.join('\n') + '\n')
}

export function signMac(run, app, stage, vars) {
  const identity = vars.APKDEV_MAC_SIGN_IDENTITY?.trim()
  const profile = vars.APKDEV_MAC_NOTARY_PROFILE?.trim()
  if (profile && (!identity || identity === '-')) {
    throw new Error('Apple 公证需要先配置签名身份 APKDEV_MAC_SIGN_IDENTITY。')
  }
  const options = identity && identity !== '-'
    ? ['--sign', identity, '--options', 'runtime', '--timestamp']
    : ['--sign', '-', '--timestamp=none']
  run('codesign', ['--force', ...options, app])
  run('codesign', ['--verify', '--strict', app])
  if (!profile) return

  // Only explicit opt-in uploads a build. Staple before creating the final zip.
  const upload = join(stage, 'notary-submission.zip')
  run('ditto', ['-c', '-k', '--keepParent', app, upload])
  const response = run('xcrun', ['notarytool', 'submit', upload, '--keychain-profile', profile,
    '--wait', '--output-format', 'json'], { capture: true })
  const result = JSON.parse(response)
  if (result.status !== 'Accepted') throw new Error('Apple 公证未通过，提交编号 ' + result.id)
  run('xcrun', ['stapler', 'staple', app])
  run('xcrun', ['stapler', 'validate', app])
  run('codesign', ['--verify', '--strict', app])
}

export function windowsSigner(vars, platform = process.platform) {
  const fingerprint = vars.APKDEV_WIN_CERT_SHA1?.trim()
  const timestamp = vars.APKDEV_WIN_TIMESTAMP_URL?.trim()
  if (!fingerprint && !timestamp) return null
  if (platform !== 'win32') throw new Error('Windows 正式签名需要在 Windows 上使用 SignTool 构建。')
  if (!/^[0-9a-f]{40}$/i.test(fingerprint || '')) {
    throw new Error('请用 APKDEV_WIN_CERT_SHA1 指定当前用户证书库中的 40 位证书指纹。')
  }
  if (!timestamp || URL.parse(timestamp)?.protocol !== 'https:') {
    throw new Error('请用 APKDEV_WIN_TIMESTAMP_URL 指定 HTTPS 时间戳服务。')
  }
  // SHA-1 identifies the certificate. The file and timestamp digests use SHA-256.
  const tool = vars.APKDEV_SIGNTOOL?.trim() || 'signtool.exe'
  return (run, path) => {
    run(tool, ['sign', '/sha1', fingerprint, '/fd', 'SHA256', '/tr', timestamp, '/td', 'SHA256', path])
    run(tool, ['verify', '/pa', path])
  }
}

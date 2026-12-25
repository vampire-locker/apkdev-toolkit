// Parse only dedicated tool output. Command lines and the scrolling log are
// deliberately excluded: they may be truncated, or contain similar text.
function attributes(line = '') {
  const fields = {}
  for (const [, key, value] of line.matchAll(/(?:^|\s)(\w+)='(.*?)'(?=\s+[\w-]+='|\s*$)/g)) {
    fields[key] = value.replace(/\\'/g, "'")
  }
  return fields
}

function present(rows) {
  return rows.filter(([, value]) => value !== '' && value != null)
}

export function packageFromBadging(badging) {
  return attributes(badging.find(line => line.startsWith('package:'))).name ?? ''
}

export function apkInfo({ badging, bytes }, input, locale = 'zh-CN') {
  const en = locale === 'en'
  const line = prefix => badging.find(item => item.startsWith(prefix)) ?? ''
  const value = prefix => line(prefix).slice(prefix.length).trim().replace(/^'|'$/g, '').replace(/\\'/g, "'")
  const pkg = attributes(line('package:'))
  const name = value('application-label:') || attributes(line('application:')).label ||
    (en
      ? value('application-label-en:') || value('application-label-zh-CN:') || value('application-label-zh:')
      : value('application-label-zh-CN:') || value('application-label-zh:') || value('application-label-en:'))
  const abi = Array.from(line('native-code:').matchAll(/'([^']+)'/g), m => m[1])
  const permissions = new Set()
  for (const item of badging) {
    if (!/^uses-permission(?:-sdk-\d+)?:/.test(item)) continue
    const permission = attributes(item).name
    if (permission) permissions.add(permission)
  }
  return {
    title: en ? 'APK Info' : 'APK 信息',
    rows: present([
      [en ? 'App Name' : '应用名称', name],
      [en ? 'Package' : '包名', pkg.name],
      [en ? 'Version Name' : '版本名称', pkg.versionName],
      [en ? 'Version Code' : '版本号', pkg.versionCode],
      [en ? 'Min SDK' : '最低 SDK', value('sdkVersion:')],
      [en ? 'Target SDK' : '目标 SDK', value('targetSdkVersion:')],
      [en ? 'Compile SDK' : '编译 SDK', pkg.compileSdkVersion],
      [en ? 'Launch Activity' : '启动 Activity', attributes(line('launchable-activity:')).name],
      [en ? 'ABIs' : '支持的 ABI', abi.join(', ')],
      [en ? 'File Size' : '文件大小', bytes >= 1048576 ? (bytes / 1048576).toFixed(2) + ' MiB' : bytes + ' B'],
      [en ? 'File Path' : '文件路径', input],
    ]),
    permissions: [...permissions],
  }
}

const certLabelsZh = {
  'certificate DN': '证书 DN',
  'certificate SHA-256 digest': '证书 SHA-256',
  'certificate SHA-1 digest': '证书 SHA-1',
  'certificate MD5 digest': '证书 MD5',
  'key algorithm': '密钥算法',
  'key size (bits)': '密钥位数',
  'public key SHA-256 digest': '公钥 SHA-256',
  'public key SHA-1 digest': '公钥 SHA-1',
  'public key MD5 digest': '公钥 MD5',
}

const certLabelsEn = {
  'certificate DN': 'Certificate DN',
  'certificate SHA-256 digest': 'Cert SHA-256',
  'certificate SHA-1 digest': 'Cert SHA-1',
  'certificate MD5 digest': 'Cert MD5',
  'key algorithm': 'Key Algorithm',
  'key size (bits)': 'Key Size (bits)',
  'public key SHA-256 digest': 'Public Key SHA-256',
  'public key SHA-1 digest': 'Public Key SHA-1',
  'public key MD5 digest': 'Public Key MD5',
}

export function signingInfo({ signature, alias, output }, locale = 'zh-CN') {
  const en = locale === 'en'
  const certLabels = en ? certLabelsEn : certLabelsZh
  const passed = signature.status === 'passed'
  const rows = [
    [en ? 'Output File' : '输出文件', output],
    [en ? 'Key Alias' : '密钥别名', alias],
  ]
  if (passed) {
    const schemes = []
    const signers = new Map()
    for (const line of signature.details) {
      const scheme = line.match(/^Verified using (v[\d.]+) scheme\b.*:\s*true$/i)
      if (scheme) schemes.push(scheme[1])
      const match = line.match(/^Signer #(\d+) ([^:]+):\s*(.+)$/)
      if (!match || !Object.hasOwn(certLabels, match[2])) continue
      const [, id, field, value] = match
      if (!signers.has(id)) signers.set(id, [])
      signers.get(id).push([certLabels[field], value])
    }
    rows.push([en ? 'Schemes' : '签名方案', schemes.join(', ')])
    for (const [id, entries] of signers) {
      const prefix = signers.size > 1 ? '#' + id + ' ' : ''
      for (const [label, value] of entries) rows.push([prefix + label, value])
    }
  }
  return {
    title: en ? 'Signing Result' : '签名结果',
    passed,
    warning: passed ? '' : signature.message,
    rows: present(rows),
  }
}

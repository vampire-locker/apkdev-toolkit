export function formatPlatform(os, arch) {
  const labels = {
    macos: 'macOS',
    windows: 'Windows',
    linux: 'Linux',
  }
  const osLabel = labels[String(os || '').toLowerCase()] || os || 'Unknown'
  return arch ? `${osLabel} (${arch})` : osLabel
}

export function formatDiagnostics({
  version = '1.0.0',
  os = '',
  arch = '',
  theme = 'system',
  resolvedTheme = 'light',
  locale = 'system',
  resolvedLocale = 'zh-CN',
  envStatus = '',
  checks = [],
} = {}) {
  const lines = [
    `APKDev: v${version}`,
    `Platform: ${formatPlatform(os, arch)}`,
    `Appearance: ${theme} (${resolvedTheme})`,
    `Language: ${locale} (${resolvedLocale})`,
  ]
  if (Array.isArray(checks) && checks.length > 0) {
    const summary = checks
      .map(c => `${c.name}: ${c.available ? 'ok' : 'missing'}`)
      .join(', ')
    lines.push(`Environment: ${envStatus || 'checked'} (${summary})`)
  } else {
    lines.push(`Environment: ${envStatus || 'unchecked'}`)
  }
  return lines.join('\n')
}

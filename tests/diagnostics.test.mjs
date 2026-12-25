import assert from 'node:assert/strict'
import { test } from 'node:test'
import { formatDiagnostics, formatPlatform } from '../src/diagnostics.js'

test('formatPlatform normalizes os names and arch', () => {
  assert.equal(formatPlatform('macos', 'aarch64'), 'macOS (aarch64)')
  assert.equal(formatPlatform('windows', 'x86_64'), 'Windows (x86_64)')
  assert.equal(formatPlatform('linux', ''), 'Linux')
})

test('formatDiagnostics emits sanitized summary without paths or secrets', () => {
  const out = formatDiagnostics({
    version: '1.0.0',
    os: 'macos',
    arch: 'aarch64',
    theme: 'system',
    resolvedTheme: 'dark',
    locale: 'en',
    resolvedLocale: 'en',
    envStatus: 'ready',
    checks: [
      { name: 'java', available: true, detail: '/Users/secret/jdk/bin/java' },
      { name: 'adb', available: false, detail: 'missing' },
    ],
  })
  assert.match(out, /APKDev: v1\.0\.0/)
  assert.match(out, /Platform: macOS \(aarch64\)/)
  assert.match(out, /java: ok, adb: missing/)
  assert.doesNotMatch(out, /\/Users\/secret/)
})

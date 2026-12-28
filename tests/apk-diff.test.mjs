import assert from 'node:assert/strict'
import { test } from 'node:test'
import { buildDiffAiContext, buildDiffMarkdown, filterDiffEntries } from '../src/apkDiff.js'

const sampleDiff = {
  basePath: '/tmp/app-1.0.apk',
  targetPath: '/tmp/app-1.1.apk',
  baseFileSize: 1000000,
  targetFileSize: 1204800,
  fileSizeDelta: 204800,
  addedCount: 1,
  removedCount: 1,
  modifiedCount: 1,
  unchangedCount: 40,
  metadata: {
    aaptAvailable: true,
    base: { packageName: 'com.demo.app', versionName: '1.0', versionCode: '10', minSdk: '24', targetSdk: '34', abis: ['arm64-v8a'] },
    target: { packageName: 'com.demo.app', versionName: '1.1', versionCode: '11', minSdk: '24', targetSdk: '35', abis: ['arm64-v8a'] },
    permissionsAdded: ['android.permission.POST_NOTIFICATIONS'],
    permissionsRemoved: ['android.permission.READ_PHONE_STATE'],
  },
  signature: {
    apksignerAvailable: true,
    certChanged: true,
    base: { status: 'passed', schemes: ['v2'], certSha256: ['AAAA'] },
    target: { status: 'passed', schemes: ['v2', 'v3'], certSha256: ['BBBB'] },
  },
  categories: [
    { id: 'dex', baseCount: 1, targetCount: 1, baseCompressed: 300000, targetCompressed: 450000, compressedDelta: 150000 },
    { id: 'lib', baseCount: 0, targetCount: 1, baseCompressed: 0, targetCompressed: 54800, compressedDelta: 54800 },
  ],
  entries: [
    { path: 'classes.dex', category: 'dex', status: 'modified', baseCompressed: 300000, targetCompressed: 450000, compressedDelta: 150000 },
    { path: 'lib/arm64-v8a/libextra.so', category: 'lib', status: 'added', baseCompressed: 0, targetCompressed: 54800, compressedDelta: 54800 },
    { path: 'assets/legacy.json', category: 'assets', status: 'removed', baseCompressed: 4000, targetCompressed: 0, compressedDelta: -4000 },
  ],
}

test('filterDiffEntries filters by status, category, and query', () => {
  assert.equal(filterDiffEntries(sampleDiff.entries, { status: 'added' }).length, 1)
  assert.equal(filterDiffEntries(sampleDiff.entries, { category: 'dex' }).length, 1)
  assert.equal(filterDiffEntries(sampleDiff.entries, { query: 'legacy' }).length, 1)
  assert.equal(filterDiffEntries(sampleDiff.entries, { status: 'removed', category: 'lib' }).length, 0)
})

test('buildDiffMarkdown renders complete bilingual reports with certificate warning', () => {
  const zh = buildDiffMarkdown(sampleDiff, 'zh-CN')
  assert.match(zh, /# APK 差异对比报告/)
  assert.match(zh, /POST_NOTIFICATIONS/)
  assert.match(zh, /READ_PHONE_STATE/)
  assert.match(zh, /无法直接覆盖安装/)
  assert.match(zh, /libextra\.so/)

  const en = buildDiffMarkdown(sampleDiff, 'en')
  assert.match(en, /# APK Diff Report/)
  assert.match(en, /Added Permissions/)
  assert.match(en, /Signing certificate or status changed/)
  assert.match(en, /classes\.dex/)
})

test('buildDiffAiContext strips local paths, includes 16 KB ELF diff, and buildDiffMarkdown appends AI turns', () => {
  const withElf = {
    ...sampleDiff,
    basePath: '/Users/secret/builds/app-1.0.apk',
    targetPath: '/Users/secret/builds/app-1.1.apk',
    baseElf: { status: 'passed', summary: { libs64: 1, misaligned64: 0 }, misalignedPaths: [] },
    targetElf: { status: 'misaligned', summary: { libs64: 2, misaligned64: 1 }, misalignedPaths: ['lib/arm64-v8a/libextra.so'] },
  }
  const ctx = buildDiffAiContext(withElf, 'zh-CN')
  assert.doesNotMatch(ctx, /\/Users\/secret/)
  assert.match(ctx, /app-1\.0\.apk/)
  assert.match(ctx, /新增未对齐/)
  assert.match(ctx, /lib\/arm64-v8a\/libextra\.so/)
  assert.match(ctx, /POST_NOTIFICATIONS/)

  const report = buildDiffMarkdown(withElf, 'en', [{ question: 'Risk check', answer: 'Certificate changed.' }])
  assert.match(report, /## AI Risk & Attribution Review/)
  assert.match(report, /Certificate changed\./)
})

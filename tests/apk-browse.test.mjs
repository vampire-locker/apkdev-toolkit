import assert from 'node:assert/strict'
import { test } from 'node:test'
import {
  buildDirectoryView,
  compressionRatio,
  filterEntries,
  formatBytes,
  formatJsonPreview,
  formatSignedBytes,
  isPreviewablePath,
  sortEntries,
} from '../src/apkBrowse.js'

const sampleEntries = [
  { path: 'classes.dex', size: 100000, compressedSize: 40000, method: 'Deflated', category: 'dex' },
  { path: 'lib/arm64-v8a/liba.so', size: 80000, compressedSize: 80000, method: 'Stored', category: 'lib' },
  { path: 'lib/arm64-v8a/libb.so', size: 30000, compressedSize: 15000, method: 'Deflated', category: 'lib' },
  { path: 'res/drawable/icon.png', size: 5000, compressedSize: 5000, method: 'Stored', category: 'res' },
]

test('formatBytes, formatSignedBytes, and compressionRatio format sizes predictably', () => {
  assert.equal(formatBytes(0), '0 B')
  assert.equal(formatBytes(1536), '1.5 KB')
  assert.equal(formatBytes(2 * 1024 * 1024), '2.00 MB')
  assert.equal(formatSignedBytes(2048), '+2.0 KB')
  assert.equal(formatSignedBytes(-1024), '-1.0 KB')
  assert.equal(formatSignedBytes(0), '0 B')
  assert.equal(compressionRatio(1000, 400), '-60%')
  assert.equal(compressionRatio(1000, 1000), '0%')
})

test('filterEntries and sortEntries filter by query, category, and compression', () => {
  assert.equal(filterEntries(sampleEntries, { category: 'lib' }).length, 2)
  assert.equal(filterEntries(sampleEntries, { compression: 'Stored' }).length, 2)
  assert.equal(filterEntries(sampleEntries, { query: 'LIBB' }).length, 1)

  const byCompressed = sortEntries(sampleEntries, 'compressed')
  assert.equal(byCompressed[0].path, 'lib/arm64-v8a/liba.so')

  const bySize = sortEntries(sampleEntries, 'size')
  assert.equal(bySize[0].path, 'classes.dex')

  const byName = sortEntries(sampleEntries, 'name')
  assert.equal(byName[0].path, 'classes.dex')
})

test('buildDirectoryView aggregates nested folders and produces breadcrumbs', () => {
  const root = buildDirectoryView(sampleEntries, '', 'compressed')
  assert.equal(root.breadcrumbs.length, 0)
  assert.equal(root.folders.length, 2)
  assert.equal(root.folders[0].name, 'lib')
  assert.equal(root.folders[0].count, 2)
  assert.equal(root.folders[0].size, 110000)
  assert.equal(root.files.length, 1)
  assert.equal(root.files[0].name, 'classes.dex')

  const arm = buildDirectoryView(sampleEntries, 'lib/arm64-v8a/', 'compressed')
  assert.deepEqual(arm.breadcrumbs.map(b => b.name), ['lib', 'arm64-v8a'])
  assert.equal(arm.folders.length, 0)
  assert.equal(arm.files.length, 2)
  assert.equal(arm.files[0].name, 'liba.so')
})

test('isPreviewablePath and formatJsonPreview detect previewable text/images and pretty-print JSON', () => {
  assert.equal(isPreviewablePath('assets/sdk_config.json'), true)
  assert.equal(isPreviewablePath('assets/channel'), true)
  assert.equal(isPreviewablePath('META-INF/MANIFEST.MF'), true)
  assert.equal(isPreviewablePath('res/drawable/ic_launcher.png'), true)
  assert.equal(isPreviewablePath('AndroidManifest.xml'), true)
  assert.equal(isPreviewablePath('res/layout/activity_main.xml'), true)
  assert.equal(isPreviewablePath('resources.arsc'), false)
  assert.equal(isPreviewablePath('lib/arm64-v8a/libdemo.so'), false)
  assert.equal(isPreviewablePath('classes.dex'), false)

  assert.equal(formatJsonPreview('{"a":1}'), '{\n  "a": 1\n}')
  assert.equal(formatJsonPreview('plain text'), null)
  assert.equal(formatJsonPreview('{broken'), null)
})

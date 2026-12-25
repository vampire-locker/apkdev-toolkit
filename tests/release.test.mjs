import assert from 'node:assert/strict'
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { test } from 'node:test'
import { checkLocalPaths, copyNotices, signMac, windowsSigner, writeChecksums } from '../scripts/release.mjs'
import { releaseEnv, root } from '../scripts/toolchain.mjs'

function temporary(t) {
  const dir = mkdtempSync(join(tmpdir(), 'apkdev 打包 '))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  return dir
}

test('release remaps workspaces and Cargo caches, preserving user flags and paths containing spaces', t => {
  const cache = temporary(t)
  const vars = Object.freeze({ CARGO_HOME: cache, RUSTFLAGS: '-C debug-assertions=no' })
  const mac = releaseEnv('aarch64-apple-darwin', vars).CARGO_ENCODED_RUSTFLAGS.split('\x1f')
  assert.deepEqual(mac.slice(0, 2), ['-C', 'debug-assertions=no'])
  assert.ok(mac.includes('--remap-path-prefix=' + resolve(root) + '=/src/apkdev'))
  assert.ok(mac.includes('--remap-path-prefix=' + cache + '=/cargo'))
  const win = releaseEnv('x86_64-pc-windows-msvc', { ...vars, CARGO_ENCODED_RUSTFLAGS: '--cfg\x1ffeature="local"' })
  const flags = win.CARGO_ENCODED_RUSTFLAGS.split('\x1f')
  assert.deepEqual(flags.slice(0, 2), ['--cfg', 'feature="local"'])
  assert.ok(flags.includes('-Clink-arg=/PDBALTPATH:%_PDB%'))
  assert.ok(!flags.includes('debug-assertions=no'))
})

test('path audit fails on UTF-8 and UTF-16LE and tolerates remapped paths', t => {
  const dir = temporary(t)
  const file = join(dir, 'program')
  for (const encoding of ['utf8', 'utf16le']) {
    writeFileSync(file, join(root, 'src-tauri', 'src', 'main.rs'), encoding)
    assert.throws(() => checkLocalPaths(file, {}), /构建机绝对路径/)
    writeFileSync(file, join(dir, 'registry', 'lib.rs'), encoding)
    assert.throws(() => checkLocalPaths(file, { CARGO_HOME: dir }), /构建机绝对路径/)
  }
  writeFileSync(file, '/src/apkdev/src-tauri/src/main.rs /cargo/registry/src/crate/src/lib.rs')
  checkLocalPaths(file, {})
})

test('notices are required and the project license is included when present', t => {
  const dir = temporary(t)
  const dest = join(dir, 'bundle')
  mkdirSync(dest)
  assert.throws(() => copyNotices(dest, dir), /第三方许可/)
  writeFileSync(join(dir, 'THIRD_PARTY_NOTICES.txt'), 'licenses')
  assert.deepEqual(copyNotices(dest, dir), ['THIRD_PARTY_NOTICES.txt'])
  writeFileSync(join(dir, 'LICENSE'), 'project license')
  assert.deepEqual(copyNotices(dest, dir), ['THIRD_PARTY_NOTICES.txt', 'LICENSE.txt'])
  assert.equal(readFileSync(join(dest, 'LICENSE.txt'), 'utf8'), 'project license')
})

test('checksum file covers only current distributable artifacts in deterministic order', t => {
  const dir = temporary(t)
  for (const name of ['z.zip', 'a.exe', 'previous.zip']) writeFileSync(join(dir, name), 'abc')
  writeChecksums(dir, ['z.zip', 'APKDev.app', 'a.exe'])
  const hash = 'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad'
  assert.equal(readFileSync(join(dir, 'SHA256SUMS'), 'utf8'), hash + '  a.exe\n' + hash + '  z.zip\n')
})

test('Apple notarization is opt-in and rejected uploads do not proceed to stapling', () => {
  const calls = []
  let status = 'Invalid'
  const mock = (cmd, args) => { calls.push([cmd, ...args]); return JSON.stringify({ status }) }
  signMac(mock, 'app', 'stage', {})
  assert.deepEqual(calls.map(c => c[0]), ['codesign', 'codesign'])
  assert.ok(calls[0].includes('--timestamp=none'))
  const vars = { APKDEV_MAC_NOTARY_PROFILE: 'test-profile' }
  assert.throws(() => signMac(mock, 'app', 'stage', vars), /签名/)
  vars.APKDEV_MAC_SIGN_IDENTITY = 'test identity'
  assert.throws(() => signMac(mock, 'app', 'stage', vars), /未通过/)
  assert.ok(!calls.some(c => c.includes('stapler')))
  status = 'Accepted'
  signMac(mock, 'app', 'stage', vars)
  assert.deepEqual(calls.slice(-3).map(c => c.slice(0, 3)), [
    ['xcrun', 'stapler', 'staple'], ['xcrun', 'stapler', 'validate'], ['codesign', '--verify', '--strict'],
  ])
})

test('Windows signer uses the certificate store and verifies each signed file', () => {
  assert.equal(windowsSigner({}, 'win32'), null)
  const vars = { APKDEV_WIN_CERT_SHA1: 'a'.repeat(40) }
  assert.throws(() => windowsSigner(vars, 'win32'), /HTTPS/)
  vars.APKDEV_WIN_TIMESTAMP_URL = 'https://example.com/timestamp'
  assert.throws(() => windowsSigner(vars, 'darwin'), /Windows/)
  const calls = []
  windowsSigner(vars, 'win32')((cmd, args) => calls.push([cmd, ...args]), 'application.exe')
  assert.deepEqual(calls[0], ['signtool.exe', 'sign', '/sha1', vars.APKDEV_WIN_CERT_SHA1,
    '/fd', 'SHA256', '/tr', vars.APKDEV_WIN_TIMESTAMP_URL, '/td', 'SHA256', 'application.exe'])
  assert.deepEqual(calls[1], ['signtool.exe', 'verify', '/pa', 'application.exe'])
})

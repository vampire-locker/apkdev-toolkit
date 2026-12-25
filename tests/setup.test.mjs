import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { delimiter, join } from 'node:path'
import { test } from 'node:test'
import { buildEnv, checksFor, exe, hasStd, host, isMac, mac, root, targetsFor, win } from '../scripts/toolchain.mjs'

function temporary(t) {
  const dir = mkdtempSync(join(realpathSync.native(tmpdir()), 'apkdev 初始化 '))
  t.after(() => rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 }))
  return dir
}

test('setup and build use the same platform-specific targets', () => {
  if (!isMac && process.platform !== 'win32') {
    assert.throws(() => targetsFor(), /支持/)
    return
  }
  assert.deepEqual(targetsFor(), isMac ? [mac, win] : [win])
  assert.deepEqual([...checksFor(targetsFor('win')).keys()], isMac ? ['rust', 'llvm-mingw', 'nsis'] : ['rust', 'nsis'])
  if (isMac) assert.deepEqual([...checksFor(targetsFor('mac')).keys()], ['rust'])
  else assert.throws(() => targetsFor('all'))
  assert.throws(() => targetsFor('invalid'))
})

test('private programs take precedence without modifying the parent environment', t => {
  const dir = temporary(t)
  const original = { ...process.env }
  for (const [folder, file] of [['rust', 'rustc'], ['nsis', 'makensis']]) {
    mkdirSync(join(dir, folder, 'bin'), { recursive: true })
    writeFileSync(join(dir, folder, 'bin', file + exe), '')
  }
  const env = buildEnv(win, dir)
  const pathKeys = Object.keys(env).filter(k => k.toUpperCase() === 'PATH')
  assert.equal(pathKeys.length, 1)
  const parts = env[pathKeys[0]].split(delimiter)
  assert.equal(parts[0], join(dir, 'rust/bin'))
  assert.ok(parts.includes(join(dir, 'nsis/bin')))
  assert.equal(parts.includes(join(dir, 'llvm-mingw/bin')), isMac)
  assert.deepEqual({ ...process.env }, original)
})

test('a rust metadata file alone does not count as a target standard library', t => {
  const dir = temporary(t)
  writeFileSync(join(dir, 'libstd-abc012.rmeta'), '')
  assert.equal(hasStd(dir), false)
  writeFileSync(join(dir, 'libstd-abc012.rlib'), '')
  assert.equal(hasStd(dir), true)
})

// Run a clean, offline CLI in an isolated project. Never change the developer's own tools.
test('checking is read-only and a corrupt archive never replaces an existing tool', {
  skip: !isMac && process.platform !== 'win32',
}, t => {
  const dir = temporary(t)
  cpSync(join(root, 'scripts'), join(dir, 'scripts'), { recursive: true })
  symlinkSync(join(root, 'node_modules'), join(dir, 'node_modules'), 'junction')
  assert.ok(existsSync(join(dir, 'scripts', 'setup.mjs')))
  assert.ok(existsSync(join(dir, 'node_modules', 'vite', 'package.json')))
  const env = { ...process.env, APKDEV_SETUP_CACHE: dir }
  for (const key of Object.keys(env)) {
    if (key.toUpperCase() === 'PATH') delete env[key]
  }
  const sysRoot = process.env.SystemRoot || process.env.SYSTEMROOT || 'C:\\Windows'
  env.PATH = isMac ? '/usr/bin:/bin' : join(sysRoot, 'System32')
  const run = (...args) => spawnSync(process.execPath, ['scripts/setup.mjs', ...args], {
    cwd: dir, encoding: 'utf8', env, timeout: 15000,
  })
  const check = run('--check')
  const checkDetail = `status=${check.status} error=${check.error?.message || ''} stderr=${check.stderr}`
  assert.equal(check.status, 1, checkDetail)
  assert.match(check.stdout, /需准备.*rust/, checkDetail)
  assert.equal(existsSync(join(dir, 'tools')), false)

  const old = join(dir, 'tools/build/rust')
  mkdirSync(old, { recursive: true })
  writeFileSync(join(old, 'keep'), 'untouched')
  const { version } = JSON.parse(readFileSync(join(dir, 'scripts/rust-dist.json'), 'utf8'))
  writeFileSync(join(dir, 'rustc-' + version + '-' + host + '.tar.xz'), 'truncated')
  const bad = run()
  const badDetail = `status=${bad.status} error=${bad.error?.message || ''} stdout=${bad.stdout} stderr=${bad.stderr}`
  assert.equal(bad.status, 1, badDetail)
  assert.match(bad.stderr, /SHA-256 校验失败/, badDetail)
  assert.equal(readFileSync(join(old, 'keep'), 'utf8'), 'untouched')
  assert.deepEqual(readdirSync(join(dir, 'tools/build')), ['rust'])
})

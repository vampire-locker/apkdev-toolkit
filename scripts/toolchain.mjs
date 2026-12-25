// Shared by setup and release builds. A private install never changes the login shell.
import { execFileSync } from 'node:child_process'
import { copyFileSync, existsSync, mkdirSync, readdirSync, realpathSync, statSync } from 'node:fs'
import { homedir } from 'node:os'
import { delimiter, dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

export const root = fileURLToPath(new URL('../', import.meta.url))
export const native = join(root, 'src-tauri')
export const tools = join(root, 'tools/build')
export const isMac = process.platform === 'darwin'
export const mac = process.arch === 'arm64' ? 'aarch64-apple-darwin' : 'x86_64-apple-darwin'
export const win = isMac ? 'x86_64-pc-windows-gnullvm' : 'x86_64-pc-windows-msvc'
export const host = isMac ? mac : win
export const exe = isMac ? '' : '.exe'

export function targetsFor(mode = isMac ? 'all' : 'win') {
  if (isMac && ['arm64', 'x64'].includes(process.arch)) {
    if (mode === 'all') return [mac, win]
    if (mode === 'mac') return [mac]
    if (mode === 'win') return [win]
    throw new Error('目标应为 mac、win 或 all。')
  }
  if (process.platform === 'win32' && process.arch === 'x64') {
    if (mode === 'win') return [win]
    throw new Error('Windows 只支持 win 目标。请在 Mac 上构建 macOS 应用。')
  }
  throw new Error('本地打包支持 macOS arm64/x64 和 Windows x64。')
}

export function buildEnv(target, base = tools) {
  const vars = { ...process.env }
  const path = []
  if (existsSync(join(base, 'rust/bin/rustc' + exe))) {
    path.push(join(base, 'rust/bin'))
    vars.CARGO_HOME = join(tools, 'cargo')
  }
  if (target === win) {
    if (isMac) path.push(join(base, 'llvm-mingw/bin'))
    const nsis = join(base, 'nsis')
    if (existsSync(join(nsis, 'bin/makensis' + exe))) {
      path.push(join(nsis, 'bin'))
      if (!isMac) vars.NSISDIR = nsis
    }
  }
  // Windows environment variable names are case-insensitive; remove duplicate case variants.
  let existing = ''
  for (const key of Object.keys(vars)) {
    if (key.toUpperCase() === 'PATH') {
      if (!existing && vars[key]) existing = vars[key]
      delete vars[key]
    }
  }
  vars.PATH = [...path, existing].filter(Boolean).join(delimiter)
  return vars
}

export function systemTool(name) {
  if (isMac) return '/usr/bin/' + name
  const sysRoot = process.env.SystemRoot || process.env.SYSTEMROOT || 'C:\\Windows'
  const full = join(sysRoot, 'System32', name + '.exe')
  return existsSync(full) ? full : name + '.exe'
}

// Node 22's native C++ fs.cpSync fast-path can mishandle non-ASCII Windows paths;
// copy explicitly via libuv UTF-16 fs APIs instead.
export function copyTree(src, dest) {
  if (statSync(src).isDirectory()) {
    mkdirSync(dest, { recursive: true })
    for (const entry of readdirSync(src, { withFileTypes: true })) {
      const from = join(src, entry.name)
      const to = join(dest, entry.name)
      if (entry.isDirectory() || (entry.isSymbolicLink() && statSync(from).isDirectory())) {
        copyTree(from, to)
      } else {
        copyFileSync(from, to)
      }
    }
    return
  }
  mkdirSync(dirname(dest), { recursive: true })
  copyFileSync(src, dest)
}

// rustc includes panic locations from dependencies even in optimized releases.
// Keep flags local to release builds. Cargo uses US separators for paths with spaces.
export function releasePaths(vars) {
  const paths = new Map()
  for (const [dir, label] of [
    [homedir(), '/home/builder'],
    [resolve(root), '/src/apkdev'],
    [resolve(native, vars.CARGO_HOME || join(homedir(), '.cargo')), '/cargo'],
    [vars.RUSTUP_HOME || join(homedir(), '.rustup'), '/rustup'],
  ]) {
    paths.set(dir, label)
    if (existsSync(dir)) paths.set(realpathSync(dir), label)
  }
  // The last matching remap wins. Prefer the most specific path.
  return [...paths].sort(([a], [b]) => a.length - b.length)
}

export function releaseEnv(target, vars = buildEnv(target)) {
  const flags = vars.CARGO_ENCODED_RUSTFLAGS
    ? vars.CARGO_ENCODED_RUSTFLAGS.split('\x1f')
    : (vars.RUSTFLAGS || '').split(/\s+/).filter(Boolean)
  for (const [path, label] of releasePaths(vars)) {
    flags.push('--remap-path-prefix=' + path + '=' + label)
  }
  if (target.endsWith('-msvc')) flags.push('-Clink-arg=/PDBALTPATH:%_PDB%')
  return { ...vars, CARGO_ENCODED_RUSTFLAGS: flags.join('\x1f') }
}

export function probe(cmd, args, env = process.env, timeout = 20000, cwd = root) {
  try {
    return execFileSync(cmd, args, {
      cwd, env, timeout, windowsHide: true, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'],
    }).trim()
  } catch (e) {
    if (e.code === 'ENOENT') throw new Error('找不到 ' + cmd)
    throw new Error(cmd + ' 不可用。' + (e.stderr?.trim() || e.message))
  }
}

export function checkPrerequisites() {
  const [major, minor] = process.versions.node.split('.').map(Number)
  if (major < 22 || (major === 22 && minor < 12)) throw new Error('请先安装 Node.js 22.12 或更高版本。')
  for (const dep of ['vite', '@vitejs/plugin-vue', 'vue', '@tauri-apps/api', '@tauri-apps/plugin-dialog']) {
    if (!existsSync(join(root, 'node_modules', dep, 'package.json'))) {
      throw new Error('缺少 ' + dep + '，请在项目根目录运行 npm ci。')
    }
  }
  if (isMac) {
    try {
      probe('xcrun', ['--find', 'clang'])
      probe('xcrun', ['--sdk', 'macosx', '--show-sdk-path'])
    } catch {
      throw new Error('未找到可用的 Xcode Command Line Tools，请运行 xcode-select --install 后重试。')
    }
  } else {
    const sysRoot = process.env.SystemRoot || process.env.SYSTEMROOT || ''
    probe(systemTool('tar'), ['--version'], process.env, 20000, sysRoot && existsSync(sysRoot) ? sysRoot : root)
  }
}

export function hasStd(dir) {
  return existsSync(dir) && readdirSync(dir).some(name => /^libstd-[\da-f]+\.rlib$/.test(name))
}

export function checkRust(targets, env) {
  const rustc = probe('rustc', ['-vV'], env)
  const cargo = probe('cargo', ['--version'], env)
  if (!rustc.split(/\r?\n/).includes('host: ' + host)) throw new Error('需要适用于 ' + host + ' 的 Rust')
  for (const text of [rustc, cargo]) {
    const match = /^(?:rustc|cargo) (\d+)\.(\d+)\./.exec(text)
    if (!match || Number(match[1]) < 1 || (Number(match[1]) === 1 && Number(match[2]) < 94)) {
      throw new Error('当前 Cargo.lock 需要 Rust 和 Cargo 1.94 或更高版本')
    }
  }
  for (const target of new Set([host, ...targets])) {
    if (!hasStd(probe('rustc', ['--print', 'target-libdir', '--target', target], env))) {
      throw new Error('缺少 Rust 标准库 ' + target)
    }
  }
  return { compiler: rustc.split(/\r?\n/)[0], cargo }
}

function checkMingw(env) {
  const clang = probe('x86_64-w64-mingw32-clang', ['--version'], env)
  if (!/Target: x86_64-.*windows/.test(clang)) throw new Error('需要 Windows x64 交叉编译器')
  probe('x86_64-w64-mingw32-windres', ['--version'], env)
  return 'LLVM-MinGW ' + clang.split(/\r?\n/)[0]
}

function checkNsis(env) {
  const version = probe('makensis', [isMac ? '-VERSION' : '/VERSION'], env)
  const match = /^v?3\.(\d+)/i.exec(version)
  if (!match || Number(match[1]) < 10) {
    throw new Error('需要 NSIS 3.10 或更高的 3.x 版本')
  }
  return 'NSIS ' + version
}

export function nsisArgs(defines) {
  const prefix = isMac ? '-' : '/'
  return [
    prefix + 'V2', prefix + 'WX', prefix + 'INPUTCHARSET', 'UTF8',
    ...defines.map(d => prefix + 'D' + d),
    join(root, 'scripts/windows.nsi'),
  ]
}

export function checksFor(targets) {
  const checks = new Map()
  checks.set('rust', base => {
    const { compiler, cargo } = checkRust(targets, buildEnv(host, base))
    return compiler + ' / ' + cargo
  })
  if (targets.includes(win)) {
    if (isMac) checks.set('llvm-mingw', base => checkMingw(buildEnv(win, base)))
    checks.set('nsis', base => checkNsis(buildEnv(win, base)))
  }
  return checks
}

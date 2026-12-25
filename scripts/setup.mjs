// Bootstrap a local toolchain using Node, curl and the platform's bsdtar.
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import {
  copyFileSync, createReadStream, existsSync, mkdirSync, mkdtempSync, readFileSync,
  realpathSync, renameSync, rmSync, symlinkSync, writeFileSync,
} from 'node:fs'
import { basename, join } from 'node:path'
import { installNsis } from './nsis.mjs'
import {
  buildEnv, checkPrerequisites, checkRust, checksFor, hasStd, host, isMac, mac,
  native, nsisArgs, probe, systemTool, targetsFor, tools, win,
} from './toolchain.mjs'

const rust = JSON.parse(readFileSync(new URL('./rust-dist.json', import.meta.url)))
const llvm = 'llvm-mingw-20261215-ucrt-macos-universal.tar.xz'
const { platform, arch } = process

async function download({ url, sha256, headers = [] }, file) {
  if (!/^[a-f0-9]{64}$/.test(sha256)) throw new Error('未配置校验值。' + url)
  const cache = process.env.APKDEV_SETUP_CACHE
  const name = basename(file)
  if (cache && existsSync(join(cache, name))) {
    console.log('读取本地安装包 ' + name)
    copyFileSync(join(cache, name), file)
  } else {
    console.log('下载 ' + url)
    execFileSync(systemTool('curl'), [
      '--disable', '--fail', '--silent', '--show-error', '--location',
      '--proto', '=https', '--proto-redir', '=https',
      '--retry', '2', '--connect-timeout', '30', '--max-time', '900',
      ...headers.flatMap(header => ['--header', header]), '--output', file, url,
    ], { stdio: 'inherit' })
  }
  const hash = createHash('sha256')
  for await (const chunk of createReadStream(file)) hash.update(chunk)
  if (hash.digest('hex') !== sha256) throw new Error(name + ' 的 SHA-256 校验失败，已停止安装。')
}

function extract(file, destination, ...args) {
  mkdirSync(destination, { recursive: true })
  execFileSync(systemTool('tar'), ['-xf', file, '-C', destination, ...args], { stdio: 'inherit' })
}

async function rustComponent(tmp, dest, name, target) {
  const archive = name + '-' + rust.version + '-' + target + '.tar.xz'
  const file = join(tmp, archive)
  await download({
    url: 'https://static.rust-lang.org/dist/' + rust.date + '/' + archive,
    sha256: rust.sha256[name + '-' + target],
  }, file)
  // The first two levels are the archive and installer component names.
  extract(file, dest, '--strip-components', '2', '--exclude', '*/manifest.in')
}

async function installRust(tmp, dest, targets) {
  await rustComponent(tmp, dest, 'rustc', host)
  await rustComponent(tmp, dest, 'cargo', host)
  for (const target of new Set([host, ...targets])) await rustComponent(tmp, dest, 'rust-std', target)
  if (isMac) {
    // rust-objcopy searches in the target's lib directory during release builds.
    const link = join(dest, 'lib/rustlib', host, 'lib/libLLVM.dylib')
    if (!existsSync(link)) symlinkSync('../../../libLLVM.dylib', link)
  }
}

async function installMingw(tmp, dest) {
  const file = join(tmp, llvm)
  await download({
    url: 'https://github.com/mstorsjo/llvm-mingw/releases/download/20261215/' + llvm,
    sha256: 'b4351e7d29b9b0a706802a29e9006b0c617e06608d8d781d521d463c783bf46c',
  }, file)
  extract(file, dest, '--strip-components', '1')
}

// Add a target to our pinned private Rust only. Never modify a system rustup install.
function needsOnlyWindowsStd(targets) {
  if (!isMac || !targets.includes(win) || !existsSync(join(tools, 'rust/bin/rustc'))) return false
  try {
    const lib = 'rust/lib/rustlib'
    if (realpathSync(join(tools, lib)) !== join(realpathSync(tools), lib)) return false
    return checkRust([host], buildEnv(host)).compiler.split(' ')[1] === rust.version
  } catch {
    return false
  }
}

function publish(from, to, check) {
  const backup = to + '.previous-' + Date.now()
  const replacing = existsSync(to)
  if (replacing) renameSync(to, backup)
  let placed = false
  try {
    renameSync(from, to)
    placed = true
    const result = check()
    if (replacing) console.log('原组件已保留在 ' + backup)
    return result
  } catch (error) {
    if (placed) renameSync(to, from)
    if (replacing) renameSync(backup, to)
    throw error
  }
}

async function install(name, targets, check) {
  const tmp = mkdtempSync(join(tools, '.setup-'))
  try {
    const dest = join(tmp, name)
    mkdirSync(dest)
    if (name === 'rust' && needsOnlyWindowsStd(targets)) {
      await rustComponent(tmp, dest, 'rust-std', win)
      const target = join('rust/lib/rustlib', win)
      if (!hasStd(join(tmp, target, 'lib'))) throw new Error('安装包缺少标准库 ' + win)
      return publish(join(tmp, target), join(tools, target), check)
    }
    if (name === 'rust') await installRust(tmp, dest, targets)
    if (name === 'llvm-mingw') await installMingw(tmp, dest)
    if (name === 'nsis') {
      const macMajor = isMac ? parseInt(probe('sw_vers', ['-productVersion']), 10) : null
      await installNsis({ dest, tmp, download, extract, platform, arch, macMajor })
    }
    check(tmp)
    return publish(dest, join(tools, name), check)
  } finally {
    rmSync(tmp, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 })
  }
}

function testLinkers(targets) {
  const tmp = mkdtempSync(join(tools, '.probe-'))
  try {
    const src = join(tmp, 'probe.rs')
    writeFileSync(src, 'fn main() {}\n')
    for (const target of new Set([host, ...targets])) {
      const binary = join(tmp, target + (target === win ? '.exe' : ''))
      const env = buildEnv(target)
      try {
        probe('rustc', [src, '--target', target, '-o', binary], env, 120000)
      } catch (e) {
        const hint = isMac ? '请检查 Xcode 工具和目标链接器。' : '请安装 Visual Studio 的 C++ 桌面开发工具和 Windows SDK。'
        throw new Error(target + ' 链接失败。' + hint + '\n' + e.message)
      }
      if (target === win) {
        probe('makensis', nsisArgs([
          'VERSION=0.0.0', 'APP_EXE=' + binary, 'APP_ICON=' + join(native, 'icons/icon.ico'),
          'OUTPUT_FILE=' + join(tmp, 'probe-setup.exe'),
        ]), env, 120000)
      }
      console.log('[验证通过] ' + target + (target === win ? ' 和 NSIS 安装模板' : ''))
    }
  } finally {
    rmSync(tmp, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 })
  }
}

async function main() {
  const args = process.argv.slice(2)
  const mode = args.filter(arg => arg !== '--check')
  if (args.includes('--help')) {
    console.log('npm run setup -- [mac|win|all] [--check]\nMac 默认准备两个平台，Windows 默认准备 win。--check 仅检测。')
    return
  }
  if (mode.length > 1) throw new Error('请指定单个打包目标，或使用 --help 查看用法。')
  const targets = targetsFor(mode[0])
  const checkOnly = args.includes('--check')
  checkPrerequisites()
  console.log('构建目标 ' + targets.join('、'))
  if (!checkOnly) mkdirSync(tools, { recursive: true })
  const missing = []
  for (const [name, check] of checksFor(targets)) {
    try {
      console.log('[可用] ' + check())
    } catch (e) {
      console.log('[需准备] ' + name + '  ' + e.message)
      if (checkOnly) missing.push(name)
      else console.log('[已安装] ' + await install(name, targets, check))
    }
  }
  if (missing.length) throw new Error('请运行 npm run setup 准备 ' + missing.join('、'))
  if (checkOnly) return
  testLinkers(targets)
  console.log('按 Cargo.lock 准备 Rust 依赖…')
  execFileSync('cargo', ['fetch', '--locked', ...targets.flatMap(t => ['--target', t])],
    { cwd: native, env: buildEnv(host), stdio: 'inherit' })
  const command = targets.length === 2 ? 'all' : targets[0] === mac ? 'mac' : 'win'
  console.log('环境就绪，可运行 npm run build:' + command)
}

main().catch(e => {
  console.error('环境初始化失败。' + e.message)
  process.exitCode = 1
})

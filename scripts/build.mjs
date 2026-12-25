// Local release builds. Keep the build toolchain private to these child processes.
import { execFileSync } from 'node:child_process'
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { buildEnv, checkPrerequisites, checksFor, isMac, mac, native, nsisArgs, releaseEnv, root, systemTool, targetsFor, win } from './toolchain.mjs'
import { checkLocalPaths, copyNotices, signMac, windowsSigner, writeChecksums } from './release.mjs'

const release = join(root, 'release')
const config = JSON.parse(readFileSync(join(native, 'tauri.conf.json'), 'utf8'))
const env = buildEnv(mac)
const winEnv = buildEnv(win)

function run(cmd, args, { cwd = root, vars = env, capture = false } = {}) {
  try {
    return execFileSync(cmd, args, {
      cwd, env: vars, encoding: 'utf8', stdio: capture ? ['ignore', 'pipe', 'inherit'] : 'inherit',
    })?.trim()
  } catch (e) {
    if (e.code === 'ENOENT') throw new Error('找不到 ' + cmd + '，请按 README 的构建说明配置工具。')
    throw new Error(cmd + ' 执行失败，请查看上方输出。')
  }
}

function compile(target) {
  // Tauri embeds the production frontend when custom-protocol is enabled.
  const targetDir = join(native, 'target')
  run('cargo', ['build', '--release', '--locked', '--features', 'tauri/custom-protocol',
    '--target', target, '--target-dir', targetDir], { cwd: native, vars: releaseEnv(target) })
  return join(targetDir, target, 'release')
}

function packageMac(stage) {
  const built = compile(mac)
  const app = join(stage, 'APKDev.app')
  const contents = join(app, 'Contents')
  const plist = join(contents, 'Info.plist')
  const binary = join(contents, 'MacOS/apkdev')
  mkdirSync(join(contents, 'MacOS'), { recursive: true })
  mkdirSync(join(contents, 'Resources'))
  copyFileSync(join(built, 'apkdev'), binary)
  copyFileSync(join(native, 'icons/icon.icns'), join(contents, 'Resources/icon.icns'))
  copyNotices(join(contents, 'Resources'))
  writeFileSync(plist, JSON.stringify({
    CFBundleName: config.productName, CFBundleDisplayName: config.productName,
    CFBundleIdentifier: config.identifier, CFBundlePackageType: 'APPL',
    CFBundleExecutable: 'apkdev', CFBundleIconFile: 'icon.icns',
    CFBundleInfoDictionaryVersion: '6.0', CFBundleVersion: config.version,
    CFBundleShortVersionString: config.version, CFBundleDevelopmentRegion: 'zh_CN',
    NSHighResolutionCapable: true, NSPrincipalClass: 'NSApplication', LSMinimumSystemVersion: '12.0',
  }))
  run('plutil', ['-convert', 'xml1', plist])
  checkLocalPaths(binary, env)
  signMac(run, app, stage, env)
  run(binary, ['--cli', '--help'], { capture: true })
  const zip = 'APKDev-macOS-' + process.arch + '.zip'
  run('ditto', ['-c', '-k', '--keepParent', app, join(stage, zip)])
  return ['APKDev.app', zip]
}

function packageWin(stage) {
  const sign = windowsSigner(winEnv)
  const built = compile(win)
  const dll = join(built, 'WebView2Loader.dll')
  const zip = 'APKDev-Windows-x64.zip'
  const setup = 'APKDev-Windows-x64-Setup.exe'
  const portable = join(stage, 'portable')
  mkdirSync(portable)
  const notices = copyNotices(portable)
  const files = ['APKDev.exe', ...notices]
  const exe = join(portable, 'APKDev.exe')
  copyFileSync(join(built, 'apkdev.exe'), exe)
  checkLocalPaths(exe, winEnv)
  sign?.(run, exe)
  const defines = ['VERSION=' + config.version, 'APP_EXE=' + exe, 'APP_ICON=' + join(native, 'icons/icon.ico'),
    'OUTPUT_FILE=' + join(stage, setup), 'NOTICES_FILE=' + join(portable, 'THIRD_PARTY_NOTICES.txt')]
  if (notices.includes('LICENSE.txt')) defines.push('LICENSE_FILE=' + join(portable, 'LICENSE.txt'))
  if (isMac) {
    // webview2-com-sys links the loader dynamically for the GNU LLVM target.
    copyFileSync(dll, join(portable, 'WebView2Loader.dll'))
    defines.push('WEBVIEW_DLL=' + dll)
    run('zip', ['-q', '-X', join(stage, zip), ...files, 'WebView2Loader.dll'], { cwd: portable })
  } else {
    run(systemTool('tar'), ['-a', '-cf', join(stage, zip), ...files], { cwd: portable })
  }
  run('makensis', nsisArgs(defines), { vars: winEnv })
  checkLocalPaths(join(stage, setup), winEnv)
  sign?.(run, join(stage, setup))
  return [setup, zip]
}

// Replace only this invocation's outputs, after every requested target succeeded.
function publish(stage, names) {
  const backup = join(stage, 'previous')
  mkdirSync(backup)
  const moved = []
  try {
    for (const name of names) {
      const dest = join(release, name)
      if (existsSync(dest)) renameSync(dest, join(backup, name))
      moved.push(name)
      renameSync(join(stage, name), dest)
    }
  } catch (error) {
    for (const name of moved.reverse()) {
      const dest = join(release, name)
      if (!existsSync(join(stage, name))) renameSync(dest, join(stage, name))
      if (existsSync(join(backup, name))) renameSync(join(backup, name), dest)
    }
    throw error
  }
  for (const name of names) console.log('已生成 release/' + name)
}

async function main() {
  const targets = targetsFor(process.argv[2])
  checkPrerequisites()
  for (const check of checksFor(targets).values()) {
    try { console.log(check()) }
    catch (e) { throw new Error(e.message + '。请运行 npm run setup 后重试。') }
  }
  const { build } = await import('vite')
  await build({ root })
  mkdirSync(release, { recursive: true })
  const stage = mkdtempSync(join(release, '.apkdev-build-'))
  try {
    const names = targets.flatMap(target => target === mac ? packageMac(stage) : packageWin(stage))
    writeChecksums(stage, names)
    publish(stage, [...names, 'SHA256SUMS'])
  } catch (e) {
    const backup = join(stage, 'previous')
    if (existsSync(backup) && readdirSync(backup).length) {
      throw new Error(e.message + ' 旧产物保留在 ' + backup)
    }
    rmSync(stage, { recursive: true, force: true })
    throw e
  }
  rmSync(stage, { recursive: true, force: true })
}

main().catch(e => {
  console.error('打包失败。' + e.message)
  process.exitCode = 1
})

// Homebrew/homebrew-core Formula/m/makensis.rb at c9323826 (3.13),
// 23958071 (3.12), cdb550c2 (3.11), 73c627a3 (3.10). Newer releases
// no longer ship Intel or older macOS bottles. Use the newest compatible one.
import { copyFileSync, cpSync, mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

const bottles = [
  [26, 'arm64', '3.13', 'e7c507dc02c50a630db44948fc68ff4dea7c2bae64592d96d134952c2624ddc1'],
  [15, 'arm64', '3.13', '02605964f5fb05003331867c10cf89dbfa0bf4eeeca7ee397787a4d8084837ac'],
  [14, 'arm64', '3.12', '5f7d8424fa7801a3f9bfa4e8bae1ffb5c8b4df6e48abf79d01a9533524fd8c91'],
  [14, 'x64',   '3.12', '9b482291c76d7965a7c535ee2fddbca5f76a0e018100f6f4950ab92c25967e1d'],
  [13, 'arm64', '3.11', '71dd1af5b0c2c9a040bac2d58965ba3141dbb2c23a95f36d7ad7fb2b2e1b40fa'],
  [13, 'x64',   '3.11', 'b41b708bb2a20b5f006d3123070d7a9d16c02796201a86fa5456b7673a299994'],
  [12, 'arm64', '3.10', 'ccbda3098670472ecc0c5fa2d1e364b49ce361fb642d3ec13b88f31a23ee8740'],
  [12, 'x64',   '3.10', '087967b7c39a1e0c6ddb70c197bc9ccc0bcce13fa52190e0f7ec87ca8511dafd'],
]

// The Homebrew executable otherwise looks up stubs in its original Cellar.
const launcher = `#!/bin/sh
set -eu
base=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd -P)
export NSISDIR="$base/share/nsis"
export LC_ALL=en_US.UTF-8
exec "$base/libexec/makensis" "$@"
`

export async function installNsis({ dest, tmp, download, extract, platform, arch, macMajor }) {
  const unpacked = join(tmp, 'nsis-unpacked')
  if (platform === 'win32' && arch === 'x64') {
    // Official portable NSIS release. The root stub delegates to Bin/makensis.exe.
    const archive = join(tmp, 'nsis-3.13.zip')
    await download({
      url: 'https://downloads.sourceforge.net/project/nsis/NSIS%203/3.13/nsis-3.13.zip',
      sha256: 'ba63dffc4410ee89193e1cb5a41989991bd77c61068da17e3156d136b7b0b3d8',
    }, archive)
    extract(archive, unpacked)
    const source = join(unpacked, 'nsis-3.13')
    cpSync(join(source, 'Bin'), join(dest, 'bin'), { recursive: true })
    copyFileSync(join(source, 'makensis.exe'), join(dest, 'makensis.exe'))
    copyResources(source, dest)
    return
  }

  const bottle = bottles.find(([min, cpu]) => arch === cpu && macMajor >= min)
  if (platform !== 'darwin' || !bottle) {
    throw new Error('NSIS 自动配置支持 macOS 12+ 和 Windows x64。其他环境请自行将 makensis 加入 PATH。')
  }
  const [, , version, sha256] = bottle
  const archive = join(tmp, 'makensis.tar.gz')
  await download({
    url: 'https://ghcr.io/v2/homebrew/core/makensis/blobs/sha256:' + sha256,
    sha256,
    headers: ['Authorization: Bearer QQ=='],
  }, archive)
  extract(archive, unpacked)
  const source = join(unpacked, 'makensis', version)
  mkdirSync(join(dest, 'libexec'))
  copyFileSync(join(source, 'bin/makensis'), join(dest, 'libexec/makensis'))
  copyResources(join(source, 'share/nsis'), join(dest, 'share/nsis'))
  mkdirSync(join(dest, 'bin'))
  writeFileSync(join(dest, 'bin/makensis'), launcher, { mode: 0o755 })
}

function copyResources(source, dest) {
  for (const name of ['COPYING', 'Contrib', 'Include', 'Stubs', 'Plugins', 'nsisconf.nsh']) {
    cpSync(join(source, name), join(dest, name), { recursive: true })
  }
}

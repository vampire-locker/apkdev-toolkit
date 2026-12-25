// Use the same project-local Rust toolchain as the release scripts without
// requiring global PATH updates or a shell-specific executable wrapper.
import { spawnSync } from 'node:child_process'
import { join } from 'node:path'
import { buildEnv, host, releaseEnv, root } from './toolchain.mjs'

const args = process.argv.slice(2)
const result = spawnSync(process.execPath,
  [join(root, 'node_modules', '@tauri-apps', 'cli', 'tauri.js'), ...args], {
    cwd: root,
    env: args[0] === 'build' ? releaseEnv(host) : buildEnv(host),
    stdio: 'inherit',
  })
if (result.error) throw result.error
process.exitCode = result.status ?? 1

<p align="center">
  <img src="src-tauri/icons/128x128.png" width="80" height="80" alt="APKDev Icon">
</p>

<h1 align="center">APKDev</h1>

<p align="center">
  Local-first desktop toolkit for inspecting, browsing, diffing, rebuilding, and signing Android APKs, plus ADB log capture and analysis.
</p>

<p align="center">
  <a href="https://github.com/vampire-locker/apkdev-toolkit/releases"><img src="https://img.shields.io/github/v/release/vampire-locker/apkdev-toolkit?display_name=tag&style=flat-square&color=10b981" alt="Release"></a>
  <a href="https://github.com/vampire-locker/apkdev-toolkit/actions/workflows/desktop.yml"><img src="https://img.shields.io/github/actions/workflow/status/vampire-locker/apkdev-toolkit/desktop.yml?branch=main&label=CI&style=flat-square" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-555555?style=flat-square" alt="MIT License"></a>
  <img src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows-3b82f6?style=flat-square" alt="macOS & Windows">
</p>

<p align="center">
  <a href="README.md">简体中文</a> ·
  <strong>English</strong>
</p>

<p align="center">
  <a href="docs/guide.md">APK Guide (ZH)</a> ·
  <a href="docs/logs.md">Logs &amp; Privacy (ZH)</a> ·
  <a href="docs/cli.md">CLI Reference (ZH)</a> ·
  <a href="docs/build.md">Build from Source (ZH)</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

APKDev brings daily Android APK inspection, diffing, rebuilding, signing, and device debugging into one fast native desktop workspace — **no pre-installed Android Studio, Python, Node.js, or Rust required**. Required tools are detected or installed on demand, and all APK processing and log capture run locally with zero telemetry.

<p align="center">
  <img src="docs/images/en-inspect.jpg" width="900" alt="APKDev — Inspect APK">
</p>

## Screenshots

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/images/en-browse.jpg" alt="Browse APK — Directory tree and size breakdown"><br>
      <sub><b>Browse APK</b>: Explore directory trees, size breakdown, and single-file extraction without decompiling</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/images/en-axml.jpg" alt="Built-in Binary AXML Preview"><br>
      <sub><b>Binary AXML Preview</b>: Pure-Rust decoding for <code>AndroidManifest.xml</code> &amp; <code>res/**/*.xml</code></sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/images/en-diff.jpg" alt="Compare APKs — Size, permissions, certificates, and 16 KB ELF diff"><br>
      <sub><b>Compare APKs</b>: Diff archive size, permissions, certificates, and 16 KB native library status</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/images/en-verify.jpg" alt="Verify APK — ZIP alignment, 16 KB ELF, and APK signatures"><br>
      <sub><b>Verify APK</b>: Independent ZIP alignment, 64-bit <code>.so</code> 16 KB ELF, and v2/v3 signature checks</sub>
    </td>
  </tr>
</table>

## Highlights

- **Pure-Rust APK Browser, Preview Search & Decoded XML Export**: Inspect directory trees, category size breakdown, and compression ratios without decompiling; decode and preview `AndroidManifest.xml` / `res/**/*.xml`, JSON, and images inline with `⌘/Ctrl+F` search & highlight navigation, full UTF-8 decoded XML export (`.decoded.xml`), and CRC-32 verified extraction.
- **APK Diff, AI Risk Review & Markdown Reports**: Compare package size, file additions/removals/changes, versions, permissions, signing certificate fingerprints, and 16 KB native library status; optionally run pre-send reviewed **AI Risk Review** with follow-up Q&A and export bilingual Markdown reports including AI findings.
- **16 KB Page-Size & Signature Verification**: Independently check ZIP alignment, 64-bit `.so` ELF `PT_LOAD` 16 KB alignment, and APK signature schemes (v1/v2/v3/v4) with full certificate digests (ZIP alignment can be fixed by aligning/re-signing, while non-16 KB `.so` ELF segments require rebuilding with 16 KB NDK settings or updating the corresponding SDK).
- **Multi-DEX Decompile, Rebuild, Sign & Smali Merge**: Preserve multi-DEX layouts on decompile/rebuild, run one-step Rebuild & Sign with JSON signing profiles, and merge smali safely on case-insensitive disks.
- **Device Control & Multi-Process Logcat**: Install, launch, or uninstall apps via ADB; capture main-process (`--pid`) or multi-process/restart-aware (`--uid`) logs; or import local logs with keyword, tag, level, and crash/ANR filters.
- **Optional Privacy-First AI Diagnostics**: Bring your own API key for major providers (DeepSeek, Qwen, Zhipu GLM, Kimi, Doubao, SiliconFlow, MiniMax, OpenAI, Google Gemini, Anthropic Claude native Messages API, xAI, Mistral, Groq, OpenRouter) or custom HTTPS endpoints, or run offline via local Ollama / LM Studio without a key; includes full pre-send log review/editing, 6 built-in redaction rules, and custom regexes.
- **Background Environment Setup & Project Doctor**: One-click batch installation of missing components with live transfer progress, proxy support, and local package import, plus a read-only **Project Doctor** tab scanning local JDKs, Android Studio, SDKs, and NDKs and checking Android project AGP / Gradle / JDK / `compileSdk` compatibility.
- **Native Desktop Polish**: Light/Dark/System themes, English/Chinese UI synced to backend errors & dialogs, collapsible hover-to-peek sidebar (`⌘\` / `Ctrl+\`), busy-state quit protection, and **Settings → About** in-app update checking and one-click sanitized diagnostics copy.

## Requirements & Installation

Download a prebuilt desktop package from [GitHub Releases](https://github.com/vampire-locker/apkdev-toolkit/releases) (or see [docs/build.md](docs/build.md) to build from source):

| Platform | Package | How to Run |
| --- | --- | --- |
| macOS 12+ · Apple Silicon | `APKDev-macOS-arm64.zip` | Extract and move `APKDev.app` into `Applications` |
| Windows 10 / 11 · x64 | `APKDev-Windows-x64-Setup.exe` | Run the installer and open from the Start Menu |
| Windows Portable · x64 | `APKDev-Windows-x64.zip` | Extract the full archive (keeping `WebView2Loader.dll` beside the `.exe`) and run `APKDev.exe` |

- **Platform Support**: Intel Macs can build natively from source ([docs/build.md](docs/build.md)). Windows 11 ARM64 runs the x64 package via emulation. Windows desktop builds require [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/consumer/).
- **Checksum Verification & First Launch**: Default CI builds use ad-hoc macOS signing (unnotarized) and unsigned Windows binaries. Always verify downloads against the matching release `SHA256SUMS` file first (see [docs/ci.md](docs/ci.md)).
  - **macOS**: If Gatekeeper reports an unverified developer or damaged app after verifying `SHA256SUMS`, open **System Settings → Privacy & Security → Open Anyway**, or run:
    ```bash
    xattr -dr com.apple.quarantine /Applications/APKDev.app
    ```
  - **Windows**: If SmartScreen warns about an unknown publisher after verifying `SHA256SUMS`, click **More info → Run anyway**.
- **External Tools**: Browse APK, Compare APKs (files & 16 KB ELF), Merge Smali, and local log import work out of the box with zero external tools. Features needing Java, Apktool, Build-Tools, or Platform-Tools reuse existing SDKs or install checksum-verified copies on demand from **Environment**.

## Quick Start

1. APKDev checks your local toolchain automatically in the background on launch (watch the status dot on **Environment**). Open **Environment** to install missing components or re-check.
2. Drop an `.apk` into any tool to get started:

| Task | Where to Start |
| --- | --- |
| Read package name, versions, SDKs, launchable activity, and permissions | **Inspect APK** |
| Explore APK structure, preview `AndroidManifest.xml`, or extract a single file | **Browse APK** |
| Diff size, permissions, certificates, 16 KB `.so`, and file changes | **Compare APKs** |
| Audit ZIP alignment, 64-bit 16 KB ELF compliance, and signature validity | **Verify APK** |
| Edit a decompiled project and produce a signed APK | **Decompile APK** → **Rebuild & Sign** |
| Merge multi-DEX smali trees safely on case-insensitive disks | **Decompile & Merge** / **Merge Smali** |
| Install/uninstall on device, capture logs, filter crashes/ANR | **App Logs** |

### Try Smali Merge Without an APK

Drop the bundled [dual-dex example](docs/examples/dual-dex) into **Merge Smali** and pick an output folder outside the project (no Java or Android SDK needed), or run the standalone Python 3.8+ CLI:

```bash
python3 -B apkdev.py smali merge docs/examples/dual-dex -o work/merged
```

![Smali merge diagram: keeps Log.smali and renames colliding log.smali to log.1.smali](docs/images/merge-example.svg)

Both classes (`Log.smali` and `log.smali`) are preserved cleanly even on case-insensitive filesystems.

## Security, Privacy & Uninstalling

- **Local-First**: All APK inspection, browsing, diffing, signing, verification, and local log viewing run strictly offline with zero telemetry and never upload APK files.
- **Credential Isolation**: AI API keys live exclusively in macOS Keychain (`dev.apkdev.toolkit.ai`) or Windows Credential Manager, isolated per provider or custom endpoint origin. Keystore passwords stay in memory for the active session only.
- **Explicit AI Consent**: Requests are sent only when you click **Test Connection** or **Confirm & Analyze**. Local Ollama / LM Studio models keep analysis completely offline. Always review the outgoing preview before confirming.
- **Local Data & Uninstall**: Settings, on-demand tools, and optional chat history (`~/.apkdev/history.sqlite3`, **unencrypted**) are stored in `~/.apkdev/` and can be disabled or cleared in **Settings → Privacy & History**. Uninstalling (Trash `APKDev.app` on macOS, or Windows Settings → Installed Apps) leaves `~/.apkdev/` untouched so personal profiles or keystores are never deleted unexpectedly. See [SECURITY.md](SECURITY.md) for details.

## Build from Source & Tests

Building requires Node.js 22.12+ and platform C/C++ build tools (no pre-installed Android SDK or Python needed). See [docs/build.md](docs/build.md) and [docs/ci.md](docs/ci.md) for details:

```bash
npm ci

# Build for macOS (on macOS)
npm run setup -- mac
npm run build:mac

# Build for Windows (natively on Windows, or cross-compiled on macOS)
npm run setup -- win
npm run build:win

# Build for both macOS and Windows (on macOS)
npm run setup
npm run build:all
```

All release packages and `SHA256SUMS` are written to `release/`.

Run the full automated test suite:

```bash
node --test tests/*.test.mjs
python3 -B -m unittest discover -s tests
PATH="$PWD/tools/build/rust/bin:$PATH" CARGO_HOME="$PWD/tools/build/cargo" cargo test --manifest-path src-tauri/Cargo.toml --locked
python3 -B .github/scripts/check_release.py versions
```

## Contributing, Feedback & License

Contributions and bug reports are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md). When reporting a bug, open **Settings → About** and click **Copy Diagnostics** to attach a sanitized summary; never share real keys, raw business logs, or proprietary APKs.

Released under the [MIT License](LICENSE). Full third-party component attributions are shipped in [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt). Only analyze or modify applications you are authorized to work on.

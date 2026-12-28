# Changelog

All notable changes to **APKDev** are documented in this file.
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and [Semantic Versioning](https://semver.org/).

## [1.1.0] - 2026-12-28

### Added
- **AI-Assisted APK Diff Risk Analysis**: Added an optional **AI Risk Review** workflow in **Compare APKs** with a pre-send review dialog (path-sanitized diff summary, editable prompt & context, token estimate, and 4 quick audit templates), streaming Markdown analysis, multi-turn follow-up Q&A, and automatic inclusion of AI review turns when exporting Markdown diff reports.
- **Android Project Environment Doctor**: Added a read-only **Project Doctor** tab inside **Environment** that scans local JDKs, Android Studio installations, and Android SDKs (Platforms, Build-Tools, NDKs), parses optional Android project files (`gradle-wrapper.properties`, `libs.versions.toml`, `build.gradle(.kts)`, `settings.gradle(.kts)`, `local.properties`), and checks AGP ↔ Gradle ↔ JDK ↔ `compileSdk` ↔ NDK 16 KB compatibility with copyable fix suggestions.
- **Browse APK Preview Search & Decoded XML Export**: Added case-insensitive in-preview keyword search (`⌘F` / `Ctrl+F`, `Enter` / `Shift+Enter` match navigation, hit counter, and highlighted scrolling) plus full untruncated UTF-8 **Export Decoded XML** (`.decoded.xml`) for compiled Android binary XML entries.
- **In-App Check for Updates**: Added manual **Check for Updates** in **Settings → About** with SemVer comparison, Markdown release notes preview, platform-matched installer & `SHA256SUMS` links, strict official GitHub URL allowlist validation, proxy support, and automatic fallback to `github.com/.../releases/latest` when `api.github.com` hits shared-IP rate limits.
- **Busy-State Exit Protection**: Added an in-app confirmation dialog when closing the window or quitting (`⌘Q` / `Alt+F4`) while background component installs, live log captures, APK tasks, or AI generations are actively running (idle closes remain immediate without interruption).

## [1.0.1] - 2026-12-28

### Improved
- **One-Click Batch Environment Setup**: Added an **Install All Missing** action in **Environment** with a unified confirmation dialog (including a single Android SDK license prompt), dependency-ordered background queue (`Java → Apktool → Platform-Tools → Build-Tools`), and automatic availability re-check immediately after each component finishes installing.
- **Non-Blocking Background Downloads with Live Progress**: Moved installation state into the shared environment store so the sidebar and all other tools remain fully usable during downloads; added per-card progress bars with live downloaded/total MB, transfer speed (MB/s), retry counter, inline cancel/remove controls, and a pulsing sidebar status dot.
- **Proxy-Aware Resilient Component Downloads**: Component downloads (`setup.rs`) now honor **Settings → General → Network Proxy** (automatic macOS `scutil` / Windows Registry system proxy detection, manual proxy, or direct), retry transient failures up to 3 times with HTTP Range resume (`-C -`), `--http1.1` retry fallback, and stalled-connection timeouts — resolving GitHub `curl (28)/(56)` failures for Apktool and Java.
- **Beginner-Friendly Error Guidance & Local Package Import**: Replaced cryptic raw `curl` failures with plain-language diagnostics and collapsible technical details; failed cards provide direct **Retry**, **Proxy Settings**, **Official Download**, and **Import Local File** actions (supporting validated local `apktool*.jar` and official SDK/JRE archives without editing environment variables).
- **Clean-Environment Testing Support**: Added `APKDEV_ISOLATED_ENV=1` opt-in discovery isolation (restricting tool lookup strictly to `$HOME/.apkdev/`) for testing fresh-machine onboarding locally.

## [1.0.0] - 2026-12-25

First public open-source release of **APKDev** (macOS & Windows desktop app + native CLI + standalone Python smali-merge utility).

### Added
- **Inspect APK**: Read package name, version name/code, min/target/compile SDK, launchable activity, supported ABIs, and permissions with one-click copy and jump to device log capture.
- **Browse APK (Built-in Pure Rust)**: Inspect APK directory trees, category size breakdown, and compression methods without decompiling; includes pure-Rust **Android Binary XML (AXML) decoding & preview** for `AndroidManifest.xml` and `res/**/*.xml`, text/JSON/image preview, and CRC-32 verified single-file extraction.
- **Compare APKs**: Diff package size, uncompressed size, category breakdown, file-level additions/removals/modifications, and 64-bit native library 16 KB ELF compliance, plus optional `aapt` metadata/permission diffs, `apksigner` certificate SHA-256 diffs, and bilingual Markdown report export.
- **16 KB Page-Size & Signature Verification**: Pure-Rust ELF `PT_LOAD` 16 KB alignment check alongside `zipalign` and `apksigner` verification with detailed certificate fingerprints.
- **Decompile, Rebuild, Align, Sign & Smali Merge**: Multi-DEX preserving decompile, staged isolated rebuild, Rebuild & Sign pipeline, JSON signing profiles, and case-insensitive filesystem-safe Smali merge (`Merge Smali` / `Decompile & Merge`).
- **Device App Management & Log Capture**: ADB install, launch (with automatic log capture start), and uninstall with explicit confirmation; main-process (`--pid`) and multi-process/restart-aware (`--uid`) logcat capture with upfront device UID capability detection; local log import (`.log`, `.txt`, `.logcat`, `.jsonl`, `.out`) with keyword, tag, level, and crash/ANR filtering.
- **Optional Privacy-First AI Log Analysis**: BYOK presets for 17 cloud & local providers (DeepSeek, Qwen, Zhipu GLM, Kimi, Doubao, SiliconFlow, MiniMax, OpenAI, Google Gemini, Anthropic Claude native `/v1/messages`, xAI, Mistral, Groq, OpenRouter, local Ollama / LM Studio, and custom HTTPS OpenAI-compatible endpoints) with on-demand `Fetch Models` list discovery and in-page model switching; local log summary strip, 3-way analysis scope (Smart Error Context ±15 lines / Filtered View Only / Full Log), 5 quick diagnostic prompts & 3 quick follow-ups, live token estimation & pre-send review/editing, 6 default redaction rules plus custom regexes, per-origin OS Keychain / Windows Credential Manager key isolation, and local SQLite session history.
- **Cross-Platform Network Proxy**: Settings → General → Network Proxy supporting automatic macOS (`scutil`) and Windows (Registry `Internet Settings`) system proxy detection, Direct mode, Manual HTTP/HTTPS/SOCKS5 proxy, optional direct bypass for China providers, and always-direct local loopback models.
- **Desktop UX & Localization**:
  - Light, Dark, and System appearance synced to native window chrome.
  - Simplified Chinese (`zh-CN`), English (`en`), and System locale synced across both frontend UI and Rust backend errors / native dialogs.
  - Collapsible hover-to-peek sidebar (`⌘\` / `Ctrl+\`), unified top-left anchored stage layout, zero-flash startup window reveal, and background environment pre-check on launch.
  - **Settings → About** panel with one-click sanitized environment diagnostics copy for bug reports.
- **Cross-Platform CI & Release Packaging**: Automated GitHub Actions builds, native tests, checksum verification (`SHA256SUMS`), bundled `LICENSE.txt` and `THIRD_PARTY_NOTICES.txt`, and Windows silent install/uninstall smoke tests.

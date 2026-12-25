# Changelog

All notable changes to **APKDev** are documented in this file.
Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and [Semantic Versioning](https://semver.org/).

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

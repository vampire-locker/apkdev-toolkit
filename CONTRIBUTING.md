# Contributing to APKDev

Thank you for your interest in contributing to **APKDev**!

## Project Layout

- `src/` — Vue 3 frontend (`src/locales/zh-CN.js` & `src/locales/en.js` for i18n, `src/style.css` for light/dark themes)
- `src-tauri/src/` — Rust Tauri 2 backend (ZIP/ELF/AXML parsers, APK workflows, ADB logcat, OS keychain vault, AI streaming, CLI)
- `apkdev.py` & `apkdev_core/` — Standalone Python 3.8+ smali-merge CLI
- `scripts/` — Hermetic toolchain setup and macOS/Windows packaging scripts
- `tests/` — Node unit tests (`*.test.mjs`) and Python unit tests (`test_*.py`)
- `docs/` — User guides, build instructions, CLI docs, and CI/release notes

## Development Setup

See [docs/build.md](docs/build.md) for platform prerequisites (Node.js 22.12+, Xcode Command Line Tools on macOS, or Visual Studio C++ Build Tools on Windows).

```bash
npm ci
npm run setup -- mac        # or: npm run setup -- win
npm run desktop             # launch Tauri desktop dev window
```

Frontend-only preview (without native Tauri commands):

```bash
npm run dev
```

## Running Tests Before Opening a PR

All automated suites must pass before merging:

```bash
# Frontend & build script unit tests (Node)
node --test tests/*.test.mjs

# Python CLI tests
python3 -B -m unittest discover -s tests

# Rust backend tests (locked dependencies, zero warnings)
PATH="$PWD/tools/build/rust/bin:$PATH" CARGO_HOME="$PWD/tools/build/cargo" \
  cargo test --manifest-path src-tauri/Cargo.toml --locked

# Version consistency & third-party notice check
python3 -B .github/scripts/check_release.py versions

# Production frontend bundle
npm run build
```

## Engineering Conventions

- **Keep dependencies minimal**: Prefer Rust `std` and existing crates over adding new dependencies. If you must add or update an npm or Cargo dependency, update lockfiles and [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt) in the same PR.
- **Bilingual parity**: Any user-facing string added to `src/locales/zh-CN.js` must also be added to `src/locales/en.js`, and user-facing Rust messages should use `crate::i18n::{tr, tr_owned}`. The `tests/i18n.test.mjs` suite enforces key parity and checks all static `t(...)` references in `src/`.
- **Theme parity**: Test UI changes in both Light and Dark themes using CSS design tokens from `src/style.css`.
- **Local-first & privacy**: Never commit real APKs, keystores, API keys, business logs, or personal file paths. Keep all APK inspection and signing operations strictly local.
- **No external telemetry**: Do not introduce analytics, crash-reporting beacons, or unsolicited network requests.

## License

By contributing to APKDev, you agree that your contributions will be licensed under the [MIT License](LICENSE).

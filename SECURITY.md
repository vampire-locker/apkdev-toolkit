# Security Policy

## Security Model

APKDev is designed as a **local-first** desktop tool:

- **Offline APK Processing**: Inspecting, browsing, AXML decoding, diffing, 16 KB ELF checking, decompiling, rebuilding, aligning, signing, and verifying APKs run entirely on your machine. APK binaries are never uploaded anywhere.
- **Credential Isolation**:
  - AI provider API keys are stored only in the OS secret store — **macOS Keychain** (`dev.apkdev.toolkit.ai`) or **Windows Credential Manager** — isolated per provider or custom endpoint origin. Keys are never written to web storage, preferences, CLI arguments, or logs.
  - APK keystore and private-key passwords stay in memory for the active session only and are passed to `apksigner` solely via child-process environment variables (`env:APKDEV_SIGN_*`), never as command-line arguments.
- **Explicit Outgoing AI Consent**:
  - AI analysis is strictly optional. Outgoing requests are sent only when you click **Test Connection** or **Confirm & Analyze** after reviewing and optionally editing the full outgoing log text.
  - Custom remote endpoints require `https://`; plain `http://` is permitted only for local loopback addresses (`127.0.0.1`, `localhost`, `[::1]`) for offline local models such as Ollama or LM Studio.
- **Checksum-Verified Tool Downloads**: On-demand component installations from the **Environment** screen accept only pinned URLs, exact byte lengths, and verified cryptographic digests (`SHA-256` / `SHA-1`) defined in `src-tauri/src/setup.rs`.
- **Known Local Caveats**:
  - Built-in log redaction is best-effort and may miss proprietary or non-standard secret formats. Always review the outgoing preview before confirming.
  - Optional local chat history (`~/.apkdev/history.sqlite3`) is stored **unencrypted** on disk (with `0600` file permissions on Unix). Disable or clear it in **Settings → Privacy & History** on shared machines.

## Supported Versions

Security fixes are provided for the latest `1.x` release.

## Reporting a Vulnerability

Please **do not** report security vulnerabilities through public GitHub issues.

Instead, report them privately using **GitHub Security Advisories** ("Report a vulnerability" under the repository's **Security** tab), including:

- Affected APKDev version and OS/architecture
- Clear reproduction steps or proof-of-concept
- Potential impact and any suggested mitigation

Please avoid attaching real signing keys, API keys, or proprietary APKs when reporting an issue.

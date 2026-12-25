[返回首页](../README.md) · [构建指南](build.md)

# 发布与验证

## 下载后核对文件

把下载的安装包和同一版本的 `SHA256SUMS` 放在同一目录。在 macOS 终端中执行下列命令，并与清单中对应文件的值比对。

```bash
shasum -a 256 APKDev-macOS-arm64.zip
```

在 Windows PowerShell 中可选择安装版或便携版的文件名。

```powershell
Get-FileHash -Algorithm SHA256 .\APKDev-Windows-x64-Setup.exe
Get-Content .\SHA256SUMS
```

只要数值不同就不要安装。校验值用于检测文件是否发生变化，来源还需通过可信的项目发布渠道和签名确认。

## GitHub Actions

[Desktop 工作流](../.github/workflows/desktop.yml)使用 macOS 和 Windows 原生运行器。推送分支和提交拉取请求时运行测试及打包，手动运行可下载临时构建产物。构建作业只有仓库读取权限。

- [预检脚本](../.github/scripts/check_release.py)核对 npm、Cargo、Tauri 及锁文件的版本。推送形如 `v1.0.0` 的标签时，还会核对标签与项目版本，并要求根目录已提供 `LICENSE`。
- 在两个系统分别安装依赖、执行测试和构建，核对归档中的许可文件、校验和与命令行合并结果。在 GitHub 托管的 Windows 运行器上，另测试静默安装、安装版命令行和卸载。桌面界面启动、设备授权和真实凭据操作仍需要人工测试。
- 两端通过后，推送版本标签才会触发具有写入权限的发布作业。它复核两端的校验值并生成统一清单，创建未公开的 Release 草稿。发布前请检查文件、变更说明、许可证、签名和公证状态。工作流没有配置任何个人凭据。

在源码根目录使用 Python 3.11+ 可运行 `python3 -B .github/scripts/check_release.py versions`。在本机完成对应平台打包后，用 `python3 -B .github/scripts/check_release.py smoke` 检查本机产物。

## 正式签名

以下变量只供已获授权的发布者在专用构建环境中使用。不需要签名时不设置。不要将证书、口令或密钥提交到仓库。

| 平台 | 配置 | 行为 |
| --- | --- | --- |
| macOS | `APKDEV_MAC_SIGN_IDENTITY` | 使用钥匙串中的代码签名身份、加固运行时和时间戳。公开分发通常使用 Developer ID Application |
| macOS | `APKDEV_MAC_NOTARY_PROFILE` | 还需正式签名身份和已配置的 notarytool 钥匙串配置。设置后才会把应用提交给 Apple 公证，成功后装订票据再打包 |
| Windows | `APKDEV_WIN_CERT_SHA1` 和 `APKDEV_WIN_TIMESTAMP_URL` | 在 Windows 上使用当前用户证书库中的指纹选择证书，调用 SignTool 对程序和安装包签名并验证。指定 HTTPS 时间戳服务，文件摘要使用 SHA-256 |
| Windows | `APKDEV_SIGNTOOL` | 可指定 SignTool 路径，默认查找 `signtool.exe` |

使用正式签名时，在对应平台执行 `npm run build:mac` 或 `npm run build:win`。未经配置的 CI 草稿产物不会自动获得正式签名。若替换草稿中的文件，必须同步更新最终文件的校验清单。

## 许可与依赖更新

[第三方声明](../THIRD_PARTY_NOTICES.txt)覆盖非开发 npm 包、四个目标架构的 Rust 常规依赖并集，以及 SQLite、WebView2 Loader、NSIS 等组件。更新锁文件、原生运行库或打包工具时，应对照上游版权、许可文件及源码地址更新清单。Rust 清单可用 `cargo tree --manifest-path src-tauri/Cargo.toml --locked --target aarch64-apple-darwin --edges normal --prefix none --format '{p}|{l}'` 核对，其他目标为 `x86_64-apple-darwin`、`x86_64-pc-windows-msvc` 和 `x86_64-pc-windows-gnullvm`。

发布构建会映射本机路径，扫描主程序里的构建目录和用户目录。macOS 声明位于应用的 `Contents/Resources/`，Windows 声明与程序位于同一目录。Java、Apktool 和 Android SDK 组件由使用者按需获取，请勿把本地工具目录打进应用包。

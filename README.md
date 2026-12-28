<p align="center">
  <img src="src-tauri/icons/128x128.png" width="80" height="80" alt="APKDev 图标">
</p>

<h1 align="center">APKDev</h1>

<p align="center">
  面向 Android 开发与测试人员的本地优先桌面 APK 工具箱。
</p>

<p align="center">
  <a href="https://github.com/vampire-locker/apkdev-toolkit/releases"><img src="https://img.shields.io/github/v/release/vampire-locker/apkdev-toolkit?display_name=tag&style=flat-square&color=10b981" alt="Release"></a>
  <a href="https://github.com/vampire-locker/apkdev-toolkit/actions/workflows/desktop.yml"><img src="https://img.shields.io/github/actions/workflow/status/vampire-locker/apkdev-toolkit/desktop.yml?branch=main&label=CI&style=flat-square" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-555555?style=flat-square" alt="MIT License"></a>
  <img src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows-3b82f6?style=flat-square" alt="macOS & Windows">
</p>

<p align="center">
  <strong>简体中文</strong> ·
  <a href="README.en.md">English</a>
</p>

<p align="center">
  <a href="docs/guide.md">APK 操作指南</a> ·
  <a href="docs/logs.md">日志与隐私</a> ·
  <a href="docs/cli.md">命令行</a> ·
  <a href="docs/build.md">从源码构建</a> ·
  <a href="CHANGELOG.md">更新日志</a>
</p>

APKDev 将 Android 开发、测试与发版日常高频操作整合到一个轻快的原生桌面应用中：**无需预先安装 Android Studio、Python、Node.js 或 Rust**，依赖组件按需自动检测与安装，所有 APK 解析、浏览、对比、签名与日志采集都在本机完成，零遥测。

<p align="center">
  <img src="docs/images/zh-inspect.jpg" width="900" alt="APKDev — 查看 APK 信息">
</p>

## 界面预览

<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/images/zh-browse.jpg" alt="浏览 APK — 包内目录树与分类体积占比"><br>
      <sub><b>浏览 APK</b>：免反编译查看目录树、体积占比与单文件提取</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/images/zh-axml.jpg" alt="二进制 AXML 直接预览"><br>
      <sub><b>二进制 AXML 预览</b>：纯 Rust 直接解码 <code>AndroidManifest.xml</code></sub>
    </td>
  </tr>
  <tr>
    <td align="center" width="50%">
      <img src="docs/images/zh-diff.jpg" alt="对比 APK — 体积、权限、证书与 16 KB ELF 差异"><br>
      <sub><b>对比 APK</b>：体积、权限、证书指纹与 16 KB 原生库对比</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/images/zh-verify.jpg" alt="验证 APK — ZIP 对齐、16 KB ELF 与签名证书"><br>
      <sub><b>验证 APK</b>：ZIP 对齐、64 位 <code>.so</code> 16 KB ELF 与 v2/v3 签名校验</sub>
    </td>
  </tr>
</table>

## 核心特性

- **内置纯 Rust 浏览、预览检索与 AXML 解码导出**：免反编译查看目录树、分类体积占比与压缩率，直接预览 `AndroidManifest.xml` / `res/**/*.xml`、JSON、图片，支持预览内关键词搜索跳转（`⌘/Ctrl+F`）、完整解码 XML 导出（`.decoded.xml`）及 CRC-32 校验单文件提取。
- **双包差异对比与 AI 风险解读**：一眼看清安装包体积、文件增删改、版本/权限变化、签名证书指纹与 16 KB 原生库状态；可选「AI 风险解读」（发前预览脱敏摘要、流式风险归因与多轮追问），一键导出含 AI 结论的中英文 Markdown 差异报告。
- **16 KB 内存页与签名验签**：独立检查 ZIP 对齐、64 位 `.so` 的 ELF `PT_LOAD` 16 KB 段对齐，以及 APK v1/v2/v3/v4 签名方案与证书摘要（ZIP 对齐可由工具修复，`.so` 内部 ELF 未对齐需用支持 16 KB 的 NDK 重编或升级对应 SDK，详见[操作指南](docs/guide.md)）。
- **多 DEX 反编译、回编、签名与合并**：支持保留 DEX 分目录回编、一步「回编并签名」、JSON 多套签名配置，以及大小写不敏感磁盘安全的「合并 smali」。
- **真机控制与多进程日志**：ADB 安装/启动/卸载应用；支持主进程（`--pid`）与多进程/重启跟踪（`--uid`）采集，或导入本地日志按关键词、级别、Tag 与崩溃/ANR 筛选。
- **隐私优先的可选 AI 诊断**：支持接入 DeepSeek、通义千问、智谱 GLM、Kimi、豆包、硅基流动、MiniMax、OpenAI、Google Gemini、Anthropic Claude（原生协议）、xAI、Mistral、Groq、OpenRouter 及自定义 HTTPS 接口（云端模型需自备 API Key），或使用本机 Ollama / LM Studio 免密钥离线分析；发送前可审阅编辑完整日志，支持 6 类默认脱敏与自定义正则。
- **运行环境安装与工程体检**：支持后台一键批量安装缺失组件（实时进度、代理透传与本地包导入），并内置只读「工程环境体检」，自动扫描本机 JDK / Android Studio / SDK / NDK 并核对 Android 工程的 AGP、Gradle、JDK 与 `compileSdk` 版本兼容矩阵。
- **原生桌面细节**：浅色/深色/跟随系统主题、中英双语（同步后端报错与弹窗）、可折叠悬停侧边栏（`⌘\` / `Ctrl+\`）、空闲直关/忙碌确认退出保护，以及「设置 → 关于」应用内检查更新与一键脱敏诊断摘要。

## 安装与要求

从 [GitHub Releases](https://github.com/vampire-locker/apkdev-toolkit/releases) 下载对应系统的预构建包（或按 [构建指南](docs/build.md) 从源码自行打包）：

| 系统 | 产物文件 | 安装与启动 |
| --- | --- | --- |
| macOS 12+ · Apple Silicon | `APKDev-macOS-arm64.zip` | 解压后将 `APKDev.app` 拖入「应用程序」 |
| Windows 10 / 11 · x64 | `APKDev-Windows-x64-Setup.exe` | 运行安装向导，完成后从开始菜单打开 |
| Windows 便携版 · x64 | `APKDev-Windows-x64.zip` | 完整解压并保留同目录的 `WebView2Loader.dll`，运行 `APKDev.exe` |

- **平台兼容**：Intel Mac 可在本机架构上[从源码构建](docs/build.md)；Windows 11 ARM64 可通过 x64 模拟运行；Windows 版需系统自带或已安装 [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/consumer/)。
- **校验与首次打开提示**：默认 CI 产物为 macOS 临时签名（未做 Apple 公证）与未签名 Windows 程序。下载后请先用同版本的 `SHA256SUMS` [核对完整性](docs/ci.md)。
  - **macOS**：首次打开如提示「无法验证开发者」或「已损坏」，确认 `SHA256SUMS` 校验一致后，可在「系统设置 → 隐私与安全性」点击「仍要打开」，或在终端执行：
    ```bash
    xattr -dr com.apple.quarantine /Applications/APKDev.app
    ```
  - **Windows**：如 SmartScreen 提示未知发布者，确认 `SHA256SUMS` 一致后选择「更多信息 → 仍要运行」。
- **外部工具**：浏览 APK、对比 APK（文件与 16 KB ELF）、合并 smali、导入本地日志均为纯内置能力；其余需要 Java、Apktool、Build-Tools 或 Platform-Tools 的功能可在「运行环境」复用本机 SDK 或一键按需安装。

## 快速上手

1. 启动后应用会在后台检测运行环境（侧边栏底部圆点反映状态），缺少组件时进入「运行环境」一键安装并点「重新检测」。
2. 拖入任意 `.apk` 即可按需使用以下功能：

| 你想做什么 | 推荐入口 |
| --- | --- |
| 核对包名、版本、SDK、启动 Activity 与权限 | **查看 APK 信息** |
| 免反编译查看目录结构、预览 `AndroidManifest.xml` 或提取单文件 | **浏览 APK** |
| 对比新旧版本的体积、权限、证书指纹与 16 KB `.so` 变化 | **对比 APK** |
| 检查 ZIP 对齐、64 位原生库 16 KB ELF 与签名证书 | **验证 APK** |
| 改包后保留多 DEX 回编并自动对齐签名 | **反编译 APK** → **回编并签名** |
| 在单目录内搜索全部类（解决大小写文件名冲突） | **反编译并合并** / **合并 smali** |
| 真机安装/卸载、按进程或 UID 抓日志、排查崩溃与 ANR | **应用日志** |

### 不用 APK 也能体验 Smali 合并

源码附带的 [dual-dex 示例](docs/examples/dual-dex) 包含两个仅文件名大小写不同的类。直接拖入「合并 smali」并选择工程外输出目录即可体验（零外部工具依赖），也可通过 Python 3.8+ 命令行运行：

```bash
python3 -B apkdev.py smali merge docs/examples/dual-dex -o work/merged
```

![合并示意图：保留 Log.smali，将冲突的 log.smali 改名为 log.1.smali](docs/images/merge-example.svg)

详细操作规则与多套签名配置请参阅 [APK 操作指南](docs/guide.md) 与 [命令行文档](docs/cli.md)。

## 安全、隐私与卸载

- **本地优先**：所有 APK 解析、浏览、对比、签名、验证与本地日志查看均完全离线，不上传 APK，无任何统计上报。
- **凭据隔离**：AI 模型 API Key 仅存在 macOS 钥匙串（`dev.apkdev.toolkit.ai`）或 Windows 凭据管理器中并按服务地址隔离；签名口令仅驻留当前内存，绝不落盘。
- **AI 发送边界**：仅在用户手动点「测试连接」或「确认发送并分析」时发送请求，支持本机 Ollama / LM Studio 全离线分析；发送前请审阅完整预览内容。
- **本地数据与卸载**：配置、按需安装的工具和默认开启的对话历史（`~/.apkdev/history.sqlite3`，**未加密**）保存在 `~/.apkdev/`，可在「设置 → 隐私与历史」随时关闭或清空。卸载应用（macOS 移入废纸篓 / Windows 在「已安装的应用」卸载）不会自动删除 `~/.apkdev/`，请按需清理并保留个人签名配置。详见 [日志与隐私](docs/logs.md) 与 [SECURITY.md](SECURITY.md)。

## 从源码构建与测试

构建桌面应用需要 Node.js 22.12+ 与平台 C/C++ 编译工具链（无需预先安装 Android SDK 或 Python），详见 [构建指南](docs/build.md) 与 [CI 发布文档](docs/ci.md)：

```bash
npm ci

# 构建 macOS 版（在 macOS 上运行）
npm run setup -- mac
npm run build:mac

# 构建 Windows 版（支持在 Windows 原生构建，或在 macOS 上交叉构建）
npm run setup -- win
npm run build:win

# 一次性构建 macOS + Windows 全平台产物（在 macOS 上运行）
npm run setup
npm run build:all
```

所有构建产物与 `SHA256SUMS` 均输出至 `release/` 目录。

运行全套自动化测试：

```bash
node --test tests/*.test.mjs
python3 -B -m unittest discover -s tests
PATH="$PWD/tools/build/rust/bin:$PATH" CARGO_HOME="$PWD/tools/build/cargo" cargo test --manifest-path src-tauri/Cargo.toml --locked
python3 -B .github/scripts/check_release.py versions
```

## 贡献、反馈与许可证

欢迎提交 Issue 和 Pull Request，开发规范见 [CONTRIBUTING.md](CONTRIBUTING.md)。反馈 Bug 时建议在应用内进入 **「设置 → 关于」** 点击 **「复制诊断信息」** 附带脱敏摘要，切勿公开上传密钥、业务日志或无权分享的 APK。

本项目基于 [MIT License](LICENSE) 开源，发行包附带完整第三方开源组件许可声明（[THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt)）。请仅处理你有权分析或修改的应用。

[返回首页](../README.md) · [命令行](cli.md) · [APK 操作指南](guide.md)

# 从源码构建 APKDev

以下命令在项目根目录执行。构建桌面应用不需要 Android SDK 或 Python。首次构建需要联网下载依赖，请先安装 Node.js 22.12 或更高版本（含 npm），再按构建电脑准备系统工具。

| 构建电脑 | 系统工具 | 可生成的安装包 |
| --- | --- | --- |
| macOS 12+ | Xcode Command Line Tools，可用 `xcode-select --install` 安装 | 与本机 Node.js 架构一致的 macOS 包、Windows x64 包 |
| Windows 10 / 11 x64 | Visual Studio Build Tools 的「使用 C++ 的桌面开发」工作负载、Windows SDK、系统 curl 和 tar | Windows x64 包 |

Windows 运行桌面界面还需 [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/consumer/)。Windows 11 ARM64 可以模拟运行 x64 软件，构建脚本要求 x64 版 Node.js。macOS 建议安装可用的系统和 Safari 更新。

## 生成安装包

### 在 Mac 上构建 macOS 版

```bash
npm ci
npm run setup -- mac
npm run build:mac
```

打开 `release/APKDev.app`。可分发的归档为 `release/APKDev-macOS-arm64.zip` 或 `release/APKDev-macOS-x64.zip`，取决于当前 Node.js 的架构。可用 `node -p "process.arch"` 核对。

### 在 Windows 或 Mac 上构建 Windows 版

```sh
npm ci
npm run setup -- win
npm run build:win
```

输出为 `release/APKDev-Windows-x64-Setup.exe` 和 `release/APKDev-Windows-x64.zip`。安装程序由 [NSIS 脚本](../scripts/windows.nsi)生成。在 Mac 上构建的便携版依赖同目录的 `WebView2Loader.dll`，请完整解压。

### 在 Mac 上同时构建两端

```bash
npm ci
npm run setup
npm run build:all
```

未指定目标时，Mac 默认准备两个平台，Windows 默认准备 Windows。只打包 Mac 版时使用 `npm run setup -- mac`，可省去 Windows 工具链。依赖没有变化时，日常打包只需再次运行对应的 `build:mac`、`build:win` 或 `build:all`。产物会在所选目标全部构建成功后更新到 `release/`。

## 初始化与故障排查

- **只检查环境**。安装 npm 依赖后，运行 `npm run setup -- mac --check` 或 `npm run setup -- win --check`。缺少工具会返回非零退出码，不会下载安装。完整的 `setup` 还会试编译链接，并在 Windows 目标上检查安装程序模板。
- **安装位置**。脚本先尝试复用已有工具，缺失或版本不兼容时放到项目内的 `tools/build/`，不修改系统 PATH。项目工具只对构建脚本及其子进程生效。
- **下载中断**。重新运行相同的 `setup` 命令。工具链归档在解压前校验 SHA-256。若事先准备了安装包，可将 `APKDEV_SETUP_CACHE` 指向本地目录。Rust 和 LLVM-MinGW 文件保留原名，Mac 上的 NSIS 归档命名为 `makensis.tar.gz`，Windows 使用 `nsis-3.13.zip`。该目录不替代 npm 和 Cargo 依赖缓存。
- **版本与来源**。Rust 与 Cargo 要求 1.94+，项目下载版本及校验值见 [rust-dist.json](../scripts/rust-dist.json)。Mac 交叉构建使用 LLVM-MinGW 和 `x86_64-pc-windows-gnullvm`，Windows 原生构建使用 `x86_64-pc-windows-msvc`。详见[初始化脚本](../scripts/setup.mjs)、[平台检测](../scripts/toolchain.mjs)和 [NSIS 来源](../scripts/nsis.mjs)。

## 开发与测试

桌面开发模式需要 [Tauri 平台开发环境](https://v2.tauri.app/start/prerequisites/)。完成上面的本机初始化后，`npm run desktop` 和 `npm run bundle` 会优先使用项目内的 Rust，无需修改系统 PATH。仅在需要直接运行 `cargo test` 等命令且系统没有 Rust 时，按平台将项目工具加入**当前终端**。

macOS（zsh 或 bash）

```bash
export PATH="$PWD/tools/build/rust/bin:$PATH"
export CARGO_HOME="$PWD/tools/build/cargo"
```

Windows（PowerShell）

```powershell
$env:Path = "$PWD\tools\build\rust\bin;$env:Path"
$env:CARGO_HOME = "$PWD\tools\build\cargo"
```

运行 `npm ci` 后可选择以下命令。

| 命令 | 用途 |
| --- | --- |
| `npm run desktop` | 启动 Tauri 桌面开发模式，使用 Vite 的 1420 端口 |
| `npm run dev` | 单独启动前端，浏览器里无法使用原生工具和系统凭据库 |
| `npm run build` | 编译前端到 `dist-desktop/` |
| `npm run bundle` | 使用 Tauri CLI 在当前平台打包，产物位于 `src-tauri/target/release/bundle/` |

### 单元测试

```sh
node --test tests/*.test.mjs
npm run build
cargo test --manifest-path src-tauri/Cargo.toml --locked
python3 -B -m unittest discover -s tests -v
```

最后一项覆盖独立 Python 入口。在 Windows 上可将 `python3` 换成 `py -3`。只想快速验证合并规则时，也可以直接运行[离线示例](cli.md)。

### Android 集成测试

[smoke_android.py](../tests/smoke_android.py) 会在临时目录生成双 DEX 测试 APK 和一次性签名密钥，检查大小写冲突、输入保护、回编、对齐、签名与验签。无需接入设备或使用生产密钥。

准备好 Python、JDK（含 `keytool`）、Apktool、Android Build-Tools 和已安装的 SDK Platform。即使指定原生程序，测试仍用 Python 查找 Java 和 `aapt`。请确保测试终端可以找到这些工具。下例在已构建桌面版的 Mac 上运行，假设 `ANDROID_HOME` 指向含 API 35 的 SDK。

```bash
python3 -B tests/smoke_android.py "$ANDROID_HOME/platforms/android-35/android.jar" \
  --native ./release/APKDev.app/Contents/MacOS/apkdev
```

省略 `--native` 及其参数会测试 Python 实现。若使用其他已安装的 SDK Platform，改为对应的 `android.jar` 路径。

## 代码导航

| 位置 | 职责 |
| --- | --- |
| [src/](../src/) | Vue 界面、操作入口、结果展示和偏好设置 |
| [operations.rs](../src-tauri/src/operations.rs)、[smali.rs](../src-tauri/src/smali.rs) | APK 工作流、工程副本和 smali 合并 |
| [environment.rs](../src-tauri/src/environment.rs)、[setup.rs](../src-tauri/src/setup.rs) | 运行时工具发现与按需安装 |
| [models.rs](../src-tauri/src/models.rs)、[analysis.rs](../src-tauri/src/analysis.rs) | 模型客户端、对话上下文和报告 |
| [privacy.rs](../src-tauri/src/privacy.rs)、[history.rs](../src-tauri/src/history.rs) | 本地脱敏和 SQLite 历史记录 |
| [apkdev.py](../apkdev.py)、[apkdev_core/](../apkdev_core/) | 独立 Python CLI |
| [scripts/](../scripts/) | 构建工具链、平台打包与 Windows 安装程序 |

## 发布前检查

1. 核对源码、图标和随包第三方组件的授权与声明。不要打包本机 SDK、密钥库、签名配置、业务 APK、日志、历史库或模型凭据。
2. 确认 npm、Cargo、Tauri 配置与锁文件版本一致。从干净的源码目录构建。可用 Rust 的 `--remap-path-prefix` 替换构建路径，完成后检查解压的可执行文件是否仍包含本机路径和用户名。
3. 在目标系统测试首次启动、安装与卸载、离线示例、运行环境检测和签名验证。确认 Windows 便携版所需 DLL 齐全。
4. 默认使用 macOS 临时签名，Windows 默认不签名。正式分发前核对签名和公证状态，详见[发布流程与证书设置](ci.md)。
5. `npm run build:mac`、`npm run build:win` 和 `npm run build:all` 自动生成 `release/SHA256SUMS`，只记录本次生成的压缩包和安装程序。若要在 Mac 上生成两端统一的校验清单，请使用 `npm run build:all`。

在 macOS 上可用下面的命令核对本次打包的文件。

```bash
cd release
shasum -a 256 -c SHA256SUMS
```

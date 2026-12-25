[返回首页](../README.md) · [APK 操作指南](guide.md) · [构建与测试](build.md)

# 命令行

桌面程序通过 `--cli` 调用与界面共用的 Rust 实现。仓库还提供 Python 3.8+ 入口。两者都支持下面的 APK 处理任务，设备日志、模型分析和历史会话请使用桌面界面。

## 先跑一个离线示例

在源码根目录运行。以下 macOS 命令使用[本地打包](build.md)生成的应用。若已安装到「应用程序」，第一行可改为 `APP="/Applications/APKDev.app/Contents/MacOS/apkdev"`。

```bash
APP="./release/APKDev.app/Contents/MacOS/apkdev"
"$APP" --cli --help
"$APP" --cli smali merge docs/examples/dual-dex -o work/native-merged
```

检查 `work/native-merged/smali/demo/`。其中应同时存在 `Log.smali` 和 `log.1.smali`。示例无需 Android SDK，只演示合并，不能用来回编 APK。

只有 Python 时，可以选用下面的命令。Windows 原生程序执行 `--cli` 时会尝试连接父控制台。需要在脚本中等待 GUI 程序完成时可使用 PowerShell 的 `Start-Process -Wait -PassThru`。

```bash
python3 -B apkdev.py smali merge docs/examples/dual-dex -o work/python-merged
```

```powershell
.\apkdev.cmd smali merge docs/examples/dual-dex -o work/python-merged
```

在交互终端中，macOS 执行 `./apkdev.command`、Windows 执行 `.\apkdev.cmd` 不带参数可进入菜单。Python 入口使用独立的[工具发现逻辑](../apkdev_core/environment.py)。可将官方 Apktool JAR 放在项目的 `tools/` 中，或设置 `APKDEV_APKTOOL`。跨文件系统合并大小写冲突的工程时，优先使用原生命令行。

## 处理 APK

以下示例沿用上面的 `APP`，输入为当前目录中你有权处理的 `demo.apk`。请为每个输出选择新路径，含空格的路径用双引号包裹。

```bash
"$APP" --cli doctor
"$APP" --cli inspect demo.apk
"$APP" --cli verify demo.apk
```

`doctor` 会检查全部组件，包括 ADB。任何一项不可用都会返回非零退出码，并不影响无需该组件的任务。`verify` 分别检查对齐与签名，任意一项失败或未完成都会返回非零退出码。

**修改后回编**。先解码，编辑 `work/demo/` 中的资源或 smali 文件，再执行回编。

```bash
"$APP" --cli decode demo.apk -o work/demo
"$APP" --cli build work/demo -o dist/demo-unsigned.apk
```

**仅供集中查阅类定义**。要在同一个目录里搜索所有类，可对已有工程运行 `smali merge`，也可以直接从 APK 生成合并后的工程。

```bash
"$APP" --cli flow decode-merge demo.apk -o work/demo-merged
```

原生交互模式下，目标文件已存在时可以确认覆盖，目标目录已存在时可以改用带编号的新目录。非交互模式和 Python 入口要求使用新路径。合并目录必须位于输入工程之外。

## 签名配置

用 [profiles.example.json](../profiles.example.json) 创建本地 `profiles.json`，不要将真实配置和密钥库提交到仓库。原生 CLI 从环境变量读取口令。下面的配置引用环境变量名，不含口令值。

```json
{
  "profiles": {
    "release": {
      "keystore": "keys/release.jks",
      "alias": "release",
      "store_pass_env": "ANDROID_STORE_PASSWORD"
    }
  }
}
```

- `keystore` 相对于 JSON 文件所在目录解析，也可用绝对路径。请替换成你自己的路径和别名。
- 通过本机安全输入或 CI 的密钥管理功能提供 `ANDROID_STORE_PASSWORD`。如果私钥口令不同，在配置里增加 `"key_pass_env": "ANDROID_KEY_PASSWORD"` 并设置对应变量。
- 查找顺序为 `--config`、`APKDEV_CONFIG`、用户目录下的 `.apkdev/profiles.json`。缺省配置名为 `release`。Python 入口也支持在交互终端输入口令。

**分步签名**。以下命令假设已在当前目录准备好 `profiles.json`，并已回编出未签名 APK。

```bash
"$APP" --cli align dist/demo-unsigned.apk -o dist/demo-aligned.apk
"$APP" --cli sign dist/demo-aligned.apk --config profiles.json --profile release -o dist/demo-signed.apk
"$APP" --cli verify dist/demo-signed.apk
```

如果确认 APK 已对齐，可直接签名未签名文件。单独执行 `sign` 后，请用 `verify` 的退出码判断最终结果。`sign` 只验证签名，验签失败时会返回非零退出码，保留原有输出文件。`verify` 还会独立检查 ZIP 对齐。

**一条命令回编并签名**。如果输入仍是工程目录，可用下面的命令代替分步回编、对齐、签名和验证。

```bash
"$APP" --cli flow release work/demo --config profiles.json --profile release -o dist/demo-release.apk
```

该流程只在需要时对齐，签名后会检查 ZIP 对齐和 APK 签名。请留意失败时输出的中间文件位置。命令输出可能包含文件路径、证书信息和密钥别名，分享前请检查。

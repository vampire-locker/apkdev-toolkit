//! Explicit, device-scoped app operations. No arbitrary shell input.
use crate::{
    environment::{probe_output, Environment},
    i18n,
    logcat::{checked_package, device_command, require_online},
    paths::tool_path,
};
use serde::Deserialize;
use std::{fs, path::PathBuf, process::Command, time::Duration};
use tauri::ipc::Channel;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use wait_timeout::ChildExt;

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Operation {
    Install,
    Launch,
    Uninstall,
}

#[derive(Deserialize)]
pub struct DeviceRequest {
    serial: String,
    package: String,
    operation: Operation,
    apk: Option<PathBuf>,
}

fn is_valid_component(component: &str, package: &str) -> bool {
    let Some((pkg, activity)) = component.split_once('/') else {
        return false;
    };
    pkg == package
        && !activity.is_empty()
        && !activity.contains('/')
        && activity
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'$'))
}

fn parse_resolved_component(text: &str, package: &str) -> Option<String> {
    text.lines()
        .rev()
        .map(str::trim)
        .find(|line| is_valid_component(line, package))
        .map(str::to_owned)
}

fn parse_badging_launchable(badging: &str, package: &str) -> Option<String> {
    let found_pkg = badging.lines().find_map(|l| {
        l.strip_prefix("package: name='")?
            .split_once('\'')
            .map(|v| v.0)
    });
    if found_pkg != Some(package) {
        return None;
    }
    let activity = badging.lines().find_map(|l| {
        l.strip_prefix("launchable-activity: name='")?
            .split_once('\'')
            .map(|v| v.0)
    })?;
    let component = format!("{package}/{activity}");
    is_valid_component(&component, package).then_some(component)
}

// `am start` with an implicit intent applies MATCH_DEFAULT_ONLY, which fails on
// most apps whose LAUNCHER intent-filter does not also declare CATEGORY_DEFAULT.
// Resolving the explicit component via PackageManager first matches real launcher behavior.
fn resolve_launch_component(
    env: &mut Environment,
    serial: &str,
    req: &DeviceRequest,
) -> Option<String> {
    for args in [
        &[
            "shell",
            "cmd",
            "package",
            "resolve-activity",
            "--brief",
            "--user",
            "current",
            "-a",
            "android.intent.action.MAIN",
            "-c",
            "android.intent.category.LAUNCHER",
            "-p",
            &req.package,
        ][..],
        &[
            "shell",
            "cmd",
            "package",
            "resolve-activity",
            "--brief",
            "--user",
            "current",
            "-a",
            "android.intent.action.MAIN",
            "-p",
            &req.package,
        ][..],
    ] {
        if let Ok(cmd) = device_command(env, serial, args) {
            env.trace(&cmd, "检测");
            if let Ok((status, text)) = probe_output(cmd) {
                if status.success() {
                    if let Some(component) = parse_resolved_component(&text, &req.package) {
                        return Some(component);
                    }
                }
            }
        }
    }
    if let Some(apk) = req.apk.as_ref().and_then(|p| p.canonicalize().ok()) {
        if apk.is_file()
            && apk
                .extension()
                .is_some_and(|v| v.eq_ignore_ascii_case("apk"))
        {
            if let Ok(mut inspect) = env.require("aapt") {
                inspect.args(["dump", "badging"]).arg(tool_path(&apk));
                env.trace(&inspect, "检测");
                if let Ok((status, badging)) = probe_output(inspect) {
                    if status.success() {
                        if let Some(component) = parse_badging_launchable(&badging, &req.package) {
                            return Some(component);
                        }
                    }
                }
            }
        }
    }
    None
}

fn command_result(operation: Operation, success: bool, text: &str) -> Result<String, String> {
    let ok = match operation {
        Operation::Install | Operation::Uninstall => text.lines().any(|s| s.trim() == "Success"),
        Operation::Launch => text.lines().any(|s| s.trim() == "Status: ok"),
    };
    if !success
        || !ok
        || text
            .lines()
            .any(|s| s.starts_with("Error:") || s.starts_with("Failure"))
    {
        return Err(i18n::tr_owned(
            format!("设备操作未完成。{}", text.trim()),
            format!("Device operation did not complete. {}", text.trim()),
        ));
    }
    Ok(match operation {
        Operation::Launch => i18n::tr("已启动应用", "App launched"),
        Operation::Install => i18n::tr("已安装 APK", "APK installed"),
        Operation::Uninstall => i18n::tr("已卸载应用", "App uninstalled"),
    }
    .into())
}

// Installation can take longer than the 12s tool probe, especially over Wi-Fi.
fn execute(mut command: Command, operation: Operation) -> Result<String, String> {
    let file = tempfile::tempfile().map_err(|e| e.to_string())?;
    let mut child = command
        .stdin(std::process::Stdio::null())
        .stdout(file.try_clone().map_err(|e| e.to_string())?)
        .stderr(file.try_clone().map_err(|e| e.to_string())?)
        .spawn()
        .map_err(|e| e.to_string())?;
    let status = match child.wait_timeout(Duration::from_secs(180)) {
        Ok(Some(status)) => status,
        _ => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(i18n::tr(
                "ADB 等待超时，请在设备上核对实际状态。",
                "ADB timed out. Check the app status directly on the device.",
            )
            .into());
        }
    };
    use std::io::Seek;
    let mut file = file;
    file.rewind().map_err(|e| e.to_string())?;
    let text = std::io::read_to_string(file).map_err(|e| e.to_string())?;
    command_result(operation, status.success(), &text)
}

fn run(
    env: &mut Environment,
    req: &DeviceRequest,
    confirm: impl Fn(&str, &str) -> bool,
) -> Result<String, String> {
    checked_package(&req.package)?;
    let serial = &req.serial;
    require_online(env, serial)?;
    let cmd = device_command(env, serial, &["shell", "pm", "path", &req.package])?;
    env.trace(&cmd, "命令");
    let (status, text) = probe_output(cmd)?;
    let installed = status.success() && text.lines().any(|s| s.starts_with("package:"));
    if !installed && req.operation != Operation::Install {
        return Err(i18n::tr(
            "未找到该应用，请核对设备和包名。",
            "App not found on device. Verify the selected device and package name.",
        )
        .into());
    }
    let target = if i18n::is_en() {
        format!("Device  {serial}\nPackage {}", req.package)
    } else {
        format!("设备  {serial}\n包名  {}", req.package)
    };
    let command = match req.operation {
        Operation::Install => {
            let path = req
                .apk
                .as_ref()
                .ok_or_else(|| i18n::tr("请选择 APK 文件。", "Please select an APK file."))?
                .canonicalize()
                .map_err(|e| e.to_string())?;
            if !path.is_file()
                || !path
                    .extension()
                    .is_some_and(|v| v.eq_ignore_ascii_case("apk"))
            {
                return Err(i18n::tr("请选择有效的 APK 文件。", "Please select a valid APK file.").into());
            }
            let raw = tool_path(&path);
            let meta = fs::metadata(&path).map_err(|e| e.to_string())?;
            let mut inspect = env.require("aapt").map_err(|e| e.to_string())?;
            inspect.args(["dump", "badging"]).arg(&raw);
            env.trace(&inspect, "检测");
            let (status, badging) = probe_output(inspect)?;
            let package = badging.lines().find_map(|l| {
                l.strip_prefix("package: name='")?
                    .split_once('\'')
                    .map(|v| v.0)
            });
            if !status.success() || package != Some(req.package.as_str()) {
                return Err(i18n::tr(
                    "APK 实际包名与当前输入不一致，请重新选择文件。",
                    "APK package name does not match the entered package. Please reselect the file.",
                )
                .into());
            }
            let title = if installed {
                i18n::tr("确认覆盖安装", "Confirm Replace Install")
            } else {
                i18n::tr("确认安装", "Confirm Install")
            };
            let detail = if installed {
                i18n::tr("将替换设备上已有的应用版本。", "This will replace the installed app on the device.")
            } else {
                i18n::tr("请确认此 APK 来源可信。", "Confirm that you trust this APK source.")
            };
            let file_label = i18n::tr("文件", "File");
            if !confirm(
                title,
                &format!("{target}\n{file_label}  {}\n\n{detail}", raw.display()),
            ) {
                return Ok(i18n::tr("已取消安装", "Install canceled").into());
            }
            let after = fs::metadata(&path).map_err(|e| e.to_string())?;
            if after.len() != meta.len() || after.modified().ok() != meta.modified().ok() {
                return Err(i18n::tr("文件已变化，请重新选择 APK。", "APK file changed on disk. Please reselect it.").into());
            }
            let mut cmd = device_command(env, serial, &["install"])?;
            // Do not replace an app installed between the device probe and confirmation.
            cmd.arg(if installed { "-r" } else { "-R" }).arg(raw);
            cmd
        }
        Operation::Launch => {
            if let Some(component) = resolve_launch_component(env, serial, req) {
                device_command(
                    env,
                    serial,
                    &[
                        "shell",
                        "am",
                        "start",
                        "-W",
                        "-a",
                        "android.intent.action.MAIN",
                        "-c",
                        "android.intent.category.LAUNCHER",
                        "-n",
                        &component,
                    ],
                )?
            } else {
                device_command(
                    env,
                    serial,
                    &[
                        "shell",
                        "am",
                        "start",
                        "-W",
                        "-a",
                        "android.intent.action.MAIN",
                        "-c",
                        "android.intent.category.LAUNCHER",
                        "-p",
                        &req.package,
                    ],
                )?
            }
        }
        Operation::Uninstall => {
            let warning = format!(
                "{target}\n\n{}",
                i18n::tr(
                    "卸载会删除该应用及其本地数据，可能影响设备上的其他用户，无法撤销。",
                    "Uninstalling removes the app and its local data and cannot be undone."
                )
            );
            if !confirm(i18n::tr("确认卸载", "Confirm Uninstall"), &warning) {
                return Ok(i18n::tr("已取消卸载", "Uninstall canceled").into());
            }
            device_command(env, serial, &["uninstall", &req.package])?
        }
    };
    env.trace(&command, "命令");
    execute(command, req.operation)
}

#[tauri::command]
pub async fn device_action(
    window: tauri::WebviewWindow,
    request: DeviceRequest,
    on_log: Channel<String>,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let trace = |line: &str| {
            let _ = on_log.send(line.to_owned());
        };
        run(
            &mut Environment::with_log(&trace),
            &request,
            |title, message| {
                window
                    .dialog()
                    .message(message)
                    .title(title)
                    .parent(&window)
                    .kind(MessageDialogKind::Warning)
                    .buttons(MessageDialogButtons::OkCancelCustom(
                        title.into(),
                        i18n::tr("取消", "Cancel").into(),
                    ))
                    .blocking_show()
            },
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_require_positive_confirmation_from_adb() {
        for op in [Operation::Install, Operation::Uninstall] {
            assert!(command_result(op, true, "Success\r\n").is_ok());
            assert!(command_result(op, true, "Failure [INSTALL_FAILED_INVALID_APK]").is_err());
            assert!(command_result(op, false, "Success").is_err());
        }
        assert!(command_result(
            Operation::Launch,
            true,
            "Starting: ...\nStatus: ok\nComplete"
        )
        .is_ok());
        assert!(command_result(Operation::Launch, true, "Error: Activity not started").is_err());
    }

    #[test]
    fn launch_component_parser_validates_package_and_activity_characters() {
        let brief = "priority=0 preferredOrder=0 match=0x108000\ncom.example.game/com.unity3d.player.UnityPlayerActivity\n";
        assert_eq!(
            parse_resolved_component(brief, "com.example.game").as_deref(),
            Some("com.example.game/com.unity3d.player.UnityPlayerActivity")
        );
        assert_eq!(
            parse_resolved_component("com.example.game/.MainActivity", "com.example.game").as_deref(),
            Some("com.example.game/.MainActivity")
        );
        assert_eq!(parse_resolved_component("No activity found", "com.example.game"), None);
        assert_eq!(parse_resolved_component("other.pkg/.MainActivity", "com.example.game"), None);
        assert_eq!(parse_resolved_component("com.example.game/.Main;id", "com.example.game"), None);

        let badging = "package: name='com.example.game' versionCode='1'\nlaunchable-activity: name='com.example.game.MainActivity' label=''\n";
        assert_eq!(
            parse_badging_launchable(badging, "com.example.game").as_deref(),
            Some("com.example.game/com.example.game.MainActivity")
        );
        assert_eq!(parse_badging_launchable(badging, "other.pkg"), None);
    }

    #[cfg(unix)]
    #[test]
    fn selected_serial_and_declined_uninstall_use_only_read_commands() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let adb = dir.path().join("adb");
        fs::write(&adb,r#"#!/bin/sh
cd "$(dirname "$0")"
echo "$*" >> called
case "$*" in
devices) printf 'A\tdevice\nB\tdevice\n';;
"-s B shell pm path dev.example.app") if [ -e absent ];then exit 1;fi;echo package:/example.apk;;
"-s B shell cmd package resolve-activity --brief --user current -a android.intent.action.MAIN -c android.intent.category.LAUNCHER -p dev.example.app") echo "priority=0"; echo "dev.example.app/.MainActivity";;
"-s B shell am start -W -a android.intent.action.MAIN -c android.intent.category.LAUNCHER -n dev.example.app/.MainActivity") echo "Status: ok";;
"-s B uninstall dev.example.app") echo "Success";;
"dump badging "*) echo "package: name='dev.example.app'";;
"-s B install -r "*|"-s B install -R "*) echo "Success";;
*) exit 1;;
esac
"#).unwrap();
        fs::set_permissions(&adb, fs::Permissions::from_mode(0o755)).unwrap();
        let mut env = Environment::fake_adb(adb.clone());
        env.fake_tool("aapt", adb);
        let mut req = DeviceRequest {
            serial: "B".into(),
            package: "dev.example.app".into(),
            operation: Operation::Uninstall,
            apk: None,
        };
        assert!(run(&mut env, &req, |_, detail| {
            assert!(detail.contains("dev.example.app") && detail.contains("设备  B"));
            false
        })
        .unwrap()
        .contains("取消"));
        let trace = dir.path().join("called");
        assert!(!fs::read_to_string(&trace).unwrap().contains("uninstall"));
        run(&mut env, &req, |_, _| true).unwrap();
        req.operation = Operation::Launch;
        run(&mut env, &req, |_, _| panic!()).unwrap();
        req.operation = Operation::Install;
        let apk = dir.path().join("应用 demo.apk");
        fs::write(&apk, b"example").unwrap();
        req.apk = Some(apk);
        assert!(run(&mut env, &req, |_, _| false).unwrap().contains("取消"));
        run(&mut env, &req, |title, detail| {
            title.contains("覆盖") && detail.contains("应用 demo.apk")
        })
        .unwrap();
        fs::write(dir.path().join("absent"), "").unwrap();
        assert!(run(&mut env, &req, |title, _| title == "确认安装")
            .unwrap()
            .contains("已安装"));
        let log = fs::read_to_string(trace).unwrap();
        assert_eq!(log.matches("install -R ").count(), 1);
        assert_eq!(log.matches("install -r ").count(), 1);
        assert!(!log.contains("-s A "));
        assert_eq!(log.matches("uninstall").count(), 1);
        req.package = "invalid;package".into();
        assert!(run(&mut env, &req, |_, _| panic!()).is_err());
    }
}

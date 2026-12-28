//! One capture at a time, restricted to the selected PID or an unshared application UID.
use crate::{
    environment::{probe_output, Environment},
    i18n::{tr, tr_owned},
    paths::{expand, tool_path},
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{File, OpenOptions},
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};
use tauri::ipc::Channel;

#[derive(Serialize, Debug)]
pub struct Device {
    serial: String,
    status: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureRequest {
    apk: String,
    package: String,
    directory: String,
    serial: String,
    clear: bool,
    #[serde(default)]
    multi_process: bool,
    timestamp: String,
}

#[derive(Serialize)]
pub struct Capture {
    pub path: String,
    pub package: String,
    lines: u64,
    warning: Option<String>,
}

#[derive(Serialize)]
#[serde(tag = "type", content = "text", rename_all = "camelCase")]
pub enum Event<'a> {
    Status(&'a str),
    Command(&'a str),
    File(&'a str),
    Log(&'a str),
}

#[derive(Default)]
struct Recording {
    stopped: AtomicBool,
    child: Mutex<Option<Child>>,
}
impl Recording {
    fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        if let Some(child) = self.child.lock().unwrap().as_mut() {
            let _ = child.kill();
        }
    }
    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }
}

#[derive(Clone)]
pub struct LogSource {
    pub path: PathBuf,
    // Imports may come from live or rotating files. Analyze the reviewed snapshot.
    pub imported: Option<Arc<str>>,
    pub aliases: crate::privacy::Aliases,
}

#[derive(Default)]
pub struct CaptureState {
    active: Mutex<Option<Arc<Recording>>>,
    last: Mutex<Option<LogSource>>,
    dropped: Mutex<Option<PathBuf>>,
}

impl CaptureState {
    pub fn is_active(&self) -> bool {
        self.active
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }
    pub fn stop(&self) {
        if let Some(recording) = self.active.lock().unwrap().as_ref() {
            recording.stop();
        }
    }
    fn begin(&self) -> Result<Arc<Recording>, String> {
        let mut active = self.active.lock().unwrap();
        if active.is_some() {
            return Err(tr(
                "已有采集任务，请先停止。",
                "A capture session is already running. Stop it first.",
            )
            .into());
        }
        let session = Arc::new(Recording::default());
        *active = Some(session.clone());
        Ok(session)
    }
    pub fn remember_drop(&self, paths: &[PathBuf]) {
        *self.dropped.lock().unwrap() = match paths {
            [path] => Some(path.clone()),
            _ => None,
        };
    }

    pub fn take_drop(&self, path: &str) -> Result<PathBuf, String> {
        self.dropped
            .lock()
            .unwrap()
            .take()
            .filter(|p| p.to_str() == Some(path))
            .ok_or_else(|| {
                tr(
                    "拖入的文件已变更，请重新拖入或点击导入已有日志。",
                    "The dropped file changed. Drop it again or click Import Log.",
                )
                .into()
            })
    }

    pub fn select_import(
        &self,
        path: PathBuf,
        text: String,
        aliases: crate::privacy::Aliases,
    ) -> Result<(), String> {
        let active = self.active.lock().unwrap();
        if active.is_some() {
            return Err(tr(
                "请先停止采集再导入日志。",
                "Stop the active capture before importing a log.",
            )
            .into());
        }
        *self.last.lock().unwrap() = Some(LogSource {
            path,
            imported: Some(text.into()),
            aliases,
        });
        Ok(())
    }

    pub fn release_import(&self, path: &str) {
        let mut last = self.last.lock().unwrap();
        if last.as_ref().is_some_and(|source| {
            source.imported.is_some() && tool_path(&source.path).to_string_lossy() == path
        }) {
            *last = None;
        }
    }

    pub fn recorded(&self, path: &str) -> Result<LogSource, String> {
        self.last
            .lock()
            .unwrap()
            .as_ref()
            .filter(|source| tool_path(&source.path).to_string_lossy() == path)
            .cloned()
            .ok_or_else(|| {
                tr(
                    "日志来源已变更，请重新确认日志。",
                    "The log source has changed. Please select or capture the log again.",
                )
                .into()
            })
    }
}

fn parse_devices(text: &str) -> Vec<Device> {
    text.lines()
        .filter_map(|line| {
            let (serial, rest) = line.split_once('\t')?;
            let status = rest.split_whitespace().next()?;
            if serial.is_empty() || serial.starts_with('-') {
                return None;
            }
            Some(Device {
                serial: serial.into(),
                status: status.into(),
            })
        })
        .collect()
}

fn devices(env: &mut Environment) -> Result<Vec<Device>, String> {
    let mut cmd = env.require("adb").map_err(|e| e.to_string())?;
    cmd.arg("devices");
    env.trace(&cmd, "命令");
    let (status, text) = probe_output(cmd)?;
    if !status.success() {
        return Err(tr_owned(
            format!("无法列出设备。{}", text.trim()),
            format!("Unable to list devices. {}", text.trim()),
        ));
    }
    Ok(parse_devices(&text))
}

pub(crate) fn require_online(env: &mut Environment, serial: &str) -> Result<(), String> {
    if !devices(env)?
        .iter()
        .any(|d| d.status == "device" && d.serial == serial)
    {
        return Err(tr(
            "设备不可用，请刷新设备列表并确认 USB 调试授权。",
            "Device unavailable. Refresh the device list and verify USB debugging authorization.",
        )
        .into());
    }
    Ok(())
}

#[tauri::command]
pub async fn connected_devices() -> Result<Vec<Device>, String> {
    tauri::async_runtime::spawn_blocking(|| devices(&mut Environment::new()))
        .await
        .map_err(|e| e.to_string())?
}

pub(crate) fn device_command(
    env: &mut Environment,
    serial: &str,
    args: &[&str],
) -> Result<Command, String> {
    let mut cmd = env.require("adb").map_err(|e| e.to_string())?;
    cmd.args(["-s", serial]).args(args);
    Ok(cmd)
}

pub(crate) fn checked_package(package: &str) -> Result<(), String> {
    if !package.contains('.')
        || !package
            .split('.')
            .all(|p| !p.is_empty() && p.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'))
    {
        return Err(tr(
            "包名格式无效，请填写类似 com.example.game 的 Android 包名。",
            "Invalid package name. Enter an Android package name such as com.example.game.",
        )
        .into());
    }
    Ok(())
}

fn output_target(req: &CaptureRequest) -> Result<(PathBuf, String), String> {
    checked_package(&req.package)?;
    if !req.apk.is_empty() {
        let path = expand(&req.apk);
        if !path.is_file()
            || !path
                .extension()
                .is_some_and(|v| v.eq_ignore_ascii_case("apk"))
        {
            return Err(tr("请重新选择有效的 APK。", "Select a valid APK file.").into());
        }
        let path = std::path::absolute(path).map_err(|e| e.to_string())?;
        Ok((
            path.parent().unwrap().to_owned(),
            path.file_stem().unwrap().to_string_lossy().into_owned(),
        ))
    } else {
        let folder = expand(&req.directory);
        if !folder.is_dir() {
            return Err(tr(
                "按包名采集时请选择日志保存目录。",
                "Choose a save folder when capturing by package name.",
            )
            .into());
        }
        Ok((folder, req.package.clone()))
    }
}

fn create_output(
    dir: &Path,
    base: &str,
    stamp: &str,
    extension: &str,
) -> Result<(PathBuf, File), String> {
    if stamp.len() != 15
        || !stamp.bytes().enumerate().all(|(i, b)| {
            if i == 8 {
                b == b'_'
            } else {
                b.is_ascii_digit()
            }
        })
    {
        return Err(tr("日期时间格式无效。", "Invalid timestamp format.").into());
    }
    create_unique(dir, &format!("{base}_{stamp}"), extension)
}

pub fn create_unique(dir: &Path, stem: &str, extension: &str) -> Result<(PathBuf, File), String> {
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    for i in 0..1000 {
        let suffix = if i == 0 {
            String::new()
        } else {
            format!("-{}", i + 1)
        };
        let path = dir.join(format!("{stem}{suffix}.{extension}"));
        match options.open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(tr_owned(
                    format!(
                        "无法在 {} 新建文件，请检查写入权限。{e}",
                        tool_path(dir).display()
                    ),
                    format!(
                        "Unable to create file in {} (check write permissions): {e}",
                        tool_path(dir).display()
                    ),
                ))
            }
        }
    }
    Err(tr("同名文件过多，请稍后再试。", "Too many files with the same name. Try again later.").into())
}

fn pid(env: &mut Environment, req: &CaptureRequest) -> Result<Option<u32>, String> {
    let cmd = device_command(env, &req.serial, &["shell", "pidof", "-s", &req.package])?;
    let (status, text) = probe_output(cmd)?;
    if text.trim().is_empty() {
        return Ok(None);
    }
    if status.success() {
        if let Some(id) = text.trim().parse::<u32>().ok().filter(|id| *id > 0) {
            return Ok(Some(id));
        }
    }
    Err(tr_owned(
        format!("无法查询进程。{}", text.trim()),
        format!("Unable to query process ID. {}", text.trim()),
    ))
}

fn exclusive_uid(packages: &str, package: &str) -> Result<u32, String> {
    let mut matches = Vec::new();
    for line in packages.lines().filter(|s| s.starts_with("package:")) {
        let mut fields = line.split_whitespace();
        let name = fields.next().unwrap().trim_start_matches("package:");
        let uid = fields
            .find_map(|v| v.strip_prefix("uid:"))
            .and_then(|v| v.parse::<u32>().ok())
            .ok_or_else(|| {
                tr(
                    "无法确认应用 UID，请改用主进程采集。",
                    "Unable to determine app UID; switch to main-process capture.",
                )
            })?;
        matches.push((name, uid));
    }
    let uid = matches
        .iter()
        .find(|(name, _)| *name == package)
        .ok_or_else(|| {
            tr(
                "未找到当前 Android 用户下的应用 UID。",
                "App UID not found for the current Android user.",
            )
        })?
        .1;
    if uid % 100000 < 10000
        || matches
            .iter()
            .any(|(name, id)| *id == uid && *name != package)
    {
        return Err(tr(
            "该 UID 属于系统或由多个应用共享，为避免混入其他应用日志，请改用主进程采集。",
            "This UID is shared or a system UID. Switch to main-process capture to avoid mixing logs from other apps.",
        )
        .into());
    }
    Ok(uid)
}

fn supports_uid(env: &mut Environment, serial: &str) -> Result<bool, String> {
    let help = device_command(env, serial, &["logcat", "--help"])?;
    let (status, text) = probe_output(help)?;
    Ok(status.success() && text.contains("--uid"))
}

#[tauri::command]
pub async fn device_uid_support(serial: String) -> Result<bool, String> {
    if serial.is_empty()
        || serial.starts_with('-')
        || serial.chars().any(char::is_whitespace)
    {
        return Ok(false);
    }
    tauri::async_runtime::spawn_blocking(move || supports_uid(&mut Environment::new(), &serial))
        .await
        .map_err(|e| e.to_string())?
}

fn application_uid(env: &mut Environment, req: &CaptureRequest) -> Result<u32, String> {
    if !supports_uid(env, &req.serial)? {
        return Err(tr(
            "设备不支持按 UID 采集，请关闭多进程选项。",
            "This device does not support UID filtering. Turn off Multi-process capture.",
        )
        .into());
    }
    let cmd = device_command(
        env,
        &req.serial,
        &["shell", "pm", "list", "packages", "-U", "--user", "current"],
    )?;
    env.trace(&cmd, "命令");
    let (status, packages) = probe_output(cmd)?;
    if !status.success() {
        return Err(tr(
            "无法查询应用 UID，请改用主进程采集。",
            "Unable to query app UID; switch to main-process capture.",
        )
        .into());
    }
    exclusive_uid(&packages, &req.package)
}

fn record(
    env: &mut Environment,
    req: &CaptureRequest,
    session: &Recording,
    file: &mut File,
    count: &mut u64,
    emit: &dyn Fn(Event),
) -> Result<(), String> {
    // Validate before clearing any log buffer. Never fall back to unfiltered logcat.
    let uid = if req.multi_process {
        Some(application_uid(env, req)?)
    } else {
        None
    };
    if req.clear && !session.stopped() {
        let cmd = device_command(env, &req.serial, &["logcat", "-c"])?;
        env.trace(&cmd, "命令");
        let (status, text) = probe_output(cmd)?;
        if !status.success() {
            return Err(tr_owned(
                format!("清空设备日志失败。{}", text.trim()),
                format!("Failed to clear device log buffer. {}", text.trim()),
            ));
        }
    }
    let (filter, label) = if let Some(uid) = uid {
        (
            format!("--uid={uid}"),
            tr_owned(
                format!("UID {uid} · 跟踪多进程和重启"),
                format!("UID {uid} · tracking all processes & restarts"),
            ),
        )
    } else {
        let wait = device_command(env, &req.serial, &["shell", "pidof", "-s", &req.package])?;
        env.trace(&wait, "命令");
        emit(Event::Status(tr(
            "等待应用启动，请在设备上打开应用…",
            "Waiting for app to start; launch it on the device…",
        )));
        let id = loop {
            if session.stopped() {
                return Ok(());
            }
            if let Some(id) = pid(env, req)? {
                break id;
            }
            for _ in 0..10 {
                if session.stopped() {
                    return Ok(());
                }
                thread::sleep(Duration::from_millis(100));
            }
        };
        (format!("--pid={id}"), format!("PID {id}"))
    };
    let mut resumed = false;
    let mut failed_retries = 0;
    loop {
        let mut cmd = device_command(env, &req.serial, &["logcat", &filter, "-v", "threadtime"])?;
        if resumed {
            cmd.args(["-T", "1"]);
        }
        env.trace(&cmd, "命令");
        let start_lines = *count;
        if stream_logs(cmd, &label, session, file, count, emit)? {
            return Ok(());
        }
        let Some(previous) = uid else {
            return Err(tr(
                "设备连接中断，已保留采集的日志。",
                "Device disconnected; captured logs have been kept.",
            )
            .into());
        };
        if *count == start_lines {
            failed_retries += 1;
            if failed_retries > 3 {
                return Err(tr(
                    "多次重连失败，已保留采集的日志。",
                    "Reconnect failed multiple times; captured logs have been kept.",
                )
                .into());
            }
        } else {
            failed_retries = 0;
        }
        emit(Event::Status(tr(
            "设备断开，等待原设备重新连接（最多 30 秒）…",
            "Device disconnected; waiting for reconnect (up to 30s)…",
        )));
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        loop {
            if session.stopped() {
                return Ok(());
            }
            if std::time::Instant::now() >= deadline {
                return Err(tr(
                    "设备重连超时，请重新开始采集。",
                    "Reconnect timed out. Start a new capture.",
                )
                .into());
            }
            if devices(env).is_ok_and(|list| {
                list.iter()
                    .any(|d| d.status == "device" && d.serial == req.serial)
            }) {
                break;
            }
            for _ in 0..10 {
                if session.stopped() {
                    return Ok(());
                }
                thread::sleep(Duration::from_millis(100));
            }
        }
        if application_uid(env, req)? != previous {
            return Err(tr(
                "重连后应用 UID 发生变化，请重新采集。",
                "App UID changed after reconnect. Please start a new capture.",
            )
            .into());
        }
        resumed = true;
        emit(Event::Status(tr(
            "设备已重连，继续采集。断开期间的记录可能缺失。",
            "Device reconnected; resuming capture. Entries during disconnect may be missing.",
        )));
    }
}

// A false result indicates a disconnected transport, not an unsupported command.
fn stream_logs(
    mut cmd: Command,
    label: &str,
    session: &Recording,
    file: &mut File,
    count: &mut u64,
    emit: &dyn Fn(Event),
) -> Result<bool, String> {
    let (stdout, stderr) = {
        let mut slot = session.child.lock().unwrap();
        if session.stopped() {
            return Ok(true);
        }
        let mut child = cmd
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .stdin(Stdio::null())
            .spawn()
            .map_err(|e| {
                tr_owned(
                    format!("无法启动 logcat。{e}"),
                    format!("Unable to start logcat: {e}"),
                )
            })?;
        let pipes = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
        *slot = Some(child);
        pipes
    };
    let status_msg = tr_owned(
        format!("正在采集 · {label}"),
        format!("Capturing · {label}"),
    );
    emit(Event::Status(&status_msg));
    let errors = thread::spawn(move || std::io::read_to_string(stderr).unwrap_or_default());
    let copied = (|| -> std::io::Result<()> {
        let mut reader = BufReader::new(stdout);
        let mut line = Vec::new();
        let mut batch = String::new();
        while reader.read_until(b'\n', &mut line)? > 0 {
            file.write_all(&line)?;
            *count += 1;
            batch.push_str(&String::from_utf8_lossy(&line));
            line.clear();
            if reader.buffer().is_empty() || batch.len() >= 16384 {
                emit(Event::Log(batch.trim_end()));
                batch.clear();
            }
        }
        if !batch.is_empty() {
            emit(Event::Log(batch.trim_end()));
        }
        file.flush()
    })();
    let mut child = session.child.lock().unwrap().take().unwrap();
    if copied.is_err() {
        let _ = child.kill();
    }
    let exit = child.wait().map_err(|e| e.to_string())?;
    let detail = errors.join().unwrap_or_default();
    copied.map_err(|e| {
        tr_owned(
            format!("写入日志失败，请检查磁盘空间。{e}"),
            format!("Failed to write log file (check disk space): {e}"),
        )
    })?;
    if !session.stopped() {
        if exit.success() {
            return Ok(false);
        }
        let reason = detail.to_ascii_lowercase();
        if [
            "device offline",
            "not found",
            "disconnected",
            "connection reset",
            "unexpected eof",
            "closed",
        ]
        .iter()
        .any(|s| reason.contains(s))
        {
            return Ok(false);
        }
        return Err(tr_owned(
            format!("设备断开或 logcat 退出（{exit}）。{}", detail.trim()),
            format!("Device disconnected or logcat exited ({exit}). {}", detail.trim()),
        ));
    }
    Ok(true)
}

fn capture(
    env: &mut Environment,
    req: &CaptureRequest,
    session: &Recording,
    emit: &dyn Fn(Event),
) -> Result<Capture, String> {
    let (dir, base) = output_target(req)?;
    require_online(env, &req.serial)?;
    let cmd = device_command(env, &req.serial, &["shell", "pm", "path", &req.package])?;
    env.trace(&cmd, "命令");
    let (status, text) = probe_output(cmd)?;
    if !status.success() || !text.lines().any(|s| s.starts_with("package:")) {
        return Err(tr_owned(
            format!(
                "未找到已安装的应用 {}，请确认包名和设备。{}",
                req.package,
                text.trim()
            ),
            format!(
                "App {} is not installed on this device. Check package name and device. {}",
                req.package,
                text.trim()
            ),
        ));
    }
    let (path, mut file) = create_output(&dir, &base, &req.timestamp, "log")?;
    let path = tool_path(&path).to_string_lossy().into_owned();
    emit(Event::File(&path));
    let mut lines = 0;
    let warning = record(env, req, session, &mut file, &mut lines, emit).err();
    Ok(Capture {
        path,
        package: req.package.clone(),
        lines,
        warning,
    })
}

#[tauri::command]
pub async fn capture_logs(
    state: tauri::State<'_, CaptureState>,
    request: CaptureRequest,
    on_event: Channel<serde_json::Value>,
) -> Result<Capture, String> {
    let session = state.begin()?;
    let result = tauri::async_runtime::spawn_blocking(move || {
        let emit = |event: Event<'_>| {
            let _ = on_event.send(serde_json::to_value(event).unwrap());
        };
        let trace = |line: &str| emit(Event::Command(line));
        capture(
            &mut Environment::with_log(&trace),
            &request,
            &session,
            &emit,
        )
    })
    .await;
    let outcome = result.map_err(|e| e.to_string()).and_then(|r| r);
    if let Ok(completed) = &outcome {
        *state.last.lock().unwrap() = Some(LogSource {
            path: PathBuf::from(&completed.path),
            imported: None,
            aliases: Default::default(),
        });
    }
    *state.active.lock().unwrap() = None;
    outcome
}

#[tauri::command]
pub fn stop_capture(state: tauri::State<'_, CaptureState>) {
    state.stop();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    fn request(root: &Path) -> CaptureRequest {
        CaptureRequest {
            apk: root.join("测试 包.apk").to_string_lossy().into_owned(),
            package: "dev.test.app".into(),
            directory: "".into(),
            serial: "serial-1".into(),
            clear: false,
            multi_process: false,
            timestamp: "20261223_094701".into(),
        }
    }

    #[test]
    fn uid_capture_only_matches_one_application() {
        let list = "package:dev.app.ext uid:10123\npackage:dev.app uid:10124\n";
        assert_eq!(exclusive_uid(list, "dev.app").unwrap(), 10124);
        assert!(exclusive_uid(list, "dev").is_err());
        assert!(exclusive_uid("package:dev.app uid:1000", "dev.app").is_err());
        assert!(exclusive_uid(
            "package:dev.app uid:10123\npackage:other.app uid:10123",
            "dev.app"
        )
        .is_err());
        assert!(exclusive_uid("package:dev.app uid:10123\npackage:other.app", "dev.app").is_err());
    }

    #[test]
    fn device_and_package_validation() {
        let found=parse_devices("* daemon started successfully\nList of devices attached\nABC\tdevice\r\nXYZ\tunauthorized\nemulator-5554\toffline\n");
        assert_eq!(found.len(), 3);
        assert_eq!(found[0].serial, "ABC");
        assert_eq!(found[1].status, "unauthorized");
        assert_eq!(found[2].status, "offline");
        for bad in [
            "com.abc;ls",
            "com..demo",
            "android",
            "com.x foo",
            "../../file",
        ] {
            assert!(checked_package(bad).is_err());
        }
    }

    #[test]
    fn output_stays_beside_apk_and_never_clobbers() {
        let dir = tempdir().unwrap();
        let mut req = request(dir.path());
        fs::write(&req.apk, b"apk").unwrap();
        let (folder, base) = output_target(&req).unwrap();
        assert_eq!(base, "测试 包");
        let (first, mut file) = create_output(&folder, &base, &req.timestamp, "log").unwrap();
        file.write_all(b"original").unwrap();
        let (second, _) = create_output(&folder, &base, &req.timestamp, "log").unwrap();
        assert!(first.ends_with("测试 包_20261223_094701.log"));
        assert!(second.ends_with("测试 包_20261223_094701-2.log"));
        assert_eq!(fs::read(first).unwrap(), b"original");
        assert!(create_output(&folder, &base, "../../x", "log").is_err());
        req.apk.clear();
        req.directory = dir.path().to_string_lossy().into_owned();
        assert_eq!(output_target(&req).unwrap().1, req.package);
    }

    #[cfg(unix)]
    #[test]
    fn uid_support_probe_detects_flag_in_logcat_help() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempdir().unwrap();
        let adb = dir.path().join("mock-adb");
        fs::write(
            &adb,
            r#"#!/bin/sh
case "$*" in
"-s new-dev logcat --help") echo "  --uid=UID  only print logs from UID";;
"-s old-dev logcat --help") echo "  --pid=PID  only print logs from PID";;
*) exit 1;;
esac
"#,
        )
        .unwrap();
        fs::set_permissions(&adb, fs::Permissions::from_mode(0o755)).unwrap();
        let mut env = Environment::fake_adb(adb);
        assert!(supports_uid(&mut env, "new-dev").unwrap());
        assert!(!supports_uid(&mut env, "old-dev").unwrap());
        assert!(!supports_uid(&mut env, "broken").unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn adb_capture_waits_filters_stops_and_keeps_partial_logs() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempdir().unwrap();
        let req = request(dir.path());
        fs::write(&req.apk, b"fixture").unwrap();
        let adb = dir.path().join("mock adb");
        fs::write(&adb,r#"#!/bin/sh
cd "$(dirname "$0")"
echo "$*" >> called
case "$*" in
"-s serial-1 logcat --help") echo "--uid=UID";;
"-s serial-1 shell pm list packages -U --user current") echo "package:dev.test.app uid:10777";;
"-s serial-1 logcat --uid=10777 -v threadtime") echo '01-01 10:00:00.123  104  521 I Demo: before'; echo 'device offline' >&2;exit 1;;
"-s serial-1 logcat --uid=10777 -v threadtime -T 1") echo '01-01 10:00:02.234  328  988 I Demo: after';exec sleep 8;;
"devices") printf 'List of devices attached\nserial-1\tdevice\nserial-2\tdevice\n';;
"-s serial-1 shell pm path dev.test.app") echo package:/data/app/base.apk;;
"-s serial-1 shell pidof -s dev.test.app") if [ ! -f seen ];then touch seen;exit 1; fi; echo 1342;;
"-s serial-1 logcat --pid=1342 -v threadtime") echo '01-01 E/APP: 测试'; if [ -e disconnect ]; then echo offline >&2;exit 1;fi;exec sleep 8;;
*) exit 2;;
esac
"#).unwrap();
        fs::set_permissions(&adb, fs::Permissions::from_mode(0o755)).unwrap();
        let mut env = Environment::fake_adb(adb);
        let state = CaptureState::default();
        let session = state.begin().unwrap();
        assert!(state.begin().is_err());
        let result = capture(&mut env, &req, &session, &|event| {
            if matches!(event, Event::Log(_)) {
                state.stop()
            }
        })
        .unwrap();
        assert!(session.stopped());
        assert_eq!(result.lines, 1);
        assert_eq!(
            fs::read_to_string(result.path).unwrap(),
            "01-01 E/APP: 测试\n"
        );
        assert!(result.warning.is_none());
        let commands = fs::read_to_string(dir.path().join("called")).unwrap();
        assert_eq!(commands.matches("pidof").count(), 2);
        assert!(!commands.contains("logcat -c"));
        fs::write(dir.path().join("disconnect"), b"").unwrap();
        let second = capture(&mut env, &req, &Recording::default(), &|_| {}).unwrap();
        assert!(second.warning.unwrap().contains("offline"));
        assert!(fs::read_to_string(second.path).unwrap().contains("测试"));
        let waiting = Recording::default();
        let third = capture(&mut env, &req, &waiting, &|event| {
            if matches!(event, Event::Status(_)) {
                waiting.stop()
            }
        })
        .unwrap();
        assert_eq!(third.lines, 0);
    }
}

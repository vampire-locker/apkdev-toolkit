#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod analysis;
mod apk_browser;
mod apk_diff;
mod apk_zip;
mod axml;
mod cli;
mod command_log;
mod device;
mod elf;
mod environment;
mod history;
mod i18n;
mod log_filter;
mod log_import;
mod logcat;
mod models;
mod operations;
mod output;
mod paths;
mod privacy;
mod profiles;
mod proxy;
mod setup;
mod smali;
mod vault;
mod verification;

use environment::{Environment, SignerAlignment};
use operations::Request;
use serde::Serialize;
use tauri::{ipc::Channel, Manager, Theme};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

#[derive(Serialize)]
struct Check {
    name: &'static str,
    available: bool,
    detail: String,
    #[serde(rename = "signerAlignment", skip_serializing_if = "Option::is_none")]
    signer_alignment: Option<SignerAlignment>,
}

fn check_tools() -> Vec<Check> {
    let mut env = Environment::new();
    ["java", "apktool", "aapt", "zipalign", "apksigner", "adb"]
        .into_iter()
        .map(|name| {
            let result = env.require(name);
            Check {
                name,
                available: result.is_ok(),
                signer_alignment: if name == "apksigner" && result.is_ok() {
                    env.signer_alignment(true)
                } else {
                    None
                },
                detail: match result {
                    Ok(_) => env.detail(name),
                    Err(error) => error.to_string(),
                },
            }
        })
        .collect()
}

#[tauri::command]
fn set_window_theme(window: tauri::WebviewWindow, theme: String) -> Result<(), String> {
    let next = match theme.as_str() {
        "light" => Some(Theme::Light),
        "dark" => Some(Theme::Dark),
        "system" => None,
        _ => return Err(i18n::tr("不支持的主题模式。", "Unsupported theme mode.").into()),
    };
    window.set_theme(next).map_err(|e| e.to_string())
}

#[tauri::command]
fn set_app_locale(locale: String) {
    i18n::set_locale(&locale);
}

#[derive(Serialize)]
struct AppInfo {
    version: &'static str,
    os: &'static str,
    arch: &'static str,
}

#[tauri::command]
fn app_diagnostics() -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION"),
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
    }
}

#[tauri::command]
fn show_main_window(window: tauri::WebviewWindow) -> Result<(), String> {
    if !window.is_visible().unwrap_or(false) {
        window.show().map_err(|e| e.to_string())?;
        let _ = window.set_focus();
    }
    Ok(())
}

#[tauri::command]
async fn doctor() -> Result<Vec<Check>, String> {
    tauri::async_runtime::spawn_blocking(check_tools)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn signer_alignment() -> Result<Option<SignerAlignment>, String> {
    tauri::async_runtime::spawn_blocking(|| Environment::new().signer_alignment(false))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn preview_profiles(config: String) -> Result<profiles::ConfigPreview, String> {
    tauri::async_runtime::spawn_blocking(move || profiles::preview(&config))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn save_profile_template(path: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        profiles::save_template(std::path::Path::new(&path))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Serialize)]
struct TaskError {
    message: String,
    environment: bool,
}

#[tauri::command]
async fn run_task(
    window: tauri::WebviewWindow,
    request: Request,
    on_log: Channel<String>,
) -> Result<operations::Outcome, TaskError> {
    tauri::async_runtime::spawn_blocking(move || {
        let confirm = |title: &str, message: &str, accept: &str| {
            window
                .dialog()
                .message(message)
                .title(title)
                .parent(&window)
                .kind(MessageDialogKind::Warning)
                .buttons(MessageDialogButtons::OkCancelCustom(
                    accept.into(),
                    i18n::tr("取消", "Cancel").into(),
                ))
                .blocking_show()
        };
        operations::run(
            request,
            &|line| {
                let _ = on_log.send(line.to_owned());
            },
            Some(&confirm),
        )
        .map_err(|e| TaskError {
            message: e.to_string(),
            environment: e.is::<environment::ToolError>(),
        })
    })
    .await
    .map_err(|e| TaskError {
        message: e.to_string(),
        environment: false,
    })?
}

#[tauri::command]
async fn install_tool(
    state: tauri::State<'_, setup::InstallState>,
    name: String,
    accepted_android_license: bool,
    on_progress: Channel<setup::InstallProgress>,
) -> Result<(), setup::InstallError> {
    let flag = state.begin()?;
    let flag_run = std::sync::Arc::clone(&flag);
    let result = tauri::async_runtime::spawn_blocking(move || {
        setup::install(&name, accepted_android_license, &flag_run, &|progress| {
            let _ = on_progress.send(progress);
        })
    })
    .await
    .map_err(|e| setup::InstallError {
        kind: "other",
        summary: e.to_string(),
        detail: e.to_string(),
    });
    state.finish(&flag);
    result?
}

#[tauri::command]
fn cancel_install(state: tauri::State<'_, setup::InstallState>) {
    state.cancel();
}

#[tauri::command]
async fn import_tool(name: String, path: String) -> Result<(), setup::InstallError> {
    tauri::async_runtime::spawn_blocking(move || {
        setup::import_local(&name, std::path::Path::new(&path))
    })
    .await
    .map_err(|e| setup::InstallError {
        kind: "other",
        summary: e.to_string(),
        detail: e.to_string(),
    })?
}

#[tauri::command]
fn open_component_download(name: String) -> Result<(), String> {
    open_target(setup::component_download_page(&name)?)
}

#[tauri::command]
fn show_location(path: Option<String>) -> Result<(), String> {
    let target = match path {
        None => "https://developer.android.com/studio/terms".to_owned(),
        Some(path) => {
            let path = std::path::Path::new(&path)
                .canonicalize()
                .map_err(|e| e.to_string())?;
            let folder = if path.is_dir() {
                path.as_path()
            } else {
                path.parent()
                    .ok_or_else(|| i18n::tr("无法定位输出目录", "Could not locate output directory."))?
            };
            paths::tool_path(folder).to_string_lossy().into_owned()
        }
    };
    open_target(&target)
}

#[tauri::command]
fn open_model_docs(id: String) -> Result<(), String> {
    open_target(models::provider(&id)?.docs)
}

fn open_target(target: &str) -> Result<(), String> {
    let opener = if cfg!(target_os = "macos") {
        "/usr/bin/open"
    } else if cfg!(windows) {
        "explorer.exe"
    } else {
        "xdg-open"
    };
    std::process::Command::new(opener)
        .arg(target)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

// Keep the desktop executable windowless, but let an interactive --cli
// invocation write to the terminal that launched it.
#[cfg(windows)]
fn attach_parent_console() {
    #[link(name = "kernel32")]
    extern "system" {
        fn AttachConsole(process_id: u32) -> i32;
    }
    // ATTACH_PARENT_PROCESS. A caller using redirected pipes may have no console.
    unsafe {
        AttachConsole(u32::MAX);
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() == Some("--cli") {
        #[cfg(windows)]
        attach_parent_console();
        if let Err(error) = cli::run(args) {
            eprintln!("{error}");
            std::process::exit(1);
        }
        return;
    }
    tauri::Builder::default()
        .setup(|app| {
            if let Some(window) = app.get_webview_window("main") {
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(1500));
                    if !window.is_visible().unwrap_or(true) {
                        let _ = window.show();
                    }
                });
            }
            Ok(())
        })
        .manage(logcat::CaptureState::default())
        .manage(models::stream::Generation::default())
        .manage(analysis::AnalysisState::default())
        .manage(analysis::Pending::default())
        .manage(setup::InstallState::default())
        .on_webview_event(|webview, event| {
            if let tauri::WebviewEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) = event {
                webview.state::<logcat::CaptureState>().remember_drop(paths);
            }
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) = event {
                window.state::<logcat::CaptureState>().remember_drop(paths);
            }
            if matches!(
                event,
                tauri::WindowEvent::CloseRequested { .. } | tauri::WindowEvent::Destroyed
            ) {
                window.state::<logcat::CaptureState>().stop();
                window.state::<models::stream::Generation>().stop();
                window.state::<setup::InstallState>().cancel();
            }
        })
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            doctor,
            set_window_theme,
            set_app_locale,
            show_main_window,
            app_diagnostics,
            apk_browser::browse_apk,
            apk_browser::preview_apk_entry,
            apk_browser::extract_apk_entry,
            apk_diff::diff_apks,
            apk_diff::export_diff_report,
            log_filter::filter_log,
            log_filter::log_summary,
            log_import::import_log,
            log_import::release_import,
            device::device_action,
            logcat::connected_devices,
            logcat::device_uid_support,
            logcat::capture_logs,
            logcat::stop_capture,
            models::model_providers,
            models::fetch_provider_models,
            open_model_docs,
            models::test_model_connection,
            models::has_api_key,
            models::update_api_key,
            privacy::privacy_settings,
            privacy::save_privacy,
            privacy::test_redaction,
            proxy::proxy_settings,
            proxy::save_proxy,
            history::manage_history,
            analysis::resume_analysis,
            analysis::history_active,
            analysis::analysis_preview,
            analysis::begin_analysis,
            analysis::analyze_log,
            analysis::export_analysis,
            analysis::end_analysis,
            models::stream::stop_generation,
            signer_alignment,
            preview_profiles,
            save_profile_template,
            run_task,
            install_tool,
            cancel_install,
            import_tool,
            open_component_download,
            show_location
        ])
        .run(tauri::generate_context!())
        .expect("无法启动 APKDev");
}

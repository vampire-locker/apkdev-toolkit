//! Only a native picker selection or a matching OS drop can become an imported log.
use crate::{
    i18n,
    logcat::CaptureState,
    paths::tool_path,
    privacy::{Policy, Redactor},
};
use serde::Serialize;
use std::{fs, path::PathBuf};
use tauri_plugin_dialog::DialogExt;

const EXTENSIONS: &[&str] = &["log", "txt", "logcat", "jsonl", "out"];

// A single combined filter makes both kinds selectable immediately on Windows.
fn picker_extensions(allow_apk: bool) -> Vec<&'static str> {
    let mut extensions = EXTENSIONS.to_vec();
    if allow_apk {
        extensions.push("apk");
    }
    extensions
}

#[derive(Serialize, Debug)]
#[serde(untagged)]
pub enum LogInput {
    Apk { apk: String },
    Log(ImportedLog),
}

#[derive(Serialize, Debug)]
pub struct ImportedLog {
    path: String,
    lines: usize,
    bytes: u64,
    preview: String,
    limited: bool,
    masked: bool,
}

fn decode(data: Vec<u8>) -> Result<String, String> {
    let invalid = i18n::tr(
        "无法识别日志编码，请将文件另存为 UTF-8 文本后重试。",
        "Unrecognized log encoding. Save the file as UTF-8 text and retry.",
    );
    let mut text = if data.starts_with(&[0xff, 0xfe]) || data.starts_with(&[0xfe, 0xff]) {
        if data.len() % 2 != 0 {
            return Err(invalid.into());
        }
        let decode = if data[0] == 0xff {
            u16::from_le_bytes
        } else {
            u16::from_be_bytes
        };
        let units = data[2..]
            .chunks_exact(2)
            .map(|pair| decode([pair[0], pair[1]]));
        char::decode_utf16(units)
            .collect::<Result<String, _>>()
            .map_err(|_| invalid)?
    } else {
        String::from_utf8(data).map_err(|_| invalid)?
    };
    if text.starts_with('\u{feff}') {
        text.remove(0);
    }
    if text.contains('\0') {
        return Err(i18n::tr(
            "文件含二进制数据，请选择纯文本日志。",
            "File contains binary data. Please select a plain-text log file.",
        )
        .into());
    }
    if text.trim().is_empty() {
        return Err(i18n::tr(
            "日志为空，请选择有内容的日志文件。",
            "Log file is empty. Please select a non-empty log file.",
        )
        .into());
    }
    if text.contains('\r') {
        text = text.replace("\r\n", "\n").replace('\r', "\n");
    }
    Ok(text)
}

fn load(state: &CaptureState, path: PathBuf, policy: Policy) -> Result<ImportedLog, String> {
    let meta = fs::metadata(&path).map_err(|e| {
        i18n::tr_owned(
            format!("无法访问日志文件。{e}"),
            format!("Unable to access log file: {e}"),
        )
    })?;
    if !meta.is_file() {
        return Err(i18n::tr(
            "请选择单个日志文件，不能导入文件夹。",
            "Select a single log file; folders cannot be imported.",
        )
        .into());
    }
    if !path
        .extension()
        .and_then(|x| x.to_str())
        .is_some_and(|ext| EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(ext)))
    {
        return Err(i18n::tr(
            "请选择 .log、.txt、.logcat、.jsonl 或 .out 文本日志。",
            "Select a .log, .txt, .logcat, .jsonl, or .out plain-text log file.",
        )
        .into());
    }
    let data = fs::read(&path).map_err(|e| {
        i18n::tr_owned(
            format!("无法读取日志文件。{e}"),
            format!("Unable to read log file: {e}"),
        )
    })?;
    let bytes = data.len() as u64;
    let mut redactor = Redactor::new(policy)?;
    let text = redactor.apply(&decode(data)?);
    // Bound only the local console. The analysis preview uses the entire snapshot.
    let lines = text.lines().count();
    let end = text
        .match_indices('\n')
        .nth(1999)
        .map_or(text.len(), |(i, _)| i + 1)
        .min(text.floor_char_boundary(256 * 1024));
    let result = ImportedLog {
        path: tool_path(&path).to_string_lossy().into_owned(),
        lines,
        bytes,
        preview: text[..end].to_owned(),
        limited: end < text.len(),
        masked: redactor.policy.enabled,
    };
    state.select_import(path, text, redactor.aliases)?;
    Ok(result)
}

#[tauri::command]
pub fn release_import(state: tauri::State<'_, CaptureState>, path: String) {
    state.release_import(&path);
}

#[tauri::command]
pub async fn import_log(
    app: tauri::AppHandle,
    state: tauri::State<'_, CaptureState>,
    dropped: Option<String>,
    allow_apk: bool,
) -> Result<Option<LogInput>, String> {
    use tauri::Manager;
    let selection = dropped.map(|path| state.take_drop(&path)).transpose()?;
    tauri::async_runtime::spawn_blocking(move || {
        let path = match selection {
            Some(path) => path,
            None => {
                let (title, filter) = if allow_apk {
                    (
                        i18n::tr("选择 APK 或日志文件", "Choose APK or Log File"),
                        i18n::tr("APK 和文本日志", "APK & Text Logs"),
                    )
                } else {
                    (
                        i18n::tr("导入已有日志", "Import Log File"),
                        i18n::tr("文本日志", "Text Logs"),
                    )
                };
                let Some(file) = app
                    .dialog()
                    .file()
                    .set_title(title)
                    .add_filter(filter, &picker_extensions(allow_apk))
                    .blocking_pick_file()
                else {
                    return Ok(None);
                };
                let path = file.into_path().map_err(|e| e.to_string())?;
                if allow_apk
                    && path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("apk"))
                {
                    return Ok(Some(LogInput::Apk {
                        apk: tool_path(&path).to_string_lossy().into_owned(),
                    }));
                }
                path
            }
        };
        load(&app.state::<CaptureState>(), path, Policy::load()?)
            .map(LogInput::Log)
            .map(Some)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn main_picker_includes_apk_and_all_supported_text_logs() {
        let combined = picker_extensions(true);
        assert!(combined.contains(&"apk"));
        assert!(EXTENSIONS.iter().all(|ext| combined.contains(ext)));
        assert_eq!(picker_extensions(false), EXTENSIONS);
        assert_eq!(
            serde_json::to_value(LogInput::Apk {
                apk: "Demo.APK".into()
            })
            .unwrap(),
            serde_json::json!({"apk":"Demo.APK"})
        );
    }

    #[test]
    fn supports_bom_and_windows_text_without_changing_original() {
        let dir = tempdir().unwrap();
        let state = CaptureState::default();
        for little in [true, false] {
            let path = dir.path().join("外部 日志.TXT");
            let bytes: Vec<_> = "\u{feff}启动😀\r\n登录失败\r\n"
                .encode_utf16()
                .flat_map(|c| {
                    if little {
                        c.to_le_bytes()
                    } else {
                        c.to_be_bytes()
                    }
                })
                .collect();
            fs::write(&path, &bytes).unwrap();
            let data = load(&state, path.clone(), Policy::default()).unwrap();
            assert_eq!(data.preview, "启动😀\n登录失败\n");
            assert_eq!(data.lines, 2);
            assert_eq!(fs::read(path).unwrap(), bytes);
        }
    }

    #[test]
    fn imported_snapshot_includes_both_ends_and_survives_failed_replacement() {
        let dir = tempdir().unwrap();
        let state = CaptureState::default();
        let path = dir.path().join("game.logcat");
        let body = format!(
            "\u{feff}FATAL EXCEPTION token=private\n{}END password=secret",
            "日志\n".repeat(10000)
        );
        fs::write(&path, &body).unwrap();
        let info = load(&state, path.clone(), Policy::default()).unwrap();
        assert_eq!(info.lines, 10002);
        assert!(
            info.limited && info.preview.starts_with("FATAL") && !info.preview.contains("private")
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), body);
        fs::write(&path, "later changes").unwrap();
        assert!(load(&state, dir.path().into(), Policy::default()).is_err());
        for (name, contents) in [("x.apk", "hello"), ("x.log", " \n"), ("x.txt", "a\0b")] {
            let other = dir.path().join(name);
            fs::write(&other, contents).unwrap();
            assert!(load(&state, other.clone(), Policy::default()).is_err());
            assert!(state.recorded(other.to_str().unwrap()).is_err());
        }
        assert!(decode(vec![0xff, 0xfe, 0x01]).is_err());
        assert!(decode(vec![0xff, 0x90]).is_err());
        let full = state.recorded(&info.path).unwrap().imported.unwrap();
        assert_eq!(full.lines().count(), 10002);
        assert!(full.starts_with("FATAL EXCEPTION token=[密钥_1]"));
        assert!(full.ends_with("END password=[密钥_2]"));
        assert!(!full.contains("later changes"));
        state.release_import("another.log");
        assert!(state.recorded(&info.path).is_ok());
        state.release_import(&info.path);
        assert!(state.recorded(&info.path).is_err());
    }

    #[test]
    fn only_matching_single_drop_can_be_consumed_once() {
        let state = CaptureState::default();
        let path = PathBuf::from("test.log");
        assert!(state.take_drop("test.log").is_err());
        state.remember_drop(&[path.clone(), path.clone()]);
        assert!(state.take_drop("test.log").is_err());
        state.remember_drop(std::slice::from_ref(&path));
        assert!(state.take_drop("other.log").is_err());
        state.remember_drop(std::slice::from_ref(&path));
        assert_eq!(state.take_drop("test.log").unwrap(), path);
        assert!(state.take_drop("test.log").is_err());
    }
}

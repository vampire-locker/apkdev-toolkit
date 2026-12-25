//! Filtering is a local view. Only import/capture can select the backing file.
use crate::{
    i18n::{tr, tr_owned},
    logcat::CaptureState,
};
use regex::{Captures, Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{BufRead, BufReader},
    sync::LazyLock,
};

const PAGE: usize = 500;
static THREADTIME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"^\s*(?:\d{4}-)?\d\d-\d\d\s+\d\d:\d\d:\d\d(?:\.\d+)?\s+(?:\S+\s+)?\d+\s+\d+\s+([VDIWEFA])\s+([^:]+):"
).unwrap()
});
static BRIEF: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|\s)([VDIWEFA])/([^:(\r\n]+)(?:\(\s*\d+\))?\s*:").unwrap());
static INCIDENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)\b(?:FATAL EXCEPTION|Fatal signal \d+|ANR|am_anr|am_crash|Input dispatching timed out|Caused by:)|\b(?:java|android|kotlin)\.[\w.]+(?:Exception|Error)\b"
).unwrap()
});

#[derive(Deserialize)]
pub struct Query {
    path: Option<String>,
    live: Option<String>,
    keyword: String,
    tag: String,
    level: String,
    incidents: bool,
    page: usize,
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct FilterSpec {
    #[serde(default)]
    pub keyword: String,
    #[serde(default)]
    pub tag: String,
    #[serde(default)]
    pub level: String,
    #[serde(default)]
    pub incidents: bool,
}

impl FilterSpec {
    pub fn is_active(&self) -> bool {
        !self.keyword.trim().is_empty()
            || !self.tag.trim().is_empty()
            || !self.level.trim().is_empty()
            || self.incidents
    }
}

#[derive(Serialize, Default, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LogSummary {
    pub total_lines: usize,
    pub bytes: usize,
    pub error_lines: usize,
    pub warn_lines: usize,
    pub incident_lines: usize,
}

#[derive(Serialize, Default)]
pub struct Matches {
    total: usize,
    rows: Vec<String>,
    pages: usize,
}

fn header_captures(line: &str) -> Option<Captures<'_>> {
    THREADTIME.captures(line).or_else(|| BRIEF.captures(line))
}

fn is_error_level(level: &str) -> bool {
    matches!(level, "E" | "F" | "A")
}

fn is_error_or_incident(line: &str) -> bool {
    INCIDENT.is_match(line)
        || header_captures(line).is_some_and(|fields| is_error_level(&fields[1]))
}

fn contains(value: &str) -> Result<Option<Regex>, String> {
    if value.trim().is_empty() {
        return Ok(None);
    }
    RegexBuilder::new(&regex::escape(value.trim()))
        .case_insensitive(true)
        .build()
        .map(Some)
        .map_err(|_| tr("检索内容过长。", "Search query is too long.").into())
}

fn matches_line(
    line: &str,
    incidents: bool,
    level: &str,
    keyword: Option<&Regex>,
    tag: Option<&Regex>,
) -> bool {
    if (incidents && !INCIDENT.is_match(line)) || keyword.is_some_and(|re| !re.is_match(line)) {
        return false;
    }
    if !level.is_empty() || tag.is_some() {
        let Some(fields) = header_captures(line) else {
            return false;
        };
        if !level.is_empty() && fields[1] != *level {
            return false;
        }
        if tag.is_some_and(|re| !re.is_match(fields[2].trim())) {
            return false;
        }
    }
    true
}

fn filter(reader: impl BufRead, q: &Query) -> Result<Matches, String> {
    let keyword = contains(&q.keyword)?;
    let tag = contains(&q.tag)?;
    let mut result = Matches::default();
    let start = q.page.saturating_mul(PAGE);
    let live = q.live.is_some() && q.path.is_none();
    for line in reader.split(b'\n') {
        let bytes = line.map_err(|_| {
            tr(
                "读取日志失败，请检查文件是否可用。",
                "Failed to read log file. Please check if the file is accessible.",
            )
        })?;
        let raw = String::from_utf8_lossy(&bytes);
        let line = raw.strip_suffix('\r').unwrap_or(&raw);
        if !matches_line(line, q.incidents, &q.level, keyword.as_ref(), tag.as_ref()) {
            continue;
        }
        if live || (result.total >= start && result.rows.len() < PAGE) {
            result.rows.push(line.to_owned());
        }
        result.total += 1;
    }
    if live {
        // The live window already has a bounded size. Keep new matches visible.
        result.pages = 1;
    } else {
        result.pages = result.total.div_ceil(PAGE);
    }
    Ok(result)
}

pub(crate) fn summarize_reader(reader: impl BufRead, bytes: usize) -> Result<LogSummary, String> {
    let mut summary = LogSummary {
        bytes,
        ..LogSummary::default()
    };
    for line in reader.split(b'\n') {
        let raw_bytes = line.map_err(|_| {
            tr(
                "读取日志失败，请检查文件是否可用。",
                "Failed to read log file. Please check if the file is accessible.",
            )
        })?;
        let raw = String::from_utf8_lossy(&raw_bytes);
        let line = raw.strip_suffix('\r').unwrap_or(&raw);
        summary.total_lines += 1;
        if INCIDENT.is_match(line) {
            summary.incident_lines += 1;
        }
        if let Some(fields) = header_captures(line) {
            match &fields[1] {
                "E" | "F" | "A" => summary.error_lines += 1,
                "W" => summary.warn_lines += 1,
                _ => {}
            }
        }
    }
    Ok(summary)
}

pub(crate) fn extract_error_context(text: &str, radius: usize) -> (String, usize, usize) {
    let lines: Vec<&str> = text.lines().collect();
    let total = lines.len();
    if total == 0 {
        return (String::new(), 0, 0);
    }
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for (idx, line) in lines.iter().enumerate() {
        if !is_error_or_incident(line) {
            continue;
        }
        let start = idx.saturating_sub(radius);
        let end = (idx + radius).min(total - 1);
        if let Some(last) = ranges.last_mut() {
            if start <= last.1 + 1 {
                last.1 = last.1.max(end);
                continue;
            }
        }
        ranges.push((start, end));
    }
    if ranges.is_empty() {
        return (String::new(), 0, total);
    }
    let mut out = String::new();
    let mut selected = 0usize;
    let mut cursor = 0usize;
    for (start, end) in ranges {
        if start > cursor {
            if !out.is_empty() {
                out.push('\n');
            }
            let skipped = start - cursor;
            out.push_str(&tr_owned(
                format!("--- [省略 {skipped} 行] ---"),
                format!("--- [{skipped} lines omitted] ---"),
            ));
        }
        for line in &lines[start..=end] {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(line);
        }
        selected += end - start + 1;
        cursor = end + 1;
    }
    if cursor < total {
        let skipped = total - cursor;
        out.push('\n');
        out.push_str(&tr_owned(
            format!("--- [省略 {skipped} 行] ---"),
            format!("--- [{skipped} lines omitted] ---"),
        ));
    }
    (out, selected, total)
}

pub(crate) fn extract_filtered_text(
    text: &str,
    spec: &FilterSpec,
) -> Result<(String, usize, usize), String> {
    let keyword = contains(&spec.keyword)?;
    let tag = contains(&spec.tag)?;
    let level = spec.level.trim();
    let mut total = 0usize;
    let mut matched = Vec::new();
    for line in text.lines() {
        total += 1;
        if matches_line(line, spec.incidents, level, keyword.as_ref(), tag.as_ref()) {
            matched.push(line);
        }
    }
    let selected = matched.len();
    Ok((matched.join("\n"), selected, total))
}

#[tauri::command]
pub async fn log_summary(
    state: tauri::State<'_, CaptureState>,
    path: String,
) -> Result<LogSummary, String> {
    let source = state.recorded(&path)?;
    tauri::async_runtime::spawn_blocking(move || match source.imported {
        Some(text) => summarize_reader(text.as_bytes(), text.len()),
        None => {
            let file = File::open(&source.path).map_err(|e| {
                tr_owned(
                    format!("无法读取已保存的日志。{e}"),
                    format!("Unable to read saved log: {e}"),
                )
            })?;
            let bytes = file.metadata().map(|m| m.len() as usize).unwrap_or(0);
            summarize_reader(BufReader::new(file), bytes)
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn filter_log(
    state: tauri::State<'_, CaptureState>,
    query: Query,
) -> Result<Matches, String> {
    let source = query
        .path
        .as_deref()
        .map(|p| state.recorded(p))
        .transpose()?;
    tauri::async_runtime::spawn_blocking(move || match source {
        Some(s) => match s.imported {
            Some(text) => filter(text.as_bytes(), &query),
            None => {
                let file = File::open(s.path).map_err(|e| {
                    tr_owned(
                        format!("无法读取已保存的日志。{e}"),
                        format!("Unable to read saved log: {e}"),
                    )
                })?;
                filter(BufReader::new(file), &query)
            }
        },
        None => filter(query.live.as_deref().unwrap_or_default().as_bytes(), &query),
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    fn query() -> Query {
        Query {
            path: None,
            live: None,
            keyword: String::new(),
            tag: String::new(),
            level: String::new(),
            incidents: false,
            page: 0,
        }
    }
    #[test]
    fn filter_combines_literal_tag_keyword_and_level() {
        let text="12-21 09:21:22.142  923  924 E AndroidRuntime: FATAL EXCEPTION: main [1]\nE/AndroidRuntime( 923): foo [1]\nI/Foo: AndroidRuntime [1]\nplain";
        let mut q = query();
        q.keyword = "[1]".into();
        q.tag = "runtime".into();
        q.level = "E".into();
        assert_eq!(filter(text.as_bytes(), &q).unwrap().total, 2);
        q.incidents = true;
        let result = filter(text.as_bytes(), &q).unwrap();
        assert_eq!(result.total, 1);
        assert!(result.rows[0].contains("main"));
        assert_eq!(
            filter(
                "ANR in app\nFatal signal 11\nCaused by: x\nInput dispatching timed out\nfoo"
                    .as_bytes(),
                &Query {
                    incidents: true,
                    ..query()
                }
            )
            .unwrap()
            .total,
            4
        );
    }
    #[test]
    fn filter_reaches_beyond_preview_and_paginates() {
        let text = format!("{}last line\n", "line\n".repeat(3000));
        let result = filter(
            text.as_bytes(),
            &Query {
                keyword: "LINE".into(),
                page: 6,
                ..query()
            },
        )
        .unwrap();
        assert_eq!((result.total, result.pages), (3001, 7));
        assert_eq!(result.rows, ["last line"]);
    }
    #[test]
    fn summary_counts_errors_warns_and_incidents() {
        let text = concat!(
            "12-21 09:21:20.000  923  924 I ActivityManager: Start proc\n",
            "12-21 09:21:21.000  923  924 W Unity: Shader fallback\n",
            "12-21 09:21:22.142  923  924 E AndroidRuntime: FATAL EXCEPTION: main\n",
            "E/SDK( 923): token expired\n",
            "Fatal signal 11 (SIGSEGV)\n"
        );
        let summary = summarize_reader(text.as_bytes(), text.len()).unwrap();
        assert_eq!(summary.total_lines, 5);
        assert_eq!(summary.bytes, text.len());
        assert_eq!(summary.warn_lines, 1);
        assert_eq!(summary.error_lines, 2);
        assert_eq!(summary.incident_lines, 2);
    }
    #[test]
    fn error_context_merges_overlapping_windows_and_marks_omissions() {
        let mut lines = Vec::new();
        for i in 0..30 {
            lines.push(format!("12-21 09:00:{i:02}.000  100  100 I App: info {i}"));
        }
        lines[5] = "12-21 09:00:05.000  100  100 E App: first error".into();
        lines[8] = "12-21 09:00:08.000  100  100 E App: second error".into();
        lines[25] = "FATAL EXCEPTION: main".into();
        let text = lines.join("\n");
        let (extracted, selected, total) = extract_error_context(&text, 2);
        assert_eq!(total, 30);
        // Window 1: [3..=7] merged with [6..=10] => [3..=10] (8 lines)
        // Window 2: [23..=27] (5 lines)
        assert_eq!(selected, 13);
        assert!(extracted.contains("first error"));
        assert!(extracted.contains("second error"));
        assert!(extracted.contains("FATAL EXCEPTION: main"));
        assert!(extracted.contains("info 3"));
        assert!(!extracted.contains("info 2\n"));
        assert!(extracted.contains("info 10"));
        assert!(!extracted.contains("info 15"));
        assert!(extracted.contains("省略 3 行") || extracted.contains("3 lines omitted"));
        assert!(extracted.contains("省略 12 行") || extracted.contains("12 lines omitted"));
        assert!(extracted.contains("省略 2 行") || extracted.contains("2 lines omitted"));
    }
    #[test]
    fn error_context_returns_empty_when_no_errors_exist() {
        let text = "I/App: ok 1\nI/App: ok 2\nW/App: minor warn\n";
        let (extracted, selected, total) = extract_error_context(text, 15);
        assert!(extracted.is_empty());
        assert_eq!((selected, total), (0, 3));
    }
    #[test]
    fn filtered_text_extracts_all_matching_lines_without_pagination() {
        let text = format!(
            "{}12-21 09:00:01.000  10  10 E Login: timeout\n",
            "12-21 09:00:00.000  10  10 I Login: ok\n".repeat(600)
        );
        let spec = FilterSpec {
            keyword: "timeout".into(),
            tag: "login".into(),
            level: "E".into(),
            incidents: false,
        };
        let (out, selected, total) = extract_filtered_text(&text, &spec).unwrap();
        assert_eq!((selected, total), (1, 601));
        assert!(out.contains("timeout"));
    }
}

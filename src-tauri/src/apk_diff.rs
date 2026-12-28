//! Compare two APKs across archive entries, category size deltas, 16 KB ELF status,
//! optional aapt metadata/permissions, and optional apksigner certificate digests.
use crate::{
    apk_zip::{self, ZipEntry},
    elf::{self, ElfSummary},
    environment::Environment,
    i18n::{tr, tr_owned},
    models::{
        self,
        stream::{Generation, Reply},
    },
    paths::tool_path,
    verification::{self, Status},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
use tauri::ipc::Channel;

const CATEGORY_ORDER: &[&str] = &["dex", "lib", "res", "assets", "meta", "other"];
const MAX_REPORT_BYTES: usize = 20 * 1024 * 1024;
const MAX_DIFF_SUMMARY_BYTES: usize = 128 * 1024;
const MAX_DIFF_QUESTION_BYTES: usize = 4096;
const MAX_DIFF_HISTORY_TURNS: usize = 12;

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ApkMetadata {
    pub app_name: String,
    pub package_name: String,
    pub version_name: String,
    pub version_code: String,
    pub min_sdk: String,
    pub target_sdk: String,
    pub compile_sdk: String,
    pub abis: Vec<String>,
    pub permissions: Vec<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MetadataDiff {
    pub aapt_available: bool,
    pub base: ApkMetadata,
    pub target: ApkMetadata,
    pub permissions_added: Vec<String>,
    pub permissions_removed: Vec<String>,
    pub abis_added: Vec<String>,
    pub abis_removed: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SignatureInfo {
    pub status: String,
    pub schemes: Vec<String>,
    pub cert_sha256: Vec<String>,
    pub cert_dn: Vec<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SignatureDiff {
    pub apksigner_available: bool,
    pub base: SignatureInfo,
    pub target: SignatureInfo,
    pub cert_changed: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ElfDiffSide {
    pub status: Status,
    pub summary: ElfSummary,
    pub misaligned_paths: Vec<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CategoryDiff {
    pub id: &'static str,
    pub base_count: usize,
    pub target_count: usize,
    pub base_size: u64,
    pub target_size: u64,
    pub size_delta: i64,
    pub base_compressed: u64,
    pub target_compressed: u64,
    pub compressed_delta: i64,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EntryDiff {
    pub path: String,
    pub category: &'static str,
    pub status: &'static str,
    pub base_size: u64,
    pub target_size: u64,
    pub size_delta: i64,
    pub base_compressed: u64,
    pub target_compressed: u64,
    pub compressed_delta: i64,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ApkDiff {
    pub base_path: String,
    pub target_path: String,
    pub base_file_size: u64,
    pub target_file_size: u64,
    pub file_size_delta: i64,
    pub base_total_size: u64,
    pub target_total_size: u64,
    pub total_size_delta: i64,
    pub base_count: usize,
    pub target_count: usize,
    pub added_count: usize,
    pub removed_count: usize,
    pub modified_count: usize,
    pub unchanged_count: usize,
    pub metadata: MetadataDiff,
    pub signature: SignatureDiff,
    pub base_elf: ElfDiffSide,
    pub target_elf: ElfDiffSide,
    pub categories: Vec<CategoryDiff>,
    pub entries: Vec<EntryDiff>,
}

fn signed_delta(target: u64, base: u64) -> i64 {
    if target >= base {
        i64::try_from(target - base).unwrap_or(i64::MAX)
    } else {
        -i64::try_from(base - target).unwrap_or(i64::MAX)
    }
}

fn extract_attr(line: &str, key: &str) -> String {
    let needle = format!("{key}='");
    let Some((_, rest)) = line.split_once(&needle) else {
        return String::new();
    };
    let mut out = String::new();
    let mut chars = rest.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.peek() == Some(&'\'') {
            chars.next();
            out.push('\'');
        } else if c == '\'' {
            break;
        } else {
            out.push(c);
        }
    }
    out
}

fn extract_single_value(line: &str, prefix: &str) -> String {
    let Some(rest) = line.strip_prefix(prefix) else {
        return String::new();
    };
    let trimmed = rest.trim();
    trimmed
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
        .unwrap_or(trimmed)
        .replace("\\'", "'")
}

fn parse_badging(lines: &[String], fallback_abis: Vec<String>) -> ApkMetadata {
    let mut meta = ApkMetadata::default();
    let mut permissions = BTreeSet::new();
    let mut abis = BTreeSet::new();

    for line in lines {
        if line.starts_with("package:") {
            meta.package_name = extract_attr(line, "name");
            meta.version_name = extract_attr(line, "versionName");
            meta.version_code = extract_attr(line, "versionCode");
            meta.compile_sdk = extract_attr(line, "compileSdkVersion");
        } else if line.starts_with("sdkVersion:") {
            meta.min_sdk = extract_single_value(line, "sdkVersion:");
        } else if line.starts_with("targetSdkVersion:") {
            meta.target_sdk = extract_single_value(line, "targetSdkVersion:");
        } else if line.starts_with("application-label:") && meta.app_name.is_empty() {
            meta.app_name = extract_single_value(line, "application-label:");
        } else if line.starts_with("application:") && meta.app_name.is_empty() {
            meta.app_name = extract_attr(line, "label");
        } else if line.starts_with("native-code:") {
            for part in line.split('\'').skip(1).step_by(2) {
                if !part.is_empty() {
                    abis.insert(part.to_owned());
                }
            }
        } else if line.starts_with("uses-permission:") || line.starts_with("uses-permission-sdk-") {
            let name = extract_attr(line, "name");
            if !name.is_empty() {
                permissions.insert(name);
            }
        }
    }

    if abis.is_empty() {
        for abi in fallback_abis {
            abis.insert(abi);
        }
    }
    meta.abis = abis.into_iter().collect();
    meta.permissions = permissions.into_iter().collect();
    meta
}

fn abis_from_entries(entries: &[ZipEntry]) -> Vec<String> {
    let mut abis = BTreeSet::new();
    for entry in entries {
        if !entry.is_dir {
            if let Some(rest) = entry.path.strip_prefix("lib/") {
                if let Some((abi, file)) = rest.split_once('/') {
                    if !abi.is_empty() && file.ends_with(".so") {
                        abis.insert(abi.to_owned());
                    }
                }
            }
        }
    }
    abis.into_iter().collect()
}

fn probe_badging(env: &mut Environment, path: &Path) -> Option<Vec<String>> {
    let mut cmd = env.require("aapt").ok()?;
    let output = cmd.args(["dump", "badging"]).arg(tool_path(path)).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    Some(stdout.lines().map(str::to_owned).collect())
}

fn parse_signature_info(check: &verification::Check) -> SignatureInfo {
    let status = match check.status {
        Status::Passed => "passed",
        Status::Unsigned => "unsigned",
        Status::Invalid => "invalid",
        Status::Unavailable => "unavailable",
        Status::Misaligned => "misaligned",
        Status::Error => "error",
    }
    .to_owned();
    let mut schemes = Vec::new();
    let mut cert_sha256 = Vec::new();
    let mut cert_dn = Vec::new();

    if check.status == Status::Passed {
        for line in &check.details {
            if let Some(rest) = line.strip_prefix("Verified using ") {
                if rest.ends_with(": true") {
                    if let Some(v) = rest.split_whitespace().next() {
                        schemes.push(v.to_owned());
                    }
                }
            } else if let Some((_, value)) = line.split_once("certificate SHA-256 digest:") {
                cert_sha256.push(value.trim().to_owned());
            } else if let Some((_, value)) = line.split_once("certificate DN:") {
                cert_dn.push(value.trim().to_owned());
            }
        }
    }

    SignatureInfo {
        status,
        schemes,
        cert_sha256,
        cert_dn,
    }
}

fn set_diff(from: &[String], to: &[String]) -> (Vec<String>, Vec<String>) {
    let base_set: BTreeSet<&str> = from.iter().map(String::as_str).collect();
    let target_set: BTreeSet<&str> = to.iter().map(String::as_str).collect();
    let added = target_set
        .difference(&base_set)
        .map(|s| (*s).to_owned())
        .collect();
    let removed = base_set
        .difference(&target_set)
        .map(|s| (*s).to_owned())
        .collect();
    (added, removed)
}

pub fn compare_apks(base_path: &Path, target_path: &Path) -> Result<ApkDiff, String> {
    let base_archive = apk_zip::read_archive(base_path)?;
    let target_archive = apk_zip::read_archive(target_path)?;

    let base_abis = abis_from_entries(&base_archive.entries);
    let target_abis = abis_from_entries(&target_archive.entries);

    let mut base_map: BTreeMap<String, &ZipEntry> = BTreeMap::new();
    let mut target_map: BTreeMap<String, &ZipEntry> = BTreeMap::new();

    let mut cat_stats: Vec<CategoryDiff> = CATEGORY_ORDER
        .iter()
        .map(|&id| CategoryDiff {
            id,
            base_count: 0,
            target_count: 0,
            base_size: 0,
            target_size: 0,
            size_delta: 0,
            base_compressed: 0,
            target_compressed: 0,
            compressed_delta: 0,
        })
        .collect();

    let mut base_total_size = 0u64;
    for entry in &base_archive.entries {
        if entry.is_dir {
            continue;
        }
        base_total_size = base_total_size.saturating_add(entry.size);
        let cat = apk_zip::classify_entry(&entry.path);
        if let Some(bucket) = cat_stats.iter_mut().find(|c| c.id == cat) {
            bucket.base_count += 1;
            bucket.base_size = bucket.base_size.saturating_add(entry.size);
            bucket.base_compressed = bucket.base_compressed.saturating_add(entry.compressed_size);
        }
        base_map.insert(entry.path.clone(), entry);
    }

    let mut target_total_size = 0u64;
    for entry in &target_archive.entries {
        if entry.is_dir {
            continue;
        }
        target_total_size = target_total_size.saturating_add(entry.size);
        let cat = apk_zip::classify_entry(&entry.path);
        if let Some(bucket) = cat_stats.iter_mut().find(|c| c.id == cat) {
            bucket.target_count += 1;
            bucket.target_size = bucket.target_size.saturating_add(entry.size);
            bucket.target_compressed = bucket.target_compressed.saturating_add(entry.compressed_size);
        }
        target_map.insert(entry.path.clone(), entry);
    }

    for bucket in &mut cat_stats {
        bucket.size_delta = signed_delta(bucket.target_size, bucket.base_size);
        bucket.compressed_delta = signed_delta(bucket.target_compressed, bucket.base_compressed);
    }

    let mut added_count = 0usize;
    let mut removed_count = 0usize;
    let mut modified_count = 0usize;
    let mut unchanged_count = 0usize;
    let mut entries = Vec::new();

    for (path, b) in &base_map {
        match target_map.get(path) {
            None => {
                removed_count += 1;
                entries.push(EntryDiff {
                    path: path.clone(),
                    category: apk_zip::classify_entry(path),
                    status: "removed",
                    base_size: b.size,
                    target_size: 0,
                    size_delta: signed_delta(0, b.size),
                    base_compressed: b.compressed_size,
                    target_compressed: 0,
                    compressed_delta: signed_delta(0, b.compressed_size),
                });
            }
            Some(t) => {
                if b.crc32 != t.crc32
                    || b.size != t.size
                    || b.compressed_size != t.compressed_size
                    || b.method != t.method
                {
                    modified_count += 1;
                    entries.push(EntryDiff {
                        path: path.clone(),
                        category: apk_zip::classify_entry(path),
                        status: "modified",
                        base_size: b.size,
                        target_size: t.size,
                        size_delta: signed_delta(t.size, b.size),
                        base_compressed: b.compressed_size,
                        target_compressed: t.compressed_size,
                        compressed_delta: signed_delta(t.compressed_size, b.compressed_size),
                    });
                } else {
                    unchanged_count += 1;
                }
            }
        }
    }

    for (path, t) in &target_map {
        if !base_map.contains_key(path) {
            added_count += 1;
            entries.push(EntryDiff {
                path: path.clone(),
                category: apk_zip::classify_entry(path),
                status: "added",
                base_size: 0,
                target_size: t.size,
                size_delta: signed_delta(t.size, 0),
                base_compressed: 0,
                target_compressed: t.compressed_size,
                compressed_delta: signed_delta(t.compressed_size, 0),
            });
        }
    }

    entries.sort_by(|a, b| {
        b.compressed_delta
            .unsigned_abs()
            .cmp(&a.compressed_delta.unsigned_abs())
            .then_with(|| b.size_delta.unsigned_abs().cmp(&a.size_delta.unsigned_abs()))
            .then_with(|| a.path.cmp(&b.path))
    });

    let (base_elf_check, base_elf_summary) = elf::check_apk_elf_alignment(base_path);
    let (target_elf_check, target_elf_summary) = elf::check_apk_elf_alignment(target_path);

    let mut env = Environment::new();
    let base_badging = probe_badging(&mut env, base_path);
    let target_badging = probe_badging(&mut env, target_path);
    let aapt_available = base_badging.is_some() && target_badging.is_some();

    let base_meta = match base_badging {
        Some(lines) => parse_badging(&lines, base_abis.clone()),
        None => ApkMetadata {
            abis: base_abis.clone(),
            ..ApkMetadata::default()
        },
    };
    let target_meta = match target_badging {
        Some(lines) => parse_badging(&lines, target_abis.clone()),
        None => ApkMetadata {
            abis: target_abis.clone(),
            ..ApkMetadata::default()
        },
    };
    let (permissions_added, permissions_removed) =
        set_diff(&base_meta.permissions, &target_meta.permissions);
    let (abis_added, abis_removed) = set_diff(&base_meta.abis, &target_meta.abis);

    let silent = |_: &str| {};
    let base_sig_check = verification::signature(&mut env, base_path, &silent);
    let target_sig_check = verification::signature(&mut env, target_path, &silent);
    let apksigner_available = base_sig_check.status != Status::Unavailable
        && target_sig_check.status != Status::Unavailable;
    let base_sig = parse_signature_info(&base_sig_check);
    let target_sig = parse_signature_info(&target_sig_check);
    let cert_changed = apksigner_available
        && (base_sig.status != target_sig.status || base_sig.cert_sha256 != target_sig.cert_sha256);

    Ok(ApkDiff {
        base_path: base_path.to_string_lossy().into_owned(),
        target_path: target_path.to_string_lossy().into_owned(),
        base_file_size: base_archive.file_size,
        target_file_size: target_archive.file_size,
        file_size_delta: signed_delta(target_archive.file_size, base_archive.file_size),
        base_total_size,
        target_total_size,
        total_size_delta: signed_delta(target_total_size, base_total_size),
        base_count: base_map.len(),
        target_count: target_map.len(),
        added_count,
        removed_count,
        modified_count,
        unchanged_count,
        metadata: MetadataDiff {
            aapt_available,
            base: base_meta,
            target: target_meta,
            permissions_added,
            permissions_removed,
            abis_added,
            abis_removed,
        },
        signature: SignatureDiff {
            apksigner_available,
            base: base_sig,
            target: target_sig,
            cert_changed,
        },
        base_elf: ElfDiffSide {
            status: base_elf_check.status,
            summary: base_elf_summary,
            misaligned_paths: base_elf_check.details,
        },
        target_elf: ElfDiffSide {
            status: target_elf_check.status,
            summary: target_elf_summary,
            misaligned_paths: target_elf_check.details,
        },
        categories: cat_stats,
        entries,
    })
}

#[tauri::command]
pub async fn diff_apks(base_path: String, target_path: String) -> Result<ApkDiff, String> {
    let base = PathBuf::from(base_path);
    let target = PathBuf::from(target_path);
    tauri::async_runtime::spawn_blocking(move || compare_apks(&base, &target))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn export_diff_report(path: String, content: String) -> Result<String, String> {
    if content.len() > MAX_REPORT_BYTES {
        return Err(tr("报告内容过大，无法导出。", "Report is too large to export.").into());
    }
    let dest = PathBuf::from(path);
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(parent) = dest.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| {
                    tr_owned(
                        format!("无法创建输出目录：{e}"),
                        format!("Unable to create output folder: {e}"),
                    )
                })?;
            }
        }
        fs::write(&dest, content.as_bytes()).map_err(|e| {
            tr_owned(
                format!("无法写入报告文件：{e}"),
                format!("Unable to write report file: {e}"),
            )
        })?;
        Ok(dest.to_string_lossy().into_owned())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffTurn {
    pub question: String,
    pub answer: String,
}

fn diff_system_prompt(locale: Option<&str>) -> &'static str {
    if models::is_en(locale) {
        "You are a senior Android release, security, and app-size optimization engineer. \
Analyze the provided APK diff summary (never fabricate files, permissions, or SDKs not present in the summary). \
Do not merely restate numbers already obvious in the table; prioritize release risks, attribution, and actionable decisions. \
When giving an initial review, structure concisely in Markdown: \
1. **Release Risk Assessment** (certificate changes, high-risk/store-sensitive permissions, ABI drops, 16 KB ELF regressions, abnormal compression/size jumps). \
2. **Size Delta & SDK Attribution** (group major `.so`, `assets/`, `res/`, `dex` changes by likely SDK/module and suggest concrete size optimizations). \
3. **Shareable Release Summary** (3–5 crisp bullet points ready to paste into team chat or QA tickets). \
For follow-up questions, answer directly and concisely based on the same diff summary."
    } else {
        "你是资深 Android 发版、合规与包体优化工程师。请基于提供的 APK 差异摘要进行分析（严禁编造摘要中不存在的文件、权限或 SDK）。\
不要机械复述表格里已经一眼可见的数字，重点给出风险判断、业务/SDK 归因与可执行建议。\
首次解读请用简洁 Markdown 按以下结构输出：\
1. **发版风险评级与重点提醒**（签名证书变更、应用商店/隐私敏感权限新增、ABI 增减影响面、16 KB 原生库退化、异常压缩方式或体积突增）；\
2. **体积增量与三方 SDK 归因**（结合 `.so`、`assets/`、`res/`、`dex` 文件路径识别主要增量来源与可能的 SDK 变动，给出可落地的瘦身建议）；\
3. **可直接转发的变更摘要**（3–5 条精炼要点，适合直接贴入工作群或提测单）。\
后续追问请结合同一份差异摘要直接、简明作答。"
    }
}

fn build_diff_messages(
    diff_summary: &str,
    history: &[DiffTurn],
    question: &str,
    locale: Option<&str>,
) -> Result<Value, String> {
    let en = models::is_en(locale);
    let summary = diff_summary.trim();
    if summary.is_empty() {
        return Err(if en {
            "Diff summary is empty."
        } else {
            "差异摘要为空，无法分析。"
        }
        .into());
    }
    if summary.len() > MAX_DIFF_SUMMARY_BYTES {
        return Err(if en {
            "Diff summary exceeds the 128 KB limit. Trim the preview before sending."
        } else {
            "差异摘要超过 128 KB 上限，请精简后再发送。"
        }
        .into());
    }
    let prompt = question.trim();
    if prompt.is_empty() {
        return Err(if en {
            "Please enter a question or pick a quick prompt."
        } else {
            "请输入分析问题或选择快捷分析模板。"
        }
        .into());
    }
    if prompt.len() > MAX_DIFF_QUESTION_BYTES {
        return Err(if en {
            "Question is too long (limit 4 KB)."
        } else {
            "问题内容过长，请精简至 4 KB 以内。"
        }
        .into());
    }

    let mut messages = vec![json!({
        "role": "system",
        "content": diff_system_prompt(locale),
    })];
    let context_prefix = if en {
        "Here is the sanitized APK diff summary:\n\n"
    } else {
        "以下是本次对比生成的脱敏 APK 差异摘要：\n\n"
    };

    let recent_start = history.len().saturating_sub(MAX_DIFF_HISTORY_TURNS);
    let recent = &history[recent_start..];
    if recent.is_empty() {
        messages.push(json!({
            "role": "user",
            "content": format!("{context_prefix}{summary}\n\n---\n\n{prompt}"),
        }));
    } else {
        for (idx, turn) in recent.iter().enumerate() {
            let user_text = if idx == 0 {
                format!("{context_prefix}{summary}\n\n---\n\n{}", turn.question.trim())
            } else {
                turn.question.trim().to_owned()
            };
            messages.push(json!({ "role": "user", "content": user_text }));
            messages.push(json!({ "role": "assistant", "content": turn.answer.trim() }));
        }
        messages.push(json!({ "role": "user", "content": prompt }));
    }
    Ok(Value::Array(messages))
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn analyze_diff(
    generation: tauri::State<'_, Generation>,
    provider: String,
    endpoint: Option<String>,
    model: String,
    diff_summary: String,
    history: Vec<DiffTurn>,
    question: String,
    locale: Option<String>,
    on_chunk: Channel<String>,
) -> Result<Reply, String> {
    let resolved =
        models::resolve_provider(&provider, &model, endpoint.as_deref(), locale.as_deref())?;
    let messages = build_diff_messages(&diff_summary, &history, &question, locale.as_deref())?;
    let job = generation.begin()?;
    let run = tauri::async_runtime::spawn_blocking(move || {
        job.run(&resolved, &model, messages, locale.as_deref(), |chunk| {
            let _ = on_chunk.send(chunk.to_owned());
        })
    })
    .await;
    generation.finish();
    run.map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apk_zip::test_util::build_zip;
    use tempfile::tempdir;

    #[test]
    fn computes_added_removed_modified_and_category_deltas() {
        let dir = tempdir().unwrap();
        let base = dir.path().join("v1.apk");
        let target = dir.path().join("v2.apk");

        let old_dex = vec![b'A'; 1000];
        let new_dex = vec![b'B'; 2500];
        let unchanged = b"same-resource-bytes";
        let old_asset = b"removed-asset";
        let new_lib = vec![b'L'; 3000];

        fs::write(
            &base,
            build_zip(&[
                ("classes.dex", &old_dex, false),
                ("res/raw/keep.bin", unchanged, false),
                ("assets/old.txt", old_asset, false),
            ]),
        )
        .unwrap();
        fs::write(
            &target,
            build_zip(&[
                ("classes.dex", &new_dex, false),
                ("res/raw/keep.bin", unchanged, false),
                ("lib/arm64-v8a/libnew.so", &new_lib, false),
            ]),
        )
        .unwrap();

        let diff = compare_apks(&base, &target).unwrap();
        assert_eq!(diff.added_count, 1);
        assert_eq!(diff.removed_count, 1);
        assert_eq!(diff.modified_count, 1);
        assert_eq!(diff.unchanged_count, 1);
        assert_eq!(diff.entries[0].path, "lib/arm64-v8a/libnew.so");
        assert_eq!(diff.entries[0].status, "added");
        assert_eq!(diff.metadata.abis_added, vec!["arm64-v8a"]);

        let dex_cat = diff.categories.iter().find(|c| c.id == "dex").unwrap();
        assert_eq!(dex_cat.size_delta, 1500);
    }

    #[test]
    fn parses_badging_permissions_and_versions() {
        let lines: Vec<String> = vec![
            "package: name='com.example.demo' versionCode='12' versionName='1.2.0' compileSdkVersion='35'".into(),
            "sdkVersion:'24'".into(),
            "targetSdkVersion:'35'".into(),
            "application-label:'Demo App'".into(),
            "uses-permission: name='android.permission.INTERNET'".into(),
            "uses-permission: name='android.permission.CAMERA'".into(),
            "native-code: 'arm64-v8a' 'armeabi-v7a'".into(),
        ];
        let meta = parse_badging(&lines, vec![]);
        assert_eq!(meta.package_name, "com.example.demo");
        assert_eq!(meta.version_code, "12");
        assert_eq!(meta.version_name, "1.2.0");
        assert_eq!(meta.target_sdk, "35");
        assert_eq!(meta.app_name, "Demo App");
        assert_eq!(
            meta.permissions,
            vec!["android.permission.CAMERA", "android.permission.INTERNET"]
        );
        assert_eq!(meta.abis, vec!["arm64-v8a", "armeabi-v7a"]);
    }

    #[test]
    fn builds_bilingual_diff_ai_messages_and_enforces_limits() {
        let msgs_zh = build_diff_messages("# APK 差异", &[], "分析发版风险", Some("zh-CN")).unwrap();
        let arr = msgs_zh.as_array().unwrap();
        assert_eq!(arr.len(), 2);
        assert!(arr[0]["content"].as_str().unwrap().contains("发版风险评级"));
        assert!(arr[1]["content"].as_str().unwrap().contains("分析发版风险"));

        let history = vec![DiffTurn {
            question: "First".into(),
            answer: "Summary".into(),
        }];
        let msgs_en = build_diff_messages("# APK Diff", &history, "Any slimming tips?", Some("en")).unwrap();
        let arr_en = msgs_en.as_array().unwrap();
        assert_eq!(arr_en.len(), 4);
        assert!(arr_en[0]["content"].as_str().unwrap().contains("Release Risk Assessment"));
        assert_eq!(arr_en[3]["content"].as_str().unwrap(), "Any slimming tips?");

        assert!(build_diff_messages("", &[], "q", Some("en")).is_err());
        assert!(build_diff_messages("x", &[], "   ", Some("en")).is_err());
        assert!(build_diff_messages(&"a".repeat(MAX_DIFF_SUMMARY_BYTES + 1), &[], "q", Some("en")).is_err());
    }
}

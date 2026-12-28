//! Built-in APK archive browser: inspects ZIP entries without decompilation
//! and extracts individual files with CRC-32 verification.
use crate::{
    apk_zip,
    i18n::{tr, tr_owned},
};
use serde::Serialize;
use std::{fs::File, path::PathBuf};

const CATEGORY_ORDER: &[&str] = &["dex", "lib", "res", "assets", "meta", "other"];
const MAX_TEXT_PREVIEW: usize = 256 * 1024;
const MAX_AXML_PREVIEW: usize = 4 * 1024 * 1024;
const MAX_AXML_EXPORT_INPUT: usize = 16 * 1024 * 1024;
const MAX_AXML_EXPORT_OUTPUT: usize = 32 * 1024 * 1024;
const MAX_IMAGE_PREVIEW: usize = 4 * 1024 * 1024;
const AXML_MAGIC: [u8; 4] = [0x03, 0x00, 0x08, 0x00];
const ARSC_MAGIC: [u8; 4] = [0x02, 0x00, 0x0c, 0x00];

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BrowserEntry {
    pub path: String,
    pub size: u64,
    pub compressed_size: u64,
    pub method: &'static str,
    pub category: &'static str,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CategoryStat {
    pub id: &'static str,
    pub count: usize,
    pub size: u64,
    pub compressed_size: u64,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ApkListing {
    pub path: String,
    pub file_size: u64,
    pub total_count: usize,
    pub total_size: u64,
    pub total_compressed: u64,
    pub stored_count: usize,
    pub deflated_count: usize,
    pub categories: Vec<CategoryStat>,
    pub entries: Vec<BrowserEntry>,
}

pub fn list_apk(path: &std::path::Path) -> Result<ApkListing, String> {
    let archive = apk_zip::read_archive(path)?;
    let mut stats: Vec<CategoryStat> = CATEGORY_ORDER
        .iter()
        .map(|&id| CategoryStat {
            id,
            count: 0,
            size: 0,
            compressed_size: 0,
        })
        .collect();

    let mut total_size = 0u64;
    let mut total_compressed = 0u64;
    let mut stored_count = 0usize;
    let mut deflated_count = 0usize;
    let mut entries = Vec::with_capacity(archive.entries.len());

    for entry in archive.entries {
        if entry.is_dir {
            continue;
        }
        let category = apk_zip::classify_entry(&entry.path);
        let method = apk_zip::method_name(entry.method);
        if entry.method == 0 {
            stored_count += 1;
        } else if entry.method == 8 {
            deflated_count += 1;
        }
        total_size = total_size.saturating_add(entry.size);
        total_compressed = total_compressed.saturating_add(entry.compressed_size);
        if let Some(bucket) = stats.iter_mut().find(|s| s.id == category) {
            bucket.count += 1;
            bucket.size = bucket.size.saturating_add(entry.size);
            bucket.compressed_size = bucket.compressed_size.saturating_add(entry.compressed_size);
        }
        entries.push(BrowserEntry {
            path: entry.path,
            size: entry.size,
            compressed_size: entry.compressed_size,
            method,
            category,
        });
    }

    entries.sort_by(|a, b| {
        b.compressed_size
            .cmp(&a.compressed_size)
            .then_with(|| a.path.cmp(&b.path))
    });

    Ok(ApkListing {
        path: path.to_string_lossy().into_owned(),
        file_size: archive.file_size,
        total_count: entries.len(),
        total_size,
        total_compressed,
        stored_count,
        deflated_count,
        categories: stats,
        entries,
    })
}

#[tauri::command]
pub async fn browse_apk(path: String) -> Result<ApkListing, String> {
    let source = PathBuf::from(path);
    tauri::async_runtime::spawn_blocking(move || list_apk(&source))
        .await
        .map_err(|e| e.to_string())?
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EntryPreview {
    pub path: String,
    pub kind: &'static str,
    pub size: u64,
    pub truncated: bool,
    pub text: Option<String>,
    pub mime: Option<&'static str>,
    pub data_base64: Option<String>,
}

fn image_mime(path: &str) -> Option<&'static str> {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".png") {
        Some("image/png")
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        Some("image/jpeg")
    } else if lower.ends_with(".webp") {
        Some("image/webp")
    } else if lower.ends_with(".gif") {
        Some("image/gif")
    } else {
        None
    }
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn decode_utf8_prefix(bytes: &[u8], truncated: bool) -> Option<String> {
    if bytes.contains(&0) {
        return None;
    }
    let slice = match std::str::from_utf8(bytes) {
        Ok(s) => s,
        Err(err) => {
            if truncated && err.error_len().is_none() {
                std::str::from_utf8(&bytes[..err.valid_up_to()]).ok()?
            } else {
                return None;
            }
        }
    };
    let text = slice.strip_prefix('\u{feff}').unwrap_or(slice);
    Some(text.to_owned())
}

pub fn preview_entry(apk_path: &std::path::Path, entry_path: &str) -> Result<EntryPreview, String> {
    if entry_path.is_empty() || entry_path.ends_with('/') {
        return Err(tr("不支持预览目录。", "Folder preview is not supported.").into());
    }
    let mut file = File::open(apk_path).map_err(|e| {
        tr_owned(
            format!("无法打开 APK 文件：{e}"),
            format!("Unable to open APK file: {e}"),
        )
    })?;
    let archive = apk_zip::read_archive_from_file(&mut file)?;
    let entry = archive
        .entries
        .iter()
        .find(|e| e.path == entry_path && !e.is_dir)
        .ok_or_else(|| tr("APK 中未找到指定条目。", "Entry not found in APK."))?;

    if let Some(mime) = image_mime(&entry.path) {
        if entry.size > MAX_IMAGE_PREVIEW as u64 {
            return Ok(EntryPreview {
                path: entry.path.clone(),
                kind: "image_too_large",
                size: entry.size,
                truncated: true,
                text: None,
                mime: Some(mime),
                data_base64: None,
            });
        }
        let bytes = apk_zip::read_entry_prefix(&mut file, entry, archive.file_size, MAX_IMAGE_PREVIEW + 1)?;
        if bytes.len() > MAX_IMAGE_PREVIEW {
            return Ok(EntryPreview {
                path: entry.path.clone(),
                kind: "image_too_large",
                size: entry.size,
                truncated: true,
                text: None,
                mime: Some(mime),
                data_base64: None,
            });
        }
        return Ok(EntryPreview {
            path: entry.path.clone(),
            kind: "image",
            size: entry.size,
            truncated: false,
            text: None,
            mime: Some(mime),
            data_base64: Some(encode_base64(&bytes)),
        });
    }

    let bytes = apk_zip::read_entry_prefix(&mut file, entry, archive.file_size, MAX_TEXT_PREVIEW + 1)?;
    if bytes.starts_with(&AXML_MAGIC) {
        let axml_bytes = if bytes.len() > MAX_TEXT_PREVIEW && entry.size <= MAX_AXML_PREVIEW as u64 {
            apk_zip::read_entry_prefix(&mut file, entry, archive.file_size, MAX_AXML_PREVIEW)?
        } else {
            bytes
        };
        if let Ok((decoded, axml_truncated)) = crate::axml::decode(&axml_bytes) {
            return Ok(EntryPreview {
                path: entry.path.clone(),
                kind: "axml",
                size: entry.size,
                truncated: axml_truncated,
                text: Some(decoded),
                mime: None,
                data_base64: None,
            });
        }
        return Ok(EntryPreview {
            path: entry.path.clone(),
            kind: "binary_xml",
            size: entry.size,
            truncated: false,
            text: None,
            mime: None,
            data_base64: None,
        });
    }
    if bytes.starts_with(&ARSC_MAGIC) {
        return Ok(EntryPreview {
            path: entry.path.clone(),
            kind: "binary_xml",
            size: entry.size,
            truncated: false,
            text: None,
            mime: None,
            data_base64: None,
        });
    }

    let truncated = bytes.len() > MAX_TEXT_PREVIEW;
    let slice = if truncated {
        &bytes[..MAX_TEXT_PREVIEW]
    } else {
        &bytes[..]
    };
    if let Some(text) = decode_utf8_prefix(slice, truncated) {
        return Ok(EntryPreview {
            path: entry.path.clone(),
            kind: "text",
            size: entry.size,
            truncated,
            text: Some(text),
            mime: None,
            data_base64: None,
        });
    }

    Ok(EntryPreview {
        path: entry.path.clone(),
        kind: "binary",
        size: entry.size,
        truncated: false,
        text: None,
        mime: None,
        data_base64: None,
    })
}

#[tauri::command]
pub async fn preview_apk_entry(apk_path: String, entry_path: String) -> Result<EntryPreview, String> {
    let apk = PathBuf::from(apk_path);
    tauri::async_runtime::spawn_blocking(move || preview_entry(&apk, &entry_path))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn extract_apk_entry(
    apk_path: String,
    entry_path: String,
    dest_path: String,
) -> Result<u64, String> {
    let apk = PathBuf::from(apk_path);
    let dest = PathBuf::from(dest_path);
    tauri::async_runtime::spawn_blocking(move || apk_zip::extract_entry_to(&apk, &entry_path, &dest))
        .await
        .map_err(|e| e.to_string())?
}

pub fn export_decoded(
    apk_path: &std::path::Path,
    entry_path: &str,
    dest_path: &std::path::Path,
) -> Result<u64, String> {
    if entry_path.is_empty() || entry_path.ends_with('/') {
        return Err(tr("不支持导出目录。", "Folder export is not supported.").into());
    }
    let mut file = File::open(apk_path).map_err(|e| {
        tr_owned(
            format!("无法打开 APK 文件：{e}"),
            format!("Unable to open APK file: {e}"),
        )
    })?;
    let archive = apk_zip::read_archive_from_file(&mut file)?;
    let entry = archive
        .entries
        .iter()
        .find(|e| e.path == entry_path && !e.is_dir)
        .ok_or_else(|| tr("APK 中未找到指定条目。", "Entry not found in APK."))?;

    let bytes = apk_zip::read_entry_prefix(&mut file, entry, archive.file_size, MAX_AXML_EXPORT_INPUT + 1)?;
    if bytes.len() > MAX_AXML_EXPORT_INPUT {
        return Err(tr(
            "二进制 XML 文件超过安全解码导出上限（16 MB），请改用「反编译 APK」。",
            "Binary XML entry exceeds the 16 MB decode export limit. Use Decompile APK instead.",
        )
        .into());
    }
    if !bytes.starts_with(&AXML_MAGIC) {
        return Err(tr(
            "该条目不是 Android 二进制 XML，请使用普通提取。",
            "This entry is not compiled Android binary XML. Use Extract instead.",
        )
        .into());
    }
    let (xml, truncated) = crate::axml::decode_with_limit(&bytes, MAX_AXML_EXPORT_OUTPUT)?;
    if truncated {
        return Err(tr(
            "解码后的 XML 超过安全导出上限（32 MB），请改用「反编译 APK」。",
            "Decoded XML exceeds the 32 MB safety limit. Use Decompile APK instead.",
        )
        .into());
    }
    std::fs::write(dest_path, xml.as_bytes()).map_err(|e| {
        tr_owned(
            format!("无法写入解码 XML 文件：{e}"),
            format!("Unable to write decoded XML file: {e}"),
        )
    })?;
    Ok(xml.len() as u64)
}

#[tauri::command]
pub async fn export_decoded_entry(
    apk_path: String,
    entry_path: String,
    dest_path: String,
) -> Result<u64, String> {
    let apk = PathBuf::from(apk_path);
    let dest = PathBuf::from(dest_path);
    tauri::async_runtime::spawn_blocking(move || export_decoded(&apk, &entry_path, &dest))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apk_zip::test_util::build_zip;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn lists_categories_compression_and_skips_directory_entries() {
        let dir = tempdir().unwrap();
        let apk = dir.path().join("sample.apk");
        let dex = vec![b'D'; 4000];
        let so = vec![b'S'; 2000];
        let res = b"resource-content";
        let zip = build_zip(&[
            ("lib/", b"", false),
            ("classes.dex", &dex, true),
            ("lib/arm64-v8a/libgame.so", &so, false),
            ("res/drawable/ic.png", res, false),
            ("assets/config.json", b"{}", true),
            ("AndroidManifest.xml", b"xml", true),
        ]);
        fs::write(&apk, zip).unwrap();

        let listing = list_apk(&apk).unwrap();
        assert_eq!(listing.total_count, 5);
        assert_eq!(listing.stored_count, 2);
        assert_eq!(listing.deflated_count, 3);
        assert_eq!(listing.total_size, 4000 + 2000 + res.len() as u64 + 2 + 3);
        let lib_cat = listing.categories.iter().find(|c| c.id == "lib").unwrap();
        assert_eq!(lib_cat.count, 1);
        assert_eq!(lib_cat.size, 2000);
        // Sorted by compressed size descending: uncompressed 2000-byte .so > compressed 4000-byte dex of 'D's.
        assert_eq!(listing.entries[0].path, "lib/arm64-v8a/libgame.so");
    }

    #[test]
    fn previews_utf8_text_images_binary_xml_and_truncates_large_text() {
        let dir = tempdir().unwrap();
        let apk = dir.path().join("preview.apk");
        let big_text = "a".repeat(MAX_TEXT_PREVIEW + 128);
        let axml = [0x03u8, 0x00, 0x08, 0x00, 0x10, 0x00, 0x00, 0x00];
        let png = [0x89u8, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        let zip = build_zip(&[
            ("assets/config.json", b"\xef\xbb\xbf{\"channel\":\"tap\"}", true),
            ("assets/huge.txt", big_text.as_bytes(), true),
            ("AndroidManifest.xml", &axml, true),
            ("res/drawable/logo.png", &png, false),
            ("lib/arm64-v8a/liba.so", &[0x7f, b'E', b'L', b'F', 0, 1], false),
        ]);
        fs::write(&apk, zip).unwrap();

        let cfg = preview_entry(&apk, "assets/config.json").unwrap();
        assert_eq!(cfg.kind, "text");
        assert!(!cfg.truncated);
        assert_eq!(cfg.text.as_deref(), Some("{\"channel\":\"tap\"}"));

        let huge = preview_entry(&apk, "assets/huge.txt").unwrap();
        assert_eq!(huge.kind, "text");
        assert!(huge.truncated);
        assert_eq!(huge.text.unwrap().len(), MAX_TEXT_PREVIEW);

        let manifest = preview_entry(&apk, "AndroidManifest.xml").unwrap();
        assert_eq!(manifest.kind, "binary_xml");

        let img = preview_entry(&apk, "res/drawable/logo.png").unwrap();
        assert_eq!(img.kind, "image");
        assert_eq!(img.mime, Some("image/png"));
        assert_eq!(img.data_base64.as_deref(), Some("iVBORw0KGgo="));

        let bin = preview_entry(&apk, "lib/arm64-v8a/liba.so").unwrap();
        assert_eq!(bin.kind, "binary");
    }

    #[test]
    fn exports_decoded_axml_to_utf8_file_and_rejects_plain_entries() {
        let dir = tempdir().unwrap();
        let apk = dir.path().join("axml_export.apk");
        let axml = crate::axml::tests::sample_manifest_axml();
        let zip = build_zip(&[
            ("AndroidManifest.xml", &axml, true),
            ("assets/config.json", b"{\"ok\":true}", true),
        ]);
        fs::write(&apk, zip).unwrap();

        let out_xml = dir.path().join("AndroidManifest.decoded.xml");
        let written = export_decoded(&apk, "AndroidManifest.xml", &out_xml).unwrap();
        let saved = fs::read_to_string(&out_xml).unwrap();
        assert_eq!(written, saved.len() as u64);
        assert!(saved.contains("package=\"com.demo.app\""));
        assert!(saved.contains("android:debuggable=\"true\""));

        let err = export_decoded(&apk, "assets/config.json", &dir.path().join("bad.xml"));
        assert!(err.is_err());
    }
}

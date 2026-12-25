//! Read-only ZIP parser for APK inspection, 16 KB ELF auditing, file browsing, and diffing.
//! Uses only std + flate2 (no extra crates) with strict size bounds against malformed archives.
use crate::i18n::{tr, tr_owned};
use flate2::{read::DeflateDecoder, Crc};
use serde::Serialize;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};

const SIG_LOCAL: u32 = 0x0403_4b50;
const SIG_CENTRAL: u32 = 0x0201_4b50;
const SIG_EOCD: u32 = 0x0605_4b50;
const SIG_ZIP64_LOCATOR: u32 = 0x0706_4b50;
const SIG_ZIP64_EOCD: u32 = 0x0606_4b50;

const MAX_CD_BYTES: u64 = 64 * 1024 * 1024;
const MAX_ENTRIES: u64 = 500_000;
const MAX_EXTRACT_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ZipEntry {
    pub path: String,
    pub size: u64,
    pub compressed_size: u64,
    pub method: u16,
    pub crc32: u32,
    pub local_header_offset: u64,
    pub is_dir: bool,
}

#[derive(Clone, Debug)]
pub struct ApkArchive {
    pub file_size: u64,
    pub entries: Vec<ZipEntry>,
}

fn u16_le(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn u32_le(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn u64_le(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
        bytes[offset + 4],
        bytes[offset + 5],
        bytes[offset + 6],
        bytes[offset + 7],
    ])
}

pub fn classify_entry(path: &str) -> &'static str {
    if path.ends_with(".dex") && !path.contains('/') {
        "dex"
    } else if path.starts_with("lib/") {
        "lib"
    } else if path.starts_with("res/") || path == "resources.arsc" {
        "res"
    } else if path.starts_with("assets/") {
        "assets"
    } else if path == "AndroidManifest.xml" || path.starts_with("META-INF/") {
        "meta"
    } else {
        "other"
    }
}

pub fn method_name(method: u16) -> &'static str {
    match method {
        0 => "Stored",
        8 => "Deflated",
        _ => "Other",
    }
}

fn parse_zip64_extra(
    extra: &[u8],
    need_uncomp: bool,
    need_comp: bool,
    need_offset: bool,
) -> Option<(Option<u64>, Option<u64>, Option<u64>)> {
    let mut i = 0;
    while i + 4 <= extra.len() {
        let id = u16_le(extra, i);
        let len = u16_le(extra, i + 2) as usize;
        let body_start = i + 4;
        let body_end = body_start.checked_add(len)?;
        if body_end > extra.len() {
            break;
        }
        if id == 0x0001 {
            let mut pos = body_start;
            let uncomp = if need_uncomp {
                if pos + 8 > body_end {
                    return None;
                }
                let v = u64_le(extra, pos);
                pos += 8;
                Some(v)
            } else {
                None
            };
            let comp = if need_comp {
                if pos + 8 > body_end {
                    return None;
                }
                let v = u64_le(extra, pos);
                pos += 8;
                Some(v)
            } else {
                None
            };
            let offset = if need_offset {
                if pos + 8 > body_end {
                    return None;
                }
                Some(u64_le(extra, pos))
            } else {
                None
            };
            return Some((uncomp, comp, offset));
        }
        i = body_end;
    }
    None
}

fn locate_central_directory(file: &mut File, file_size: u64) -> Result<(u64, u64, u64), String> {
    if file_size < 22 {
        return Err(tr(
            "不是有效的 ZIP/APK 文件（文件过短）。",
            "Not a valid ZIP/APK archive (file too small).",
        )
        .into());
    }
    let tail_len = file_size.min(65_557) as usize;
    let tail_start = file_size - tail_len as u64;
    file.seek(SeekFrom::Start(tail_start)).map_err(|e| {
        tr_owned(
            format!("无法读取 APK 尾部信息：{e}"),
            format!("Unable to read APK tail: {e}"),
        )
    })?;
    let mut tail = vec![0u8; tail_len];
    file.read_exact(&mut tail).map_err(|e| {
        tr_owned(
            format!("无法读取 APK 尾部信息：{e}"),
            format!("Unable to read APK tail: {e}"),
        )
    })?;

    let mut eocd_rel = None;
    for pos in (0..=tail_len - 22).rev() {
        if u32_le(&tail, pos) == SIG_EOCD {
            let comment_len = u16_le(&tail, pos + 20) as usize;
            if pos + 22 + comment_len == tail_len {
                eocd_rel = Some(pos);
                break;
            }
        }
    }
    let eocd_rel = eocd_rel.ok_or_else(|| {
        tr(
            "未找到 ZIP 中央目录结束标记，文件可能不是有效的 APK。",
            "ZIP End of Central Directory not found; the file may not be a valid APK.",
        )
    })?;
    let eocd_abs = tail_start + eocd_rel as u64;

    let mut entries = u16_le(&tail, eocd_rel + 10) as u64;
    let mut cd_size = u32_le(&tail, eocd_rel + 12) as u64;
    let mut cd_offset = u32_le(&tail, eocd_rel + 16) as u64;

    if entries == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_offset == 0xFFFF_FFFF {
        if eocd_abs < 20 {
            return Err(tr("ZIP64 定位信息不完整。", "Incomplete ZIP64 locator.").into());
        }
        let mut loc = [0u8; 20];
        file.seek(SeekFrom::Start(eocd_abs - 20)).map_err(|e| {
            tr_owned(
                format!("无法读取 ZIP64 定位信息：{e}"),
                format!("Unable to read ZIP64 locator: {e}"),
            )
        })?;
        file.read_exact(&mut loc).map_err(|e| {
            tr_owned(
                format!("无法读取 ZIP64 定位信息：{e}"),
                format!("Unable to read ZIP64 locator: {e}"),
            )
        })?;
        if u32_le(&loc, 0) != SIG_ZIP64_LOCATOR {
            return Err(tr("ZIP64 定位标记无效。", "Invalid ZIP64 locator signature.").into());
        }
        let z64_offset = u64_le(&loc, 8);
        if z64_offset.checked_add(56).is_none_or(|end| end > file_size) {
            return Err(
                tr("ZIP64 中央目录偏移越界。", "ZIP64 central directory offset out of range.").into(),
            );
        }
        let mut z64 = [0u8; 56];
        file.seek(SeekFrom::Start(z64_offset)).map_err(|e| {
            tr_owned(
                format!("无法读取 ZIP64 中央目录记录：{e}"),
                format!("Unable to read ZIP64 EOCD record: {e}"),
            )
        })?;
        file.read_exact(&mut z64).map_err(|e| {
            tr_owned(
                format!("无法读取 ZIP64 中央目录记录：{e}"),
                format!("Unable to read ZIP64 EOCD record: {e}"),
            )
        })?;
        if u32_le(&z64, 0) != SIG_ZIP64_EOCD {
            return Err(
                tr("ZIP64 中央目录记录标记无效。", "Invalid ZIP64 EOCD signature.").into(),
            );
        }
        entries = u64_le(&z64, 32);
        cd_size = u64_le(&z64, 40);
        cd_offset = u64_le(&z64, 48);
    }

    if entries > MAX_ENTRIES {
        return Err(tr_owned(
            format!("APK 条目数量过多（{entries}），已中止解析。"),
            format!("Too many APK entries ({entries}); parsing aborted."),
        ));
    }
    if cd_size > MAX_CD_BYTES {
        return Err(tr(
            "APK 中央目录过大，已中止解析。",
            "APK central directory is too large; parsing aborted.",
        )
        .into());
    }
    if cd_offset.checked_add(cd_size).is_none_or(|end| end > file_size) {
        return Err(tr(
            "APK 中央目录范围越界，文件可能已损坏。",
            "APK central directory extends past end of file; the archive may be corrupt.",
        )
        .into());
    }
    Ok((cd_offset, cd_size, entries))
}

pub fn read_archive_from_file(file: &mut File) -> Result<ApkArchive, String> {
    let file_size = file
        .metadata()
        .map_err(|e| {
            tr_owned(
                format!("无法读取文件信息：{e}"),
                format!("Unable to read file metadata: {e}"),
            )
        })?
        .len();
    let (cd_offset, cd_size, expected_entries) = locate_central_directory(file, file_size)?;

    file.seek(SeekFrom::Start(cd_offset)).map_err(|e| {
        tr_owned(
            format!("无法定位 ZIP 中央目录：{e}"),
            format!("Unable to seek to ZIP central directory: {e}"),
        )
    })?;
    let mut cd = vec![0u8; cd_size as usize];
    file.read_exact(&mut cd).map_err(|e| {
        tr_owned(
            format!("无法读取 ZIP 中央目录：{e}"),
            format!("Unable to read ZIP central directory: {e}"),
        )
    })?;

    let mut entries = Vec::with_capacity(expected_entries.min(4096) as usize);
    let mut pos = 0usize;
    while pos < cd.len() {
        if pos + 46 > cd.len() {
            return Err(tr(
                "ZIP 中央目录条目不完整。",
                "Truncated ZIP central directory entry.",
            )
            .into());
        }
        if u32_le(&cd, pos) != SIG_CENTRAL {
            return Err(tr(
                "ZIP 中央目录条目标记无效。",
                "Invalid ZIP central directory entry signature.",
            )
            .into());
        }
        let method = u16_le(&cd, pos + 10);
        let crc32 = u32_le(&cd, pos + 16);
        let comp32 = u32_le(&cd, pos + 20);
        let uncomp32 = u32_le(&cd, pos + 24);
        let name_len = u16_le(&cd, pos + 28) as usize;
        let extra_len = u16_le(&cd, pos + 30) as usize;
        let comment_len = u16_le(&cd, pos + 32) as usize;
        let offset32 = u32_le(&cd, pos + 42);

        let name_start = pos + 46;
        let extra_start = name_start
            .checked_add(name_len)
            .ok_or_else(|| tr("ZIP 条目长度溢出。", "ZIP entry name length overflow."))?;
        let comment_start = extra_start
            .checked_add(extra_len)
            .ok_or_else(|| tr("ZIP 条目扩展区溢出。", "ZIP entry extra field overflow."))?;
        let next = comment_start
            .checked_add(comment_len)
            .ok_or_else(|| tr("ZIP 条目注释溢出。", "ZIP entry comment overflow."))?;
        if next > cd.len() {
            return Err(tr(
                "ZIP 中央目录条目超出范围。",
                "ZIP central directory entry out of bounds.",
            )
            .into());
        }

        let path = String::from_utf8_lossy(&cd[name_start..extra_start]).into_owned();
        let need_uncomp = uncomp32 == 0xFFFF_FFFF;
        let need_comp = comp32 == 0xFFFF_FFFF;
        let need_offset = offset32 == 0xFFFF_FFFF;

        let mut size = uncomp32 as u64;
        let mut compressed_size = comp32 as u64;
        let mut local_header_offset = offset32 as u64;
        if need_uncomp || need_comp || need_offset {
            let (u64_uncomp, u64_comp, u64_off) = parse_zip64_extra(
                &cd[extra_start..comment_start],
                need_uncomp,
                need_comp,
                need_offset,
            )
            .ok_or_else(|| tr("ZIP64 条目扩展字段无效。", "Invalid ZIP64 extra field."))?;
            if let Some(v) = u64_uncomp {
                size = v;
            }
            if let Some(v) = u64_comp {
                compressed_size = v;
            }
            if let Some(v) = u64_off {
                local_header_offset = v;
            }
        }
        let is_dir = path.ends_with('/');
        entries.push(ZipEntry {
            path,
            size,
            compressed_size,
            method,
            crc32,
            local_header_offset,
            is_dir,
        });
        pos = next;
    }

    Ok(ApkArchive { file_size, entries })
}

pub fn read_archive(path: &Path) -> Result<ApkArchive, String> {
    let mut file = File::open(path).map_err(|e| {
        tr_owned(
            format!("无法打开 APK 文件：{e}"),
            format!("Unable to open APK file: {e}"),
        )
    })?;
    read_archive_from_file(&mut file)
}

pub fn data_offset(file: &mut File, entry: &ZipEntry, file_size: u64) -> Result<u64, String> {
    if entry
        .local_header_offset
        .checked_add(30)
        .is_none_or(|end| end > file_size)
    {
        return Err(tr(
            "ZIP 本地文件头偏移越界。",
            "ZIP local header offset out of bounds.",
        )
        .into());
    }
    file.seek(SeekFrom::Start(entry.local_header_offset))
        .map_err(|e| {
            tr_owned(
                format!("无法定位 ZIP 本地文件头：{e}"),
                format!("Unable to seek to ZIP local header: {e}"),
            )
        })?;
    let mut header = [0u8; 30];
    file.read_exact(&mut header).map_err(|e| {
        tr_owned(
            format!("无法读取 ZIP 本地文件头：{e}"),
            format!("Unable to read ZIP local header: {e}"),
        )
    })?;
    if u32_le(&header, 0) != SIG_LOCAL {
        return Err(tr(
            "ZIP 本地文件头标记无效。",
            "Invalid ZIP local file header signature.",
        )
        .into());
    }
    let name_len = u16_le(&header, 26) as u64;
    let extra_len = u16_le(&header, 28) as u64;
    let offset = entry
        .local_header_offset
        .checked_add(30)
        .and_then(|v| v.checked_add(name_len))
        .and_then(|v| v.checked_add(extra_len))
        .ok_or_else(|| tr("ZIP 条目数据偏移溢出。", "ZIP entry data offset overflow."))?;
    if offset
        .checked_add(entry.compressed_size)
        .is_none_or(|end| end > file_size)
    {
        return Err(tr(
            "ZIP 条目数据超出文件末尾。",
            "ZIP entry data extends past end of file.",
        )
        .into());
    }
    Ok(offset)
}

pub fn read_entry_prefix(
    file: &mut File,
    entry: &ZipEntry,
    file_size: u64,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    let offset = data_offset(file, entry, file_size)?;
    file.seek(SeekFrom::Start(offset)).map_err(|e| {
        tr_owned(
            format!("无法定位条目数据：{e}"),
            format!("Unable to seek to entry data: {e}"),
        )
    })?;
    let bounded = file.take(entry.compressed_size);
    let mut out = Vec::with_capacity(max_bytes.min(entry.size as usize).min(65_536));
    match entry.method {
        0 => {
            bounded
                .take(max_bytes as u64)
                .read_to_end(&mut out)
                .map_err(|e| {
                    tr_owned(
                        format!("读取条目数据失败：{e}"),
                        format!("Failed to read entry data: {e}"),
                    )
                })?;
        }
        8 => {
            let mut decoder = DeflateDecoder::new(bounded).take(max_bytes as u64);
            decoder.read_to_end(&mut out).map_err(|e| {
                tr_owned(
                    format!("解压条目数据失败：{e}"),
                    format!("Failed to decompress entry data: {e}"),
                )
            })?;
        }
        other => {
            return Err(tr_owned(
                format!("不支持的 ZIP 压缩方式（method={other}）。"),
                format!("Unsupported ZIP compression method ({other})."),
            ));
        }
    }
    Ok(out)
}

pub fn extract_entry_to(apk_path: &Path, entry_path: &str, dest_path: &Path) -> Result<u64, String> {
    if entry_path.is_empty() || entry_path.ends_with('/') {
        return Err(tr(
            "请选择具体的包内文件，不支持直接提取目录。",
            "Select a specific file inside the APK; extracting folders directly is not supported.",
        )
        .into());
    }
    let mut file = File::open(apk_path).map_err(|e| {
        tr_owned(
            format!("无法打开 APK 文件：{e}"),
            format!("Unable to open APK file: {e}"),
        )
    })?;
    let archive = read_archive_from_file(&mut file)?;
    let entry = archive
        .entries
        .iter()
        .find(|e| e.path == entry_path && !e.is_dir)
        .ok_or_else(|| tr("APK 中未找到指定条目。", "Entry not found in APK."))?;
    if entry.size > MAX_EXTRACT_BYTES {
        return Err(tr(
            "目标条目超过 512 MiB 导出上限，请使用反编译工具处理。",
            "Entry exceeds the 512 MiB extraction limit. Use Decompile instead.",
        )
        .into());
    }

    let offset = data_offset(&mut file, entry, archive.file_size)?;
    file.seek(SeekFrom::Start(offset)).map_err(|e| {
        tr_owned(
            format!("无法定位条目数据：{e}"),
            format!("Unable to seek to entry data: {e}"),
        )
    })?;
    let limited = file.take(entry.compressed_size);
    let mut reader: Box<dyn Read> = match entry.method {
        0 => Box::new(limited),
        8 => Box::new(DeflateDecoder::new(limited)),
        other => {
            return Err(tr_owned(
                format!("不支持的 ZIP 压缩方式（method={other}）。"),
                format!("Unsupported ZIP compression method ({other})."),
            ))
        }
    };

    if let Some(parent) = dest_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| {
                tr_owned(
                    format!("无法创建输出目录：{e}"),
                    format!("Unable to create output folder: {e}"),
                )
            })?;
        }
    }
    let mut out = File::create(dest_path).map_err(|e| {
        tr_owned(
            format!("无法创建目标文件：{e}"),
            format!("Unable to create destination file: {e}"),
        )
    })?;
    let mut crc = Crc::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    let limit = entry.size.max(MAX_EXTRACT_BYTES).min(MAX_EXTRACT_BYTES);

    loop {
        let n = reader.read(&mut buf).map_err(|e| {
            tr_owned(
                format!("提取文件内容失败：{e}"),
                format!("Failed to extract file contents: {e}"),
            )
        })?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > limit {
            drop(out);
            let _ = std::fs::remove_file(dest_path);
            return Err(tr(
                "解压后大小超过安全上限，已中止提取。",
                "Decompressed size exceeds the safety limit; extraction aborted.",
            )
            .into());
        }
        crc.update(&buf[..n]);
        out.write_all(&buf[..n]).map_err(|e| {
            tr_owned(
                format!("写入目标文件失败：{e}"),
                format!("Failed to write destination file: {e}"),
            )
        })?;
    }
    out.flush().map_err(|e| {
        tr_owned(
            format!("写入目标文件失败：{e}"),
            format!("Failed to write destination file: {e}"),
        )
    })?;
    if crc.sum() != entry.crc32 {
        drop(out);
        let _ = std::fs::remove_file(dest_path);
        return Err(tr(
            "提取文件 CRC-32 校验不一致，APK 条目可能已损坏。",
            "CRC-32 mismatch on extracted file; the APK entry may be corrupt.",
        )
        .into());
    }
    Ok(total)
}

#[cfg(test)]
pub(crate) mod test_util {
    use flate2::{write::DeflateEncoder, Compression, Crc};
    use std::io::Write;

    /// Build a minimal valid ZIP byte buffer from (path, raw_bytes, compress) tuples.
    pub fn build_zip(items: &[(&str, &[u8], bool)]) -> Vec<u8> {
        let mut buf = Vec::new();
        let mut central = Vec::new();
        for &(name, raw, deflate) in items {
            let local_offset = buf.len() as u32;
            let mut crc = Crc::new();
            crc.update(raw);
            let checksum = crc.sum();
            let (method, data): (u16, Vec<u8>) = if deflate {
                let mut enc = DeflateEncoder::new(Vec::new(), Compression::fast());
                enc.write_all(raw).unwrap();
                (8, enc.finish().unwrap())
            } else {
                (0, raw.to_vec())
            };
            let name_bytes = name.as_bytes();

            // Local file header
            buf.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            buf.extend_from_slice(&20u16.to_le_bytes());
            buf.extend_from_slice(&0u16.to_le_bytes());
            buf.extend_from_slice(&method.to_le_bytes());
            buf.extend_from_slice(&0u16.to_le_bytes());
            buf.extend_from_slice(&0u16.to_le_bytes());
            buf.extend_from_slice(&checksum.to_le_bytes());
            buf.extend_from_slice(&(data.len() as u32).to_le_bytes());
            buf.extend_from_slice(&(raw.len() as u32).to_le_bytes());
            buf.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            buf.extend_from_slice(&0u16.to_le_bytes());
            buf.extend_from_slice(name_bytes);
            buf.extend_from_slice(&data);

            // Central directory header
            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&method.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&checksum.to_le_bytes());
            central.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(raw.len() as u32).to_le_bytes());
            central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&local_offset.to_le_bytes());
            central.extend_from_slice(name_bytes);
        }
        let cd_offset = buf.len() as u32;
        let cd_size = central.len() as u32;
        buf.extend_from_slice(&central);

        // End of central directory
        buf.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&(items.len() as u16).to_le_bytes());
        buf.extend_from_slice(&(items.len() as u16).to_le_bytes());
        buf.extend_from_slice(&cd_size.to_le_bytes());
        buf.extend_from_slice(&cd_offset.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn reads_stored_and_deflated_entries_and_extracts_with_crc_check() {
        let dir = tempdir().unwrap();
        let apk = dir.path().join("demo.apk");
        let payload = b"hello world from deflated apk entry".repeat(40);
        let zip = test_util::build_zip(&[
            ("AndroidManifest.xml", b"manifest", false),
            ("classes.dex", &payload, true),
            ("lib/arm64-v8a/libdemo.so", b"so-bytes", false),
        ]);
        fs::write(&apk, zip).unwrap();

        let archive = read_archive(&apk).unwrap();
        assert_eq!(archive.entries.len(), 3);
        assert_eq!(classify_entry("classes.dex"), "dex");
        assert_eq!(classify_entry("lib/arm64-v8a/libdemo.so"), "lib");
        assert_eq!(classify_entry("AndroidManifest.xml"), "meta");

        let mut file = File::open(&apk).unwrap();
        let prefix = read_entry_prefix(&mut file, &archive.entries[1], archive.file_size, 11).unwrap();
        assert_eq!(prefix, b"hello world");

        let dest = dir.path().join("extracted.dex");
        let written = extract_entry_to(&apk, "classes.dex", &dest).unwrap();
        assert_eq!(written, payload.len() as u64);
        assert_eq!(fs::read(&dest).unwrap(), payload);
    }

    #[test]
    fn rejects_non_zip_files() {
        let dir = tempdir().unwrap();
        let bad = dir.path().join("not-a-zip.apk");
        fs::write(&bad, b"plain text file without eocd").unwrap();
        assert!(read_archive(&bad).is_err());
    }
}

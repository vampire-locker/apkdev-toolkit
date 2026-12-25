//! Inspect ELF PT_LOAD segment alignment of native .so libraries inside an APK
//! for Android 16 KB page-size compatibility (64-bit ABIs require p_align >= 16384).
use crate::{
    apk_zip::{self, ZipEntry},
    i18n::{tr, tr_owned},
    verification::{Check, Status},
};
use serde::Serialize;
use std::{fs::File, path::Path};

const ELF_MAGIC: [u8; 4] = [0x7f, b'E', b'L', b'F'];
const ELFCLASS32: u8 = 1;
const ELFCLASS64: u8 = 2;
const ELFDATA2LSB: u8 = 1;
const ELFDATA2MSB: u8 = 2;
const PT_LOAD: u32 = 1;
const PAGE_16K: u64 = 16 * 1024;
const INITIAL_PREFIX: usize = 16 * 1024;
const MAX_HEADER_PREFIX: usize = 2 * 1024 * 1024;

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ElfSummary {
    pub libs_64: usize,
    pub libs_32: usize,
    pub misaligned_64: usize,
    pub errors: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ElfClass {
    Bit32,
    Bit64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ElfInspection {
    class: ElfClass,
    load_alignments: Vec<u64>,
}

fn read_u16(bytes: &[u8], offset: usize, le: bool) -> u16 {
    let pair = [bytes[offset], bytes[offset + 1]];
    if le {
        u16::from_le_bytes(pair)
    } else {
        u16::from_be_bytes(pair)
    }
}

fn read_u32(bytes: &[u8], offset: usize, le: bool) -> u32 {
    let quad = [
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ];
    if le {
        u32::from_le_bytes(quad)
    } else {
        u32::from_be_bytes(quad)
    }
}

fn read_u64(bytes: &[u8], offset: usize, le: bool) -> u64 {
    let oct = [
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
        bytes[offset + 4],
        bytes[offset + 5],
        bytes[offset + 6],
        bytes[offset + 7],
    ];
    if le {
        u64::from_le_bytes(oct)
    } else {
        u64::from_be_bytes(oct)
    }
}

fn program_header_span(bytes: &[u8]) -> Result<(ElfClass, bool, usize, usize, usize), String> {
    if bytes.len() < 52 {
        return Err(tr("ELF 头不完整", "Truncated ELF header").into());
    }
    if bytes[0..4] != ELF_MAGIC {
        return Err(tr("不是有效的 ELF 文件", "Not a valid ELF binary").into());
    }
    let class = match bytes[4] {
        ELFCLASS32 => ElfClass::Bit32,
        ELFCLASS64 => ElfClass::Bit64,
        other => {
            return Err(tr_owned(
                format!("未知的 ELF 位宽标记 ({other})"),
                format!("Unknown ELF class ({other})"),
            ))
        }
    };
    let le = match bytes[5] {
        ELFDATA2LSB => true,
        ELFDATA2MSB => false,
        other => {
            return Err(tr_owned(
                format!("未知的 ELF 字节序 ({other})"),
                format!("Unknown ELF endianness ({other})"),
            ))
        }
    };
    let (phoff, phentsize, phnum, min_ent) = match class {
        ElfClass::Bit64 => {
            if bytes.len() < 64 {
                return Err(tr("64 位 ELF 头不完整", "Truncated 64-bit ELF header").into());
            }
            (
                read_u64(bytes, 32, le),
                read_u16(bytes, 54, le) as usize,
                read_u16(bytes, 56, le) as usize,
                56usize,
            )
        }
        ElfClass::Bit32 => (
            read_u32(bytes, 28, le) as u64,
            read_u16(bytes, 42, le) as usize,
            read_u16(bytes, 44, le) as usize,
            32usize,
        ),
    };
    if phnum == 0 {
        return Err(tr("ELF 未包含程序头表", "ELF contains no program headers").into());
    }
    if phentsize < min_ent {
        return Err(tr_owned(
            format!("ELF 程序头表项过小 ({phentsize})"),
            format!("ELF program header entry too small ({phentsize})"),
        ));
    }
    let table_len = phentsize
        .checked_mul(phnum)
        .ok_or_else(|| tr("ELF 程序头表长度溢出", "ELF program header table length overflow"))?;
    let phoff = usize::try_from(phoff)
        .map_err(|_| tr("ELF 程序头偏移超出范围", "ELF program header offset out of range"))?;
    let end = phoff
        .checked_add(table_len)
        .ok_or_else(|| tr("ELF 程序头范围溢出", "ELF program header range overflow"))?;
    Ok((class, le, phoff, phentsize, end))
}

fn parse_elf(bytes: &[u8]) -> Result<ElfInspection, String> {
    let (class, le, phoff, phentsize, end) = program_header_span(bytes)?;
    if end > bytes.len() {
        return Err(tr(
            "ELF 程序头表超出已读取范围",
            "ELF program header table extends past read buffer",
        )
        .into());
    }
    let mut load_alignments = Vec::new();
    let mut cursor = phoff;
    while cursor < end {
        let p_type = read_u32(bytes, cursor, le);
        if p_type == PT_LOAD {
            let p_align = match class {
                ElfClass::Bit64 => read_u64(bytes, cursor + 48, le),
                ElfClass::Bit32 => read_u32(bytes, cursor + 28, le) as u64,
            };
            load_alignments.push(p_align);
        }
        cursor += phentsize;
    }
    if load_alignments.is_empty() {
        return Err(tr("ELF 未包含 PT_LOAD 段", "ELF contains no PT_LOAD segments").into());
    }
    Ok(ElfInspection {
        class,
        load_alignments,
    })
}

fn inspect_entry(file: &mut File, entry: &ZipEntry, file_size: u64) -> Result<ElfInspection, String> {
    let mut prefix = apk_zip::read_entry_prefix(file, entry, file_size, INITIAL_PREFIX)?;
    let (_, _, _, _, end) = program_header_span(&prefix)?;
    if end > prefix.len() {
        if end > MAX_HEADER_PREFIX {
            return Err(tr(
                "ELF 程序头表偏移过大，超出安全检查范围",
                "ELF program header offset exceeds safe inspection limit",
            )
            .into());
        }
        prefix = apk_zip::read_entry_prefix(file, entry, file_size, end)?;
    }
    parse_elf(&prefix)
}

fn format_align(align: u64) -> String {
    if align > 0 && align % 1024 == 0 {
        format!("{} KB (0x{align:x})", align / 1024)
    } else {
        format!("{align} B (0x{align:x})")
    }
}

pub fn is_native_lib(entry: &ZipEntry) -> bool {
    !entry.is_dir && entry.path.starts_with("lib/") && entry.path.ends_with(".so")
}

pub fn check_apk_elf_alignment(path: &Path) -> (Check, ElfSummary) {
    let mut file = match File::open(path) {
        Ok(f) => f,
        Err(e) => {
            return (
                Check::new(
                    Status::Error,
                    tr_owned(
                        format!("无法打开 APK 进行 16 KB ELF 检查：{e}"),
                        format!("Unable to open APK for 16 KB ELF check: {e}"),
                    ),
                    vec![],
                ),
                ElfSummary::default(),
            );
        }
    };
    let archive = match apk_zip::read_archive_from_file(&mut file) {
        Ok(a) => a,
        Err(e) => {
            return (
                Check::new(
                    Status::Error,
                    tr_owned(
                        format!("无法解析 APK 结构：{e}"),
                        format!("Unable to parse APK structure: {e}"),
                    ),
                    vec![],
                ),
                ElfSummary::default(),
            );
        }
    };

    let mut summary = ElfSummary::default();
    let mut misaligned_details = Vec::new();
    let mut error_details = Vec::new();

    for entry in archive.entries.iter().filter(|e| is_native_lib(e)) {
        match inspect_entry(&mut file, entry, archive.file_size) {
            Ok(info) => match info.class {
                ElfClass::Bit32 => {
                    summary.libs_32 += 1;
                }
                ElfClass::Bit64 => {
                    summary.libs_64 += 1;
                    let bad_min = info
                        .load_alignments
                        .iter()
                        .copied()
                        .filter(|&a| a < PAGE_16K || a % PAGE_16K != 0)
                        .min();
                    if let Some(min_align) = bad_min {
                        summary.misaligned_64 += 1;
                        misaligned_details.push(format!(
                            "{}  (PT_LOAD p_align = {})",
                            entry.path,
                            format_align(min_align)
                        ));
                    }
                }
            },
            Err(reason) => {
                summary.errors += 1;
                error_details.push(format!("{}  ({})", entry.path, reason));
            }
        }
    }

    if summary.misaligned_64 > 0 {
        let mut details = misaligned_details;
        details.extend(error_details);
        let msg = if summary.errors > 0 {
            tr_owned(
                format!(
                    "发现 {} 个 64 位原生库未按 16 KB 对齐，另有 {} 个原生库无法解析。",
                    summary.misaligned_64, summary.errors
                ),
                format!(
                    "Found {} 64-bit native libraries not aligned to 16 KB ({} more could not be parsed).",
                    summary.misaligned_64, summary.errors
                ),
            )
        } else {
            tr_owned(
                format!(
                    "发现 {} / {} 个 64 位原生库的 ELF LOAD 段未按 16 KB 对齐。",
                    summary.misaligned_64, summary.libs_64
                ),
                format!(
                    "Found {} of {} 64-bit native libraries with ELF LOAD segments not aligned to 16 KB.",
                    summary.misaligned_64, summary.libs_64
                ),
            )
        };
        return (Check::new(Status::Misaligned, msg, details), summary);
    }

    if summary.errors > 0 {
        let msg = tr_owned(
            format!(
                "{} 个原生库的 16 KB ELF 检查未完成，请展开详情查看原因。",
                summary.errors
            ),
            format!(
                "16 KB ELF check failed for {} native libraries. Expand details for reasons.",
                summary.errors
            ),
        );
        return (Check::new(Status::Error, msg, error_details), summary);
    }

    if summary.libs_64 == 0 && summary.libs_32 == 0 {
        return (
            Check::new(
                Status::Passed,
                tr(
                    "APK 未包含原生库 (.so)，无需 16 KB ELF 段对齐检查。",
                    "No native libraries (.so) in APK; 16 KB ELF alignment check not required.",
                ),
                vec![],
            ),
            summary,
        );
    }

    if summary.libs_64 == 0 {
        return (
            Check::new(
                Status::Passed,
                tr_owned(
                    format!(
                        "仅包含 {} 个 32 位原生库，无 64 位原生库需要 16 KB ELF 对齐。",
                        summary.libs_32
                    ),
                    format!(
                        "Contains {} 32-bit native libraries only; no 64-bit libraries require 16 KB ELF alignment.",
                        summary.libs_32
                    ),
                ),
                vec![],
            ),
            summary,
        );
    }

    let msg = tr_owned(
        format!(
            "已检查 {} 个 64 位原生库，所有 ELF PT_LOAD 段均满足 16 KB 页面对齐。",
            summary.libs_64
        ),
        format!(
            "Checked {} 64-bit native libraries; all ELF PT_LOAD segments meet 16 KB page alignment.",
            summary.libs_64
        ),
    );
    (Check::new(Status::Passed, msg, vec![]), summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apk_zip::test_util::build_zip;
    use std::fs;
    use tempfile::tempdir;

    fn make_elf64(p_aligns: &[u64]) -> Vec<u8> {
        let phoff = 64u64;
        let phentsize = 56u16;
        let phnum = p_aligns.len() as u16;
        let mut buf = vec![0u8; 64 + p_aligns.len() * 56];
        buf[0..4].copy_from_slice(&ELF_MAGIC);
        buf[4] = ELFCLASS64;
        buf[5] = ELFDATA2LSB;
        buf[32..40].copy_from_slice(&phoff.to_le_bytes());
        buf[54..56].copy_from_slice(&phentsize.to_le_bytes());
        buf[56..58].copy_from_slice(&phnum.to_le_bytes());
        for (i, &align) in p_aligns.iter().enumerate() {
            let base = 64 + i * 56;
            buf[base..base + 4].copy_from_slice(&PT_LOAD.to_le_bytes());
            buf[base + 48..base + 56].copy_from_slice(&align.to_le_bytes());
        }
        buf
    }

    fn make_elf32(p_aligns: &[u32]) -> Vec<u8> {
        let phoff = 52u32;
        let phentsize = 32u16;
        let phnum = p_aligns.len() as u16;
        let mut buf = vec![0u8; 52 + p_aligns.len() * 32];
        buf[0..4].copy_from_slice(&ELF_MAGIC);
        buf[4] = ELFCLASS32;
        buf[5] = ELFDATA2LSB;
        buf[28..32].copy_from_slice(&phoff.to_le_bytes());
        buf[42..44].copy_from_slice(&phentsize.to_le_bytes());
        buf[44..46].copy_from_slice(&phnum.to_le_bytes());
        for (i, &align) in p_aligns.iter().enumerate() {
            let base = 52 + i * 32;
            buf[base..base + 4].copy_from_slice(&PT_LOAD.to_le_bytes());
            buf[base + 28..base + 32].copy_from_slice(&align.to_le_bytes());
        }
        buf
    }

    #[test]
    fn passes_for_16k_and_64k_aligned_64bit_libs_both_stored_and_deflated() {
        let dir = tempdir().unwrap();
        let apk = dir.path().join("aligned.apk");
        let lib16 = make_elf64(&[0x4000, 0x4000]);
        let lib64 = make_elf64(&[0x10000]);
        let lib32 = make_elf32(&[0x1000]);
        let zip = build_zip(&[
            ("lib/arm64-v8a/liba.so", &lib16, false),
            ("lib/x86_64/libb.so", &lib64, true),
            ("lib/armeabi-v7a/libc.so", &lib32, false),
        ]);
        fs::write(&apk, zip).unwrap();

        let (check, summary) = check_apk_elf_alignment(&apk);
        assert_eq!(check.status, Status::Passed);
        assert_eq!(summary.libs_64, 2);
        assert_eq!(summary.libs_32, 1);
        assert_eq!(summary.misaligned_64, 0);
        assert_eq!(summary.errors, 0);
    }

    #[test]
    fn flags_4k_aligned_64bit_so_with_exact_path_and_alignment() {
        let dir = tempdir().unwrap();
        let apk = dir.path().join("misaligned.apk");
        let good = make_elf64(&[0x4000]);
        let bad = make_elf64(&[0x4000, 0x1000]);
        let zip = build_zip(&[
            ("lib/arm64-v8a/libgood.so", &good, false),
            ("lib/arm64-v8a/liblegacy.so", &bad, true),
        ]);
        fs::write(&apk, zip).unwrap();

        let (check, summary) = check_apk_elf_alignment(&apk);
        assert_eq!(check.status, Status::Misaligned);
        assert_eq!(summary.libs_64, 2);
        assert_eq!(summary.misaligned_64, 1);
        assert_eq!(check.details.len(), 1);
        assert!(check.details[0].contains("lib/arm64-v8a/liblegacy.so"));
        assert!(check.details[0].contains("4 KB"));
    }

    #[test]
    fn reports_error_with_reason_when_so_is_corrupt_and_passes_when_no_libs() {
        let dir = tempdir().unwrap();
        let corrupt = dir.path().join("corrupt.apk");
        fs::write(&corrupt, build_zip(&[("lib/arm64-v8a/libbad.so", b"not-elf", false)])).unwrap();
        let (check, summary) = check_apk_elf_alignment(&corrupt);
        assert_eq!(check.status, Status::Error);
        assert_eq!(summary.errors, 1);
        assert!(check.details[0].contains("libbad.so"));

        let pure_dex = dir.path().join("pure.apk");
        fs::write(&pure_dex, build_zip(&[("classes.dex", b"dex", true)])).unwrap();
        let (check, summary) = check_apk_elf_alignment(&pure_dex);
        assert_eq!(check.status, Status::Passed);
        assert_eq!(summary.libs_64, 0);
        assert_eq!(summary.libs_32, 0);
    }
}

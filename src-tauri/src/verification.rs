//! A negative APK check is a finding. An unavailable tool or unreadable input
//! means that the corresponding check could not complete.
use crate::{
    elf::{check_apk_elf_alignment, ElfSummary},
    environment::{Environment, ToolError},
    i18n::{tr, tr_owned},
    paths::tool_path,
};
use serde::Serialize;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Passed,
    Misaligned,
    Unsigned,
    Invalid,
    Unavailable,
    Error,
}

#[derive(Debug, Serialize)]
pub struct Check {
    pub status: Status,
    pub message: String,
    pub details: Vec<String>,
}

impl Check {
    pub(crate) fn new(status: Status, message: impl Into<String>, details: Vec<String>) -> Self {
        Self {
            status,
            message: message.into(),
            details,
        }
    }

    pub fn failure(&self) -> Box<dyn std::error::Error + Send + Sync> {
        if self.status == Status::Unavailable {
            ToolError(self.message.clone()).into()
        } else {
            self.message.clone().into()
        }
    }

    pub fn ensure_passed(&self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if self.status == Status::Passed {
            Ok(())
        } else {
            Err(self.failure())
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub alignment: Check,
    #[serde(rename = "nativeElf")]
    pub native_elf: Check,
    #[serde(rename = "elfSummary")]
    pub elf_summary: ElfSummary,
    pub signature: Check,
    #[serde(rename = "canAutoAlign")]
    pub can_auto_align: bool,
}

impl Report {
    pub fn ensure_passed(&self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let failed: Vec<_> = [&self.alignment, &self.signature]
            .into_iter()
            .filter(|item| item.status != Status::Passed)
            .collect();
        if failed.is_empty() {
            return Ok(());
        }
        let message = failed
            .iter()
            .map(|item| item.message.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        if failed.iter().any(|item| item.status == Status::Unavailable) {
            return Err(ToolError(message).into());
        }
        Err(message.into())
    }
}

fn run_check(
    env: &mut Environment,
    source: &Path,
    tool: &str,
    args: &[&str],
    parse: fn(bool, Vec<String>) -> Check,
) -> Check {
    let mut command = match env.require(tool) {
        Ok(cmd) => cmd,
        Err(e) => return Check::new(Status::Unavailable, e.to_string(), vec![]),
    };
    command.args(args).arg(tool_path(source));
    env.trace(&command, tr("命令", "CMD"));
    let output = match command.output() {
        Ok(output) => output,
        Err(e) => {
            return Check::new(
                Status::Unavailable,
                tr_owned(
                    format!("无法执行 {tool}，{e}"),
                    format!("Unable to run {tool}: {e}"),
                ),
                vec![],
            )
        }
    };
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let lines = stdout
        .lines()
        .chain(stderr.lines())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    parse(output.status.success(), lines)
}

fn parse_alignment(success: bool, lines: Vec<String>) -> Check {
    if success {
        return Check::new(
            Status::Passed,
            tr(
                "ZIP 对齐已通过，无需再次对齐。",
                "ZIP alignment passed; no realignment needed.",
            ),
            vec![],
        );
    }
    // A nonzero exit alone can also indicate a broken ZIP or an I/O error.
    let bad: Vec<_> = lines
        .iter()
        .filter(|line| {
            line.rsplit_once(" (BAD - ").is_some_and(|(_, offset)| {
                offset
                    .strip_suffix(')')
                    .is_some_and(|n| n.parse::<u64>().is_ok())
            })
        })
        .cloned()
        .collect();
    if bad.is_empty() || !lines.iter().any(|line| line == "Verification FAILED") {
        return Check::new(
            Status::Error,
            tr(
                "无法完成 ZIP 对齐检查，请确认文件可读且为有效的 APK。",
                "Unable to complete ZIP alignment check. Make sure the file is readable and a valid APK.",
            ),
            lines,
        );
    }
    Check::new(
        Status::Misaligned,
        tr_owned(
            format!("发现 {} 个未对齐的 ZIP 条目。", bad.len()),
            format!("Found {} misaligned ZIP entries.", bad.len()),
        ),
        bad,
    )
}

fn parse_signature(success: bool, lines: Vec<String>) -> Check {
    if success {
        let schemes = lines
            .iter()
            .filter_map(|line| {
                let rest = line.strip_prefix("Verified using ")?;
                rest.ends_with(": true")
                    .then(|| rest.split_whitespace().next())
                    .flatten()
            })
            .collect::<Vec<_>>();
        let summary = if schemes.is_empty() {
            tr("APK 签名验证通过。", "APK signature verified.").to_string()
        } else {
            tr_owned(
                format!("APK 签名验证通过，使用 {}。", schemes.join("、")),
                format!("APK signature verified using {}.", schemes.join(", ")),
            )
        };
        return Check::new(Status::Passed, summary, lines);
    }
    let errors: Vec<_> = lines
        .iter()
        .filter_map(|line| line.strip_prefix("ERROR: "))
        .collect();
    if !errors.is_empty()
        && errors.iter().all(|e| {
            matches!(
                *e,
                "Missing META-INF/MANIFEST.MF" | "No JAR signatures" | "No signatures"
            )
        })
    {
        return Check::new(
            Status::Unsigned,
            tr("未检测到可验证的 APK 签名。", "No verifiable APK signature detected."),
            lines,
        );
    }
    if lines.iter().any(|s| s == "DOES NOT VERIFY") {
        return Check::new(
            Status::Invalid,
            tr(
                "APK 签名验证未通过，请检查签名详情。",
                "APK signature verification failed. Check the details below.",
            ),
            lines,
        );
    }
    Check::new(
        Status::Error,
        tr(
            "无法完成签名检查，请确认 APK 格式及清单是否有效。",
            "Unable to complete signature check. Make sure the APK archive and manifest are valid.",
        ),
        lines,
    )
}

pub fn alignment(env: &mut Environment, source: &Path) -> Check {
    run_check(
        env,
        source,
        "zipalign",
        &["-c", "-v", "-P", "16", "4"],
        parse_alignment,
    )
}

pub fn signature(env: &mut Environment, source: &Path, log: &dyn Fn(&str)) -> Check {
    log(tr("验证 APK 签名", "Verifying APK signature"));
    let signature = run_check(
        env,
        source,
        "apksigner",
        &["verify", "--verbose", "--print-certs"],
        parse_signature,
    );
    log(&signature.message);
    for detail in &signature.details {
        log(detail);
    }
    signature
}

pub fn verify(env: &mut Environment, source: &Path, log: &dyn Fn(&str)) -> Report {
    log(tr("检查 ZIP 对齐", "Checking ZIP alignment"));
    let alignment = alignment(env, source);
    log(&alignment.message);
    for detail in &alignment.details {
        log(detail);
    }
    log(tr(
        "检查原生库 16 KB ELF 段对齐",
        "Checking 16 KB ELF segment alignment for native libraries",
    ));
    let (native_elf, elf_summary) = check_apk_elf_alignment(source);
    log(&native_elf.message);
    for detail in &native_elf.details {
        log(detail);
    }
    let signature = signature(env, source, log);
    // This is a recommendation only. It never changes either check result.
    let can_auto_align = alignment.status == Status::Misaligned
        && matches!(signature.status, Status::Unsigned | Status::Passed)
        && env
            .signer_alignment(false)
            .is_some_and(|info| info.confirmed());
    if can_auto_align {
        if signature.status == Status::Passed {
            log(tr(
                "重新签名会替换现有签名并自动对齐资源。如需覆盖安装，请使用原签名证书。",
                "Re-signing replaces the existing signature and aligns resources automatically. Use the original certificate for in-place updates.",
            ));
        } else {
            log(tr(
                "当前 apksigner 默认会在签名时对齐普通资源和原生库，可直接签名。",
                "This apksigner aligns resources and native libraries automatically during signing; you can sign directly.",
            ));
        }
    }
    Report {
        alignment,
        native_elf,
        elf_summary,
        signature,
        can_auto_align,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn lines(s: &str) -> Vec<String> {
        s.lines().map(str::to_owned).collect()
    }

    #[test]
    fn only_count_actual_bad_entries() {
        let data="42 res/BAD.png (OK)\n45 res/bad name.png (BAD - 1)\n66 lib/arm64-v8a/libx.so (BAD - 66)\nVerification FAILED";
        let check = parse_alignment(false, lines(data));
        assert_eq!(check.status, Status::Misaligned);
        assert_eq!(check.details.len(), 2);
        assert!(check.details[0].contains("bad name.png"));
        assert_eq!(
            parse_alignment(false, lines("Unable to open 'bad.apk' for verification")).status,
            Status::Error
        );
        assert_eq!(
            parse_alignment(true, lines("Verification successful")).status,
            Status::Passed
        );
    }

    #[test]
    fn unsigned_invalid_and_unreadable_are_different_results() {
        assert_eq!(
            parse_signature(
                false,
                lines("DOES NOT VERIFY\nERROR: Missing META-INF/MANIFEST.MF")
            )
            .status,
            Status::Unsigned
        );
        assert_eq!(
            parse_signature(
                false,
                lines("DOES NOT VERIFY\nERROR: SHA-256 digest mismatch")
            )
            .status,
            Status::Invalid
        );
        assert_eq!(
            parse_signature(false, lines("Malformed APK: not a ZIP archive")).status,
            Status::Error
        );
        let valid=parse_signature(true,lines("Verifies\nVerified using v1 scheme (JAR signing): false\nVerified using v2 scheme (APK Signature Scheme v2): true\nSigner #1 certificate SHA-256 digest: ABC"));
        assert!(valid.message.contains("v2") && !valid.message.contains("v1"));
        assert!(valid.details.last().unwrap().contains("ABC"));
    }

    #[test]
    fn standalone_sign_requires_a_verified_product() {
        for status in [
            Status::Unsigned,
            Status::Invalid,
            Status::Unavailable,
            Status::Error,
        ] {
            let check = Check::new(status, "unverified", vec![]);
            let error = check.ensure_passed().unwrap_err();
            assert_eq!(error.is::<ToolError>(), status == Status::Unavailable);
        }
        assert!(Check::new(Status::Passed, "verified", vec![])
            .ensure_passed()
            .is_ok());
    }

    #[test]
    fn both_checks_must_pass_for_cli_and_release() {
        for a in [
            Status::Passed,
            Status::Misaligned,
            Status::Unavailable,
            Status::Error,
        ] {
            for s in [
                Status::Passed,
                Status::Unsigned,
                Status::Invalid,
                Status::Unavailable,
            ] {
                let report = Report {
                    can_auto_align: true,
                    alignment: Check::new(a, "zip", vec![]),
                    native_elf: Check::new(Status::Passed, "elf", vec![]),
                    elf_summary: ElfSummary::default(),
                    signature: Check::new(s, "sign", vec![]),
                };
                let result = report.ensure_passed();
                assert_eq!(result.is_ok(), a == Status::Passed && s == Status::Passed);
                if let Err(e) = result {
                    assert_eq!(
                        e.is::<ToolError>(),
                        a == Status::Unavailable || s == Status::Unavailable
                    );
                }
            }
        }
    }
}

use crate::{
    command_log::format_command,
    environment::{Environment, ToolError},
    i18n::{tr, tr_owned},
    output::{staged, Confirm},
    paths::{expand, tool_path},
    profiles::{self, ExpectedKey, Profile},
    smali,
    verification::{self, Report, Status},
};
use serde::{Deserialize, Serialize};
use std::error::Error;
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use tempfile::Builder;

type Result<T = ()> = std::result::Result<T, Box<dyn Error + Send + Sync>>;
type Log<'a> = &'a (dyn Fn(&str) + Sync);

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Outcome {
    Cancelled,
    Output(String),
    Verification(Report),
    Inspection {
        badging: Vec<String>,
        bytes: u64,
    },
    Signed {
        output: String,
        alias: String,
        signature: verification::Check,
    },
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Action {
    Inspect,
    Decode,
    Merge,
    DecodeMerge,
    Build,
    Align,
    Sign,
    Verify,
    Release,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub action: Action,
    pub input: String,
    #[serde(default)]
    pub output: String,
    #[serde(default)]
    pub signing: Signing,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Signing {
    pub config: String,
    pub profile: String,
    pub keystore: String,
    pub alias: String,
    pub expected: Option<ExpectedKey>,
    pub store_password: String,
    pub key_password: String,
}

impl Signing {
    fn prepare(&self, command: &mut Command) -> Result<String> {
        let profile = if self.keystore.is_empty() {
            let profile = profiles::selected(&self.config, &self.profile)?;
            if let Some(expected) = &self.expected {
                if tool_path(&profile.keystore).to_string_lossy() != expected.keystore
                    || profile.alias != expected.alias
                {
                    return Err(tr(
                        "签名配置已发生变化，请刷新并确认密钥库和别名。",
                        "Signing configuration has changed. Please refresh and confirm the keystore and alias.",
                    )
                    .into());
                }
            }
            profile
        } else {
            Profile {
                keystore: expand(&self.keystore),
                alias: self.alias.clone(),
                ..Profile::default()
            }
        };
        profile.validate()?;
        command
            .arg("sign")
            .arg("--ks")
            .arg(tool_path(&profile.keystore))
            .arg("--ks-key-alias")
            .arg(&profile.alias);
        for (flag, var, provided, configured) in [
            (
                "--ks-pass",
                "APKDEV_SIGN_STORE",
                &self.store_password,
                profile.store_pass_env,
            ),
            (
                "--key-pass",
                "APKDEV_SIGN_KEY",
                &self.key_password,
                profile.key_pass_env,
            ),
        ] {
            if !provided.is_empty() {
                command
                    .env(var, provided)
                    .arg(flag)
                    .arg(format!("env:{var}"));
            } else if let Some(key) = configured {
                if std::env::var_os(&key).is_none_or(|s| s.is_empty()) {
                    return Err(tr(
                        "签名配置指定的口令环境变量未设置，请直接输入口令或检查配置",
                        "The password environment variable in the signing profile is not set. Enter the password directly or check your config.",
                    )
                    .into());
                }
                command.arg(flag).arg(format!("env:{key}"));
            } else if flag == "--ks-pass" {
                return Err(tr(
                    "请填写密钥库口令，或通过配置中的 store_pass_env 提供",
                    "Enter the keystore password, or configure store_pass_env in your profile.",
                )
                .into());
            }
        }
        Ok(profile.alias)
    }
}

#[derive(Default)]
struct Diagnostics {
    badging: Vec<String>,
    has_output: bool,
    password_error: bool,
}

fn stream(reader: impl Read, log: Log, inspect: bool) -> std::io::Result<Diagnostics> {
    let mut diagnostics = Diagnostics::default();
    for line in BufReader::new(reader).split(b'\n') {
        let bytes = line?;
        let line = String::from_utf8_lossy(&bytes);
        if !inspect
            || [
                "package:",
                "sdkVersion:",
                "targetSdkVersion:",
                "application-label:",
                "application-label-zh",
                "application-label-en:",
                "application:",
                "launchable-activity:",
                "native-code:",
                "uses-permission:",
                "uses-permission-sdk-",
            ]
            .iter()
            .any(|f| line.starts_with(f))
        {
            diagnostics.has_output |= !line.trim().is_empty();
            diagnostics.password_error |= line.contains("password was incorrect")
                || line.contains("Cannot recover key")
                || line.contains("Failed to obtain key with alias") && line.contains("password");
            if inspect {
                diagnostics.badging.push(line.trim_end().to_owned());
            }
            log(line.trim_end());
        }
    }
    Ok(diagnostics)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Inspect,
    Decode,
    Build,
    Align,
    Sign,
}

impl Step {
    fn label(self) -> &'static str {
        match self {
            Step::Inspect => tr("读取 APK 信息", "Reading APK info"),
            Step::Decode => tr("反编译 APK", "Decompiling APK"),
            Step::Build => tr("回编工程", "Rebuilding project"),
            Step::Align => tr("对齐 APK", "Aligning APK"),
            Step::Sign => tr("签名 APK", "Signing APK"),
        }
    }
}

fn execute(command: &mut Command, step: Step, log: Log) -> Result<Vec<String>> {
    let label = step.label();
    log(label);
    log(&format!("{} {}", tr("[命令]", "[CMD]"), format_command(command)));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            ToolError(tr_owned(
                format!("无法启动{label}所需的工具。{e}"),
                format!("Unable to start tool required for {label}: {e}"),
            ))
        })?;
    let stderr = child.stderr.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let result = std::thread::scope(|scope| {
        let err = scope.spawn(move || stream(stderr, log, false));
        let out = stream(stdout, log, step == Step::Inspect);
        (out, err.join().unwrap())
    });
    let status = child.wait()?;
    let (out, err) = (result.0?, result.1?);
    if !status.success() {
        if step == Step::Sign && (err.password_error || out.password_error) {
            return Err(tr(
                "无法解锁密钥，请检查密钥库口令和私钥口令后重试。",
                "Unable to unlock the key. Check your keystore and key passwords and try again.",
            )
            .into());
        }
        let hint = if err.has_output || out.has_output {
            tr(
                "请查看执行日志中的工具输出。",
                "Check the tool output in the execution log.",
            )
        } else {
            tr(
                "工具未返回详细原因。",
                "The tool did not report a detailed reason.",
            )
        };
        return Err(tr_owned(
            format!("{label}失败（{status}）。{hint}"),
            format!("{label} failed ({status}). {hint}"),
        )
        .into());
    }
    Ok(out.badging)
}

fn apktool(env: &mut Environment, mode: &str, source: &Path, output: &Path, log: Log) -> Result {
    let mut command = env.require("apktool")?;
    command.arg(mode);
    if let Some(path) = std::env::var_os("APKDEV_FRAME_PATH") {
        command.arg("-p").arg(tool_path(Path::new(&path)));
    }
    execute(
        command
            .arg("-o")
            .arg(tool_path(output))
            .arg(tool_path(source)),
        if mode == "b" {
            Step::Build
        } else {
            Step::Decode
        },
        log,
    )?;
    if mode == "d" && !output.join("apktool.yml").is_file() {
        return Err(tr(
            "反编译结果缺少 apktool.yml",
            "Decompiled output is missing apktool.yml.",
        )
        .into());
    }
    Ok(())
}

// Only rewrite an APK when zipalign actually found a misaligned entry.
// A standalone align command still promises a new output at the requested path.
fn align_if_needed(env: &mut Environment, source: &Path, output: &Path, log: Log) -> Result<bool> {
    log(tr("检查 ZIP 对齐", "Checking ZIP alignment"));
    let check = verification::alignment(env, source);
    log(&check.message);
    match check.status {
        Status::Passed => Ok(false),
        Status::Misaligned => {
            execute(
                env.require("zipalign")?
                    .args(["-P", "16", "4"])
                    .arg(tool_path(source))
                    .arg(tool_path(output)),
                Step::Align,
                log,
            )?;
            Ok(true)
        }
        _ => {
            for line in &check.details {
                log(line);
            }
            Err(check.failure())
        }
    }
}

// Never follow project links into other directories. For merge, read smali directly
// from the source so a case-insensitive staging volume cannot clobber a class.
fn copy_project(source: &Path, dest: &Path, merge: bool, stage: &Path, lock: &Path) -> Result {
    let mut dirs = vec![(source.to_owned(), dest.to_owned())];
    while let Some((from, to)) = dirs.pop() {
        if from != source {
            fs::create_dir(&to)?;
        }
        for entry in fs::read_dir(&from)? {
            let entry = entry?;
            let name = entry.file_name();
            let path = entry.path();
            if path == stage || path == lock {
                continue;
            }
            if from == source
                && (if merge {
                    smali::is_smali_tree(&name)
                } else {
                    name == "build" || name == "dist"
                })
            {
                continue;
            }
            let target = to.join(&name);
            let kind = entry.file_type()?;
            if kind.is_dir() {
                dirs.push((path, target));
            } else if kind.is_file() {
                if fs::symlink_metadata(&target).is_ok() {
                    return Err(tr_owned(
                        format!("工程文件路径冲突，已停止复制 {}", path.display()),
                        format!("Project path conflict; stopped copying {}", path.display()),
                    )
                    .into());
                }
                fs::copy(&path, target)?;
            } else {
                return Err(tr_owned(
                    format!("工程含符号链接或特殊文件 {}", path.display()),
                    format!(
                        "Project contains a symbolic link or special file: {}",
                        path.display()
                    ),
                )
                .into());
            }
        }
    }
    Ok(())
}

// Apktool can omit the system framework when decoding an APK without a resource
// table. aapt2 still needs it to link android:* attributes in the text manifest.
// Only amend the isolated build copy, never the source or an existing mapping.
fn prepare_manifest_only(copy: &Path, log: Log) -> Result {
    if copy.join("res").exists() || copy.join("resources.arsc").exists() {
        return Ok(());
    }
    let manifest = copy.join("AndroidManifest.xml");
    if !fs::read_to_string(manifest)
        .is_ok_and(|text| text.contains("http://schemas.android.com/apk/res/android"))
    {
        return Ok(());
    }
    let path = copy.join("apktool.yml");
    let mut yaml = fs::read_to_string(&path)?;
    if yaml
        .lines()
        .any(|line| line.trim_start().starts_with("usesFramework:"))
        || !yaml
            .lines()
            .any(|line| line.starts_with("version: 3.") || line.starts_with("version: 2.12."))
    {
        return Ok(());
    }
    log(tr(
        "在临时副本中为无资源表的清单补充 Android 系统框架",
        "Added Android framework reference to temporary copy for resource-less manifest",
    ));
    yaml.push_str("\nusesFramework:\n  ids:\n  - 1\n");
    fs::write(path, yaml)?;
    Ok(())
}

fn build(
    env: &mut Environment,
    src: &Path,
    stage: &Path,
    lock: &Path,
    apk: &Path,
    log: Log,
) -> Result {
    if !src.join("apktool.yml").is_file() {
        return Err(tr("工程缺少 apktool.yml", "Project is missing apktool.yml.").into());
    }
    log(tr(
        "复制工程到临时目录",
        "Copying project to staging directory",
    ));
    let copy = stage.join("project");
    fs::create_dir(&copy)?;
    copy_project(src, &copy, false, stage, lock)?;
    prepare_manifest_only(&copy, log)?;
    apktool(env, "b", &copy, apk, log)?;
    if !apk.is_file() {
        return Err(tr("回编未生成 APK", "Rebuild did not produce an APK.").into());
    }
    Ok(())
}

pub fn run(request: Request, log: Log, confirm: Option<Confirm<'_>>) -> Result<Outcome> {
    use Action::*;
    let action = request.action;
    let mut env = Environment::with_log(log);
    let input = expand(&request.input);
    if request.input.trim().is_empty() {
        return Err(tr("请选择输入文件或目录", "Select an input file or folder.").into());
    }
    let src = input.canonicalize().map_err(|e| {
        tr_owned(
            format!("无法读取 {}，{e}", input.display()),
            format!("Unable to read {}: {e}", input.display()),
        )
    })?;
    let project = matches!(action, Build | Release | Merge);
    if project && !src.is_dir() {
        return Err(tr("请选择工程目录", "Select a project folder.").into());
    }
    if !project && !src.is_file() {
        return Err(tr("请选择 APK 文件", "Select an APK file.").into());
    }
    if action == Inspect {
        let badging = execute(
            env.require("aapt")?
                .args(["dump", "badging"])
                .arg(tool_path(&src)),
            Step::Inspect,
            log,
        )?;
        return Ok(Outcome::Inspection {
            badging,
            bytes: src.metadata()?.len(),
        });
    }
    if action == Verify {
        return Ok(Outcome::Verification(verification::verify(
            &mut env, &src, log,
        )));
    }
    let directory = matches!(action, Merge | Decode | DecodeMerge);
    let mut signed = None;
    let result = staged(
        &src,
        directory,
        &request.output,
        confirm,
        |stage, product, lock| {
            match action {
                Merge => {
                    if let (Ok(exe), Some(parent), Some(name)) =
                        (std::env::current_exe(), stage.parent(), product.file_name())
                    {
                        let mut cli = Command::new(tool_path(&exe));
                        cli.args(["--cli", "smali", "merge"])
                            .arg(tool_path(&src))
                            .arg("-o")
                            .arg(tool_path(&parent.join(name)));
                        log(&format!(
                            "{} {}",
                            tr("[内置合并，等效命令]", "[Built-in merge, equivalent]"),
                            format_command(&cli)
                        ));
                    }
                    fs::create_dir(product)?;
                    smali::merge_into(&src, product, log)?;
                    log(tr(
                        "复制工程中的其他文件",
                        "Copying remaining project files",
                    ));
                    copy_project(&src, product, true, stage, lock)?;
                }
                Decode | DecodeMerge => {
                    apktool(&mut env, "d", &src, product, log)?;
                    if action == DecodeMerge {
                        log(tr(
                            "合并 smali（内置操作，无外部命令）",
                            "Merging smali (built-in operation)",
                        ));
                        smali::merge_project(product, log)?;
                    }
                }
                Build => build(&mut env, &src, stage, lock, product, log)?,
                Align => {
                    if !align_if_needed(&mut env, &src, product, log)? {
                        fs::copy(&src, product)?;
                        log(tr(
                            "已按原样复制 APK，文件内容保持不变。",
                            "Copied APK as-is; file contents unchanged.",
                        ));
                    }
                }
                Sign | Release => {
                    let mut signer = env.require("apksigner")?;
                    let alias = request.signing.prepare(&mut signer)?;
                    signer.arg("--out").arg(tool_path(product));
                    if action == Sign {
                        execute(signer.arg(tool_path(&src)), Step::Sign, log)?;
                        // Fail inside staging, before an invalid product can replace a good APK.
                        let signature = verification::signature(&mut env, product, log);
                        signature.ensure_passed()?;
                        signed = Some((alias, signature));
                        return Ok(());
                    }
                    env.require("apktool")?;
                    env.require("zipalign")?;
                    let unsigned = stage.join("unsigned.apk");
                    let aligned = stage.join("aligned.apk");
                    build(&mut env, &src, stage, lock, &unsigned, log)?;
                    let alignment = align_if_needed(&mut env, &unsigned, &aligned, log);
                    let keep_aligned = matches!(alignment, Ok(true));
                    let result = alignment.and_then(|changed| {
                        let input = if changed { &aligned } else { &unsigned };
                        execute(signer.arg(tool_path(input)), Step::Sign, log)?;
                        let report = verification::verify(&mut env, product, log);
                        report.ensure_passed()?;
                        signed = Some((alias, report.signature));
                        Ok(())
                    });
                    if let Err(error) = result {
                        let salvage = Builder::new()
                            .prefix("apkdev-release-")
                            .tempdir_in(stage.parent().unwrap())?
                            .keep();
                        log(&tr_owned(
                            format!("可重试的中间文件保留在 {}", tool_path(&salvage).display()),
                            format!(
                                "Intermediate artifacts kept for retry at {}",
                                tool_path(&salvage).display()
                            ),
                        ));
                        fs::rename(unsigned, salvage.join("unsigned.apk"))?;
                        if keep_aligned {
                            fs::rename(aligned, salvage.join("aligned.apk"))?;
                        }
                        return Err(error);
                    }
                }
                _ => unreachable!(),
            }
            Ok(())
        },
    )?;
    let Some(result) = result else {
        return Ok(Outcome::Cancelled);
    };
    let result = tool_path(&result);
    log(&tr_owned(
        format!("输出到 {}", result.display()),
        format!("Output saved to {}", result.display()),
    ));
    let output = result.to_string_lossy().into_owned();
    match signed {
        Some((alias, signature)) => Ok(Outcome::Signed {
            output,
            alias,
            signature,
        }),
        None => Ok(Outcome::Output(output)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn manifest_only_fills_missing_framework_preserving_existing_mappings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("apktool.yml");
        fs::write(
            dir.path().join("AndroidManifest.xml"),
            r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android"/>"#,
        )
        .unwrap();
        fs::write(&path, "version: 3.0.3\n").unwrap();
        prepare_manifest_only(dir.path(), &|_| {}).unwrap();
        assert!(fs::read_to_string(&path)
            .unwrap()
            .contains("usesFramework:\n  ids:\n  - 1"));
        let custom = "version: 3.0.3\nusesFramework:\n  ids: [1, 2]\n";
        fs::write(&path, custom).unwrap();
        prepare_manifest_only(dir.path(), &|_| panic!("unexpected rewrite")).unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), custom);
    }

    #[test]
    fn merge_rejects_nested_dest_and_malformed_classes_without_publishing() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("输入");
        fs::create_dir_all(src.join("smali")).unwrap();
        fs::write(src.join("smali/bad.smali"), "bad").unwrap();
        let request = |dest: &Path| Request {
            action: Action::Merge,
            input: src.to_str().unwrap().into(),
            output: dest.to_str().unwrap().into(),
            signing: Signing::default(),
        };
        let out = dir.path().join("out");
        assert!(run(request(&out), &|_| {}, None)
            .unwrap_err()
            .to_string()
            .contains(".class"));
        assert!(!out.exists());
        assert!(run(request(&src.join("copy/out")), &|_| {}, None)
            .unwrap_err()
            .to_string()
            .contains("以外"));
        assert!(!src.join("copy").exists());
        assert!(src.join("smali/bad.smali").exists());
    }

    #[test]
    fn merge_preserves_resources_and_skips_non_projects_before_copying() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source");
        let dest = dir.path().join("result");
        let request = || Request {
            action: Action::Merge,
            input: source.to_str().unwrap().into(),
            output: dest.to_str().unwrap().into(),
            signing: Signing::default(),
        };
        fs::create_dir_all(source.join("assets")).unwrap();
        fs::write(source.join("assets/data.txt"), "keep").unwrap();
        assert!(run(
            request(),
            &|line| assert!(line.starts_with("[内置合并")),
            None
        )
        .unwrap_err()
        .to_string()
        .contains("未找到 smali"));
        assert!(!dest.exists());
        fs::create_dir(source.join("smali_classes2")).unwrap();
        fs::write(source.join("smali_classes2/A.smali"), ".class public LA;").unwrap();
        run(request(), &|_| {}, None).unwrap();
        assert_eq!(
            fs::read_to_string(dest.join("assets/data.txt")).unwrap(),
            "keep"
        );
        assert!(dest.join("smali/A.smali").is_file());
        assert!(!dest.join("smali_classes2").exists());
    }

    #[test]
    fn renamed_alias_requires_another_preview() {
        let dir = tempfile::tempdir().unwrap();
        let key = dir.path().join("test.jks");
        let config = dir.path().join("profiles.json");
        fs::write(&key, b"fixture").unwrap();
        fs::write(
            &config,
            r#"{"profiles":{"release":{"keystore":"test.jks","alias":"now"}}}"#,
        )
        .unwrap();
        let mut signing = Signing {
            config: config.to_str().unwrap().into(),
            expected: Some(ExpectedKey {
                keystore: tool_path(&key).to_string_lossy().into_owned(),
                alias: "old".into(),
            }),
            store_password: "temporary".into(),
            ..Default::default()
        };
        let mut command = Command::new("apksigner");
        assert!(signing
            .prepare(&mut command)
            .unwrap_err()
            .to_string()
            .contains("刷新"));
        assert_eq!(command.get_args().len(), 0);
        signing.expected.as_mut().unwrap().alias = "now".into();
        signing.prepare(&mut command).unwrap();
        assert!(command.get_args().any(|v| v == "now"));
        fs::remove_file(key).unwrap();
        assert!(signing.prepare(&mut Command::new("apksigner")).is_err());
    }

    #[test]
    fn passwords_are_passed_only_in_the_child_environment() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("key.jks");
        fs::write(&file, b"test").unwrap();
        let config = dir.path().join("profiles.json");
        fs::write(
            &config,
            r#"{"profiles":{"release":{"keystore":"key.jks","alias":"test"}}}"#,
        )
        .unwrap();
        let options = Signing {
            config: config.to_str().unwrap().into(),
            store_password: "secret value".into(),
            ..Default::default()
        };
        let mut cmd = Command::new("apksigner");
        options.prepare(&mut cmd).unwrap();
        assert!(!cmd
            .get_args()
            .any(|s| s.to_string_lossy().contains("secret value")));
        assert!(cmd
            .get_envs()
            .any(|(_, v)| v.is_some_and(|v| v == "secret value")));
        assert!(cmd.get_args().any(|s| s == file.as_os_str()));
    }
}

//! Terminal entry to the same operations as the desktop UI.
use super::operations::{self, Action, Request, Signing};
use std::io::{self, IsTerminal, Write};
const USAGE:&str="用法  apkdev --cli <命令> [输入路径] [-o 输出路径] [--config 配置文件] [--profile 名称]
命令  doctor | inspect | decode | smali merge | build | align | sign | verify | flow decode-merge | flow release
签名口令由配置中的 store_pass_env 和 key_pass_env 指定。";

pub fn run(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    let action = match args.next().as_deref() {
        Some("doctor") => {
            let checks = super::check_tools();
            for c in &checks {
                println!(
                    "{} {}  {}",
                    if c.available { "✓" } else { "×" },
                    c.name,
                    c.detail
                );
                if let Some(info) = c.signer_alignment {
                    let describe = |value| match value {
                        Some(true) => "支持",
                        Some(false) => "未默认启用",
                        None => "未确认",
                    };
                    println!(
                        "  普通资源自动对齐 {}，原生库 16 KB 自动对齐 {}",
                        describe(info.resources),
                        describe(info.native_16k)
                    );
                }
            }
            if checks.iter().any(|c| !c.available) {
                return Err("部分组件不可用".into());
            }
            return Ok(());
        }
        Some("--help" | "-h") | None => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("inspect") => Action::Inspect,
        Some("decode") => Action::Decode,
        Some("smali") if args.next().as_deref() == Some("merge") => Action::Merge,
        Some("build") => Action::Build,
        Some("align") => Action::Align,
        Some("sign") => Action::Sign,
        Some("verify") => Action::Verify,
        Some("flow") => match args.next().as_deref() {
            Some("release") => Action::Release,
            Some("decode-merge") => Action::DecodeMerge,
            _ => return Err(USAGE.into()),
        },
        _ => return Err(USAGE.into()),
    };
    let mut req = Request {
        action,
        input: String::new(),
        output: String::new(),
        signing: Signing::default(),
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-o" | "--out" => req.output = args.next().ok_or(USAGE)?,
            "--profile" => req.signing.profile = args.next().ok_or(USAGE)?,
            "--config" => req.signing.config = args.next().ok_or(USAGE)?,
            _ if !arg.starts_with('-') && req.input.is_empty() => req.input = arg,
            _ => return Err(USAGE.into()),
        }
    }
    let confirm = |title: &str, message: &str, _: &str| {
        eprint!("{title}\n{message}\n[y/N] ");
        let mut response = String::new();
        io::stderr().flush().is_ok()
            && io::stdin().read_line(&mut response).is_ok()
            && matches!(response.trim().to_ascii_lowercase().as_str(), "y" | "yes")
    };
    let interactive = io::stdin().is_terminal() && io::stderr().is_terminal();
    let prompt = interactive.then_some(&confirm as super::output::Confirm<'_>);
    match operations::run(req, &|msg| println!("{msg}"), prompt).map_err(|e| e.to_string())? {
        operations::Outcome::Verification(report) => {
            report.ensure_passed().map_err(|e| e.to_string())
        }
        operations::Outcome::Cancelled => Err("已取消，未改动原输出。".into()),
        operations::Outcome::Output(_)
        | operations::Outcome::Inspection { .. }
        | operations::Outcome::Signed { .. } => Ok(()),
    }
}

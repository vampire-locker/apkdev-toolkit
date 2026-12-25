//! Format argv for the execution log only. Never log Command's Debug representation:
//! it includes child environment overrides, including keystore passwords.
use std::process::Command;

fn quoted(word: &str, windows: bool) -> String {
    if !word.is_empty()
        && word
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_./:-".contains(&c))
    {
        return word.to_owned();
    }
    let escaped = word.replace('\'', if windows { "''" } else { "'\\''" });
    format!("'{escaped}'")
}

pub fn format_command(command: &Command) -> String {
    let windows = cfg!(windows);
    let mut text = if windows {
        String::from("& ")
    } else {
        String::new()
    };
    text.push_str(&quoted(&command.get_program().to_string_lossy(), windows));
    let mut password = false;
    for arg in command.get_args() {
        let value = arg.to_string_lossy();
        let shown = if password && !value.starts_with("env:") {
            "[已隐藏]"
        } else if value.starts_with("--ks-pass=") || value.starts_with("--key-pass=") {
            "[口令参数已隐藏]"
        } else {
            &value
        };
        text.push(' ');
        text.push_str(&quoted(shown, windows));
        password = matches!(value.as_ref(), "--ks-pass" | "--key-pass");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_uses_argv_not_secrets_or_debug_environment() {
        let mut cmd = Command::new("/路径 with spaces/java");
        cmd.args([
            "-jar",
            "signer.jar",
            "sign",
            "--ks-pass",
            "env:STORE",
            "--key-pass",
            "pass:private-secret",
            "--ks-pass=pass:hidden-secret",
            "game 1.apk",
        ])
        .env("STORE", "store-secret");
        let line = format_command(&cmd);
        assert!(line.contains("'/路径 with spaces/java' -jar signer.jar sign --ks-pass env:STORE"));
        assert!(line.contains("'game 1.apk'"));
        assert!(!line.contains("secret"));
        assert_eq!(quoted("A's file", false), r"'A'\''s file'");
        assert_eq!(quoted("A's file", true), "'A''s file'");
    }
}

//! Inspect the signing defaults of the selected executable or JAR. A working
//! apksigner remains usable even if its help text is missing or unfamiliar.
use super::{probe_output, Environment};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignerAlignment {
    pub resources: Option<bool>,
    pub native_16k: Option<bool>,
}

impl SignerAlignment {
    pub fn confirmed(self) -> bool {
        self.resources == Some(true) && self.native_16k == Some(true)
    }

    fn parse(help: &str) -> Self {
        // An indented mention of --lib-page-alignment is not its declaration.
        let help = help.replace("\r\n", "\n").to_ascii_lowercase();
        let section = |flag: &str| {
            help.split("\n--")
                .find(|part| part.trim_start_matches('-').split_whitespace().next() == Some(flag))
                .unwrap_or_default()
                .split("\n\n")
                .next()
                .unwrap_or_default()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        };
        let alignment = section("alignment-preserved");
        if alignment.contains("default for this setting is true.") {
            return Self {
                resources: Some(false),
                native_16k: Some(false),
            };
        }
        if !alignment.contains("default for this setting is false.") {
            return Self::default();
        }
        let library = section("lib-page-alignment");
        let page_size = library
            .split_once("default value is ")
            .and_then(|(_, rest)| rest.split_once('.'))
            .and_then(|(value, _)| value.parse::<u32>().ok());
        Self {
            resources: alignment
                .contains("all other files will be aligned to 4 bytes")
                .then_some(true),
            native_16k: page_size.map(|size| size == 16384),
        }
    }
}

// Tool discovery is task-local. Cache only this small result across tasks,
// keyed by the selected launcher and its companion JAR (which can change separately).
#[derive(PartialEq)]
struct Stamp(PathBuf, u64, SystemTime);

fn stamp(path: &Path) -> Option<Stamp> {
    let meta = fs::metadata(path).ok()?;
    Some(Stamp(path.to_owned(), meta.len(), meta.modified().ok()?))
}

type CacheKey = (Stamp, Option<Stamp>);
static CACHE: Mutex<Option<(CacheKey, SignerAlignment)>> = Mutex::new(None);

impl Environment<'_> {
    pub fn signer_alignment(&mut self, refresh: bool) -> Option<SignerAlignment> {
        let mut command = self.require("apksigner").ok()?;
        let path = &self.tools.get("apksigner")?.path;
        let key = stamp(path).map(|tool| {
            let jar = path
                .parent()
                .and_then(|dir| stamp(&dir.join("lib/apksigner.jar")));
            (tool, jar)
        });
        let mut cache = CACHE.lock().unwrap_or_else(|error| error.into_inner());
        if !refresh {
            if let Some((previous, value)) = &*cache {
                if Some(previous) == key.as_ref() {
                    return Some(*value);
                }
            }
        }
        *cache = None;
        command.args(["sign", "--help"]);
        self.trace(&command, "检测");
        let Ok((status, text)) = probe_output(command) else {
            return Some(SignerAlignment::default());
        };
        if !status.success() {
            return Some(SignerAlignment::default());
        }
        let value = SignerAlignment::parse(&text);
        *cache = key.map(|key| (key, value));
        Some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELP: &str = "--align-file-size   Produces APK file sized as multiples of 4K bytes.\n\n\
--alignment-preserved  Whether the existing alignment within the APK should\n\
   be preserved; the default for this setting is false.\n\
   When this value is false, the value provided to\n   --lib-page-alignment will be used to page align native\n\
   library files and all other files will be aligned to 4\n   bytes in the APK.\n\n\
--lib-page-alignment  The number of bytes to be used to page align native\n\
   library files in the APK; the default value is 16384.\n";

    #[test]
    fn requires_documented_defaults_for_both_types() {
        assert!(SignerAlignment::parse(HELP).confirmed());
        assert!(SignerAlignment::parse(&HELP.replace('\n', "\r\n")).confirmed());
        let small = SignerAlignment::parse(&HELP.replace("16384", "4096"));
        assert_eq!(small.resources, Some(true));
        assert_eq!(small.native_16k, Some(false));
        assert!(!small.confirmed());
        assert!(
            !SignerAlignment::parse(&HELP.replace("setting is false", "setting is true"))
                .confirmed()
        );
        assert!(!SignerAlignment::parse(&HELP.replace("4\n   bytes", "8 bytes")).confirmed());
    }

    #[test]
    fn unrelated_options_or_incomplete_help_do_not_imply_auto_alignment() {
        for help in [
            "",
            "--align-file-size  Produces APK file sized as multiples of 4K bytes.",
            "--alignment-preserved\n--lib-page-alignment",
            HELP.split("\n\n--lib-page-alignment").next().unwrap(),
        ] {
            assert!(!SignerAlignment::parse(help).confirmed());
        }
    }
    #[cfg(unix)]
    #[test]
    fn cache_tracks_companion_jar_and_manual_refresh_without_breaking_tool_availability() {
        use super::super::{tests::mock_tool, Tool};
        let dir = tempfile::tempdir().unwrap();
        let path = mock_tool(
            dir.path(),
            "apksigner",
            r#"
test "$1" = sign && test "$2" = --help || exit 2
cd "$(dirname "$0")"
echo called >> calls
cat help >&2
"#,
        );
        let mut env = Environment::new();
        env.tools.insert(
            "apksigner".into(),
            Tool {
                path,
                detail: "test".into(),
            },
        );
        let help = dir.path().join("help");
        let count = || {
            fs::read_to_string(dir.path().join("calls"))
                .unwrap()
                .lines()
                .count()
        };
        fs::write(&help, format!("{}\\n{HELP}", " ".repeat(90000))).unwrap();
        assert!(env.signer_alignment(false).unwrap().confirmed());
        fs::write(&help, "old signer").unwrap();
        assert!(env.signer_alignment(false).unwrap().confirmed());
        assert_eq!(count(), 1);
        fs::create_dir(dir.path().join("lib")).unwrap();
        fs::write(dir.path().join("lib/apksigner.jar"), "v2").unwrap();
        assert!(!env.signer_alignment(false).unwrap().confirmed());
        assert_eq!(count(), 2);
        fs::write(&help, HELP).unwrap();
        assert!(env.signer_alignment(true).unwrap().confirmed());
        fs::remove_file(&help).unwrap();
        assert!(!env.signer_alignment(true).unwrap().confirmed());
        assert!(env.require("apksigner").is_ok());
    }
}

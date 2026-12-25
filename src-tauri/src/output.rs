use crate::{
    i18n::{tr, tr_owned},
    paths::{expand, tool_path},
};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
pub type Confirm<'a> = &'a dyn Fn(&str, &str, &str) -> bool;

struct OutputLock(PathBuf);
impl Drop for OutputLock {
    fn drop(&mut self) {
        let _ = fs::remove_dir(&self.0);
    }
}

// A confirmation applies to the file shown in the prompt, not to a replacement
// another process might create while apktool is running.
#[derive(PartialEq)]
struct FileStamp {
    len: u64,
    modified: SystemTime,
    created: Option<SystemTime>,
    #[cfg(unix)]
    inode: u64,
}

fn file_stamp(path: &Path) -> Result<Option<FileStamp>> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
        Ok(m) if m.is_file() => Ok(Some(FileStamp {
            len: m.len(),
            modified: m.modified()?,
            created: m.created().ok(),
            #[cfg(unix)]
            inode: std::os::unix::fs::MetadataExt::ino(&m),
        })),
        Ok(_) => Err(tr_owned(
            format!(
                "不能覆盖目录、符号链接或特殊文件，请更换输出路径。{}",
                tool_path(path).display()
            ),
            format!(
                "Cannot overwrite a folder, symbolic link, or special file. Choose another output path: {}",
                tool_path(path).display()
            ),
        )
        .into()),
    }
}

fn next_directory(path: &Path) -> Result<PathBuf> {
    let name = path.file_name().unwrap().to_string_lossy();
    let (base, mut number) = name
        .rsplit_once('-')
        .and_then(|(base, suffix)| {
            let index = suffix.parse::<u64>().ok()?;
            (index >= 2 && (base.ends_with("-decoded") || base.ends_with("-merged")))
                .then_some((base, index.checked_add(1)?))
        })
        .unwrap_or((&name, 2));
    loop {
        let candidate = path.with_file_name(format!("{base}-{number}"));
        match fs::symlink_metadata(&candidate) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(candidate),
            Err(e) => return Err(e.into()),
            Ok(_) => {
                number = number
                    .checked_add(1)
                    .ok_or_else(|| tr("请更换输出目录名。", "Choose a different output folder name."))?
            }
        }
    }
}

// Stage on the destination volume. Only a complete result may replace an
// existing file. A declined prompt returns None, without starting any tools.
pub fn staged(
    source: &Path,
    directory: bool,
    output: &str,
    confirm: Option<Confirm<'_>>,
    work: impl FnOnce(&Path, &Path, &Path) -> Result,
) -> Result<Option<PathBuf>> {
    if output.trim().is_empty() {
        return Err(tr("请指定输出路径", "Specify an output path.").into());
    }
    let raw = std::path::absolute(expand(output))?;
    let name = raw
        .file_name()
        .ok_or_else(|| tr("无效的输出文件名", "Invalid output file name."))?;
    let parent = raw
        .parent()
        .ok_or_else(|| tr("无效的输出位置", "Invalid output location."))?;
    let merging = directory && source.is_dir();
    if merging {
        let existing = parent
            .ancestors()
            .find(|p| p.exists())
            .ok_or_else(|| tr("找不到输出位置", "Output location not found."))?;
        if existing.canonicalize()?.starts_with(source) {
            return Err(tr(
                "合并结果请选择输入工程以外的位置",
                "Choose an output location outside the input project.",
            )
            .into());
        }
    }
    fs::create_dir_all(parent)?;
    let parent = parent.canonicalize()?;
    if merging && parent.starts_with(source) {
        return Err(tr(
            "合并结果请选择输入工程以外的位置",
            "Choose an output location outside the input project.",
        )
        .into());
    }
    let mut dest = parent.join(name);
    if directory && fs::symlink_metadata(&dest).is_ok_and(|m| m.is_dir()) {
        if dest.canonicalize()? == source {
            return Err(tr(
                "输出目录不能与输入工程相同。",
                "Output folder cannot be the same as the input project.",
            )
            .into());
        }
        let Some(ask) = confirm else {
            return Err(tr_owned(
                format!("输出已存在，请指定新路径 {}", tool_path(&dest).display()),
                format!(
                    "Output already exists. Specify a new path: {}",
                    tool_path(&dest).display()
                ),
            )
            .into());
        };
        let next = next_directory(&dest)?;
        let message = tr_owned(
            format!(
                "原目录将保留。是否将结果保存到以下新目录？\n\n{}",
                tool_path(&next).display()
            ),
            format!(
                "The existing folder will be kept. Save the output to this new folder instead?\n\n{}",
                tool_path(&next).display()
            ),
        );
        if !ask(
            tr("输出目录已存在", "Output Folder Exists"),
            &message,
            tr("使用新目录", "Use New Folder"),
        ) {
            return Ok(None);
        }
        dest = next;
    }
    let name = dest.file_name().unwrap();
    let lock = parent.join(format!(".{}.apkdev-lock", name.to_string_lossy()));
    fs::create_dir(&lock).map_err(|e| {
        tr_owned(
            format!(
                "无法锁定输出路径 {}，请检查是否有相同任务。{e}",
                tool_path(&lock).display()
            ),
            format!(
                "Unable to lock output path {} (check if another task is running): {e}",
                tool_path(&lock).display()
            ),
        )
    })?;
    let lock = OutputLock(lock);
    let before = file_stamp(&dest)?;
    if before.is_some() {
        if directory {
            return Err(tr(
                "输出位置已被文件占用，请选择其他目录。",
                "Output location is occupied by a file. Choose another folder.",
            )
            .into());
        }
        if dest.canonicalize()? == source {
            return Err(tr(
                "输出文件不能与输入文件相同，请选择其他路径。",
                "Output file cannot be the same as the input file. Choose another path.",
            )
            .into());
        }
        let Some(ask) = confirm else {
            return Err(tr_owned(
                format!("输出已存在，请指定新路径 {}", tool_path(&dest).display()),
                format!(
                    "Output already exists. Specify a new path: {}",
                    tool_path(&dest).display()
                ),
            )
            .into());
        };
        let message = tr_owned(
            format!(
                "是否覆盖以下文件？\n\n{}\n\n新文件生成成功后才会替换原文件。",
                tool_path(&dest).display()
            ),
            format!(
                "Overwrite the following file?\n\n{}\n\nThe original file will only be replaced after the new build succeeds.",
                tool_path(&dest).display()
            ),
        );
        if !ask(
            tr("输出文件已存在", "Output File Exists"),
            &message,
            tr("覆盖", "Overwrite"),
        ) {
            return Ok(None);
        }
    }
    let tmp = tempfile::Builder::new()
        .prefix(".apkdev-")
        .tempdir_in(&parent)?;
    let product = tmp.path().join("output").join(name);
    fs::create_dir(product.parent().unwrap())?;
    work(tmp.path(), &product, &lock.0)?;
    if file_stamp(&dest)? != before {
        return Err(tr(
            "处理期间输出目标发生变化，未覆盖。请检查后重试。",
            "The output destination changed during processing and was not overwritten. Check and try again.",
        )
        .into());
    }
    if !directory && before.is_none() {
        tempfile::TempPath::try_from_path(product)?
            .persist_noclobber(&dest)
            .map_err(|e| e.error)?;
    } else {
        fs::rename(product, &dest)?;
    }
    Ok(Some(dest))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn staged_is_exclusive_and_rolls_back_failures() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("out");
        let out = dest.to_str().unwrap();
        let src = Path::new("input");
        let error = staged(src, false, out, None, |_, file, _| {
            assert!(staged(src, false, out, None, |_, _, _| panic!()).is_err());
            fs::write(file, b"incomplete")?;
            Err("failed".into())
        });
        assert!(error.is_err());
        assert_eq!(dir.path().read_dir().unwrap().count(), 0);
        staged(src, false, out, None, |_, file, _| {
            Ok(fs::write(file, b"ok")?)
        })
        .unwrap();
        assert!(staged(src, false, out, None, |_, _, _| panic!()).is_err());
        assert_eq!(fs::read(dest).unwrap(), b"ok");
    }
    #[test]
    fn overwrite_requires_consent_and_a_complete_result() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("input.apk");
        let dest = dir.path().join("existing.apk");
        let out = dest.to_str().unwrap();
        fs::write(&src, b"input").unwrap();
        fs::write(&dest, b"old").unwrap();
        let decline = |_: &str, message: &str, button: &str| {
            assert!(message.contains("existing.apk"));
            assert_eq!(button, "覆盖");
            false
        };
        assert!(staged(&src, false, out, Some(&decline), |_, _, _| panic!())
            .unwrap()
            .is_none());
        assert_eq!(fs::read(&dest).unwrap(), b"old");
        assert!(
            staged(&src, false, out, Some(&|_, _, _| true), |_, file, _| {
                fs::write(file, b"partial")?;
                Err("failed".into())
            })
            .is_err()
        );
        assert_eq!(fs::read(&dest).unwrap(), b"old");
        staged(&src, false, out, Some(&|_, _, _| true), |_, file, _| {
            fs::write(file, b"new")?;
            assert_eq!(fs::read(&dest)?, b"old");
            Ok(())
        })
        .unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"new");
        assert_eq!(dir.path().read_dir().unwrap().count(), 2);
    }

    #[test]
    fn refuses_input_symlink_and_mid_task_changes() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("input.apk");
        fs::write(&src, b"input").unwrap();
        let src = src.canonicalize().unwrap();
        let dest = dir.path().join("dest.apk");
        let out = dest.to_str().unwrap();
        assert!(staged(
            &src,
            false,
            src.to_str().unwrap(),
            Some(&|_, _, _| panic!()),
            |_, _, _| panic!()
        )
        .is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&src, &dest).unwrap();
            assert!(staged(
                &src,
                false,
                out,
                Some(&|_, _, _| panic!()),
                |_, _, _| panic!()
            )
            .is_err());
            fs::remove_file(&dest).unwrap();
        }
        for first in [true, false] {
            if !first {
                fs::write(&dest, b"old").unwrap();
            }
            let result = staged(&src, false, out, Some(&|_, _, _| true), |_, file, _| {
                fs::write(file, b"new")?;
                fs::write(&dest, b"another writer")?;
                Ok(())
            });
            assert!(result.is_err());
            assert_eq!(fs::read(&dest).unwrap(), b"another writer");
        }
        assert_eq!(fs::read(src).unwrap(), b"input");
    }

    #[test]
    fn directory_conflicts_propose_a_new_sibling_without_deleting_old_contents() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("game.apk");
        let dest = dir.path().join("game-decoded");
        let out = dest.to_str().unwrap();
        fs::create_dir(&dest).unwrap();
        fs::write(dest.join("edited"), b"keep").unwrap();
        fs::create_dir(dir.path().join("game-decoded-2")).unwrap();
        assert!(
            staged(&src, true, out, Some(&|_, _, _| false), |_, _, _| panic!())
                .unwrap()
                .is_none()
        );
        let result = staged(
            &src,
            true,
            out,
            Some(&|_, message, _| message.contains("game-decoded-3")),
            |_, folder, _| {
                fs::create_dir(folder)?;
                Ok(())
            },
        )
        .unwrap()
        .unwrap();
        assert!(result.ends_with("game-decoded-3") && result.is_dir());
        assert!(next_directory(&result).unwrap().ends_with("game-decoded-4"));
        assert_eq!(fs::read(dest.join("edited")).unwrap(), b"keep");
    }
}

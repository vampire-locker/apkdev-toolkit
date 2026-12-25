//! Merge by exact DEX class identity, while treating output paths as case-insensitive.
use crate::i18n::tr_owned;
use regex::bytes::Regex;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use unicode_casefold::UnicodeCaseFold;
use unicode_normalization::UnicodeNormalization;

pub fn is_smali_tree(name: &OsStr) -> bool {
    name == "smali"
        || name
            .to_str()
            .and_then(|s| s.strip_prefix("smali_classes"))
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
}

fn is_smali(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("smali"))
}

fn at<T>(path: &Path, result: io::Result<T>) -> Result<T, String> {
    result.map_err(|e| format!("{}: {e}", path.display()))
}

fn entries(dir: &Path) -> Result<Vec<fs::DirEntry>, String> {
    let items = at(dir, fs::read_dir(dir))?;
    let mut items = at(dir, items.collect::<io::Result<Vec<_>>>())?;
    items.sort_by_cached_key(|e| e.file_name());
    Ok(items)
}

fn smali_trees(root: &Path) -> Result<Vec<PathBuf>, String> {
    // The primary tree sorts first, followed by classes10 before classes2.
    let mut trees = Vec::new();
    for entry in entries(root)? {
        if is_smali_tree(&entry.file_name()) {
            let path = entry.path();
            if !at(&path, entry.file_type())?.is_dir() {
                return Err(tr_owned(
                    format!("需要普通目录: {}", path.display()),
                    format!("Expected a regular directory: {}", path.display()),
                ));
            }
            trees.push(path);
        }
    }
    if trees.is_empty() {
        return Err(tr_owned(
            format!("未找到 smali 或 smali_classesN 目录: {}", root.display()),
            format!("No smali or smali_classesN folders found in {}", root.display()),
        ));
    }
    Ok(trees)
}

fn visit_files(
    tree: &Path,
    mut visit: impl FnMut(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let mut todo = vec![tree.to_owned()];
    while let Some(dir) = todo.pop() {
        let mut children = Vec::new();
        for entry in entries(&dir)? {
            let path = entry.path();
            let kind = at(&path, entry.file_type())?;
            if kind.is_dir() {
                children.push(path);
            } else if !kind.is_file() {
                return Err(tr_owned(
                    format!("无法合并符号链接或特殊文件: {}", path.display()),
                    format!("Cannot merge symbolic link or special file: {}", path.display()),
                ));
            } else if entry.file_name() != ".DS_Store" {
                visit(&path)?;
            }
        }
        // Match os.walk: process files first, then descend in lexical order.
        todo.extend(children.into_iter().rev());
    }
    Ok(())
}

fn class_name(path: &Path) -> Result<Vec<u8>, String> {
    static DECL: OnceLock<Regex> = OnceLock::new();
    let decl = DECL
        .get_or_init(|| Regex::new(r"(?-u)^\s*\.class\s+(?:\S+\s+)*?(L.+?;)\s*(?:#.*)?$").unwrap());
    let reader = BufReader::new(at(path, fs::File::open(path))?);
    for line in reader.split(b'\n') {
        if let Some(captures) = decl.captures(&at(path, line)?) {
            return Ok(captures[1].to_vec());
        }
    }
    Err(tr_owned(
        format!("找不到 .class 声明: {}", path.display()),
        format!("Missing .class declaration in {}", path.display()),
    ))
}

fn disk_key(path: &Path) -> Result<String, String> {
    let text = path.to_str().ok_or_else(|| {
        tr_owned(
            format!("路径不是 UTF-8: {}", path.display()),
            format!("Path is not valid UTF-8: {}", path.display()),
        )
    })?;
    Ok(text.replace('\\', "/").nfc().case_fold().collect())
}

#[derive(Default)]
struct Plan {
    // Both indices point into files, in visit order. This also preserves the
    // first spelling of case-insensitive parent directories (e.g. p/ vs P/).
    classes: HashMap<Vec<u8>, usize>,
    paths: HashMap<String, usize>,
    files: Vec<(PathBuf, PathBuf)>,
    renamed: usize,
    replaced: usize,
}

impl Plan {
    fn add(&mut self, source: &Path, relative: &Path, log: &dyn Fn(&str)) -> Result<(), String> {
        let mut target = relative.to_owned();
        let mut key = disk_key(relative)?;
        if is_smali(relative) {
            let descriptor = class_name(source)?;
            if let Some(&slot) = self.classes.get(&descriptor) {
                self.files[slot].1 = source.to_owned();
                self.replaced += 1;
                return Ok(());
            }
            if self.paths.contains_key(&key) {
                let stem = relative.file_stem().unwrap().to_string_lossy();
                let mut number = 1;
                loop {
                    target = relative.with_file_name(format!("{stem}.{number}.smali"));
                    key = disk_key(&target)?;
                    if !self.paths.contains_key(&key) {
                        break;
                    }
                    number += 1;
                }
                log(&tr_owned(
                    format!(
                        "保留冲突类 {}: {} → {}",
                        String::from_utf8_lossy(&descriptor),
                        relative.display(),
                        target.display()
                    ),
                    format!(
                        "Preserved colliding class {}: {} → {}",
                        String::from_utf8_lossy(&descriptor),
                        relative.display(),
                        target.display()
                    ),
                ));
                self.renamed += 1;
            }
            self.classes.insert(descriptor, self.files.len());
        } else if let Some(&slot) = self.paths.get(&key) {
            self.files[slot].1 = source.to_owned();
            return Ok(());
        }
        self.paths.insert(key, self.files.len());
        self.files.push((target, source.to_owned()));
        Ok(())
    }

    fn write(mut self, merged: &Path, log: &dyn Fn(&str)) -> Result<(), String> {
        let count = self.classes.len();
        log(&tr_owned(
            format!("写入 {} 个文件，复核 {count} 个类声明", self.files.len()),
            format!("Writing {} files and verifying {count} classes", self.files.len()),
        ));
        at(merged, fs::create_dir(merged))?;
        drop(self.paths);
        for (relative, source) in self.files {
            let path = merged.join(relative);
            let parent = path.parent().unwrap();
            at(parent, fs::create_dir_all(parent))?;
            at(&path, fs::copy(source, &path))?;
        }
        // Consuming the expected set detects both duplicate and missing declarations.
        visit_files(merged, |path| {
            if is_smali(path) && self.classes.remove(&class_name(path)?).is_none() {
                return Err(tr_owned(
                    format!("输出中存在重复或未知类: {}", path.display()),
                    format!("Duplicate or unexpected class in output: {}", path.display()),
                ));
            }
            Ok(())
        })?;
        if !self.classes.is_empty() {
            return Err(tr_owned(
                format!("合并后缺少 {} 个类", self.classes.len()),
                format!("Missing {} classes after merge", self.classes.len()),
            ));
        }
        log(&tr_owned(
            format!(
                "合并完成: {count} 个类，{} 个冲突文件已改名，{} 个重复声明已覆盖",
                self.renamed, self.replaced
            ),
            format!(
                "Merge complete: {count} classes, {} colliding files renamed, {} duplicates overwritten",
                self.renamed, self.replaced
            ),
        ));
        Ok(())
    }
}

fn merge_trees(trees: &[PathBuf], merged: &Path, log: &dyn Fn(&str)) -> Result<(), String> {
    let mut plan = Plan::default();
    for tree in trees {
        log(&tr_owned(
            format!("读取 {}", tree.display()),
            format!("Reading {}", tree.display()),
        ));
        visit_files(tree, |file| {
            plan.add(file, file.strip_prefix(tree).unwrap(), log)
        })?;
    }
    plan.write(merged, log)
}

/// Read original names before copying to a possibly case-insensitive destination.
/// The caller copies the rest of the project, excluding top-level smali trees.
pub fn merge_into(source: &Path, dest: &Path, log: &dyn Fn(&str)) -> Result<(), String> {
    merge_trees(&smali_trees(source)?, &dest.join("smali"), log)
}

/// Only for an already isolated decode output. Never pass the user's source here.
pub fn merge_project(root: &Path, log: &dyn Fn(&str)) -> Result<(), String> {
    let trees = smali_trees(root)?;
    let work = at(root, tempfile::tempdir_in(root))?;
    let merged = work.path().join("smali");
    merge_trees(&trees, &merged, log)?;
    for tree in trees {
        at(&tree, fs::remove_dir_all(&tree))?;
    }
    at(root, fs::rename(merged, root.join("smali")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn class(dir: &Path, name: &str, desc: &str, marker: &str) -> PathBuf {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            format!("# {marker}\r\n.class public final {desc} # test\r\n"),
        )
        .unwrap();
        path
    }

    #[test]
    fn same_directory_names_and_occupied_suffixes() {
        assert_eq!(
            disk_key(Path::new(r"pkg\A.1.smali")).unwrap(),
            disk_key(Path::new("pkg/a.1.smali")).unwrap()
        );
        // Feed the original names separately so this runs on case-insensitive APFS too.
        let src = tempdir().unwrap();
        let mut plan = Plan::default();
        for (index, (name, desc)) in [
            ("pkg/A.1.smali", "Lpkg/Existing;"),
            ("pkg/A.smali", "Lpkg/A;"),
            ("pkg/a.smali", "Lpkg/a;"),
            ("other/a.smali", "Lother/a;"),
        ]
        .into_iter()
        .enumerate()
        {
            let source = class(src.path(), &format!("{index}.smali"), desc, "");
            plan.add(&source, Path::new(name), &|_| {}).unwrap();
        }
        let merged = src.path().join("merged");
        assert_eq!(plan.renamed, 1);
        plan.write(&merged, &|_| {}).unwrap();
        assert_eq!(
            class_name(&merged.join("pkg/a.2.smali")).unwrap(),
            b"Lpkg/a;"
        );
        assert_eq!(class_name(&merged.join("pkg/A.smali")).unwrap(), b"Lpkg/A;");
        assert!(merged.join("other/a.smali").is_file());
    }

    #[test]
    fn merge_from_source_keeps_both_classes_and_replaces_only_the_duplicate() {
        let src = tempdir().unwrap();
        let dst = tempdir().unwrap();
        let original = class(src.path(), "smali/p/A.smali", "Lp/A;", "primary");
        class(src.path(), "smali_classes10/P/a.smali", "Lp/a;", "ten");
        class(src.path(), "smali_classes2/X.smali", "Lp/a;", "two");
        merge_into(src.path(), dst.path(), &|_| {}).unwrap();
        let merged = dst.path().join("smali");
        let renamed = merged.join("P/a.1.smali");
        if entries(&merged).unwrap().len() == 1 {
            assert_eq!(entries(&merged).unwrap()[0].file_name(), "p");
        }
        assert_eq!(class_name(&renamed).unwrap(), b"Lp/a;");
        assert!(fs::read_to_string(renamed).unwrap().contains("# two"));
        assert_eq!(
            fs::read(original).unwrap(),
            fs::read(merged.join("p/A.smali")).unwrap()
        );
        assert!(!merged.join("X.smali").exists());
        assert!(src.path().join("smali_classes2/X.smali").exists());
    }

    #[test]
    fn decoded_project_normalizes_unicode_for_paths_only() {
        let temp = tempdir().unwrap();
        let root = temp.path();
        class(root, "smali/Éß.smali", "LÉß;", "");
        class(root, "smali_classes2/e\u{301}ss.smali", "Léss;", "");
        fs::write(root.join("smali_classes2/.DS_Store"), b"").unwrap();
        fs::write(root.join("smali_classes2/keep.txt"), b"ok").unwrap();
        fs::create_dir(root.join("smali_classes_backup")).unwrap();
        merge_project(root, &|_| {}).unwrap();
        assert_eq!(
            class_name(&root.join("smali/e\u{301}ss.1.smali")).unwrap(),
            "Léss;".as_bytes()
        );
        assert_eq!(fs::read(root.join("smali/keep.txt")).unwrap(), b"ok");
        assert!(!root.join("smali/.DS_Store").exists());
        assert!(!root.join("smali_classes2").exists());
        assert!(root.join("smali_classes_backup").is_dir());
    }

    #[test]
    fn malformed_file_does_not_replace_trees() {
        let temp = tempdir().unwrap();
        let root = temp.path();
        let original = class(root, "smali/A.smali", "LA;", "");
        let invalid = class(root, "smali_classes2/B.smali", "invalid", "");
        let error = merge_project(root, &|_| {}).unwrap_err();
        assert!(error.contains(".class"));
        assert!(original.is_file() && invalid.is_file());
        assert_eq!(entries(root).unwrap().len(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn refuses_links_inside_or_in_place_of_a_tree() {
        use std::os::unix::fs::symlink;
        let temp = tempdir().unwrap();
        let root = temp.path();
        let original = class(root, "smali/A.smali", "LA;", "");
        let link = root.join("smali/B.smali");
        symlink(&original, &link).unwrap();
        assert!(merge_project(root, &|_| {})
            .unwrap_err()
            .contains("符号链接"));
        fs::remove_file(link).unwrap();
        symlink(root.join("smali"), root.join("smali_classes2")).unwrap();
        assert!(merge_project(root, &|_| {})
            .unwrap_err()
            .contains("普通目录"));
        assert!(original.is_file());
    }
}

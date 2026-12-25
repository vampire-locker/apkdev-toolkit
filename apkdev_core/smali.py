import os
from pathlib import Path
import re
import shutil
import tempfile
import unicodedata


CLASS_DECL = re.compile(rb'^\s*\.class\s+(?:\S+\s+)*?(L.+?;)\s*(?:#.*)?$')


def class_name(path):
    with path.open('rb') as stream:
        for line in stream:
            match = CLASS_DECL.match(line)
            if match:
                return match.group(1)
    raise ValueError(f"找不到 .class 声明: {path}")


def raise_walk_error(error):
    raise error


def files_in(tree):
    if tree.is_symlink() or not tree.is_dir():
        raise ValueError(f"需要普通目录: {tree}")
    for directory, dirs, names in os.walk(tree, onerror=raise_walk_error):
        dirs.sort()
        for name in dirs:
            path = Path(directory, name)
            if path.is_symlink():
                raise ValueError(f"无法合并符号链接: {path}")
        for name in sorted(names):
            if name == '.DS_Store':
                continue
            path = Path(directory, name)
            if path.is_symlink() or not path.is_file():
                raise ValueError(f"需要普通文件: {path}")
            yield path


def disk_key(path):
    return unicodedata.normalize('NFC', str(path)).casefold()


def build_merged(trees, merged):
    # 相同的类沿用先前的落盘路径，按原脚本的目录顺序用后来的内容覆盖。
    class_paths = {}
    occupied = {}
    renamed = 0
    for tree in trees:
        print(f"{tree.name} -> 合并目录", flush=True)
        for source in files_in(tree):
            relative = source.relative_to(tree)
            key = disk_key(relative)
            if relative.suffix.lower() == '.smali':
                descriptor = class_name(source)
                if descriptor in class_paths:
                    relative = class_paths[descriptor]
                else:
                    if key in occupied:
                        number = 1
                        while True:
                            candidate = relative.with_name(f"{relative.stem}.{number}.smali")
                            if disk_key(candidate) not in occupied:
                                break
                            number += 1
                        print(f"保留冲突类 {os.fsdecode(descriptor)}: {relative} -> {candidate}")
                        relative = candidate
                        renamed += 1
                    class_paths[descriptor] = relative
            elif key in occupied:
                relative = occupied[key]

            target = merged / relative
            target.parent.mkdir(parents=True, exist_ok=True)
            if target.is_file():
                target.unlink()
            shutil.copy2(source, target)
            occupied[disk_key(relative)] = relative

    # 从实际输出重新读取声明，既检查漏类，也检查重复定义。
    verified = set()
    for path in files_in(merged):
        if path.suffix.lower() == '.smali':
            descriptor = class_name(path)
            if descriptor in verified:
                raise ValueError(f"输出中存在重复类: {path}")
            verified.add(descriptor)
    if verified != class_paths.keys():
        raise ValueError("合并前后的类声明集合不一致")
    return len(verified), renamed



def merge_project(root):
    """Only called on a private staged copy of the project."""
    trees = sorted(p for p in root.iterdir() if re.fullmatch(r'smali_classes[0-9]+', p.name))
    primary = root / 'smali'
    if primary.exists():
        trees.insert(0, primary)
    if not trees:
        raise ValueError(f"未找到 smali 或 smali_classesN 目录: {root}")
    with tempfile.TemporaryDirectory(prefix='.merge-', dir=root) as work:
        merged = Path(work) / 'smali'
        merged.mkdir()
        count, renamed = build_merged(trees, merged)
        for tree in trees:
            shutil.rmtree(tree)
        merged.rename(primary)
    print(f"合并完成: {count} 个类，{renamed} 个冲突路径已改名")

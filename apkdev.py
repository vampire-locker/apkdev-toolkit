"""APK development toolkit CLI, Python 3.8+."""
import argparse
import os
from pathlib import Path
import shlex
import subprocess
import sys

from apkdev_core import operations as ops
from apkdev_core.environment import Environment, SDK_TOOLS
from apkdev_core.smali import merge_project


ACTIONS = [
    ("doctor", "检测开发环境"), ("inspect", "查看 APK 信息"),
    ("decode", "反编译 APK"), ("smali merge", "合并 smali 分目录"),
    ("build", "回编工程"), ("align", "对齐 APK"), ("sign", "签名 APK"),
    ("verify", "检查 APK 对齐和签名"),
    ("flow decode-merge", "反编译并合并 smali"),
    ("flow release", "回编、对齐、签名并验证"),
]
DIRECTORY_INPUT = {"build", "flow release", "smali merge"}
READ_ONLY = {"doctor", "inspect", "verify"}


def parser():
    p = argparse.ArgumentParser(prog="apkdev", description="Android APK 开发工具箱")
    top = p.add_subparsers(dest="command", required=True)
    groups = {}
    for name, desc in ACTIONS:
        parent = top
        words = name.split()
        if len(words) == 2:
            if words[0] not in groups:
                groups[words[0]] = top.add_parser(words[0]).add_subparsers(required=True)
            parent = groups[words[0]]
        sub = parent.add_parser(words[-1], help=desc, description=desc)
        sub.set_defaults(action=name)
        if name != "doctor":
            sub.add_argument("input", metavar="PROJECT" if name in DIRECTORY_INPUT else "APK")
        if name not in READ_ONLY:
            sub.add_argument("-o", "--out", required=True, help="新建的输出路径")
        if name in ("sign", "flow release"):
            sub.add_argument("--profile", default="release", help="签名配置名（默认 release）")
            sub.add_argument("--config", help="签名配置 JSON 路径")
    return p


def prompt_path(label):
    value = input(label).strip()
    if len(value) >= 2 and value[0] == value[-1] == '"':
        value = value[1:-1]
    elif os.name != "nt" and (value.startswith("'") or "\\" in value):
        parts = shlex.split(value)
        if len(parts) == 1:
            value = parts[0]
    if not value:
        raise ValueError("路径不能为空")
    return value


def menu():
    for index, (name, desc) in enumerate(ACTIONS, 1):
        print(f"{index:2}. {desc}  ({name})")
    choice = input("选择功能编号: ").strip()
    if not choice.isdigit() or not 1 <= int(choice) <= len(ACTIONS):
        raise ValueError("无效的功能编号")
    name = ACTIONS[int(choice) - 1][0]
    argv = name.split()
    if name != "doctor":
        label = "工程目录" if name in DIRECTORY_INPUT else "APK 文件"
        argv.append(prompt_path("输入或拖入" + label + ": "))
    if name not in READ_ONLY:
        argv += ["--out", prompt_path("输出路径（新目录或文件）: ")]
    if name in ("sign", "flow release"):
        argv += ["--profile", input("签名配置名 [release]: ").strip() or "release"]
    return argv


def main(argv):
    p = parser()
    if not argv:
        if not sys.stdin.isatty():
            p.print_help()
            return 0
        argv = menu()
    args = p.parse_args(argv)
    name = args.action
    env = Environment()
    if name == "doctor":
        print(f"Python {sys.version.split()[0]}  {sys.executable}")
        missing = False
        for tool in ("java", "apktool", *SDK_TOOLS):
            try:
                env.require(tool)
                print(f"[可用] {tool}: {env.details[tool]}")
            except ValueError as exc:
                missing = True
                print(f"[缺失或不可用] {tool}: {exc}")
        return int(missing)
    source = ops.existing(args.input, name in DIRECTORY_INPUT)
    if name == "inspect":
        ops.inspect(env, source)
    elif name == "verify":
        ops.verify(env, source)
    else:
        with ops.staged(args.out, source, name in ("decode", "smali merge", "flow decode-merge")) as dest:
            if name in ("decode", "flow decode-merge"):
                ops.decode(env, source, dest)
                if name == "flow decode-merge":
                    merge_project(dest)
            elif name == "smali merge":
                ops.merge(source, dest)
            elif name == "build":
                ops.build(env, source, dest)
            elif name == "align":
                ops.align(env, source, dest)
            else:
                options = ops.signing_args(args.profile, args.config)
                if name == "sign":
                    ops.sign(env, source, dest, options)
                    ops.verify_signature(env, dest)
                else:
                    ops.release(env, source, dest, options)
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except subprocess.CalledProcessError as exc:
        sys.exit(f"外部工具执行失败，退出码 {exc.returncode}。请查看上方命令和错误输出。")
    except (ValueError, OSError, EOFError) as exc:
        sys.exit(f"错误: {exc}")
    except KeyboardInterrupt:
        print("\n已取消", file=sys.stderr)
        sys.exit(130)

import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
from contextlib import contextmanager

from .smali import merge_project


def invoke(env, name, *args, capture=False):
    command = env.require(name) + [str(arg) for arg in args]
    print(f"[{name}] {' '.join(map(str, args))}", flush=True)
    return subprocess.run(command, env=env.env, check=True,
                          stdout=subprocess.PIPE if capture else None)


def existing(path, directory=False):
    p = Path(path).expanduser().resolve()
    if not (p.is_dir() if directory else p.is_file()):
        raise ValueError(f"找不到{'目录' if directory else '文件'}: {p}")
    return p


@contextmanager
def staged(output, source, directory_output=True):
    # Reserve the destination between concurrent toolkit processes.
    dest = Path(output).expanduser().absolute()
    if directory_output and source.is_dir() and source.resolve() in (dest.resolve(), *dest.resolve().parents):
        raise ValueError("工程输出请选择输入目录以外的位置，以免将输出再次复制进工程。")
    dest.parent.mkdir(parents=True, exist_ok=True)
    lock = dest.with_name("." + dest.name + ".apkdev-lock")
    try:
        lock.mkdir()
    except FileExistsError:
        raise ValueError(f"输出已有任务: {dest}。若上次进程被强制终止，请确认后移除 {lock}")
    try:
        if os.path.lexists(dest):
            raise ValueError(f"输出已存在，请指定新路径: {dest}")
        with tempfile.TemporaryDirectory(prefix=".apkdev-", dir=dest.parent) as tmp:
            product = Path(tmp) / dest.name
            yield product
            if os.path.lexists(dest):
                raise ValueError(f"目标已被创建: {dest}")
            product.rename(dest)
        print(f"输出: {dest}", flush=True)
    finally:
        lock.rmdir()


def frame_args(env):
    frame = env.env.get("APKDEV_FRAME_PATH")
    return ["-p", frame] if frame else []


def decode(env, apk, dest):
    invoke(env, "apktool", "d", *frame_args(env), "-o", dest, apk)
    existing(dest / "apktool.yml")


def build(env, project, dest):
    existing(project / "apktool.yml")
    # Apktool writes build/ even when -o points elsewhere. Keep user input and
    # concurrent builds independent; stale build/dist files are unnecessary.
    def ignore(folder, names):
        ignored = {"build", "dist"} if Path(folder) == project else set()
        # -o may point inside the input project. Exclude our scratch directory
        # even if a caller chooses an output location other than dist/.
        if Path(folder) == scratch.parent:
            ignored.add(scratch.name)
        return ignored

    with tempfile.TemporaryDirectory(dir=dest.parent) as temp:
        scratch = dest.parent.resolve()
        work = Path(temp) / "project"
        shutil.copytree(project, work, ignore=ignore)
        invoke(env, "apktool", "b", *frame_args(env), "-o", dest, work)
    existing(dest)


def needs_alignment(env, apk):
    try:
        invoke(env, "zipalign", "-c", "-v", "-P", "16", "4", apk, capture=True)
    except subprocess.CalledProcessError as exc:
        lines = (exc.stdout or b"").decode("utf-8", errors="replace").splitlines()
        bad = [line.strip() for line in lines if re.search(r" \(BAD - [0-9]+\)$", line)]
        if not bad or "Verification FAILED" not in lines:
            raise ValueError("无法完成 ZIP 对齐检查，请确认文件可读且为有效的 APK。") from exc
        print(f"发现 {len(bad)} 个未对齐的 ZIP 条目。")
        for line in bad:
            print(line)
        return True
    print("ZIP 对齐已通过，无需再次对齐。")
    return False


def align(env, apk, dest):
    if needs_alignment(env, apk):
        invoke(env, "zipalign", "-P", "16", "4", apk, dest)
    else:
        shutil.copyfile(apk, dest)
        print("已按原样复制 APK，文件内容保持不变。")


def signing_args(profile, config):
    config = Path(config or os.environ.get("APKDEV_CONFIG") or
                  Path.home() / ".apkdev/profiles.json").expanduser().resolve()
    if not config.is_file():
        raise ValueError(f"找不到签名配置 {config}。请参照 profiles.example.json 创建，或指定 --config。")
    data = json.loads(config.read_text(encoding="utf-8-sig"))
    profiles = data.get("profiles") if isinstance(data, dict) else None
    item = profiles.get(profile) if isinstance(profiles, dict) else None
    if not isinstance(item, dict):
        raise ValueError(f"配置 {config} 缺少 profiles.{profile}")
    for field in ("keystore", "alias"):
        if not isinstance(item.get(field), str) or not item[field].strip():
            raise ValueError(f"签名配置缺少 {field}")
    keystore = existing(config.parent / Path(item["keystore"]).expanduser())
    args = ["--ks", str(keystore), "--ks-key-alias", item["alias"]]
    for key, opt in (("store_pass_env", "--ks-pass"), ("key_pass_env", "--key-pass")):
        if key in item:
            var = item[key]
            if not isinstance(var, str) or not var or not os.environ.get(var):
                raise ValueError(f"签名配置 {key} 指定的环境变量尚未设置")
            args.extend([opt, "env:" + var])
    return args


def sign(env, apk, dest, options):
    invoke(env, "apksigner", "sign", *options, "--out", dest, apk)


def verify_signature(env, apk):
    invoke(env, "apksigner", "verify", "--verbose", "--print-certs", apk)


def verify(env, apk):
    issues = []
    try:
        if needs_alignment(env, apk):
            issues.append("ZIP 对齐未通过")
    except (ValueError, OSError) as exc:
        issues.append(str(exc))
    try:
        verify_signature(env, apk)
    except subprocess.CalledProcessError:
        issues.append("APK 签名验证未通过")
    except (ValueError, OSError) as exc:
        issues.append(str(exc))
    if issues:
        raise ValueError("。".join(issues))
    print("对齐和签名验证通过。")


def release(env, project, dest, options):
    for name in ("apktool", "zipalign", "apksigner"):
        env.require(name)
    work = Path(tempfile.mkdtemp(prefix="apkdev-release-", dir=dest.parent.parent))
    try:
        unsigned = work / "unsigned.apk"
        aligned = work / "aligned.apk"
        with staged(unsigned, project, directory_output=False) as temp_unsigned:
            build(env, project, temp_unsigned)
        signing_input = unsigned
        if needs_alignment(env, unsigned):
            with staged(aligned, unsigned) as temp_aligned:
                invoke(env, "zipalign", "-P", "16", "4", unsigned, temp_aligned)
            signing_input = aligned
        sign(env, signing_input, dest, options)
        verify(env, dest)
    except BaseException:
        print(f"本次构建工作目录: {work}。可从已成功的步骤继续。", flush=True)
        raise
    else:
        shutil.rmtree(work)


def inspect(env, apk):
    result = invoke(env, "aapt", "dump", "badging", apk, capture=True)
    fields = ("package:", "sdkVersion:", "targetSdkVersion:", "application-label:",
              "launchable-activity:", "native-code:", "uses-permission:")
    for line in result.stdout.decode("utf-8", errors="replace").splitlines():
        if line.startswith(fields):
            print(line)


def merge(source, dest):
    shutil.copytree(source, dest, symlinks=True)
    merge_project(dest)

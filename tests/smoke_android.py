"""Exercise the Python CLI or a native APKDev binary with an installed android.jar."""
import argparse
import json
from pathlib import Path
import secrets
import subprocess
import sys
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from apkdev_core.environment import Environment

MANIFEST = """<manifest xmlns:android="http://schemas.android.com/apk/res/android"
    package="dev.apkdev.smoke" android:versionCode="1" android:versionName="1.0">
    <uses-sdk android:minSdkVersion="23" android:targetSdkVersion="35"/>
    <application android:label="APKDev Smoke">
        <activity android:name=".Main" android:exported="true">
            <intent-filter><action android:name="android.intent.action.MAIN"/>
            <category android:name="android.intent.category.LAUNCHER"/></intent-filter>
        </activity>
    </application>
</manifest>
"""


def check_case_merge(root, cli):
    # Split the files across DEX trees so this also works on case-insensitive APFS.
    source = root / "大小写 输入"
    dest = root / "大小写 输出"
    upper = b".class public Lpkg/A;\n.super Ljava/lang/Object;\n"
    lower = b".class public Lpkg/a;\n.super Ljava/lang/Object;\n"
    original = {"smali/pkg/A.smali": upper, "smali_classes2/pkg/a.smali": lower}
    for name, contents in original.items():
        path = source / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(contents)

    def snapshot(folder):
        return {p.relative_to(folder).as_posix(): p.read_bytes()
                for p in folder.rglob("*") if p.is_file()}

    args = ("smali", "merge", source.name, "-o", dest.name)
    cli(*args)
    expected = {"smali/pkg/A.smali": upper, "smali/pkg/a.1.smali": lower}
    if snapshot(dest) != expected or (dest / "smali_classes2").exists():
        raise AssertionError("跨 DEX 大小写冲突未正确改名或类内容发生变化")
    (dest / "keep.txt").write_bytes(b"keep")
    expected["keep.txt"] = b"keep"
    rejected = cli(*args, check=False)
    if rejected.returncode <= 0 or snapshot(dest) != expected:
        raise AssertionError("未正确拒绝已存在的输出目录")
    if snapshot(source) != original:
        raise AssertionError("合并修改了输入工程")


def run(root, platform, native=None):
    tools = Environment()
    tools.require("java")
    env = tools.env.copy()
    env.update(APKDEV_FRAME_PATH=str(root / "framework"), APKDEV_SMOKE_PASS=secrets.token_hex(16))
    entry = [native.resolve(), "--cli"] if native else [sys.executable, "-B", ROOT / "apkdev.py"]

    def command(*args, check=True):
        return subprocess.run([str(arg) for arg in args], env=env, cwd=root, check=check,
                              capture_output=not check)

    def cli(*args, check=True):
        return command(*entry, *args, check=check)

    check_case_merge(root, cli)
    (root / "AndroidManifest.xml").write_text(MANIFEST, encoding="utf-8")
    command(*tools.require("aapt"), "package", "-M", "AndroidManifest.xml", "-I", platform, "-F", "seed.apk")
    # 30-byte local header plus the filename puts the stored data off a 4-byte boundary.
    with zipfile.ZipFile(root / "seed.apk") as seed, zipfile.ZipFile(root / "raw.apk", "w") as raw:
        raw.writestr("assets/icon.png", b"unaligned", compress_type=zipfile.ZIP_STORED)
        raw.writestr("AndroidManifest.xml", seed.read("AndroidManifest.xml"), compress_type=zipfile.ZIP_DEFLATED)
    rejected = cli("verify", "raw.apk", check=False)
    report = rejected.stdout + rejected.stderr
    if rejected.returncode <= 0 or b"(BAD -" not in report or b"DOES NOT VERIFY" not in report:
        raise AssertionError("未对齐、未签名的 APK 应同时显示两项问题并返回非零退出码")
    cli("align", "raw.apk", "-o", "raw-aligned.apk")
    rejected = cli("verify", "raw-aligned.apk", check=False)
    report = rejected.stdout + rejected.stderr
    if rejected.returncode <= 0 or b"(BAD -" in report or b"DOES NOT VERIFY" not in report:
        raise AssertionError("对齐后的未签名 APK 应只报告签名问题")
    cli("decode", "seed.apk", "-o", "工程 A")
    for folder, name, parent in [("smali", "Main", "android/app/Activity"),
                                 ("smali_classes2", "Helper", "java/lang/Object")]:
        out = root / "工程 A" / folder / "dev/apkdev/smoke"
        out.mkdir(parents=True, exist_ok=True)
        (out / (name + ".smali")).write_text(
            f".class public Ldev/apkdev/smoke/{name};\n.super L{parent};\n"
            ".method public constructor <init>()V\n    .locals 0\n"
            f"    invoke-direct {{p0}}, L{parent};-><init>()V\n    return-void\n.end method\n",
            encoding="utf-8")
    cli("build", "工程 A", "-o", "工程 A/outputs/base.apk")
    cli("flow", "decode-merge", "工程 A/outputs/base.apk", "-o", "merged")
    if sorted(p.stem for p in (root / "merged/smali").rglob("*.smali")) != ["Helper", "Main"]:
        raise AssertionError("合并后类集合不匹配")
    command("keytool", "-genkeypair", "-alias", "local", "-keyalg", "RSA", "-validity", "1",
            "-keystore", "test.p12", "-storepass:env", "APKDEV_SMOKE_PASS", "-dname", "CN=APKDev Smoke")
    profile = {"profiles": {"release": {"alias": "local", "keystore": "test.p12",
                                         "store_pass_env": "APKDEV_SMOKE_PASS"}}}
    (root / "test.json").write_text(json.dumps(profile), encoding="utf-8")
    cli("flow", "release", "工程 A", "--config", "test.json", "-o", "release.apk")
    cli("inspect", "release.apk")
    with zipfile.ZipFile(root / "release.apk") as apk:
        if not {"classes.dex", "classes2.dex"}.issubset(apk.namelist()):
            raise AssertionError("发布流程应保留两个 DEX")
    cli("align", "工程 A/outputs/base.apk", "-o", "aligned.apk")
    cli("sign", "aligned.apk", "--config", "test.json", "-o", "signed.apk")
    cli("verify", "signed.apk")
    cli("align", "signed.apk", "-o", "unchanged.apk")
    if (root / "signed.apk").read_bytes() != (root / "unchanged.apk").read_bytes():
        raise AssertionError("已经对齐的签名包应按原样复制")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("android_jar", type=Path)
    parser.add_argument("--native", type=Path, metavar="BINARY", help="通过指定的原生 APKDev 程序运行 --cli")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="apkdev smoke ") as work:
        run(Path(work), args.android_jar.resolve(), args.native)
    print("双 DEX 样包通过全部流程。")

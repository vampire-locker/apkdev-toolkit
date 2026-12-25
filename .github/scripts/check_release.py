"""Verify release metadata or a packaged desktop app. Uses Python 3.11+."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import tomllib
import zipfile

ROOT = Path(__file__).resolve().parents[2]
RELEASE = ROOT / "release"
NOTICES = "THIRD_PARTY_NOTICES.txt"


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def versions():
    def config(path):
        return json.loads((ROOT / path).read_text(encoding="utf-8"))

    version = config("package.json")["version"]
    npm = config("package-lock.json")
    cargo = tomllib.loads((ROOT / "src-tauri/Cargo.toml").read_text(encoding="utf-8"))
    lock = tomllib.loads((ROOT / "src-tauri/Cargo.lock").read_text(encoding="utf-8"))
    versions = {version, npm["version"], npm["packages"][""]["version"],
                config("src-tauri/tauri.conf.json")["version"], cargo["package"]["version"],
                next(p["version"] for p in lock["package"] if p["name"] == "apkdev")}
    require(len(versions) == 1, f"Inconsistent versions: {versions}")
    if os.environ.get("GITHUB_REF_TYPE") == "tag":
        require(os.environ.get("GITHUB_REF_NAME") == "v" + version, "Tag does not match package version")
        require((ROOT / "LICENSE").is_file(), "Confirm the project license before tagging a release")
    notices = (ROOT / NOTICES).read_text(encoding="utf-8")
    for name, meta in npm["packages"].items():
        if name and not meta.get("dev"):
            package = name.rsplit("node_modules/", 1)[-1] + "@" + meta["version"]
            require("npm  " + package + "  |" in notices, "Check notices for " + package)
    print("APKDev", version)


def cli(exe):
    with tempfile.TemporaryDirectory(prefix="APKDev smoke ") as tmp:
        def call(*args):
            result = subprocess.run([str(exe), "--cli", *args], cwd=tmp, timeout=40,
                                    stdin=subprocess.DEVNULL, capture_output=True, check=True)
            return result.stdout

        require(b"smali merge" in call("--help"), "CLI output missing")
        source = ROOT / "docs/examples/dual-dex"
        call("smali", "merge", str(source), "-o", "merged")
        out = Path(tmp) / "merged/smali/demo"
        for path, name in [("smali/demo/Log.smali", "Log.smali"),
                           ("smali_classes2/demo/log.smali", "log.1.smali")]:
            require((source / path).read_bytes() == (out / name).read_bytes(), "Unexpected merge result")


def check_windows_setup():
    # Only exercise install/uninstall in a clean, ephemeral Windows runner.
    if os.environ.get("APKDEV_CI_RUNNER") != "github-hosted" or os.environ.get("GITHUB_ACTIONS") != "true":
        print("Skipping installer outside GitHub-hosted Windows CI")
        return
    folder = Path(os.environ["LOCALAPPDATA"]) / "Programs/APKDev"
    require(not folder.exists(), "Refusing to touch an existing installation")
    subprocess.run([str(RELEASE / "APKDev-Windows-x64-Setup.exe"), "/S"], check=True, timeout=90)
    try:
        require((folder / NOTICES).is_file(), "Missing installed notices")
        cli(folder / "APKDev.exe")
    finally:
        subprocess.run([str(folder / "Uninstall.exe"), "/S"], check=True, timeout=60)
    for _ in range(100):
        if not folder.exists():
            break
        time.sleep(0.1)
    require(not folder.exists(), "Uninstall left application files")


def smoke():
    versions()
    names = set()
    for line in (RELEASE / "SHA256SUMS").read_text().splitlines():
        digest, name = line.split("  ", 1)
        require(Path(name).name == name, "Unexpected artifact path")
        with (RELEASE / name).open("rb") as file:
            require(hashlib.file_digest(file, "sha256").hexdigest() == digest, "Checksum mismatch: " + name)
        names.add(name)
        if name.endswith(".zip"):
            with zipfile.ZipFile(RELEASE / name) as archive:
                require(archive.testzip() is None, "Corrupt archive: " + name)
                prefix = "APKDev.app/Contents/Resources/" if "macOS" in name else ""
                require(archive.read(prefix + NOTICES) == (ROOT / NOTICES).read_bytes(), "Notice mismatch")
                if (ROOT / "LICENSE").exists():
                    require(archive.read(prefix + "LICENSE.txt") == (ROOT / "LICENSE").read_bytes(),
                            "Project license mismatch")
    if sys.platform == "darwin":
        require(any(name.startswith("APKDev-macOS-") for name in names), "Missing Mac package")
        app = RELEASE / "APKDev.app"
        subprocess.run(["codesign", "--verify", "--strict", str(app)], check=True)
        cli(app / "Contents/MacOS/apkdev")
    elif sys.platform == "win32":
        require({"APKDev-Windows-x64.zip", "APKDev-Windows-x64-Setup.exe"} <= names, "Missing Windows files")
        with tempfile.TemporaryDirectory() as tmp:
            with zipfile.ZipFile(RELEASE / "APKDev-Windows-x64.zip") as archive:
                archive.extractall(tmp)
            cli(Path(tmp) / "APKDev.exe")
        check_windows_setup()
    else:
        raise SystemExit("Run smoke checks on the native packaging platform")
    print("Verified checksums, package contents and CLI")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("versions", "smoke"))
    (versions if parser.parse_args().mode == "versions" else smoke)()

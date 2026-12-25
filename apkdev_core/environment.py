"""Locate and probe dependencies. Only the current subprocess environment is changed."""
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import xml.etree.ElementTree as ET

WINDOWS = os.name == "nt"
MAC = sys.platform == "darwin"
ROOT = Path(__file__).resolve().parents[1]
SDK_TOOLS = ("zipalign", "apksigner", "aapt")
HINT = {
    "java": "安装 Android Studio（含 JBR）或 JDK 17+，自定义安装可设置 JAVA_HOME。",
    "apktool": "安装 Apktool（macOS 可用 brew install apktool），或将官方 apktool.jar 放入工具箱 tools/，也可设置 APKDEV_APKTOOL 指向 JAR。",
    "zipalign": "在 Android Studio → SDK Manager → SDK Tools 安装 Android SDK Build-Tools 35.0.0 或更新版本（需要 -P 16）。",
    "apksigner": "在 Android Studio → SDK Manager → SDK Tools 安装 Android SDK Build-Tools 35.0.0 或更新版本。",
    "aapt": "在 Android Studio → SDK Manager → SDK Tools 安装 Android SDK Build-Tools。",
}
PROBES = {"java": ["-version"], "apktool": ["--version"], "aapt": ["version"],
          "zipalign": [], "apksigner": ["version"]}


def version_key(path):
    numbers = tuple(int(part) for part in re.findall(r'\d+', path.name))
    return (not bool(re.search(r'(?:rc|beta|alpha|preview)', path.name, re.I)), numbers)


def sdk_roots(environ, home, cwd):
    for key in ("ANDROID_HOME", "ANDROID_SDK_ROOT"):
        if environ.get(key):
            yield Path(environ[key]).expanduser(), key
    props = cwd / "local.properties"
    if props.is_file():
        for line in props.read_text(encoding="utf-8", errors="replace").splitlines():
            match = re.match(r"\s*sdk\.dir\s*=\s*(.*?)\s*$", line)
            if match:
                value = re.sub(r"\\([\\: =])", r"\1", match[1])
                yield (cwd / value).expanduser(), str(props)
                break
    adb = shutil.which("adb", path=environ.get("PATH", ""))
    if adb and Path(adb).resolve().parent.name == "platform-tools":
        yield Path(adb).resolve().parents[1], "adb 所在 SDK"
    # Android Studio records custom SDK locations in its JDK table.
    prefs = [home / "Library/Application Support/Google",
             Path(environ.get("APPDATA") or home / "AppData/Roaming") / "Google"]
    for base in prefs:
        for table in sorted(base.glob("AndroidStudio*/options/jdk.table.xml"), reverse=True):
            try:
                entries = ET.parse(table).findall(".//jdk")
            except (OSError, ET.ParseError):
                continue
            for entry in entries:
                kind, location = entry.find("type"), entry.find("homePath")
                if kind is not None and kind.get("value") == "Android SDK" and location is not None:
                    value = location.get("value", "").replace("$USER_HOME$", str(home))
                    if value:
                        yield Path(value).expanduser(), "Android Studio SDK 配置"
    local = Path(environ.get("LOCALAPPDATA") or home / "AppData/Local")
    yield local / "Android/Sdk", "Windows SDK 默认目录"
    yield home / "Library/Android/sdk", "macOS SDK 默认目录"
    yield home / "Android/Sdk", "SDK 默认目录"


def java_locations(env):
    if env.get("JAVA_HOME"):
        yield Path(env["JAVA_HOME"]), "JAVA_HOME"
    if MAC:
        for base in (Path("/Applications"), Path.home() / "Applications"):
            for studio in sorted(base.glob("Android Studio*.app")):
                yield studio / "Contents/jbr/Contents/Home", "Android Studio JBR"
        for base in (Path("/Library"), Path.home() / "Library"):
            for jdk in sorted((base / "Java/JavaVirtualMachines").glob("*/Contents/Home"), reverse=True):
                yield jdk, "已安装 JDK"
    if WINDOWS:
        for key in ("ProgramFiles", "LOCALAPPDATA"):
            if env.get(key):
                base = Path(env[key])
                yield base / "Android/Android Studio/jbr", "Android Studio JBR"
                yield base / "Programs/Android Studio/jbr", "Android Studio JBR"
                for vendor in ("Java", "Eclipse Adoptium", "Microsoft"):
                    for jdk in sorted((base / vendor).glob("jdk*"), key=version_key, reverse=True):
                        yield jdk, "已安装 JDK"


class Environment:
    def __init__(self):
        self.env = os.environ.copy()
        self.commands = {}
        self.details = {}

    def candidates(self, name):
        suffix = ".exe" if WINDOWS else ""
        if name == "apktool" and self.env.get("APKDEV_APKTOOL"):
            yield Path(self.env["APKDEV_APKTOOL"]).expanduser(), "APKDEV_APKTOOL"
            return
        if name == "java" and self.env.get("JAVA_HOME"):
            yield Path(self.env["JAVA_HOME"]) / "bin" / ("java" + suffix), "JAVA_HOME"
        found = shutil.which(name, path=self.env.get("PATH"))
        if found:
            yield Path(found), "PATH"
        if name in SDK_TOOLS:
            for root, source in sdk_roots(self.env, Path.home(), Path.cwd()):
                for folder in sorted((root / "build-tools").glob("*"), key=version_key, reverse=True):
                    if name == "apksigner" and WINDOWS:
                        yield folder / "lib/apksigner.jar", source
                    else:
                        yield folder / (name + suffix), source
        elif name == "java":
            for home, source in java_locations(self.env):
                yield home / "bin" / ("java" + suffix), source
        elif name == "apktool":
            folders = [ROOT / "tools", Path.home() / "bin"]
            if WINDOWS:
                folders += [Path(self.env.get("SystemRoot", "C:/Windows")), Path("C:/apktool"),
                            Path.home() / "scoop/apps/apktool/current"]
            else:
                folders += [Path("/opt/homebrew/opt/apktool/libexec"),
                            Path("/usr/local/opt/apktool/libexec"), Path("/usr/local/bin")]
            for folder in folders:
                yield folder / "apktool.jar", str(folder)
                for jar in sorted(folder.glob("apktool*.jar"), key=version_key, reverse=True):
                    yield jar, str(folder)

    def require(self, name):
        if name in self.commands:
            return self.commands[name]
        if name in ("apktool", "apksigner"):
            self.require("java")
        attempted = []
        seen = set()
        older_java = None
        for path, source in self.candidates(name):
            if WINDOWS and path.suffix.lower() in (".bat", ".cmd"):
                # Avoid cmd.exe argument re-parsing. Official distributions include these JARs.
                path = path.parent / ("lib/apksigner.jar" if name == "apksigner" else "apktool.jar")
            if path in seen:
                continue
            seen.add(path)
            if not path.is_file():
                continue
            command = [str(path)]
            if path.suffix.lower() == ".jar":
                command = self.commands["java"] + ["-jar", str(path)]
            try:
                probe = subprocess.run(command + PROBES[name], env=self.env, timeout=12,
                                       stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
                output = probe.stdout.decode(errors="replace").strip()
                # zipalign prints usage and exits nonzero without input.
                if name == "zipalign":
                    valid = "-P <pagesize_kb>" in output
                else:
                    valid = probe.returncode == 0 and bool(output)
                if not valid:
                    attempted.append(f"{path}（{output.splitlines()[0] if output else probe.returncode}）")
                    continue
            except (OSError, subprocess.TimeoutExpired) as exc:
                attempted.append(f"{path}（{exc}）")
                continue
            if name == "java":
                match = re.search(r'version "(?:1\.)?(\d+)', output)
                if match and int(match[1]) < 17:
                    if older_java is None:
                        older_java = (path, source, command, output)
                    continue
                self.use_java(path)
            info = "支持 16 KB 对齐" if name == "zipalign" else output.splitlines()[0]
            self.details[name] = f"{path}  [{source}，{info}]"
            self.commands[name] = command
            return command
        if older_java:
            path, source, command, output = older_java
            self.use_java(path)
            self.details[name] = f"{path}  [{source}，{output.splitlines()[0]}]"
            self.commands[name] = command
            return command
        detail = (" 已尝试 " + "、".join(attempted)) if attempted else ""
        sdk_hint = " 若 SDK 在自定义位置，设置 ANDROID_HOME 或从含 local.properties 的工程目录启动。" if name in SDK_TOOLS else ""
        raise ValueError(f"{name} 不可用。{HINT[name]}{sdk_hint}{detail}")

    def use_java(self, path):
        actual = path.resolve()
        self.env["PATH"] = str(path.parent) + os.pathsep + self.env.get("PATH", "")
        if actual != Path("/usr/bin/java") and actual.parent.name == "bin":
            self.env["JAVA_HOME"] = str(actual.parent.parent)
        else:
            self.env.pop("JAVA_HOME", None)

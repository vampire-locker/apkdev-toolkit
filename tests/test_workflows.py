import io
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from contextlib import redirect_stdout
from unittest.mock import patch

import apkdev
from apkdev_core.environment import Environment, sdk_roots
from apkdev_core.operations import align, release, signing_args, staged, verify


class ToolkitTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.src = self.root / "输入 工程"
        self.src.mkdir()
        self.dest = self.root / "新工程"

    def smali(self, tree, name, descriptor, tail=""):
        path = self.src / tree / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(f".class public {descriptor}\n.super Ljava/lang/Object;\n{tail}", encoding="utf-8")

    def merge(self):
        with redirect_stdout(io.StringIO()):
            apkdev.main(["smali", "merge", str(self.src), "-o", str(self.dest)])

    def test_smali_case_collision_and_duplicate(self):
        self.smali("smali", "A.smali", "LA;")
        self.smali("smali_classes2", "a.smali", "La;")
        self.smali("smali_classes3", "other.smali", "LA;", "# latest")
        self.merge()
        self.assertEqual(sorted(p.name for p in (self.dest / "smali").iterdir()), ["A.smali", "a.1.smali"])
        self.assertIn("# latest", (self.dest / "smali/A.smali").read_text())
        self.assertTrue((self.src / "smali_classes2/a.smali").is_file())

    def test_failed_merge_does_not_publish(self):
        self.smali("smali", "A.smali", "LA;")
        (self.src / "smali/bad.smali").touch()
        with self.assertRaisesRegex(ValueError, ".class"):
            self.merge()
        self.assertEqual(list(self.root.iterdir()), [self.src])

    def test_existing_output_and_concurrent_use(self):
        with staged(self.dest, self.src) as work:
            with self.assertRaisesRegex(ValueError, "已有任务"):
                with staged(self.dest, self.src):
                    self.fail()
            work.write_text("first")
        with self.assertRaisesRegex(ValueError, "输出已存在"):
            with staged(self.dest, self.src):
                self.fail()
        self.assertEqual(self.dest.read_text(), "first")

    def test_overlap_refused(self):
        with self.assertRaises(ValueError):
            with staged(self.src / "copy", self.src):
                self.fail()

    def test_windows_sdk_layout_without_path(self):
        sdk = self.root / "AppData/Local/Android/Sdk"
        for version in ("9.0.0", "35.0.1-rc1", "35.0.0"):
            (sdk / "build-tools" / version / "lib").mkdir(parents=True)
        env = Environment()
        env.env = {"LOCALAPPDATA": str(self.root / "AppData/Local"), "PATH": ""}
        with patch("apkdev_core.environment.WINDOWS", True), patch.object(Path, "home", return_value=self.root):
            align = list(env.candidates("zipalign"))
            sign = list(env.candidates("apksigner"))
        self.assertEqual(align[0][0], sdk / "build-tools/35.0.0/zipalign.exe")
        self.assertEqual(sign[0][0], sdk / "build-tools/35.0.0/lib/apksigner.jar")

    def test_sdk_local_properties(self):
        (self.src / "local.properties").write_text("sdk.dir=Android\\ SDK\n")
        self.assertEqual(next(sdk_roots({}, self.root, self.src))[0], self.src / "Android SDK")

    def test_old_zipalign_falls_back_to_sdk(self):
        old, new = self.root / "old", self.root / "new"
        old.touch()
        new.touch()
        env = Environment()
        probes = [subprocess.CompletedProcess([], 1, stdout=b"Usage: zipalign [-p]"),
                  subprocess.CompletedProcess([], 1, stdout=b"Usage: zipalign [-P <pagesize_kb>]")]
        with patch.object(env, "candidates", return_value=[(old, "PATH"), (new, "SDK")]), patch(
                "subprocess.run", side_effect=probes):
            self.assertEqual(env.require("zipalign"), [str(new)])
        with patch.object(Environment, "candidates", return_value=[]):
            with self.assertRaisesRegex(ValueError, "SDK Manager"):
                Environment().require("zipalign")

    def test_android_studio_custom_sdk(self):
        base = self.root / "AppData/Roaming/Google/AndroidStudio2025.1/options"
        base.mkdir(parents=True)
        (base / "jdk.table.xml").write_text(
            '<application><jdk><type value="Android SDK"/><homePath value="$USER_HOME$/custom"/>'
            '</jdk></application>')
        roots = list(sdk_roots({"PATH": ""}, self.root, self.src))
        self.assertIn((self.root / "custom", "Android Studio SDK 配置"), roots)

    def test_verify_runs_both_checks_when_alignment_fails(self):
        failure = subprocess.CalledProcessError(1, "zipalign",
                output=b"25 assets/icon.png (BAD - 1)\nVerification FAILED\n")
        with patch("apkdev_core.operations.invoke", side_effect=[failure, None]) as invoke, redirect_stdout(io.StringIO()):
            with self.assertRaisesRegex(ValueError, "ZIP"):
                verify(Environment(), self.src)
        self.assertEqual([call.args[1] for call in invoke.call_args_list], ["zipalign", "apksigner"])

    def test_standalone_sign_does_not_publish_when_verification_fails(self):
        apk = self.src / "demo.apk"
        apk.write_bytes(b"original")
        with patch("apkdev_core.operations.signing_args", return_value=[]), patch(
                "apkdev_core.operations.sign", side_effect=lambda env, source, target, args: target.write_bytes(b"bad")), patch(
                "apkdev_core.operations.verify_signature", side_effect=subprocess.CalledProcessError(1, "verify")):
            with self.assertRaises(subprocess.CalledProcessError):
                apkdev.main(["sign", str(apk), "-o", str(self.dest)])
        self.assertFalse(self.dest.exists())
        self.assertEqual(apk.read_bytes(), b"original")

    def test_already_aligned_is_unchanged(self):
        apk = self.src / "signed.apk"
        apk.write_bytes(b"signed bytes")
        with patch("apkdev_core.operations.invoke") as invoke, redirect_stdout(io.StringIO()):
            align(Environment(), apk, self.dest)
        self.assertEqual(invoke.call_count, 1)
        self.assertEqual(apk.read_bytes(), self.dest.read_bytes())

    def test_release_skips_realigning_aligned_input(self):
        with patch.object(Environment, "require"), patch(
                "apkdev_core.operations.build", side_effect=lambda env, project, dest: dest.write_bytes(b"apk")), patch(
                "apkdev_core.operations.needs_alignment", return_value=False), patch(
                "apkdev_core.operations.sign") as sign, patch("apkdev_core.operations.verify"), redirect_stdout(io.StringIO()):
            release(Environment(), self.src, self.dest, [])
        self.assertEqual(sign.call_args.args[1].name, "unsigned.apk")

    def test_release_failure_retains_only_completed_steps(self):
        def failing_align(env, name, *args):
            self.assertEqual(name, "zipalign")
            args[-1].write_bytes(b"partial")
            raise ValueError("alignment failed")

        with patch.object(Environment, "require"), patch(
                "apkdev_core.operations.build", side_effect=lambda env, project, dest: dest.write_bytes(b"apk")), patch(
                "apkdev_core.operations.needs_alignment", return_value=True), patch(
                "apkdev_core.operations.invoke", side_effect=failing_align), redirect_stdout(io.StringIO()):
            with self.assertRaisesRegex(ValueError, "alignment failed"):
                with staged(self.dest, self.src) as dest:
                    release(Environment(), self.src, dest, [])
        self.assertFalse(self.dest.exists())
        work, = self.root.glob("apkdev-release-*")
        self.assertEqual(list(work.iterdir()), [work / "unsigned.apk"])

    def test_profile_secret_stays_in_environment(self):
        (self.src / "sample.jks").touch()
        config = self.src / "keys.json"
        config.write_text(json.dumps({"profiles": {"ci": {
            "keystore": "sample.jks", "alias": "local", "store_pass_env": "APKDEV_TEST_SECRET"}}}))
        with patch.dict(os.environ, {"APKDEV_TEST_SECRET": "temporary-value"}):
            args = signing_args("ci", config)
        self.assertIn("env:APKDEV_TEST_SECRET", args)
        self.assertNotIn("temporary-value", args)


if __name__ == "__main__":
    unittest.main()

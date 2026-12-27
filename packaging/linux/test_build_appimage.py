"""Offline staging checks. Does not start DotPool or touch an account."""
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import tempfile
import unittest

SCRIPT = Path(__file__).with_name("build_appimage.py")


@unittest.skipUnless(platform.system() == "Linux" and platform.machine() in ("x86_64", "aarch64"),
                     "native ELF fixture required")
class PackageTests(unittest.TestCase):
    def command(self, *args):
        return subprocess.run([sys.executable, str(SCRIPT), "--gui", "/usr/bin/true",
                               "--cli", "/usr/bin/false", *map(str, args)],
                              text=True, capture_output=True)

    def test_appdir_contents_and_dispatch(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "Fixture.AppDir"
            result = self.command("--appdir", root)
            self.assertEqual(result.returncode, 0, result.stderr)
            report = json.loads(result.stdout)
            self.assertEqual(report["architecture"], platform.machine())
            self.assertIn("libc.so.6", report["host_dt_needed"])
            self.assertEqual(report["bundled_sonames"], [])
            for name in ("AppRun", "dotpool.desktop", "dotpool.svg",
                         "usr/bin/dotpool", "usr/bin/dotpoolctl",
                         "usr/share/licenses/dotpool/LICENSE",
                         "usr/share/dotpool/runtime-dependencies.json"):
                self.assertTrue((root / name).is_file(), name)
            env = {k: v for k, v in os.environ.items() if k != "APPDIR"}
            self.assertEqual(subprocess.run([str(root / "AppRun")], env=env).returncode, 0)
            self.assertEqual(subprocess.run([str(root / "AppRun"), "--cli"], env=env).returncode, 1)
            repeat = self.command("--appdir", root)
            self.assertNotEqual(repeat.returncode, 0)
            self.assertTrue((root / "AppRun").is_file())

    def test_fail_closed_inputs(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            wrong = "aarch64" if platform.machine() == "x86_64" else "x86_64"
            wrong_arch = self.command("--arch", wrong, "--appdir", root / "Wrong.AppDir")
            self.assertNotEqual(wrong_arch.returncode, 0)
            self.assertFalse((root / "Wrong.AppDir").exists())
            host_lib = self.command("--appdir", root / "Host.AppDir", "--bundle",
                                    "libc.so.6", "/usr/bin/true", "/usr/bin/true")
            self.assertNotEqual(host_lib.returncode, 0)
            self.assertFalse((root / "Host.AppDir").exists())
            output = root / "Wrong.AppImage"
            mismatch = self.command("--output", output, "--tool", "/usr/bin/true",
                                    "--tool-sha256", "0" * 64, "--runtime", "/usr/bin/true",
                                    "--runtime-sha256", "0" * 64)
            self.assertNotEqual(mismatch.returncode, 0)
            self.assertIn("SHA-256 mismatch", mismatch.stderr)
            self.assertFalse(output.exists())
            output.write_bytes(b"preserve")
            repeat = self.command("--output", output, "--tool", "/usr/bin/true",
                                  "--runtime", "/usr/bin/true")
            self.assertNotEqual(repeat.returncode, 0)
            self.assertEqual(output.read_bytes(), b"preserve")


if __name__ == "__main__":
    unittest.main()

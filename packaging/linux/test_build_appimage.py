"""Offline staging checks. Does not start Conclave or touch an account."""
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
            self.assertEqual(report["application"], "Conclave")
            self.assertEqual(report["architecture"], platform.machine())
            self.assertIn("libc.so.6", report["host_dt_needed"])
            self.assertEqual(report["bundled_sonames"], [])
            expected = {"AppRun", "conclave.desktop", "conclave.svg", ".DirIcon",
                        "usr/bin/conclave", "usr/bin/conclavectl",
                        "usr/share/applications/conclave.desktop",
                        "usr/share/icons/hicolor/scalable/apps/conclave.svg",
                        "usr/share/licenses/conclave/LICENSE",
                        "usr/share/conclave/runtime-dependencies.json"}
            for notice in sorted((SCRIPT.parent / "licenses").glob("*.txt")):
                target = root / "usr/share/licenses/conclave" / notice.name
                expected.add(target.relative_to(root).as_posix())
                self.assertEqual(target.read_bytes(), notice.read_bytes())
            self.assertTrue((root / "usr/share/licenses/conclave/PDFium-Font-LICENSE.txt").is_file())
            self.assertTrue((root / "usr/share/licenses/conclave/Adobe-CMap-LICENSE.txt").is_file())
            actual = {p.relative_to(root).as_posix() for p in root.rglob("*")
                      if p.is_file() or p.is_symlink()}
            self.assertEqual(actual, expected)
            self.assertEqual((root / ".DirIcon").readlink(), Path("conclave.svg"))
            desktop = (root / "conclave.desktop").read_text()
            for field in ("Name=Conclave", "Exec=conclave", "Icon=conclave"):
                self.assertIn(field, desktop.splitlines())
            self.assertEqual((root / "usr/share/applications/conclave.desktop").read_text(), desktop)
            self.assertEqual((root / "usr/share/licenses/conclave/LICENSE").read_bytes(),
                             (SCRIPT.parent.parent.parent / "LICENSE").read_bytes())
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

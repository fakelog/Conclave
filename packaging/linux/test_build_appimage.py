"""Offline staging checks. Does not start Conclave or touch an account."""
import hashlib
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
            self.assertIsNone(report["optional_audio"])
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
            for field in ("Name=Conclave", "Exec=conclave", "Icon=conclave",
                          f"StartupWMClass={(root / 'conclave.desktop').stem}"):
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

    @unittest.skipUnless(platform.machine() == "x86_64", "optional helper is x86_64 only")
    def test_optional_audio_isolated_elf_and_exact_layout(self):
        # Inert ELF fixture with the exact required DT_NEEDED name. No real
        # PipeWire library, server, device, socket, helper execution or install.
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            lib = root / "libpipewire-0.3.so.0"
            (root / "fixture-library.c").write_text("void fixture(void) {}\n")
            (root / "fixture-helper.c").write_text("void fixture(void); int main(void){fixture();return 0;}\n")
            subprocess.run(["cc", "-shared", "-fPIC", "-Wl,-soname,libpipewire-0.3.so.0",
                            str(root / "fixture-library.c"), "-o", str(lib)], check=True)
            helper = root / "fixture-helper"
            subprocess.run(["cc", str(root / "fixture-helper.c"), str(lib), "-o", str(helper)], check=True)
            appdir = root / "Audio.AppDir"
            result = self.command("--audio-helper", helper, "--library-dir", root, "--appdir", appdir)
            self.assertEqual(result.returncode, 0, result.stderr)
            report = json.loads(result.stdout)
            audio = report["optional_audio"]
            self.assertIn("libpipewire-0.3.so.0", audio["host_dt_needed"])
            self.assertNotIn("libpipewire-0.3.so.0", report["host_dt_needed"])
            self.assertEqual(report["bundled_sonames"], [])
            self.assertEqual(list((appdir / "usr/lib").iterdir()), [])
            staged_helper = appdir / "usr/bin/conclave-audio-helper"
            self.assertEqual(staged_helper.read_bytes(), helper.read_bytes())
            self.assertEqual(staged_helper.stat().st_mode & 0o777, 0o755)
            source = SCRIPT.parent.parent.parent / "crates/audio-helper"
            config_dir = appdir / "usr/bin/conclave-audio-config"
            config = config_dir / "conclave-audio.conf"
            license_file = appdir / "usr/share/licenses/conclave/Audio-helper-DEPENDENCY-LICENSES.txt"
            self.assertEqual(list(config_dir.iterdir()), [config])
            self.assertEqual(config.read_bytes(), (source / "assets/conclave-audio.conf").read_bytes())
            self.assertEqual(license_file.read_bytes(), (source / "DEPENDENCY-LICENSES.txt").read_bytes())
            for field, path in [("helper_sha256", staged_helper), ("config_sha256", config),
                                ("licenses_sha256", license_file)]:
                self.assertEqual(audio[field], hashlib.sha256(path.read_bytes()).hexdigest())
            floor = lambda value: tuple(map(int, value.split("."))) if value else ()
            self.assertGreaterEqual(floor(report["minimum_detected_glibc"]), floor(audio["minimum_detected_glibc"]))

            rpath_helper = root / "rpath-helper"
            subprocess.run(["cc", str(root / "fixture-helper.c"), str(lib),
                            "-Wl,-rpath," + str(root), "-o", str(rpath_helper)], check=True)
            for bad in (Path("/usr/bin/true"), lib, rpath_helper, root / "missing"):
                output = root / "Bad.AppDir"
                result = self.command("--audio-helper", bad, "--library-dir", root, "--appdir", output)
                self.assertNotEqual(result.returncode, 0)
                self.assertFalse(output.exists())
            # Neither the optional layer nor explicit bundling may redistribute
            # the host PipeWire or SPA runtime.
            for soname in ("libpipewire-0.3.so.0", "libspa-support.so", "libspa.so"):
                output = root / "Bundle.AppDir"
                result = self.command("--bundle", soname, lib, source / "DEPENDENCY-LICENSES.txt",
                                      "--appdir", output)
                self.assertNotEqual(result.returncode, 0)
                self.assertFalse(output.exists())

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

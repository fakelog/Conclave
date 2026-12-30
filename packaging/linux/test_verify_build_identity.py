"""Synthetic extracted-launcher build identity checks. No real package launch."""
import tempfile
import unittest
from pathlib import Path

from verify_build_identity import expected_line, valid_source_sha, verify_launcher

SHA = "0123456789abcdef0123456789abcdef01234567"
VERSION = "1.2.3-rc.1"


class BuildIdentityTests(unittest.TestCase):
    def fake_launcher(self, root, fault=""):
        launcher = Path(root) / "AppRun"
        launcher.write_text(
            "#!/usr/bin/python3\n"
            "import os, pathlib, sys\n"
            f"fault = {fault!r}\n"
            f"source = {SHA!r}\n"
            f"version = {VERSION!r}\n"
            "assert 'CONCLAVE_API_KEY' not in os.environ\n"
            "assert 'DISPLAY' not in os.environ and 'WAYLAND_DISPLAY' not in os.environ\n"
            "path = pathlib.Path(os.environ['CONCLAVE_DATA_PATH'])\n"
            "assert path.parent.is_file() and not path.exists()\n"
            "assert os.environ['DOTPOOL_DATA_PATH'] == str(path)\n"
            "assert sys.argv[1:] in (['--version'], ['--cli', '--version'])\n"
            "program = 'conclavectl' if sys.argv[1] == '--cli' else 'conclave'\n"
            "if fault == 'wrong-cli' and program == 'conclavectl': source = 'f' * 40\n"
            "if fault == 'wrong-gui' and program == 'conclave': version = '9.9.9'\n"
            "if fault == 'failed': sys.exit(2)\n"
            "if fault == 'workspace': path.parent.write_bytes(b'changed')\n"
            "if fault == 'state': (pathlib.Path(os.environ['XDG_DATA_HOME']) / 'unexpected').touch()\n"
            "print(f'{program} {version} (build source: {source})')\n"
            "if fault == 'extra': print('additional output')\n"
            "if fault == 'stderr': print('unexpected stderr', file=sys.stderr)\n",
            encoding="ascii",
        )
        launcher.chmod(0o700)
        return launcher

    def test_strict_identity_format(self):
        self.assertTrue(valid_source_sha(SHA))
        self.assertEqual(
            expected_line("conclave", VERSION, SHA),
            f"conclave {VERSION} (build source: {SHA})\n".encode("ascii"),
        )
        self.assertEqual(expected_line("conclavectl", "0.1.2", SHA),
                         f"conclavectl 0.1.2 (build source: {SHA})\n".encode("ascii"))
        for invalid in ("", "A" * 40, "a" * 39, "a" * 41, "g" * 40,
                        "é" * 40, "a" * 39 + "\n", None):
            self.assertFalse(valid_source_sha(invalid))
            with self.assertRaises(ValueError):
                expected_line("conclave", VERSION, invalid)
        for version in ("", "v1.2.3", "01.2.3", "1.2", "1.2.3+build", "1.2.3-01", "1.2.3\n"):
            with self.assertRaises(ValueError):
                expected_line("conclave", version, SHA)

    def test_both_commands_exact_and_no_state_write(self):
        with tempfile.TemporaryDirectory() as directory:
            launcher = self.fake_launcher(directory)
            verify_launcher(launcher, VERSION, SHA)
            self.assertEqual(list(Path(directory).iterdir()), [launcher])

    def test_reject_mismatch_error_or_synthetic_state_write(self):
        for fault in ("wrong-cli", "wrong-gui", "failed", "workspace", "state", "extra", "stderr"):
            with self.subTest(fault=fault), tempfile.TemporaryDirectory() as directory:
                with self.assertRaises(ValueError):
                    verify_launcher(self.fake_launcher(directory, fault), VERSION, SHA)


if __name__ == "__main__":
    unittest.main()

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from bump_version import check_tag, next_version, plan


def fixture(version="0.1.2"):
    return (
        f'[package]\nname = "conclave"\nversion = "{version}"\n'
        '[dependencies]\nexample = "0.1.2"\n',
        f'version = 4\n\n[[package]]\nname = "conclave"\nversion = "{version}"\n'
        'dependencies = ["example"]\n\n[[package]]\nname = "example"\nversion = "0.1.2"\n',
    )


class BumpVersionTests(unittest.TestCase):
    def test_repeated_patch_and_no_dependency_change(self):
        manifest, lock = fixture()
        old, new, manifest, lock = plan(manifest, lock)
        self.assertEqual((old, new), ("0.1.2", "0.1.3"))
        self.assertIn('example = "0.1.2"', manifest)
        self.assertIn('name = "example"\nversion = "0.1.2"', lock)
        self.assertEqual(plan(manifest, lock)[:2], ("0.1.3", "0.1.4"))

    def test_invalid_or_overflow(self):
        for value in ("0.01.2", "1.2", "1.2.3-rc.1", "1.2.3+meta",
                      "1.2.18446744073709551615", "18446744073709551616.0.0",
                      "1.2." + "9" * 100):
            with self.subTest(value=value), self.assertRaises(ValueError):
                next_version(value)

    def test_mismatched_or_duplicate_lock_entry(self):
        manifest, lock = fixture()
        for invalid in (
            lock.replace('name = "conclave"\nversion = "0.1.2"', 'name = "conclave"\nversion = "0.1.1"'),
            lock + '\n[[package]]\nname = "conclave"\nversion = "0.1.2"\n',
            lock.replace('name = "conclave"\nversion = "0.1.2"', 'name = "conclave"\nversion = "0.1.2"\nsource = "registry+x"'),
        ):
            with self.subTest(invalid=invalid), self.assertRaises(ValueError):
                plan(manifest, invalid)

    def test_existing_tag_fails_closed(self):
        check_tag("0.1.3", {"v0.1.2", "v0.1.30"})
        with self.assertRaises(ValueError):
            check_tag("0.1.3", {"v0.1.3"})

    def test_cli_failure_keeps_both_files_and_valid_apply_changes_only_two_lines(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            manifest, lock = fixture()
            (root / "Cargo.toml").write_text(manifest)
            (root / "Cargo.lock").write_text(lock)
            tags = root / "tags"
            tags.write_text("v0.1.3\n")
            command = [sys.executable, str(Path(__file__).with_name("bump_version.py")),
                       "--root", str(root), "--existing-tags", str(tags), "--apply"]
            for expected in ("0.1.1", "0.1.2"):
                result = subprocess.run(command + ["--expect", expected], capture_output=True)
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual((root / "Cargo.toml").read_text(), manifest)
                self.assertEqual((root / "Cargo.lock").read_text(), lock)
            tags.write_text("")
            result = subprocess.run(command + ["--expect", "0.1.2"], capture_output=True, check=True)
            self.assertEqual(json.loads(result.stdout)["tag"], "v0.1.3")
            self.assertEqual((root / "Cargo.toml").read_text(), manifest.replace('version = "0.1.2"', 'version = "0.1.3"', 1))
            self.assertEqual((root / "Cargo.lock").read_text(), lock.replace('version = "0.1.2"', 'version = "0.1.3"', 1))

    def test_nonforce_push_rejects_concurrent_sibling_version_commit(self):
        def git(cwd, *args, check=True):
            return subprocess.run(["git", *args], cwd=cwd, capture_output=True,
                                  text=True, check=check)
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            remote = root / "remote.git"
            git(root, "init", "--bare", str(remote))
            first = root / "first"
            git(root, "clone", str(remote), str(first))
            git(first, "switch", "-c", "main")
            (first / "version").write_text("0.1.2")
            git(first, "add", "version")
            git(first, "-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
                "commit", "-m", "base")
            git(first, "push", "origin", "HEAD:refs/heads/main")
            second = root / "second"
            git(root, "clone", "--branch", "main", str(remote), str(second))
            for checkout, content in ((first, "0.1.3 A"), (second, "0.1.3 B")):
                (checkout / "version").write_text(content)
                git(checkout, "-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
                    "commit", "-am", content)
            git(first, "push", "origin", "HEAD:refs/heads/main")
            before = git(remote, "rev-parse", "refs/heads/main").stdout
            result = git(second, "push", "origin", "HEAD:refs/heads/main", check=False)
            self.assertNotEqual(result.returncode, 0)
            self.assertEqual(git(remote, "rev-parse", "refs/heads/main").stdout, before)


if __name__ == "__main__":
    unittest.main()

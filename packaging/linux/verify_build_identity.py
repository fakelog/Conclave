#!/usr/bin/env python3
"""Verify declared build source on extracted GUI/CLI without workspace access.

This is not a binary signature or authentication proof. Only invoke the
already-built, locally extracted launcher; no downloads, install or platform
launch. The exact standalone version commands exit before GUI/Store startup.
"""
import argparse
import os
from pathlib import Path
import re
import subprocess
import tempfile

_NUM = r"(?:0|[1-9][0-9]*)"
_IDENT = rf"(?:{_NUM}|[0-9]*[A-Za-z-][0-9A-Za-z-]*)"
_VERSION = re.compile(rf"{_NUM}\.{_NUM}\.{_NUM}(?:-{_IDENT}(?:\.{_IDENT})*)?")


def valid_source_sha(value):
    return isinstance(value, str) and re.fullmatch(r"[0-9a-f]{40}", value) is not None


def expected_line(program, version, source):
    if program not in {"conclave", "conclavectl"}:
        raise ValueError("Unexpected build identity program")
    if not isinstance(version, str) or len(version) > 80 or not _VERSION.fullmatch(version):
        raise ValueError("Invalid build identity version")
    if not valid_source_sha(source):
        raise ValueError("Invalid build identity source SHA")
    return f"{program} {version} (build source: {source})\n".encode("ascii")


def verify_launcher(launcher, version, source):
    expected = [
        (["--version"], expected_line("conclave", version, source)),
        (["--cli", "--version"], expected_line("conclavectl", version, source)),
    ]
    launcher = Path(launcher).resolve(strict=True)
    if not launcher.is_file() or not os.access(launcher, os.X_OK):
        raise ValueError("Expected extracted executable launcher")
    with tempfile.TemporaryDirectory(prefix="conclave-build-identity-") as directory:
        root = Path(directory)
        for name in ("home", "data", "config", "cache", "state", "runtime", "tmp"):
            (root / name).mkdir(mode=0o700)
        poison = root / "not-a-directory"
        marker = b"synthetic-impossible-workspace"
        poison.write_bytes(marker)
        impossible = str(poison / "workspace.json")
        env = {
            "PATH": "/usr/bin:/bin",
            "HOME": str(root / "home"),
            "TMPDIR": str(root / "tmp"),
            "CONCLAVE_DATA_PATH": impossible,
            "DOTPOOL_DATA_PATH": impossible,
            "LANG": "C",
            "LC_ALL": "C",
        }
        for name in ("data", "config", "cache", "state"):
            env[f"XDG_{name.upper()}_HOME"] = str(root / name)
        env["XDG_RUNTIME_DIR"] = str(root / "runtime")
        for flags, stdout in expected:
            result = subprocess.run(
                [str(launcher), *flags], env=env, cwd=root,
                stdin=subprocess.DEVNULL, capture_output=True, timeout=30,
                check=False,
            )
            if result.returncode != 0 or result.stdout != stdout or result.stderr:
                raise ValueError("Extracted executable reported a mismatched build identity")
        if poison.read_bytes() != marker or Path(impossible).exists():
            raise ValueError("Version inspection altered the synthetic workspace")
        for name in ("home", "data", "config", "cache", "state", "runtime"):
            if any((root / name).iterdir()):
                raise ValueError("Version inspection wrote local state")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", required=True)
    parser.add_argument("--source", required=True)
    parser.add_argument("launcher", type=Path)
    args = parser.parse_args()
    verify_launcher(args.launcher, args.version, args.source)
    print("Extracted GUI/CLI declared build source checked (not a signature)")


if __name__ == "__main__":
    main()

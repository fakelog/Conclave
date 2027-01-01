#!/usr/bin/env python3
"""Advance only Conclave's stable patch version in a disposable checkout.

No Git commands, tags, network or publication. The workflow reviews the
resulting two-file diff, verifies artifacts, and commits/pushes separately.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path
import re
import tomllib

MAX_COMPONENT = (1 << 64) - 1
STABLE = re.compile(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)")


def next_version(version: str) -> str:
    match = STABLE.fullmatch(version)
    if not match or any(len(x) > 20 for x in match.groups()):
        raise ValueError("automatic patch bump requires a bounded stable SemVer")
    major, minor, patch = map(int, match.groups())
    if max(major, minor, patch) > MAX_COMPONENT or patch == MAX_COMPONENT:
        raise ValueError("version component overflow")
    return f"{major}.{minor}.{patch + 1}"


def plan(manifest: str, lock: str) -> tuple[str, str, str, str]:
    package = tomllib.loads(manifest)["package"]
    if package["name"] != "conclave" or not isinstance(package["version"], str):
        raise ValueError("not the Conclave package manifest")
    old = package["version"]
    new = next_version(old)
    rows = [row for row in tomllib.loads(lock)["package"] if row["name"] == "conclave"]
    if len(rows) != 1 or rows[0]["version"] != old or "source" in rows[0] or "checksum" in rows[0]:
        raise ValueError("exact local Conclave lock entry does not match manifest")

    # Change the version in the package table only, not dependency versions,
    # metadata, or arbitrary equal strings elsewhere in either TOML file.
    package_sections = list(re.finditer(r"(?m)^\[package\]\s*\n(?:(?!^\[)[\s\S])*", manifest))
    if len(package_sections) != 1:
        raise ValueError("ambiguous package section")
    section = package_sections[0]
    old_line = f'version = "{old}"'
    new_line = f'version = "{new}"'
    text = section.group()
    if len(re.findall(r"(?m)^" + re.escape(old_line) + r"$", text)) != 1:
        raise ValueError("unexpected exact package version layout")
    updated = manifest[:section.start()] + re.sub(r"(?m)^" + re.escape(old_line) + r"$", new_line, text, count=1) + manifest[section.end():]

    lock_header = f'[[package]]\nname = "conclave"\n{old_line}\n'
    if lock.count(lock_header) != 1:
        raise ValueError("unexpected exact local lock layout")
    updated_lock = lock.replace(lock_header, lock_header.replace(old_line, new_line), 1)

    # Reparse both and prove no other decoded value changed.
    before_manifest = tomllib.loads(manifest)
    before_manifest["package"]["version"] = new
    before_lock = tomllib.loads(lock)
    next(row for row in before_lock["package"] if row["name"] == "conclave")["version"] = new
    if tomllib.loads(updated) != before_manifest or tomllib.loads(updated_lock) != before_lock:
        raise ValueError("version rewrite changed unrelated source")
    return old, new, updated, updated_lock


def check_tag(new: str, existing: set[str]) -> None:
    if f"v{new}" in existing:
        raise ValueError("next version tag already exists; refusing overwrite")


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=Path("."))
    parser.add_argument("--expect", required=True, help="exact currently reviewed version")
    parser.add_argument("--existing-tags", type=Path, required=True,
                        help="one literal existing tag name per line, supplied by workflow")
    parser.add_argument("--apply", action="store_true")
    args = parser.parse_args()
    manifest = args.root / "Cargo.toml"
    lock = args.root / "Cargo.lock"
    for path in (manifest, lock):
        if path.is_symlink() or not path.is_file():
            raise ValueError("expected ordinary tracked source files")
    old, new, updated, updated_lock = plan(
        manifest.read_bytes().decode("utf-8"), lock.read_bytes().decode("utf-8"))
    if old != args.expect:
        raise ValueError("reviewed version changed")
    check_tag(new, set(args.existing_tags.read_text().splitlines()))
    if args.apply:
        # This is a disposable checkout. No source is committed or pushed
        # unless both writes and the subsequent exact diff checks succeed.
        manifest.write_bytes(updated.encode("utf-8"))
        lock.write_bytes(updated_lock.encode("utf-8"))
    print(json.dumps({"previous": old, "version": new, "tag": f"v{new}"}, sort_keys=True))


if __name__ == "__main__":
    main()

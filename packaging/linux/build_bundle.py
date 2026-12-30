#!/usr/bin/env python3
"""Build and statically verify Conclave's unsigned EROFS Bundle.

Use the official CLI and adjacent runtime from pinned Bundle source. No launch,
permission grant, installation, signing, provider or FUSE mount is performed.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import tomllib
from verify_build_identity import verify_launcher, valid_source_sha

HERE = Path(__file__).resolve().parent
BUNDLE_SHA = "0c8c096663ec265843e3a750f602fd6f473252c3"


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def command(args, **kwargs):
    return subprocess.run([str(arg) for arg in args], check=True, **kwargs)


def expect(condition, message):
    if not condition:
        raise ValueError(message)


def verify_manifest(observed, expected):
    for field in ("version", "id", "entrypoint", "home_layout", "document_recipient", "desktop"):
        expect(observed.get(field) == expected[field], f"Bundle manifest mismatch: {field}")
    expect(not observed.get("permissions") and not observed.get("argv")
           and not observed.get("environment") and not observed.get("managed_launch_actions")
           and not observed.get("local_profile"), "unexpected launch or permission declarations")
    # Upstream serializes some intentionally false group fields and empty maps.
    def enabled(group):
        return {k: v for k, v in group.items() if v not in (False, {}, [])}
    permission = observed["permission"]
    expect(set(permission) == {"required", "optional"}, "unexpected permission group")
    for group in ("required", "optional"):
        expect(enabled(permission[group]) == expected["permission"][group],
               f"unexpected Bundle {group} permission")


def extract_verified_image(package, runtime, image):
    """Read the documented native v1 footer after official bundle verify."""
    length = package.stat().st_size
    with package.open("rb") as source:
        source.seek(-64, os.SEEK_END)
        magic, version, arch, fs, flags, json_size, image_size, reserved, internal = struct.unpack(
            "<8sHHHHIQ4s32s", source.read(64))
        expect((magic, version, arch, fs, flags, reserved) ==
               (b"BUNDLE01", 1, 62, 1, 0, bytes(4)), "not unsigned x86_64 EROFS Bundle v1")
        offset = length - 64 - json_size - image_size
        expect(0 < json_size <= 65536 and image_size >= 1152 and offset == runtime.stat().st_size,
               "invalid Bundle section geometry")
        # Cross-check the exact embedded runtime, not merely the footer magic.
        source.seek(0)
        prefix_hash = hashlib.sha256()
        left = offset
        while left:
            block = source.read(min(left, 1024 * 1024))
            expect(bool(block), "truncated Bundle runtime")
            prefix_hash.update(block)
            left -= len(block)
        expect(prefix_hash.hexdigest() == digest(runtime), "embedded runtime differs from pinned build")
        with image.open("xb") as dest:
            left = image_size
            while left:
                block = source.read(min(left, 1024 * 1024))
                expect(bool(block), "truncated EROFS section")
                dest.write(block)
                left -= len(block)
        observed = json.loads(source.read(json_size))
        # The official verify already checked the internal digest; retain it
        # separately from the full-file artifact SHA-256 in the report.
        return observed, internal.hex()


def verify_tree(original, extracted):
    def files(root):
        return {p.relative_to(root) for p in root.rglob("*")}
    expect(files(original) == files(extracted), "EROFS payload file list changed")
    for rel in files(original):
        a, b = original / rel, extracted / rel
        if a.is_symlink():
            expect(b.is_symlink() and a.readlink() == b.readlink(), "payload symlink mismatch")
        elif a.is_dir():
            expect(b.is_dir() and not b.is_symlink(), "payload directory mismatch")
        else:
            expect(a.is_file() and b.is_file() and not b.is_symlink()
                   and digest(a) == digest(b), "payload file digest mismatch")
            expect(bool(a.stat().st_mode & 0o111) == bool(b.stat().st_mode & 0o111),
                   "payload executable bit mismatch")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--gui", type=Path, required=True)
    parser.add_argument("--cli", type=Path, required=True)
    parser.add_argument("--bundle-cli", type=Path, required=True)
    parser.add_argument("--bundle-source", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--expected-build-source-sha")
    args = parser.parse_args()
    tool = args.bundle_cli.resolve(strict=True)
    runtime = tool.with_name("bundle-runtime")
    source = args.bundle_source.resolve(strict=True)
    output = args.output.absolute()
    expect(output.suffix == ".bundle" and not output.exists() and not output.is_symlink(),
           "output must be a new .bundle file")
    output.parent.resolve(strict=True)
    expect(tool.name == "bundle" and tool.is_file() and runtime.is_file(),
           "expected official bundle and adjacent bundle-runtime")
    for binary in (tool, runtime):
        expect(os.access(binary, os.X_OK), "Bundle tools must be executable")
        header = command(["readelf", "-W", "-h", binary], stdout=subprocess.PIPE, text=True, env={**os.environ, "LC_ALL": "C"}).stdout
        ph = command(["readelf", "-W", "-l", binary], stdout=subprocess.PIPE, text=True, env={**os.environ, "LC_ALL": "C"}).stdout
        dyn = command(["readelf", "-W", "-d", binary], stdout=subprocess.PIPE, text=True, env={**os.environ, "LC_ALL": "C"}).stdout
        expect("Advanced Micro Devices X86-64" in header and "INTERP" not in ph
               and "(NEEDED)" not in dyn, "Bundle tools must be static x86_64 musl builds")
    actual = command(["git", "-C", source, "rev-parse", "HEAD"], stdout=subprocess.PIPE, text=True).stdout.strip()
    expect(actual == BUNDLE_SHA, "unexpected Bundle source checkout")
    expect(not command(["git", "-C", source, "status", "--porcelain", "--untracked-files=no"],
                       stdout=subprocess.PIPE).stdout, "Bundle source modified")
    package_metadata = tomllib.loads((HERE.parent.parent / "Cargo.toml").read_text())["package"]
    version = package_metadata["version"]
    source_sha = args.expected_build_source_sha
    if source_sha is not None:
        release = package_metadata.get("metadata", {}).get("conclave", {}).get("release", {})
        expect(release.get("build-source") == "recorded-sha-v1" and valid_source_sha(source_sha),
               "expected recorded-sha-v1 build identity and exact source SHA")
    expected = tomllib.loads((HERE / "bundle.toml").read_text())
    with tempfile.TemporaryDirectory(prefix=".conclave-bundle-", dir=output.parent) as directory:
        work = Path(directory)
        appdir = work / "Conclave.AppDir"
        # Reuse the audited AppDir staging only; no AppImage tool/runtime.
        # Bundle exposes PulseAudio, not PipeWire; omit native audio helper.
        command([sys.executable, HERE / "build_appimage.py", "--gui", args.gui.resolve(strict=True),
                 "--cli", args.cli.resolve(strict=True), "--arch", "x86_64", "--version", version,
                 "--appdir", appdir])
        notices = appdir / "usr/share/licenses/conclave"
        (notices / "Bundle-runtime-LICENSE").write_bytes(
            command(["git", "-C", source, "show", f"{BUNDLE_SHA}:LICENSE"],
                    stdout=subprocess.PIPE).stdout)
        (notices / "Bundle-runtime-source.txt").write_text(
            "https://github.com/fakelog/Bundle/commit/" + BUNDLE_SHA + "\n", encoding="utf-8")
        package = work / "Conclave.bundle"
        home = work / "home"
        home.mkdir(mode=0o700)
        state = home / "state"
        state.mkdir(mode=0o700)
        # Caller PATH locates the audited mkfs.erofs; no session or credentials.
        clean = {"PATH": os.environ["PATH"], "HOME": str(home), "XDG_STATE_HOME": str(state),
                 "LANG": "C", "LC_ALL": "C", "TMPDIR": str(work)}
        command([tool, "pack", appdir, "--manifest", HERE / "bundle.toml",
                 "--filesystem", "erofs", "-o", package], env=clean)
        verified = command([tool, "verify", package], env=clean, stdout=subprocess.PIPE, text=True).stdout.strip()
        expect(verified == "OK (unsigned, SHA-256 and structure only)", "unexpected Bundle verify result")
        inspected = json.loads(command([tool, "inspect", "--manifest", package], env=clean,
                                       stdout=subprocess.PIPE).stdout)
        verify_manifest(inspected, expected)
        image = work / "payload.erofs"
        footer_manifest, internal_digest = extract_verified_image(package, runtime, image)
        expect(footer_manifest == inspected, "inspect/embedded manifest mismatch")
        extracted = work / "extracted"
        extracted.mkdir()
        # Own verified image only; nonprivileged offline extraction, not FUSE.
        command(["fsck.erofs", f"--extract={extracted}", "--no-preserve", image], env=clean)
        verify_tree(appdir, extracted)
        report = json.loads((extracted / "usr/share/conclave/runtime-dependencies.json").read_text())
        expect(report["optional_audio"] is None and report["bundled_sonames"] == []
               and tuple(map(int, report["minimum_detected_glibc"].split("."))) <= (2, 39),
               "unexpected packaged audio, bundled libraries or glibc floor")
        # Artifact-only build. Native CLI smoke is OUTSIDE Bundle sandbox;
        # runtime launch/Wayland/portal/PDF in Bundle are not established.
        for name in ("config", "data", "cache", "runtime"):
            (home / name).mkdir(mode=0o700)
        result = command([extracted / "AppRun", "--cli", "status"], env={
            **clean, "XDG_CONFIG_HOME": str(home / "config"), "XDG_DATA_HOME": str(home / "data"),
            "XDG_CACHE_HOME": str(home / "cache"), "XDG_RUNTIME_DIR": str(home / "runtime"),
        }, stdout=subprocess.PIPE)
        expect(json.loads(result.stdout) == {"accounts": 0, "rooms": 0, "messages": 0},
               "unexpected fresh CLI state")
        if source_sha is not None:
            verify_launcher(extracted / "AppRun", version, source_sha)
        os.chmod(package, 0o755)
        os.link(package, output)  # atomic no-overwrite, same filesystem
        print(json.dumps({"bundle_source": BUNDLE_SHA, "unsigned": True, "filesystem": "erofs",
                          "sha256": digest(output), "bundle_internal_sha256": internal_digest,
                          "minimum_detected_glibc": report["minimum_detected_glibc"],
                          "payload_verified": True, "offline_extracted_cli": True,
                          "declared_build_source_checked": source_sha is not None,
                          "sandbox_launch": "NOT_RUN"}, sort_keys=True, indent=2))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as error:
        print(f"Bundle packaging failed: {error}", file=sys.stderr)
        sys.exit(1)

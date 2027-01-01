#!/usr/bin/env python3
"""Stage native Linux binaries into an AppDir, optionally generate an AppImage.

No downloads, sudo, installs, FUSE mount, arbitrary copy from a whole build tree,
or invocation of the packaged application. Only explicitly selected build inputs
are included. readelf inspects dependency metadata without executing an input.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib

HERE = Path(__file__).resolve().parent
ARCH = {
    "x86_64": ("Advanced Micro Devices X86-64", "x86_64-linux-gnu", "ld-linux-x86-64.so.2"),
    "aarch64": ("AArch64", "aarch64-linux-gnu", "ld-linux-aarch64.so.1"),
}
SONAME = re.compile(r"^[A-Za-z0-9][A-Za-z0-9_.+\-]*\.so(?:\.[A-Za-z0-9_.+\-]+)?$")
SHA256 = re.compile(r"^[0-9a-f]{64}$")
# Do not ship loaders, glibc, kernel-facing graphics/driver stacks. These must
# match the destination operating system. Other libraries may be explicitly
# bundled by name, with their own licence notice.
HOST_ONLY = re.compile(r"^(?:ld-linux.*|lib(?:c|m|mvec|dl|rt|pthread|resolv|nss_.*|"
                       r"GL.*|EGL.*|vulkan.*|drm.*|gbm|cuda.*|nvidia.*|wayland.*|"
                       r"X11.*|Xau|Xdmcp|Xext.*|xcb.*|udev|pipewire(?:-.*)?|spa(?:-.*)?)\.so(?:\..*)?)$")


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def regular(path):
    path = Path(path).resolve(strict=True)
    if not path.is_file():
        raise ValueError(f"not a regular input file: {path.name}")
    return path


def readelf(flag, path):
    result = subprocess.run(["readelf", "-W", flag, str(path)], check=True,
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                            text=True, env={**os.environ, "LC_ALL": "C"})
    return result.stdout


def check_elf(path, arch):
    header = readelf("-h", path)
    if (not re.search(r"Class:\s+ELF64\s*$", header, re.M)
            or not re.search(r"Data:.*little endian", header)
            or not re.search(r"Machine:\s+" + re.escape(ARCH[arch][0]) + r"\s*$", header, re.M)):
        raise ValueError(f"ELF architecture mismatch: {path.name}")
    return header


def dependencies(path, arch):
    check_elf(path, arch)
    info = readelf("-d", path)
    # RPATH/RUNPATH could silently escape audited resolution; refuse binary
    # inputs carrying them rather than patching the user's executable.
    if re.search(r"\((?:RPATH|RUNPATH)\)", info):
        raise ValueError(f"RPATH/RUNPATH unsupported: {path.name}")
    names = re.findall(r"\(NEEDED\).*?\[([^\]]+)\]", info)
    if any(not SONAME.fullmatch(name) for name in names):
        raise ValueError(f"unsupported DT_NEEDED entry in {path.name}")
    versions = readelf("-V", path)
    versions = versions.partition("Version needs section")[2]
    glibc = {tuple(map(int, n.split("."))) for n in re.findall(r"\bName: GLIBC_(\d+(?:\.\d+)+)\b", versions)}
    return names, max(glibc, default=())


def check_executable(path, arch):
    header = check_elf(path, arch)
    if not re.search(r"Type:\s+(?:EXEC|DYN)\b", header):
        raise ValueError("expected executable ELF binary")
    ph = readelf("-l", path)
    interp = re.search(r"Requesting program interpreter:\s*([^\]]+)\]", ph)
    if interp and Path(interp.group(1)).name != ARCH[arch][2]:
        raise ValueError("unexpected Linux ELF interpreter")


def closure(binaries, arch, bundle, roots):
    triple = ARCH[arch][1]
    system_roots = [Path(p) for p in (f"/usr/lib/{triple}", f"/lib/{triple}",
                                      "/usr/lib64", "/lib64", "/usr/lib", "/lib")]
    search = roots + system_roots
    waiting = list(binaries)
    supplied = {p.resolve() for p in binaries}
    visited = set()
    host = set()
    glibc = ()
    while waiting:
        path = waiting.pop().resolve()
        if path in visited:
            continue
        visited.add(path)
        if len(visited) > 256:
            raise ValueError("dependency closure exceeds 256 ELF files")
        names, floor = dependencies(path, arch)
        if path in supplied:
            glibc = max(glibc, floor)
        for name in names:
            if name in bundle:
                waiting.append(bundle[name][0])
            else:
                candidates = [p / name for p in search if (p / name).is_file()]
                if not candidates:
                    raise ValueError(f"unresolved host dependency: {name}")
                # Verify the declared target architecture without executing it.
                resolved = candidates[0].resolve()
                check_elf(resolved, arch)
                waiting.append(resolved)
                host.add(name)
    # The host includes more than DT_NEEDED: fontconfig, Vulkan/GL display
    # drivers, CA trust, X11/Wayland, and optional dlopen dependencies.
    return sorted(host), ".".join(map(str, glibc)) if glibc else None


def copy(src, dest, mode):
    dest.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(src, dest)
    os.chmod(dest, mode)


def audio_soname(name):
    return re.fullmatch(r"lib(?:pipewire(?:-.*)?|spa(?:-.*)?)\.so(?:\..*)?", name) is not None


def merge_glibc_floor(first, second):
    versions = [tuple(map(int, value.split("."))) for value in (first, second) if value]
    return ".".join(map(str, max(versions))) if versions else None


def stage_optional_audio(args, appdir, roots):
    if args.audio_helper is None:
        return None
    # The first reviewed native helper and release baseline are Linux x86_64.
    if args.arch != "x86_64":
        raise ValueError("optional audio helper is only verified for x86_64")
    helper = appdir / "usr/bin/conclave-audio-helper"
    copy(regular(args.audio_helper), helper, 0o755)
    check_executable(helper, args.arch)
    interpreter = re.search(r"Requesting program interpreter:\s*([^\]]+)\]", readelf("-l", helper))
    if not interpreter or Path(interpreter.group(1)).name != ARCH[args.arch][2]:
        raise ValueError("optional audio helper must be a dynamic executable")
    needed, _ = dependencies(helper, args.arch)
    allowed = {"libpipewire-0.3.so.0", "libc.so.6", "libgcc_s.so.1", "libm.so.6",
               "libdl.so.2", "librt.so.1", "libpthread.so.0", ARCH[args.arch][2]}
    if "libpipewire-0.3.so.0" not in needed or not set(needed) <= allowed:
        raise ValueError("unexpected optional audio helper DT_NEEDED")
    # The process deliberately does not inherit AppRun's LD_LIBRARY_PATH.
    # Resolve its ELF closure independently, with no bundled libraries.
    host, floor = closure([helper], args.arch, {}, roots)
    source = HERE.parent.parent / "crates/audio-helper"
    config_source = source / "assets/conclave-audio.conf"
    licenses_source = source / "DEPENDENCY-LICENSES.txt"
    config = appdir / "usr/bin/conclave-audio-config/conclave-audio.conf"
    licenses = appdir / "usr/share/licenses/conclave/Audio-helper-DEPENDENCY-LICENSES.txt"
    for original, staged in [(config_source, config), (licenses_source, licenses)]:
        if original.is_symlink() or not original.is_file():
            raise ValueError("missing exact audio helper configuration or notices")
        copy(original, staged, 0o644)
        if digest(original) != digest(staged):
            raise ValueError("audio helper configuration or notices changed")
    return {"helper_sha256": digest(helper), "config_sha256": digest(config),
            "licenses_sha256": digest(licenses), "host_dt_needed": host,
            "minimum_detected_glibc": floor,
            "host_runtime": ["PipeWire client library (libpipewire-0.3.so.0)",
                             "PipeWire protocol-native, client-node and adapter modules",
                             "SPA support and audioconvert plugins",
                             "Existing local PipeWire session (never installed or started)"]}


def stage(args, appdir):
    gui, cli = appdir / "usr/bin/conclave", appdir / "usr/bin/conclavectl"
    copy(regular(args.gui), gui, 0o755)
    copy(regular(args.cli), cli, 0o755)
    for path in (gui, cli):
        check_executable(path, args.arch)
    (appdir / "usr/lib").mkdir()
    bundle = {}
    for name, path, notice in args.bundle:
        if not SONAME.fullmatch(name) or HOST_ONLY.fullmatch(name) or name in bundle:
            raise ValueError(f"invalid, duplicate or host-only SONAME: {name}")
        src, notice = regular(path), regular(notice)
        path = appdir / "usr/lib" / name
        copy(src, path, 0o644)
        check_elf(path, args.arch)
        dynamic = readelf("-d", path)
        soname = re.search(r"\(SONAME\).*?\[([^\]]+)\]", dynamic)
        if not soname or soname.group(1) != name:
            raise ValueError(f"library SONAME mismatch: {name}")
        bundle[name] = (path, notice)
    roots = [Path(p).resolve(strict=True) for p in args.library_dir]
    if any(not p.is_dir() for p in roots):
        raise ValueError("library roots must be directories")
    host, glibc = closure([gui, cli, *(item[0] for item in bundle.values())], args.arch, bundle, roots)
    if any(audio_soname(name) for name in host):
        raise ValueError("main GUI/CLI dependency closure must not require PipeWire or SPA")
    optional_audio = stage_optional_audio(args, appdir, roots)
    if optional_audio is not None:
        glibc = merge_glibc_floor(glibc, optional_audio["minimum_detected_glibc"])
    for name, (_, notice) in bundle.items():
        copy(notice, appdir / "usr/share/licenses/conclave" / (name + ".txt"), 0o644)
    copy(HERE / "AppRun", appdir / "AppRun", 0o755)
    copy(HERE / "conclave.desktop", appdir / "conclave.desktop", 0o644)
    copy(HERE / "conclave.desktop", appdir / "usr/share/applications/conclave.desktop", 0o644)
    copy(HERE / "conclave.svg", appdir / "conclave.svg", 0o644)
    copy(HERE / "conclave.svg", appdir / "usr/share/icons/hicolor/scalable/apps/conclave.svg", 0o644)
    (appdir / ".DirIcon").symlink_to("conclave.svg")
    copy(HERE.parent.parent / "LICENSE", appdir / "usr/share/licenses/conclave/LICENSE", 0o644)
    for notice in sorted((HERE / "licenses").glob("*.txt")):
        copy(regular(notice), appdir / "usr/share/licenses/conclave" / notice.name, 0o644)
    report = {"application": "Conclave", "architecture": args.arch, "version": args.version, "minimum_detected_glibc": glibc,
              "host_dt_needed": host, "bundled_sonames": sorted(bundle),
              "gui_sha256": digest(gui), "cli_sha256": digest(cli),
              "optional_audio": optional_audio}
    (appdir / "usr/share/conclave").mkdir(parents=True)
    (appdir / "usr/share/conclave/runtime-dependencies.json").write_text(
        json.dumps(report, sort_keys=True, indent=2) + "\n", encoding="utf-8")
    return report


def verified(path, expected):
    path = regular(path)
    if not expected or not SHA256.fullmatch(expected) or digest(path) != expected:
        raise ValueError(f"SHA-256 mismatch or missing expected digest: {path.name}")
    return path


def appimage(args):
    output = Path(args.output).absolute()
    if output.suffix != ".AppImage" or output.exists() or output.is_symlink():
        raise ValueError("output must be a new .AppImage path")
    output.parent.resolve(strict=True)
    if platform.machine() != args.arch:
        raise ValueError("native appimagetool execution requires matching host architecture")
    tool = verified(args.tool, args.tool_sha256)
    runtime = verified(args.runtime, args.runtime_sha256)
    for path in (tool, runtime):
        check_executable(path, args.arch)
    with tempfile.TemporaryDirectory(prefix=".conclave-appimage-", dir=output.parent) as temp:
        temp = Path(temp)
        appdir = temp / "Conclave.AppDir"
        appdir.mkdir()
        report = stage(args, appdir)
        temporary_tool = temp / "appimagetool.AppImage"
        temporary_runtime = temp / "runtime"
        copy(tool, temporary_tool, 0o700)
        copy(runtime, temporary_runtime, 0o600)
        # Reverify the exact staged bytes that will be executed/embedded.
        verified(temporary_tool, args.tool_sha256)
        verified(temporary_runtime, args.runtime_sha256)
        # Pin runtime explicitly: appimagetool must not retrieve "latest".
        # Disable automatic AppStream checks; no update information/signing.
        artifact = temp / "Conclave.AppImage"
        env = {**os.environ, "APPIMAGE_EXTRACT_AND_RUN": "1", "ARCH": args.arch,
               "VERSION": args.version, "LC_ALL": "C"}
        subprocess.run([str(temporary_tool), "--no-appstream", "--runtime-file",
                        str(temporary_runtime), "--comp", "zstd", "--mksquashfs-opt", "-processors",
                        "--mksquashfs-opt", "2", str(appdir), str(artifact)],
                       cwd=temp, env=env, check=True)
        check_elf(artifact, args.arch)
        with artifact.open("rb") as f:
            if f.read(11)[8:11] != b"AI\x02":
                raise ValueError("output is not a Type 2 AppImage")
        # Atomic publication of a complete file, refusing any overwrite.
        os.chmod(artifact, 0o755)
        os.link(artifact, output)
        report["appimage_sha256"] = digest(output)
        print(json.dumps(report, sort_keys=True, indent=2))


def run():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--arch", choices=ARCH, default=platform.machine())
    parser.add_argument("--gui", required=True, type=Path)
    parser.add_argument("--cli", required=True, type=Path)
    parser.add_argument("--audio-helper", type=Path,
                        help="Optional verified x86_64 PipeWire helper ELF; host audio stack is not bundled")
    with (HERE.parent.parent / "Cargo.toml").open("rb") as manifest:
        version = tomllib.load(manifest)["package"]["version"]
    parser.add_argument("--version", default=version)
    parser.add_argument("--library-dir", action="append", default=[], type=Path,
                        help="Explicit additional dependency lookup root (not copied recursively)")
    parser.add_argument("--bundle", action="append", nargs=3, default=[],
                        metavar=("SONAME", "FILE", "LICENCE"),
                        help="Explicit non-host library and corresponding licence notice")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--appdir", type=Path, help="Stage to a new AppDir; do not run appimagetool")
    mode.add_argument("--output", type=Path, help="Generate a new .AppImage")
    for name in ("tool", "runtime"):
        parser.add_argument("--" + name, type=Path)
        parser.add_argument("--" + name + "-sha256")
    args = parser.parse_args()
    if args.arch not in ARCH or not re.fullmatch(r"[0-9A-Za-z][0-9A-Za-z.+-]{0,79}", args.version):
        parser.error("invalid architecture or version")
    if args.appdir:
        if args.appdir.suffix != ".AppDir":
            parser.error("staging path must end in .AppDir")
        args.appdir.mkdir()  # fails if exists; never overwrite
        try:
            report = stage(args, args.appdir)
        except Exception:
            shutil.rmtree(args.appdir)
            raise
        print(json.dumps(report, sort_keys=True, indent=2))
    else:
        if not args.tool or not args.runtime:
            parser.error("AppImage build requires explicit tool/runtime and their SHA-256 digests")
        appimage(args)


if __name__ == "__main__":
    try:
        run()
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        print(f"AppImage packaging failed: {error}", file=sys.stderr)
        sys.exit(1)

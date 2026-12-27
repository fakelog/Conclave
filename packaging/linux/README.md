# Linux AppImage packaging

Build **only AppImage** packages; no system installation, no automatic
downloads, no release publishing. The builder works with explicit reviewed
Linux GUI and CLI build outputs. It stages only those two ELF files, the
desktop file, icon, launcher, and an audited optional set of bundled libraries.
It does not include a workspace, credentials, cache, or account data.

## Prepare an AppDir

Build native binaries in an ordinary Linux build environment using the pinned
Rust toolchain and Cargo lockfile:

```sh
cargo build --locked --release --bin dotpool --bin dotpoolctl
python3 packaging/linux/build_appimage.py \
  --gui target/release/dotpool --cli target/release/dotpoolctl \
  --arch x86_64 --version 0.1.0 --appdir DotPool.AppDir
```

The output directory must be new. `--library-dir /path/to/lib` adds an
explicit lookup root for ELF dependency auditing, not recursive copying.
The builder inspects native ELF headers and DT_NEEDED closure using
`readelf`; it does not execute arbitrary input binaries or use `ldd`.
RPATH/RUNPATH and missing/mismatched ELF dependencies are rejected.
The staged JSON manifest reports exact binary digests, detected GLIBC
requirements from application/bundled ELF files, bundled and remaining host
SONAMEs. Dynamic loading can require additional host libraries beyond
DT_NEEDED; this is not a universal distro compatibility claim.

Optional: add `--bundle SONAME FILE LICENCE` for each explicitly selected
non-host shared library. The provided licence notice must match the selected
file; the builder includes it and verifies library architecture and SONAME.
Platform loader, glibc, GPU/display drivers, XCB/X11/Wayland and similar host
libraries are deliberately not bundled. The host must provide a compatible
glibc, desktop display/driver stack, XKB, fonts, CA trust and any needed
optional runtime libraries. The actual baseline is dictated by the build
environment; use an older compatible build environment when targeting older
Linux distributions, rather than bundling a foreign glibc.

## Build the AppImage

Obtain a reviewed native appimagetool and matching Type 2 runtime from the
official release repositories. Verify pinned SHA-256 values independently.
The builder has no network/download path and passes `--runtime-file` to
appimagetool (never its implicit latest runtime). It refuses missing or
mismatching hashes, incompatible architecture, and existing output paths.
It uses extract-and-run for appimagetool, avoiding a FUSE mount.

Example with the official x86_64 inputs verified 2026-12-27:

- [appimagetool 1.9.1 release](https://github.com/AppImage/appimagetool/releases/tag/1.9.1):
  `appimagetool-x86_64.AppImage`, SHA-256
  `ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0`
- [type2-runtime continuous release](https://github.com/AppImage/type2-runtime/releases/tag/continuous):
  `runtime-x86_64`, SHA-256
  `617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46`

The continuous release can be replaced upstream. A changed hash is a hard
failure: review a new pin before using it. These examples are not permanent
download URLs for verified old bytes.

```sh
python3 packaging/linux/build_appimage.py \
  --gui target/release/dotpool --cli target/release/dotpoolctl \
  --arch x86_64 --version 0.1.0 \
  --tool ./appimagetool-x86_64.AppImage \
  --tool-sha256 ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0 \
  --runtime ./runtime-x86_64 \
  --runtime-sha256 617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46 \
  --output DotPool-x86_64.AppImage
```

No output artifact is published automatically. The resulting file is checked
for its ELF architecture and Type 2 AppImage magic, published atomically only
if the destination is absent, and its SHA-256 is printed. The builder accepts
aarch64 with independently reviewed native tool/runtime inputs, but the
current local packaging and CLI smoke were on x86_64 only.

## Run and verify

Start the native GUI only when desired:

```sh
./DotPool-x86_64.AppImage
```

For a system where FUSE mounting is unavailable, use extract-and-run:

```sh
./DotPool-x86_64.AppImage --appimage-extract-and-run
```

An explicit CPU-local CLI smoke with an isolated new workspace needs no token,
network, display, or system installation:

```sh
smoke="$(mktemp -d)"
DOTPOOL_DATA_PATH="$smoke/workspace.json" \
  ./DotPool-x86_64.AppImage --appimage-extract-and-run --cli status
```

Expected: an empty workspace report. `--cli` dispatches to packaged
dotpoolctl, otherwise AppRun invokes the native GUI. `--appimage-extract`
is another optional offline structure check (writes squashfs-root in the
current directory). Never run a real account during packaging.

`python3 packaging/linux/test_build_appimage.py -v` checks staging,
architecture and hash refusal, host-library refusal, no-overwrite and AppRun
dispatch with local ELF fixtures.

Local evidence: actual x86_64 Type 2 appimagetool build, extraction, extracted
AppRun CLI status and runtime extract-and-run CLI status succeeded on an
isolated empty workspace. The tested native debug payload had detected glibc
floor 2.39; no physical window, FUSE mount, different distro/architecture, or
live Dot account was tested as part of packaging.

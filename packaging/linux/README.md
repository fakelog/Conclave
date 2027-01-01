# Conclave Linux packages

## AppImage

Build the native binaries first:

```sh
cargo build --locked --release --bin conclave --bin conclavectl
python3 packaging/linux/build_appimage.py \
  --gui target/release/conclave --cli target/release/conclavectl \
  --arch x86_64 --appdir Conclave.AppDir
```

To build a Type 2 AppImage, obtain the reviewed, matching-architecture
[appimagetool 1.9.1](https://github.com/AppImage/appimagetool/releases/tag/1.9.1)
and [type2-runtime](https://github.com/AppImage/type2-runtime/releases/tag/continuous).
The x86_64 pins below are exact; if upstream replaces the continuous runtime,
review its new hash before using it.

```sh
python3 packaging/linux/build_appimage.py \
  --gui target/release/conclave --cli target/release/conclavectl \
  --arch x86_64 \
  --tool ./appimagetool-x86_64.AppImage \
  --tool-sha256 ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0 \
  --runtime ./runtime-x86_64 \
  --runtime-sha256 617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46 \
  --output Conclave-x86_64.AppImage
```

Output must not exist. The builder uses explicit pinned tooling without
downloads or installation, audits ELF architecture and DT_NEEDED dependencies,
and checks Type 2 magic before atomically writing the image. Use
`--library-dir /path/to/lib` for additional dependency lookup and
`--bundle SONAME FILE LICENCE` for an explicitly selected non-host library.
Compatible host glibc/display/GPU/font/CA libraries are required. The embedded
`usr/share/conclave/runtime-dependencies.json` records the detected baseline,
host libraries and exact binary hashes. No workspace or credentials are bundled.

Without FUSE, run `./Conclave-x86_64.AppImage --appimage-extract-and-run`.
For offline CLI verification:

```sh
smoke="$(mktemp -d)"
CONCLAVE_DATA_PATH="$smoke/workspace.json" \
  ./Conclave-x86_64.AppImage --appimage-extract-and-run --cli status
python3 packaging/linux/test_build_appimage.py -v
```

The launcher does not copy, move or migrate workspace data; application-level
compatibility handles existing installations. No release is published.

## Bundle (manual build artifact)

The manual **Build Linux Packages** workflow builds Bundle, AppImage, or both
from the exact current main commit with successful Linux CI. **Build Linux
Bundle** remains the Bundle-only entry; **Release Linux AppImage** is the
separate manual release entry. Each successful verified package build reserves
one patch version in Cargo.toml and Cargo.lock, then runs CI on that exact
commit. If post-reservation CI fails, the version remains reserved and no
release is created. Uploaded packages are provisional until the overall
manual run succeeds; do not use artifacts from a failed or incomplete run.
No ordinary push CI bumps the version. Download the raw
`Conclave-x86_64.bundle` and `Conclave-x86_64.bundle.sha256` artifacts from the
completed run; it does not create a GitHub Release.

This uses [Bundle 0.4.0-rc2 source at an exact commit](https://github.com/fakelog/Bundle/commit/0c8c096663ec265843e3a750f602fd6f473252c3),
not the older published v0.3.0 CLI. Local Linux x86_64 build (Noble 24.04 / glibc
2.39 payload baseline; install the distro build dependencies, including
`musl-tools`, `erofs-utils`, and `binutils`):

```sh
git clone https://github.com/fakelog/Bundle.git bundle-toolchain
git -C bundle-toolchain checkout --detach 0c8c096663ec265843e3a750f602fd6f473252c3
rustup target add --toolchain 1.100.1 x86_64-unknown-linux-musl
(cd bundle-toolchain && cargo +1.100.1 build --locked --release \
  --target x86_64-unknown-linux-musl -p bundle-cli -p bundle-runtime)
cargo build --locked --release --bins
python3 packaging/linux/build_bundle.py \
  --gui target/release/conclave --cli target/release/conclavectl \
  --bundle-cli bundle-toolchain/target/x86_64-unknown-linux-musl/release/bundle \
  --bundle-source bundle-toolchain --output Conclave-x86_64.bundle
sha256sum Conclave-x86_64.bundle > Conclave-x86_64.bundle.sha256
```

The build verifies the exact embedded musl runtime, unsigned Bundle integrity,
manifest and EROFS payload bytes, then runs a fresh native CLI from the
extracted payload outside the sandbox. It does not execute the Bundle loader,
mount FUSE, grant permissions, sign, or test live accounts.

For an artifact obtained from a trusted local build, check its full-file
checksum, inspect the manifest and verify with the pinned CLI before making
it executable (downloaded artifacts may lose the executable mode).
Unsigned integrity is not publisher authentication. Launch requires a
[compatible Bundle host](https://github.com/fakelog/Bundle/blob/0c8c096663ec265843e3a750f602fd6f473252c3/docs/host-setup.md):
Wayland, qualified Bubblewrap and EROFS FUSE support. The manifest requests
Wayland and network (the Bundle runtime shares the host network namespace,
including loopback); selected read-only files/folders and DRI are optional.
Private XDG state is independent of the existing AppImage workspace: no
implicit migration. The external trusted Bundle manager/CLI can grant selected
read-only paths which are visible inside the sandbox, but the GPUI in-app
host FileChooser is not supported by this runtime's filtered D-Bus. Use
granted virtual paths where Conclave accepts manual input. Save exports in
the private profile and transfer them explicitly with Bundle's data exchange;
no arbitrary host writes or home access are declared. The manifest launches
the GUI ELF directly, without the AppImage `--cli` launcher convention. Audio
is not packaged because this Bundle runtime exposes PulseAudio, not the native
PipeWire socket. PDF worker initialization fails closed where the outer
sandbox denies its required limits. Real sandboxed GUI launch/portal access
remain untested. AppImage remains the verified release format.

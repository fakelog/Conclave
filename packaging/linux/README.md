# Linux packaging

## GitHub Actions

Run a manual workflow on main. The source SHA is captured automatically at dispatch; queued builds never silently switch to a newer commit:

- **Build Linux Packages**: Bundle, AppImage or both; artifact only.
- **Build Linux Bundle**: Bundle only.
- **Release Linux AppImage**: build and publish; the prerelease option is enabled by default.

Packaging starts without waiting for the preceding push CI. A verified build reserves one patch version in `Cargo.toml` and `Cargo.lock` and runs CI on that exact commit. The release tag is derived from this version. Push CI never bumps it. Download the package and its SHA-256 file only after the entire run succeeds; failed post-reservation CI leaves the version reserved without a release.

## AppImage locally

```sh
cargo build --locked --release --bin conclave --bin conclavectl
python3 packaging/linux/build_appimage.py \
  --gui target/release/conclave --cli target/release/conclavectl \
  --arch x86_64 --appdir Conclave.AppDir
```

For a Type 2 AppImage, download [appimagetool 1.9.1](https://github.com/AppImage/appimagetool/releases/tag/1.9.1) and [type2-runtime](https://github.com/AppImage/type2-runtime/releases/tag/continuous). Review changed hashes before using updated tools.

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

Output must not already exist. Host glibc, display, GPU, font and CA libraries are required. The packaged `usr/share/conclave/runtime-dependencies.json` records the ABI baseline and binary hashes. Packages contain no workspace or credentials. For explicitly bundled libraries, see `build_appimage.py --help` (`--library-dir`, `--bundle`).

Without FUSE, use `--appimage-extract-and-run`. Offline CLI verification:

```sh
smoke="$(mktemp -d)"
CONCLAVE_DATA_PATH="$smoke/workspace.json" \
  ./Conclave-x86_64.AppImage --appimage-extract-and-run --cli status
python3 packaging/linux/test_build_appimage.py -v
```

## Bundle locally

The Bundle uses [the exact 0.4.0-rc2 source](https://github.com/fakelog/Bundle/commit/0c8c096663ec265843e3a750f602fd6f473252c3), not v0.3.0. For x86_64 with a glibc 2.39 baseline, build on Ubuntu 24.04; install `musl-tools`, `erofs-utils` and `binutils` alongside the native build dependencies.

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

Check the checksum, manifest and pinned CLI verification before making a downloaded Bundle executable. The builder verifies the exact runtime and EROFS payload and runs an extracted CLI; unsigned integrity is not publisher authentication.

A [compatible Bundle host](https://github.com/fakelog/Bundle/blob/0c8c096663ec265843e3a750f602fd6f473252c3/docs/host-setup.md) needs Wayland, Bubblewrap and EROFS FUSE. Network access (including host loopback) is required; read-only document grants and DRI are optional. Private XDG state does not share the AppImage workspace. Use the trusted Bundle manager to grant files and transfer exports; the filtered D-Bus runtime does not support the GPUI host file chooser. The manifest starts the GUI directly, not the AppImage CLI wrapper. Native PipeWire audio is not packaged, and PDF previews may be unavailable under the sandbox. Real sandboxed GUI launch and portal access remain unverified.

# Conclave Linux AppImage

Only AppImage packaging is supported. Build the native binaries first:

```sh
cargo build --locked --release --bin conclave --bin conclavectl
python3 packaging/linux/build_appimage.py \
  --gui target/release/conclave --cli target/release/conclavectl \
  --arch x86_64 --version 0.1.0 --appdir Conclave.AppDir
```

To build a Type 2 AppImage, obtain the reviewed, matching-architecture
[appimagetool 1.9.1](https://github.com/AppImage/appimagetool/releases/tag/1.9.1)
and [type2-runtime](https://github.com/AppImage/type2-runtime/releases/tag/continuous).
The x86_64 pins below are exact; if upstream replaces the continuous runtime,
review its new hash before using it.

```sh
python3 packaging/linux/build_appimage.py \
  --gui target/release/conclave --cli target/release/conclavectl \
  --arch x86_64 --version 0.1.0 \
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

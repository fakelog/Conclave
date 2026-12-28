//! Verify the packaged client config and sanitized environment at worker entry.
use std::{fs, io, path::PathBuf};
const CONFIG: &[u8] = include_bytes!("../assets/conclave-audio.conf");
fn err() -> io::Error {
    io::Error::other("Audio helper configuration unavailable")
}
pub fn validate() -> io::Result<PathBuf> {
    let exe = std::env::current_exe()?.canonicalize()?;
    let dir = exe.parent().ok_or_else(err)?.join("conclave-audio-config");
    if fs::canonicalize(&dir)? != dir || !fs::symlink_metadata(&dir)?.is_dir() {
        return Err(err());
    }
    if std::env::var_os("PIPEWIRE_CONFIG_DIR").as_deref() != Some(dir.as_os_str())
        || std::env::var_os("PIPEWIRE_CONFIG_NAME").as_deref()
            != Some(std::ffi::OsStr::new("conclave-audio.conf"))
    {
        return Err(err());
    }
    let entries = fs::read_dir(&dir)?.collect::<Result<Vec<_>, _>>()?;
    if entries.len() != 1 || entries[0].file_name() != "conclave-audio.conf" {
        return Err(err());
    }
    // PipeWire later opens this named config; the checked bytes are not a
    // sealed descriptor. The package directory and its owner are trusted.
    let path = dir.join("conclave-audio.conf");
    let m = fs::symlink_metadata(&path)?;
    if !m.is_file() || m.len() != CONFIG.len() as u64 || fs::read(&path)? != CONFIG {
        return Err(err());
    }
    // The parent uses env_clear. This independently rejects every unexpected
    // runtime override. Extracted SDK module paths are fixture-only builds.
    for (key, _) in std::env::vars_os() {
        let Some(key) = key.to_str() else {
            return Err(err());
        };
        let allowed = matches!(
            key,
            "XDG_RUNTIME_DIR" | "PIPEWIRE_CONFIG_DIR" | "PIPEWIRE_CONFIG_NAME" | "LANG" | "LC_ALL"
        );
        let fixture = cfg!(feature = "fixture-null")
            && matches!(
                key,
                "PIPEWIRE_MODULE_DIR" | "SPA_PLUGIN_DIR" | "LD_LIBRARY_PATH"
            );
        if !allowed && !fixture {
            return Err(err());
        }
    }
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .ok_or_else(err)
}

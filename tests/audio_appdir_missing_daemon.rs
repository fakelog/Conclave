//! CI-only executable witness for the packaged parent audio supervisor.
//! Ordinary cargo tests never probe the host session. The packaging workflow
//! runs this ignored fixture from the disposable AppDir with an empty,
//! owner-only XDG runtime and an explicitly staged production helper.
#![cfg(target_os = "linux")]
#![forbid(unsafe_code)]

use conclave::audio_supervisor::{AudioFailure, probe};
use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf, sync::atomic::AtomicBool};

#[test]
#[ignore = "only run from isolated AppDir with a private empty runtime"]
fn packaged_parent_rejects_missing_daemon() {
    let runtime = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").expect("isolated runtime"));
    assert_eq!(runtime.canonicalize().unwrap(), runtime);
    assert_eq!(
        fs::metadata(&runtime).unwrap().permissions().mode() & 0o777,
        0o700
    );
    // Refuse even to invoke the parent supervisor unless this special test
    // has its isolated empty runtime. No real session socket is contacted.
    assert!(runtime.read_dir().unwrap().next().is_none());
    let exe = std::env::current_exe().unwrap();
    let parent = exe.parent().unwrap();
    assert_eq!(exe.file_name().unwrap(), "audio-appdir-probe-fixture");
    assert_eq!(parent.file_name().unwrap(), "bin");
    assert!(parent.join("conclave-audio-helper").is_file());
    let config = parent.join("conclave-audio-config/conclave-audio.conf");
    assert_eq!(
        fs::read(config).unwrap(),
        include_bytes!("../crates/audio-helper/assets/conclave-audio.conf")
    );
    assert!(matches!(
        probe(&AtomicBool::new(false)),
        Err(AudioFailure::Unavailable)
    ));
    assert!(runtime.read_dir().unwrap().next().is_none());
}

//! Native process fixtures. Version/help must not inspect or lock even an
//! explicitly unusable/locked workspace, and runtime values cannot spoof the
//! compile-time build declaration. No account, provider or real workspace.
use conclave::{Store, build_identity::BuildIdentity};
use std::{
    ffi::OsStr,
    path::Path,
    process::{Command, Output},
};

const TOKEN_SENTINEL: &str = "synthetic-secret-never-displayed";
const RUNTIME_SHA_SENTINEL: &str = "ffffffffffffffffffffffffffffffffffffffff";

fn command(binary: &str, path: &Path) -> Command {
    let mut command = Command::new(binary);
    command
        .env_clear()
        .env("CONCLAVE_DATA_PATH", path)
        .env("DOTPOOL_DATA_PATH", path)
        .env("CONCLAVE_API_KEY", TOKEN_SENTINEL)
        .env("CONCLAVE_BUILD_SOURCE_SHA", RUNTIME_SHA_SENTINEL)
        .env("CONCLAVE_RECORDED_BUILD_SOURCE_SHA", RUNTIME_SHA_SENTINEL);
    command
}

fn cli(path: &Path, args: &[impl AsRef<OsStr>]) -> Output {
    command(env!("CARGO_BIN_EXE_conclavectl"), path)
        .args(args)
        .output()
        .unwrap()
}

fn assert_no_secret(output: &Output) {
    for bytes in [&output.stdout, &output.stderr] {
        assert!(!String::from_utf8_lossy(bytes).contains(TOKEN_SENTINEL));
    }
}

fn exact_version(output: &Output, program: &str) {
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("{}\n", BuildIdentity::compiled().line(program))
    );
    assert!(output.stderr.is_empty());
    assert_no_secret(output);
}

#[test]
fn version_and_help_ignore_impossible_workspace_without_writes() {
    let dir = tempfile::tempdir().unwrap();
    let blocked_parent = dir.path().join("regular-file");
    std::fs::write(&blocked_parent, b"synthetic-not-a-directory").unwrap();
    let impossible = blocked_parent.join("workspace.json");

    for arg in ["--version", "-V"] {
        exact_version(&cli(&impossible, &[arg]), "conclavectl");
    }
    let help = cli(&impossible, &["--help"]);
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("conclavectl status"));
    assert_no_secret(&help);
    for args in [vec!["-h"], vec!["help"], vec![]] {
        let output = cli(&impossible, &args);
        assert!(output.status.success());
        assert_eq!(output.stdout, help.stdout);
        assert_eq!(output.stderr, help.stderr);
        assert_no_secret(&output);
    }

    for first in ["--version", "-V", "--help", "-h", "help"] {
        let invalid = cli(&impossible, &[first, "ignored-extra"]);
        assert!(!invalid.status.success());
        assert!(invalid.stdout.is_empty());
        assert_eq!(
            String::from_utf8_lossy(&invalid.stderr).trim(),
            "invalid input: use one standalone --version or --help flag"
        );
        assert_no_secret(&invalid);
    }
    #[cfg(unix)]
    {
        use std::{ffi::OsString, os::unix::ffi::OsStringExt};
        let args = [OsString::from("--version"), OsString::from_vec(vec![0xff])];
        let invalid = cli(&impossible, &args);
        assert!(!invalid.status.success());
        assert!(invalid.stdout.is_empty());
        assert_eq!(
            String::from_utf8_lossy(&invalid.stderr).trim(),
            "invalid input: use one standalone --version or --help flag"
        );
    }

    // The path is genuinely unusable by the existing stateful operation.
    assert!(!cli(&impossible, &["status"]).status.success());
    assert_eq!(
        std::fs::read(&blocked_parent).unwrap(),
        b"synthetic-not-a-directory"
    );
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    assert!(!impossible.exists());
}

#[test]
fn version_and_help_do_not_contend_with_an_existing_workspace_owner() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let store = Store::new(path.clone()).lock().unwrap();
    store.save(&conclave::Snapshot::default()).unwrap();
    let baseline = std::fs::read(&path).unwrap();
    let paths: Vec<_> = {
        let mut names = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect::<Vec<_>>();
        names.sort();
        names
    };
    exact_version(&cli(&path, &["--version"]), "conclavectl");
    assert!(cli(&path, &["--help"]).status.success());
    let status = cli(&path, &["status"]);
    assert!(!status.status.success());
    assert_eq!(
        String::from_utf8_lossy(&status.stderr).trim(),
        "workspace is locked by another Conclave process"
    );
    assert_eq!(std::fs::read(&path).unwrap(), baseline);
    let mut current = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect::<Vec<_>>();
    current.sort();
    assert_eq!(current, paths);
    drop(store);
    let output = cli(&path, &["status"]);
    assert!(output.status.success());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap(),
        serde_json::json!({"accounts":0,"rooms":0,"messages":0})
    );
}

#[cfg(feature = "desktop")]
#[test]
fn gui_version_exits_before_workspace_and_platform_initialization() {
    let dir = tempfile::tempdir().unwrap();
    let blocked_parent = dir.path().join("regular-file");
    std::fs::write(&blocked_parent, b"blocked").unwrap();
    let impossible = blocked_parent.join("workspace.json");
    for arg in ["--version", "-V"] {
        let output = command(env!("CARGO_BIN_EXE_conclave"), &impossible)
            .arg(arg)
            .output()
            .unwrap();
        exact_version(&output, "conclave");
    }
    let invalid = command(env!("CARGO_BIN_EXE_conclave"), &impossible)
        .args(["--version", "extra"])
        .output()
        .unwrap();
    assert_eq!(invalid.status.code(), Some(2));
    assert!(invalid.stdout.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&invalid.stderr).trim(),
        "Use --version as a standalone flag."
    );
    assert_eq!(std::fs::read(&blocked_parent).unwrap(), b"blocked");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

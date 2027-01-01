#![cfg(all(target_os = "linux", feature = "desktop"))]

use std::{
    fs::{self, File},
    process::{Command, ExitStatus},
    thread,
    time::{Duration, Instant},
};

struct EntryResult {
    status: ExitStatus,
    stdout: String,
    stderr: String,
}

fn isolated_entry(args: &[&str]) -> EntryResult {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    for path in ["home", "config", "data", "cache", "state", "runtime"] {
        fs::create_dir(root.join(path)).unwrap();
    }
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(root.join("runtime"), fs::Permissions::from_mode(0o700)).unwrap();

    let stdout = root.join("stdout");
    let stderr = root.join("stderr");
    let mut child = Command::new(env!("CARGO_BIN_EXE_conclave"))
        .args(args)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("LANG", "C.UTF-8")
        .env("HOME", root.join("home"))
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_DATA_HOME", root.join("data"))
        .env("XDG_CACHE_HOME", root.join("cache"))
        .env("XDG_STATE_HOME", root.join("state"))
        .env("XDG_RUNTIME_DIR", root.join("runtime"))
        .env("CONCLAVE_DATA_PATH", root.join("workspace.json"))
        .env(
            "DBUS_SESSION_BUS_ADDRESS",
            format!("unix:path={}/no-session-bus", root.display()),
        )
        .env(
            "DBUS_SYSTEM_BUS_ADDRESS",
            format!("unix:path={}/no-system-bus", root.display()),
        )
        .stdout(File::create(&stdout).unwrap())
        .stderr(File::create(&stderr).unwrap())
        .spawn()
        .unwrap();

    let deadline = Instant::now() + Duration::from_secs(15);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("desktop entry did not exit without a graphical session");
        }
        thread::sleep(Duration::from_millis(20));
    };
    EntryResult {
        status,
        stdout: fs::read_to_string(stdout).unwrap(),
        stderr: fs::read_to_string(stderr).unwrap(),
    }
}

#[test]
fn no_graphical_session_reports_startup_failure_and_exits_nonzero() {
    let result = isolated_entry(&[]);
    assert_eq!(result.status.code(), Some(1), "{}", result.stderr);
    assert!(result.stdout.is_empty());
    assert!(
        result.stderr.contains(
            "Conclave could not open its main window: no graphical session is connected."
        ),
        "{}",
        result.stderr
    );
}

#[test]
fn version_still_exits_successfully_without_a_graphical_session() {
    let result = isolated_entry(&["--version"]);
    assert!(result.status.success(), "{}", result.stderr);
    assert!(result.stdout.starts_with("conclave "));
    assert!(result.stderr.is_empty());
}

use std::process::Command;

#[test]
fn new_cli_honors_legacy_workspace_and_prefers_explicit_new_path() {
    let dir = tempfile::tempdir().unwrap();
    let legacy = dir.path().join("legacy.json");
    let current = dir.path().join("current.json");
    let run = |new: Option<&std::path::Path>| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_conclavectl"));
        cmd.env("DOTPOOL_DATA_PATH", &legacy)
            .env_remove("CONCLAVE_DATA_PATH")
            .env_remove("DOTPOOL_API_KEY")
            .env_remove("CONCLAVE_API_KEY");
        if let Some(path) = new {
            cmd.env("CONCLAVE_DATA_PATH", path);
        }
        let result = cmd.args(["status"]).output().unwrap();
        assert!(result.status.success(), "{:?}", result.stderr);
        let status: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(status["accounts"], 0);
    };
    run(None);
    let legacy_lock = dir.path().join("legacy.json.dotpool-lock");
    assert!(legacy_lock.is_file());
    assert!(!dir.path().join("current.json.dotpool-lock").exists());
    run(Some(&current));
    assert!(dir.path().join("current.json.dotpool-lock").is_file());
    assert!(legacy_lock.is_file());
}

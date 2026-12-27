use conclave::{Account, Provider, Snapshot, Store};
use std::{
    io::Write,
    process::{Command, Stdio},
};
#[test]
fn explicit_import_stdin_only_status_is_read_only_and_redacts_secret() {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("workspace.json");
    let store = Store::new(path.clone()).lock().unwrap();
    let mut s = Snapshot::default();
    let mut a = Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    a.set_dot_account_id("workspace").unwrap();
    let id = a.id;
    s.add_account(a).unwrap();
    store.save(&s).unwrap();
    drop(store);
    let before = std::fs::read(&path).unwrap();
    let jwt = format!(
        "{}.{}.fake",
        URL_SAFE_NO_PAD.encode(b"{}"),
        URL_SAFE_NO_PAD.encode(
            br#"{"exp":5,"https://api.openai.com/auth":{"chatgpt_account_id":"workspace"}}"#
        )
    );
    let input = serde_json::json!({"accessToken":jwt,"chatgptAccountId":"workspace"}).to_string();
    let mut child = Command::new(env!("CARGO_BIN_EXE_conclavectl"))
        .env("CONCLAVE_DATA_PATH", &path)
        .env_remove("CONCLAVE_API_KEY")
        .args(["dot-auth-status", &id.to_string(), "inspect-import-stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success(), "{:?}", result.stderr);
    let out = String::from_utf8(result.stdout).unwrap();
    assert!(!out.contains(&jwt));
    let status: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(status["remote_authentication"], "not_checked");
    assert_eq!(status["token_format"], "unverified_jwt");
    assert_eq!(status["expiry_hint"], "expired_by_claim");
    assert_eq!(status["workspace_hint"], "matches_configured_hint");
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

use super::*;
use serde_json::json;
fn account() -> Account {
    let mut a = Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    a.set_dot_account_id("workspace-fixture").unwrap();
    a.remote_profile = Some("dot-fixture".into());
    a.remote_room = Some("room-fixture".into());
    a.set_proxy("http://127.0.0.1:1").unwrap();
    a
}
fn token(v: serde_json::Value) -> String {
    format!(
        "{}.{}.",
        URL_SAFE_NO_PAD.encode(br#"{"alg":"none","typ":"JWT"}"#),
        URL_SAFE_NO_PAD.encode(v.to_string())
    )
}
#[test]
fn exact_upstream_hints_remain_unverified_and_local_route_unchanged() {
    let a = account();
    let secret = token(json!({
        "https://api.openai.com/auth":{"chatgpt_account_id":"workspace-other","chatgpt_user_id":"user-fixture","user_id":"fallback","chatgpt_plan_type":"plus"},
        "https://api.openai.com/profile":{"email":"owner@example.invalid","name":"Fixture Name"},
        "client_id":"app_fixture","exp":1000,
        "email":"top-level-ignored@example.invalid","access_token":"SECRET_IGNORED"
    }));
    let status = inspect(&a, Some(&secret), 100).unwrap();
    assert_eq!(status.remote_authentication, Authentication::NotChecked);
    assert!(status.credential_present);
    assert!(!status.has_refresh_token);
    assert!(status.has_proxy);
    assert_eq!(status.token_format, TokenFormat::UnverifiedJwt);
    assert_eq!(
        status.workspace_hint,
        WorkspaceHint::DiffersFromConfiguredHint
    );
    assert_eq!(status.configured_workspace_id, a.dot_account_id);
    assert_eq!(status.active_dot_id, a.remote_profile);
    assert_eq!(status.room_id, a.remote_room);
    let h = &status.unverified_claims;
    assert_eq!(h.chatgpt_account_id.as_deref(), Some("workspace-other"));
    assert_eq!(h.chatgpt_user_id.as_deref(), Some("user-fixture"));
    assert_eq!(h.plan_type.as_deref(), Some("plus"));
    assert_eq!(h.email.as_deref(), Some("owner@example.invalid"));
    assert_eq!(h.display_name.as_deref(), Some("Fixture Name"));
    assert_eq!(h.client_id.as_deref(), Some("app_fixture"));
    assert_eq!(h.expires_at_ms, Some(1_000_000));
    assert_eq!(status.expiry_hint, ExpiryHint::NotExpiredByClaim);
    let json = serde_json::to_string(&status).unwrap();
    assert!(!json.contains(&secret));
    assert!(!json.contains("SECRET_IGNORED"));
    assert!(!json.contains("top-level-ignored"));
    assert!(!format!("{status:?}").contains("owner@example.invalid"));
}
#[test]
fn expiry_boundaries_fallback_fields_and_missing_identity() {
    let a = account();
    let secret = token(
        json!({"exp":1000,"https://api.openai.com/auth":{"chatgpt_account_id":"workspace-fixture","user_id":"fallback"},"https://api.openai.com/profile":{"email":"fixture@example.invalid"}}),
    );
    let exp = 1_000_000;
    assert_eq!(
        inspect(&a, Some(&secret), exp).unwrap().expiry_hint,
        ExpiryHint::ExpiredByClaim
    );
    assert_eq!(
        inspect(&a, Some(&secret), exp + 1).unwrap().expiry_hint,
        ExpiryHint::ExpiredByClaim
    );
    assert_eq!(
        inspect(&a, Some(&secret), exp - SOON_MS)
            .unwrap()
            .expiry_hint,
        ExpiryHint::ExpiresSoonByClaim
    );
    let status = inspect(&a, Some(&secret), exp - SOON_MS - 1).unwrap();
    assert_eq!(status.expiry_hint, ExpiryHint::NotExpiredByClaim);
    assert_eq!(status.workspace_hint, WorkspaceHint::MatchesConfiguredHint);
    assert_eq!(
        status.unverified_claims.chatgpt_user_id.as_deref(),
        Some("fallback")
    );
    assert_eq!(
        status.unverified_claims.display_name.as_deref(),
        Some("fixture")
    );
    assert!(status.unverified_claims.plan_type.is_none());
    assert!(status.unverified_claims.client_id.is_none());
    let blank = token(
        json!({"sub":"must-not-use","email":"ignored@example.invalid","plan_type":"ignored"}),
    );
    let status = inspect(&a, Some(&blank), 0).unwrap();
    assert_eq!(status.unverified_claims, JwtHints::default());
    assert_eq!(status.expiry_hint, ExpiryHint::Unknown);
    assert_eq!(status.workspace_hint, WorkspaceHint::Unknown);
}
#[test]
fn opaque_malformed_bounds_and_unsafe_hints_are_unknown() {
    let a = account();
    let missing = inspect(&a, None, 0).unwrap();
    assert!(!missing.credential_present);
    assert_eq!(missing.token_format, TokenFormat::Missing);
    for s in ["opaque-token", "encrypted.aaa.bbb.ccc.ddd"] {
        let status = inspect(&a, Some(s), 0).unwrap();
        assert!(status.credential_present);
        assert_eq!(status.token_format, TokenFormat::Opaque);
        assert_eq!(status.unverified_claims, JwtHints::default());
        assert_eq!(status.remote_authentication, Authentication::NotChecked);
    }
    for s in ["a.b.c", "e30.eA.c", "e30.!!.c"] {
        let status = inspect(&a, Some(s), 0).unwrap();
        assert_eq!(status.token_format, TokenFormat::MalformedJwt);
        assert_eq!(status.unverified_claims, JwtHints::default());
    }
    let duplicate = format!(
        "{}.{}.",
        URL_SAFE_NO_PAD.encode(b"{}"),
        URL_SAFE_NO_PAD.encode(br#"{"exp":1,"exp":2}"#)
    );
    assert_eq!(
        inspect(&a, Some(&duplicate), 0).unwrap().token_format,
        TokenFormat::MalformedJwt
    );
    let unsafe_claims = token(json!({
        "https://api.openai.com/auth":{"chatgpt_account_id":"bad\nvalue","chatgpt_user_id":"rt_secret","chatgpt_plan_type":"x".repeat(200)},
        "https://api.openai.com/profile":{"email":"bad value@example.invalid","name":"bad\u{202e}value"},
        "client_id":"sk-secret","exp":18446744073709551615u64
    }));
    let status = inspect(&a, Some(&unsafe_claims), 0).unwrap();
    assert_eq!(status.unverified_claims, JwtHints::default());
    assert_eq!(status.expiry_hint, ExpiryHint::Unknown);
    let oversized = "a".repeat(MAX_TOKEN + 1);
    assert!(inspect(&a, Some(&oversized), 0).is_err());
    let other = Account::new(
        "other",
        Provider::Hermes,
        Provider::Hermes.default_url(),
        "hermes",
    )
    .unwrap();
    assert!(matches!(
        inspect(&other, Some("opaque"), 0),
        Err(Error::Unsupported)
    ));
}

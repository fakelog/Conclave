//! Native provider presets for Alibaba DashScope Qwen and Volcano Ark Doubao.
//! Adapted from BotArk shared/qwen.ts, shared/doubao.ts and clients (MIT).
//! Presets are offline labels, not evidence of activation or account access.
use crate::{Account, Error, Message, Provider, Result, Role};
use serde_json::{Value, json};
pub const QWEN_CN: &str = "https://dashscope.aliyuncs.com/compatible-mode/v1";
pub const QWEN_INTL: &str = "https://dashscope-intl.aliyuncs.com/compatible-mode/v1";
pub const DOUBAO: &str = "https://ark.cn-beijing.volces.com/api/v3";
pub fn preset_models(provider: Provider) -> &'static [(&'static str, &'static str)] {
    match provider {
        Provider::Qwen => &[
            ("qwen-plus", "Qwen Plus"),
            ("qwen-max", "Qwen Max"),
            ("qwen-turbo", "Qwen Turbo"),
        ],
        Provider::Doubao => &[
            ("doubao-seed-2-2-turbo-261215", "Doubao Seed 2.2 Turbo"),
            ("doubao-seed-2-1-pro-260915", "Doubao Seed 2.1 Pro"),
            ("doubao-seed-2-1-lite-260915", "Doubao Seed 2.1 Lite"),
        ],
        _ => &[],
    }
}
pub fn valid_model(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 160
        && !matches!(s, "." | "..")
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}
pub(crate) fn chat_body(a: &Account, history: &[&Message], stream: bool) -> Result<Value> {
    if !matches!(a.provider, Provider::Qwen | Provider::Doubao) {
        return Err(Error::Unsupported);
    }
    if !valid_model(&a.model) {
        return Err(Error::Invalid("regional provider model"));
    }
    let messages:Vec<_>=history.iter().map(|m|json!({"role":match m.role{Role::User=>"user",Role::Assistant=>"assistant",Role::System=>"system"},"content":m.text})).collect();
    let mut body = json!({"model":a.model,"messages":messages,"stream":stream});
    // Ark may otherwise use extended thinking for synchronous isolated runs.
    // Do not enable search/function/tool options implicitly.
    if a.provider == Provider::Doubao && !stream {
        body["thinking"] = json!({"type":"disabled"});
    }
    Ok(body)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Delivery, provider::validate_endpoint};
    #[test]
    fn exact_regional_origins_and_model_boundary() {
        for allowed in [QWEN_CN, QWEN_INTL] {
            assert!(validate_endpoint(Provider::Qwen, allowed).is_ok());
        }
        assert!(validate_endpoint(Provider::Doubao, DOUBAO).is_ok());
        for invalid in [
            "https://dashscope.aliyuncs.com.evil.test/compatible-mode/v1",
            "https://dashscope.aliyuncs.com/compatible-mode/v1/other",
            "http://127.0.0.1:99",
            "https://dashscope-intl.aliyuncs.com/compatible-mode/v1?secret=x",
            DOUBAO,
        ] {
            assert!(
                validate_endpoint(Provider::Qwen, invalid).is_err(),
                "{invalid}"
            );
        }
        assert!(validate_endpoint(Provider::Doubao, QWEN_CN).is_err());
        assert!(!valid_model("../secret"));
        assert!(!valid_model("a b"));
        assert!(valid_model("ep-2026-fixture"));
    }
    #[test]
    fn chat_body_is_text_only_and_thinking_explicit() {
        let message = Message::new(Role::User, "prompt".into(), None, Delivery::Pending).unwrap();
        for provider in [Provider::Qwen, Provider::Doubao] {
            let a = Account::new(
                "fixture",
                provider,
                provider.default_url(),
                provider.default_model(),
            )
            .unwrap();
            let sync = chat_body(&a, &[&message], false).unwrap();
            assert_eq!(sync["messages"][0]["content"], "prompt");
            assert_eq!(sync["stream"], false);
            assert!(sync.get("tools").is_none());
            if provider == Provider::Doubao {
                assert_eq!(sync["thinking"]["type"], "disabled");
            } else {
                assert!(sync.get("thinking").is_none());
            }
            let stream = chat_body(&a, &[&message], true).unwrap();
            assert_eq!(stream["stream"], true);
            assert!(stream.get("thinking").is_none());
        }
    }
}

//! Explicit model discovery, adapted from BotArk Gemini model listing (MIT).
//! A generic /models listing does not establish chat capability.
use crate::{
    Account, Adapter, Error, Provider, Result,
    provider::{path, validate_endpoint},
};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const MAX_MODELS: usize = 512;
const MAX_PAGES: usize = 8;
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub text_generation_advertised: bool,
}
#[derive(Debug, Clone, Default, Serialize)]
pub struct Catalog {
    pub models: Vec<Model>,
    pub truncated: bool,
}
pub fn supports_discovery(p: Provider) -> bool {
    matches!(
        p,
        Provider::GeminiApi | Provider::Hermes | Provider::GrokApi | Provider::OpenAiCompatible
    )
}
fn model_id(raw: &str, gemini: bool) -> bool {
    !raw.is_empty()
        && raw.len() <= 160
        && !raw.chars().any(char::is_control)
        && (!gemini
            || raw
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')))
}
fn parse_page(
    provider: Provider,
    value: &Value,
    models: &mut BTreeMap<String, Model>,
) -> Result<(Option<String>, bool)> {
    let gemini = provider == Provider::GeminiApi;
    let rows = value
        .get(if gemini { "models" } else { "data" })
        .and_then(Value::as_array)
        .ok_or(Error::Protocol)?;
    let mut limited = false;
    for row in rows.iter().take(2048) {
        let Some(raw) = row
            .get(if gemini { "name" } else { "id" })
            .and_then(Value::as_str)
        else {
            continue;
        };
        let id = if gemini {
            let Some(id) = raw.strip_prefix("models/") else {
                continue;
            };
            if !row
                .get("supportedGenerationMethods")
                .and_then(Value::as_array)
                .is_some_and(|methods| {
                    methods
                        .iter()
                        .any(|m| m.as_str() == Some("generateContent"))
                })
            {
                continue;
            }
            id
        } else {
            raw
        };
        if !model_id(id, gemini) {
            continue;
        }
        if models.len() >= MAX_MODELS && !models.contains_key(id) {
            limited = true;
            break;
        }
        let name: String = row
            .get("displayName")
            .and_then(Value::as_str)
            .unwrap_or(id)
            .chars()
            .filter(|c| !c.is_control())
            .take(160)
            .collect();
        models.entry(id.to_owned()).or_insert_with(|| Model {
            id: id.into(),
            name,
            text_generation_advertised: gemini,
        });
    }
    limited |= rows.len() > 2048;
    let token = if gemini {
        match value
            .get("nextPageToken")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            Some(t) if t.len() <= 2048 && !t.chars().any(char::is_control) => Some(t.to_owned()),
            Some(_) => return Err(Error::Protocol),
            None => None,
        }
    } else {
        limited |= value.get("has_more").and_then(Value::as_bool) == Some(true);
        None
    };
    Ok((token, limited))
}
impl Adapter {
    pub fn models(&self, account: &Account, secret: Option<&str>) -> Result<Catalog> {
        if !supports_discovery(account.provider) {
            return Err(Error::Unsupported);
        }
        let gemini = account.provider == Provider::GeminiApi;
        let mut root = validate_endpoint(account.provider, &account.base_url)?;
        if account.provider == Provider::Hermes
            && !root.path().trim_end_matches('/').ends_with("/v1")
        {
            root = path(&root, &["v1"])?;
        }
        let base = path(&root, &["models"])?;
        let mut models = BTreeMap::new();
        let mut seen = BTreeSet::new();
        let mut token: Option<String> = None;
        let mut truncated = false;
        for _ in 0..MAX_PAGES {
            let mut url = base.clone();
            if gemini {
                url.query_pairs_mut().append_pair("pageSize", "100");
                if let Some(t) = &token {
                    url.query_pairs_mut().append_pair("pageToken", t);
                }
            }
            let value =
                Self::json(self.request(account, secret, url, reqwest::Method::GET, None)?)?;
            let (next, limited) = parse_page(account.provider, &value, &mut models)?;
            truncated |= limited;
            token = next;
            if truncated || token.is_none() {
                break;
            }
            if !seen.insert(token.clone().expect("checked token")) {
                return Err(Error::Protocol);
            }
        }
        truncated |= token.is_some();
        Ok(Catalog {
            models: models.into_values().collect(),
            truncated,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn gemini_models_filter_generation_and_validate_ids() {
        let mut models = BTreeMap::new();
        let (token,truncated) = parse_page(Provider::GeminiApi, &json!({"models":[{"name":"models/embed","supportedGenerationMethods":["embedContent"]},{"name":"models/chat","displayName":"Chat","supportedGenerationMethods":["generateContent"]},{"name":"models/bad/path","supportedGenerationMethods":["generateContent"]}],"nextPageToken":"next"}), &mut models).unwrap();
        assert_eq!(token.as_deref(), Some("next"));
        assert!(!truncated);
        assert_eq!(models.len(), 1);
        assert!(models["chat"].text_generation_advertised);
        parse_page(Provider::GeminiApi,&json!({"models":[{"name":"models/chat","displayName":"duplicate","supportedGenerationMethods":["generateContent"]}]}),&mut models).unwrap();
        assert_eq!(models["chat"].name, "Chat");
    }
    #[test]
    fn actual_openai_compatible_model_listing() {
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
            thread,
            time::Duration,
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
        let worker = thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut reader = BufReader::new(&mut s);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert!(line.starts_with("GET /v1/models HTTP/"));
            let mut auth = false;
            loop {
                line.clear();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                assert!(!line.is_empty());
                auth |= line
                    .to_ascii_lowercase()
                    .contains("authorization: bearer fixture");
            }
            assert!(auth);
            let body = r#"{"data":[{"id":"alpha"},{"id":"beta"},{"id":"alpha"}],"has_more":true}"#;
            write!(s,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
        });
        let account =
            Account::new("fixture", Provider::OpenAiCompatible, &endpoint, "alpha").unwrap();
        let list = Adapter::for_account(&account)
            .unwrap()
            .models(&account, Some("fixture"))
            .unwrap();
        assert_eq!(list.models.len(), 2);
        assert!(list.truncated);
        assert!(!list.models[0].text_generation_advertised);
        worker.join().unwrap();
    }
}

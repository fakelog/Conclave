//! Strict, local-only import of a small Streamable HTTP configuration subset.
//! No workspace scanning, variable expansion, stdio, credentials, process
//! launch, network connection, or tool invocation is performed here.
use crate::{Error, Id, Result, Snapshot, Store, mcp::Server};
use serde::{
    Deserialize, Deserializer,
    de::{self, MapAccess, Visitor},
};
use std::{collections::BTreeSet, fmt};

pub const MAX_MCP_IMPORT_BYTES: usize = 128 * 1024;
const MAX_SERVERS: usize = 64;
const MAX_ENDPOINT_BYTES: usize = 2048;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawServer {
    url: String,
    #[serde(rename = "type", default, deserialize_with = "optional_string")]
    kind: Option<String>,
    #[serde(default, deserialize_with = "optional_string")]
    transport: Option<String>,
}
fn optional_string<'de, D: Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<String>, D::Error> {
    // An omitted field is allowed; explicit null is not a transport.
    String::deserialize(d).map(Some)
}

struct ServerMap(Vec<(String, RawServer)>);
impl<'de> Deserialize<'de> for ServerMap {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct MapVisitor;
        impl<'de> Visitor<'de> for MapVisitor {
            type Value = ServerMap;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a bounded named MCP server object")
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<ServerMap, A::Error> {
                let mut names = BTreeSet::new();
                let mut entries = Vec::new();
                while let Some(name) = map.next_key::<String>()? {
                    if entries.len() == MAX_SERVERS || !names.insert(name.clone()) {
                        return Err(de::Error::custom("duplicate or excessive MCP entries"));
                    }
                    entries.push((name, map.next_value::<RawServer>()?));
                }
                if entries.is_empty() {
                    return Err(de::Error::custom("empty MCP server object"));
                }
                Ok(ServerMap(entries))
            }
        }
        d.deserialize_map(MapVisitor)
    }
}
struct Config(ServerMap);
impl<'de> Deserialize<'de> for Config {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct RootVisitor;
        impl<'de> Visitor<'de> for RootVisitor {
            type Value = Config;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("one mcpServers or servers object")
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<Config, A::Error> {
                let key = map
                    .next_key::<String>()?
                    .ok_or_else(|| de::Error::custom("missing MCP container"))?;
                if !matches!(key.as_str(), "mcpServers" | "servers") {
                    return Err(de::Error::custom("unsupported MCP container"));
                }
                let servers = map.next_value::<ServerMap>()?;
                if map.next_key::<de::IgnoredAny>()?.is_some() {
                    return Err(de::Error::custom("exactly one MCP container required"));
                }
                Ok(Config(servers))
            }
        }
        d.deserialize_map(RootVisitor)
    }
}

/// Do not allow WHATWG URL parsing to normalize a suspicious spelling of
/// a loopback authority (decimal/hex IPv4, aliases, encoded host, etc.).
/// The accepted endpoint is the canonical URL shown in the review.
fn imported_server(name: &str, raw: RawServer) -> Result<Server> {
    if name.chars().any(char::is_control) {
        return Err(Error::Invalid("MCP name"));
    }
    if raw.kind.is_some() && raw.transport.is_some() {
        return Err(Error::Invalid("ambiguous MCP transport"));
    }
    if raw
        .kind
        .or(raw.transport)
        .as_deref()
        .is_some_and(|kind| !matches!(kind, "http" | "streamable-http"))
    {
        return Err(Error::Invalid(
            "only Streamable HTTP MCP import is supported",
        ));
    }
    let url = raw.url.as_str();
    if url.len() > MAX_ENDPOINT_BYTES
        || url.chars().any(|c| c.is_control() || c.is_whitespace())
        || url.contains('\\')
        || url.contains("${")
    {
        return Err(Error::Invalid("MCP endpoint"));
    }
    let rest = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
        .ok_or(Error::Invalid("MCP URL scheme"))?;
    let authority = rest
        .split('/')
        .next()
        .ok_or(Error::Invalid("MCP URL authority"))?;
    let port = authority
        .strip_prefix("127.0.0.1:")
        .or_else(|| authority.strip_prefix("[::1]:"))
        .ok_or(Error::Invalid("literal loopback MCP URL required"))?;
    if port.is_empty()
        || port.len() > 5
        || port.starts_with('0')
        || !port.bytes().all(|c| c.is_ascii_digit())
        || port.parse::<u16>().is_err()
    {
        return Err(Error::Invalid("explicit nonzero MCP port required"));
    }
    // Existing policy also rejects userinfo, query, fragment and default
    // ports that the parser omits. Never quietly downgrade these fields.
    let mut server = Server::new(name, url)?;
    let canonical = server.validate()?.to_string();
    if canonical.len() > MAX_ENDPOINT_BYTES {
        return Err(Error::Limit);
    }
    server.endpoint = canonical;
    Ok(server)
}

fn sha(input: &str) -> [u8; 32] {
    let digest = ring::digest::digest(&ring::digest::SHA256, input.as_bytes());
    let mut bytes = [0; 32];
    bytes.copy_from_slice(digest.as_ref());
    bytes
}
fn additions(state: &Snapshot, input: &str) -> Result<Vec<Server>> {
    if input.len() > MAX_MCP_IMPORT_BYTES {
        return Err(Error::Limit);
    }
    // Never echo parse errors or raw unsupported entries; pasted configs may
    // contain credentials. Only the accepted canonical rows enter the review.
    let Config(ServerMap(entries)) = serde_json::from_str(input)
        .map_err(|_| Error::Invalid("unsupported MCP JSON configuration"))?;
    if state
        .mcp_servers
        .len()
        .checked_add(entries.len())
        .is_none_or(|count| count > MAX_SERVERS)
    {
        return Err(Error::Limit);
    }
    let mut names = BTreeSet::new();
    let mut endpoints = BTreeSet::new();
    for server in &state.mcp_servers {
        names.insert(server.name.trim().to_lowercase());
        endpoints.insert(server.validate()?.to_string());
    }
    let mut servers = Vec::with_capacity(entries.len());
    for (name, raw) in entries {
        let server = imported_server(&name, raw)?;
        if !names.insert(server.name.to_lowercase()) || !endpoints.insert(server.endpoint.clone()) {
            return Err(Error::Conflict);
        }
        servers.push(server);
    }
    Ok(servers)
}

/// Session-only, immutable review of exact additions and the current global
/// local server list. Raw config and credential-like rejected fields are
/// never stored or retained here. Every preparation gets a fresh UUID.
pub struct McpImportReview {
    id: Id,
    input_sha: [u8; 32],
    base: Vec<Server>,
    additions: Vec<Server>,
}
impl McpImportReview {
    pub fn prepare(state: &Snapshot, input: &str) -> Result<Self> {
        let additions = additions(state, input)?;
        Ok(Self {
            id: Id::new_v4(),
            input_sha: sha(input),
            base: state.mcp_servers.clone(),
            additions,
        })
    }
    pub fn id(&self) -> Id {
        self.id
    }
    pub fn additions(&self) -> &[Server] {
        &self.additions
    }
    pub fn current(&self, state: &Snapshot, input: &str) -> bool {
        self.base == state.mcp_servers
            && input.len() <= MAX_MCP_IMPORT_BYTES
            && self.input_sha == sha(input)
    }
}
impl Store {
    /// Add the entire reviewed batch atomically. No connection, auto-start
    /// or execution is performed, and no existing record is overwritten.
    pub fn confirm_mcp_import(
        &self,
        state: &mut Snapshot,
        review: McpImportReview,
        review_id: Id,
        input: &str,
        explicit: bool,
    ) -> Result<usize> {
        if !explicit || review.id != review_id || !review.current(state, input) {
            return Err(Error::Conflict);
        }
        let count = review.additions.len();
        let mut next = state.clone();
        next.mcp_servers.extend(review.additions);
        next.validate()?;
        self.save(&next)?;
        *state = next;
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const TWO: &str = r#"{"mcpServers":{"Alpha":{"url":"http://127.0.0.1:1234/tools/../mcp","type":"http"},"Beta":{"url":"https://[::1]:8443/mcp","transport":"streamable-http"}}}"#;

    #[test]
    fn strict_named_containers_and_canonical_review() {
        let state = Snapshot::default();
        let a = McpImportReview::prepare(&state, TWO).unwrap();
        let b = McpImportReview::prepare(&state, &TWO.replace("mcpServers", "servers")).unwrap();
        assert_ne!(a.id(), b.id());
        for review in [a, b] {
            assert_eq!(
                review
                    .additions()
                    .iter()
                    .map(|s| (s.name.as_str(), s.endpoint.as_str()))
                    .collect::<Vec<_>>(),
                vec![
                    ("Alpha", "http://127.0.0.1:1234/mcp"),
                    ("Beta", "https://[::1]:8443/mcp")
                ]
            );
        }
        assert!(state.mcp_servers.is_empty());
    }
    #[test]
    fn strict_parse_rejects_duplicate_unsupported_and_suspicious_values() {
        let state = Snapshot::default();
        for raw in [
            r#"{}"#,
            r#"{"mcpServers":{}}"#,
            r#"{"mcpServers":null}"#,
            r#"{"mcpServers":{"a":{"url":"http://127.0.0.1:1/mcp"}},"servers":{}}"#,
            r#"{"mcpServers":{"a":{"url":"http://127.0.0.1:1/mcp"}},"mcpServers":{"b":{"url":"http://127.0.0.1:2/mcp"}}}"#,
            r#"{"mcpServers":{"a":{"url":"http://127.0.0.1:1/mcp"},"a":{"url":"http://127.0.0.1:2/mcp"}}}"#,
            r#"{"mcpServers":{"a":{"url":"http://127.0.0.1:1/mcp","url":"http://127.0.0.1:2/mcp"}}}"#,
            r#"{"mcpServers":{"a":{"url":"http://127.0.0.1:1/mcp","type":null}}}"#,
            r#"{"mcpServers":{"a":{"url":"http://127.0.0.1:1/mcp","type":"http","transport":"http"}}}"#,
            r#"{"mcpServers":{"a":{"url":"http://127.0.0.1:1/mcp","type":"sse"}}}"#,
            r#"{"mcpServers":{"a":{"command":"node","args":[]}}}"#,
            r#"{"mcpServers":{"a":{"url":"http://127.0.0.1:1/mcp","headers":{"Authorization":"REJECTED_SECRET"}}}}"#,
            r#"{"mcpServers":{"a":{"url":"http://127.0.0.1:1/mcp","env":{}}}}"#,
            r#"{"mcpServers":{"a":{"url":"http://127.0.0.1:1/mcp","autoStart":true}}}"#,
            r#"{"mcpServers":{"a":{"url":"http://127.0.0.1:1/mcp","disabled":true}}}"#,
            r#"{"mcpServers":{"a":{"url":"http://127.0.0.1:1/mcp"}," A ":{"url":"http://127.0.0.1:2/mcp"}}}"#,
            r#"{"mcpServers":{"a":{"url":"http://127.0.0.1:1/mcp"},"b":{"url":"http://127.0.0.1:1/x/../mcp"}}}"#,
            r#"{"mcpServers":{"a":{"url":"http://127.0.0.1:1/mcp"}}} trailing"#,
            r#"{"mcpServers":{/*comment*/"a":{"url":"http://127.0.0.1:1/mcp"}}}"#,
        ] {
            let err = McpImportReview::prepare(&state, raw)
                .err()
                .expect("unsupported configuration");
            assert!(!err.to_string().contains("REJECTED_SECRET"));
        }
        for url in [
            "http://localhost:1234/mcp",
            "http://2130706433:1234/mcp",
            "http://127.1:1234/mcp",
            "http://0x7f000001:1234/mcp",
            "http://%31%32%37.0.0.1:1234/mcp",
            "http://127.0.0.1:0/mcp",
            "http://127.0.0.1:01234/mcp",
            "http://127.0.0.1/mcp",
            "http://127.0.0.1:80/mcp",
            "http://user@127.0.0.1:1234/mcp",
            "http://127.0.0.1:1234/mcp?secret=x",
            "http://127.0.0.1:1234/mcp#fragment",
            "http://127.0.0.1:1234\\mcp",
            "https://example.org:8443/mcp",
            "http://[0:0:0:0:0:0:0:1]:1234/mcp",
            "http://127.0.0.1:65536/mcp",
            "http://127.0.0.1:1234/ mcp",
            "http://127.0.0.1:${PORT}/mcp",
        ] {
            let raw = serde_json::json!({"servers":{"x":{"url":url}}}).to_string();
            assert!(McpImportReview::prepare(&state, &raw).is_err(), "{url}");
        }
        assert!(McpImportReview::prepare(&state, &" ".repeat(MAX_MCP_IMPORT_BYTES + 1)).is_err());
    }
    #[test]
    fn bounded_capacity_and_existing_duplicates() {
        let mut state = Snapshot::default();
        state
            .mcp_servers
            .push(Server::new("alpha", "http://127.0.0.1:5555/mcp").unwrap());
        assert!(McpImportReview::prepare(&state, TWO).is_err());
        state.mcp_servers[0].name = "Existing".into();
        state.mcp_servers[0].endpoint = "http://127.0.0.1:1234/mcp".into();
        assert!(McpImportReview::prepare(&state, TWO).is_err());
        let mut map = serde_json::Map::new();
        for idx in 0..MAX_SERVERS {
            map.insert(
                format!("Server {idx}"),
                serde_json::json!({"url":format!("http://127.0.0.1:{}/mcp",10000+idx)}),
            );
        }
        let raw = serde_json::json!({"servers":map}).to_string();
        assert!(McpImportReview::prepare(&state, &raw).is_err());
        assert_eq!(
            McpImportReview::prepare(&Snapshot::default(), &raw)
                .unwrap()
                .additions()
                .len(),
            MAX_SERVERS
        );
    }
    #[test]
    fn exact_review_id_input_list_and_atomic_commit() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut state = Snapshot::default();
        store.save(&state).unwrap();
        let before = std::fs::read(store.path()).unwrap();
        for (wrong_id, changed_input, explicit) in [
            (true, false, true),
            (false, true, true),
            (false, false, false),
        ] {
            let review = McpImportReview::prepare(&state, TWO).unwrap();
            let id = if wrong_id { Id::new_v4() } else { review.id() };
            let changed = format!(" {TWO}");
            let input = if changed_input { changed.as_str() } else { TWO };
            assert!(
                store
                    .confirm_mcp_import(&mut state, review, id, input, explicit)
                    .is_err()
            );
            assert!(state.mcp_servers.is_empty());
            assert_eq!(std::fs::read(store.path()).unwrap(), before);
        }
        let review = McpImportReview::prepare(&state, TWO).unwrap();
        let id = review.id();
        state
            .mcp_servers
            .push(Server::new("Other", "http://127.0.0.1:1235/mcp").unwrap());
        assert!(
            store
                .confirm_mcp_import(&mut state, review, id, TWO, true)
                .is_err()
        );
        assert_eq!(state.mcp_servers.len(), 1);
        assert_eq!(std::fs::read(store.path()).unwrap(), before);
        state.mcp_servers.clear();
        let review = McpImportReview::prepare(&state, TWO).unwrap();
        let id = review.id();
        let unlocked = Store::new(store.path().to_owned());
        assert!(
            unlocked
                .confirm_mcp_import(&mut state, review, id, TWO, true)
                .is_err()
        );
        assert!(state.mcp_servers.is_empty());
        assert_eq!(std::fs::read(store.path()).unwrap(), before);
        let review = McpImportReview::prepare(&state, TWO).unwrap();
        let id = review.id();
        let expected = review.additions().to_vec();
        assert_eq!(
            store
                .confirm_mcp_import(&mut state, review, id, TWO, true)
                .unwrap(),
            2
        );
        assert_eq!(state.mcp_servers, expected);
        assert_eq!(store.load().unwrap().mcp_servers, expected);
    }
}

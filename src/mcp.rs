//! Minimal Streamable HTTP MCP client. Only explicit loopback endpoints in
//! this profile. Tool listing is read-only; a call requires a fresh, exact
//! human approval. No stdio subprocess, auto-execution, remote tools, or shell.
use crate::{Error, Id, Result};
use reqwest::blocking::{Client, Response};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{io::Read, time::Duration};
use url::Url;
use uuid::Uuid;
const MAX: usize = 2 * 1024 * 1024;
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Server {
    pub id: Id,
    pub name: String,
    pub endpoint: String,
}
impl Server {
    pub fn new(name: &str, endpoint: &str) -> Result<Self> {
        let s = Self {
            id: Uuid::new_v4(),
            name: name.trim().into(),
            endpoint: endpoint.trim().into(),
        };
        s.validate()?;
        Ok(s)
    }
    pub fn validate(&self) -> Result<Url> {
        if self.name.is_empty() || self.name.len() > 100 || self.name.chars().any(char::is_control)
        {
            return Err(Error::Invalid("MCP name"));
        }
        let u = Url::parse(&self.endpoint).map_err(|_| Error::Invalid("MCP URL"))?;
        if !matches!(u.scheme(), "http" | "https")
            || !u
                .host_str()
                .is_some_and(|h| matches!(h, "127.0.0.1" | "[::1]" | "::1"))
            || u.port().is_none()
            || !u.username().is_empty()
            || u.password().is_some()
            || u.query().is_some()
            || u.fragment().is_some()
        {
            return Err(Error::Invalid(
                "MCP requires literal loopback URL with explicit port",
            ));
        }
        Ok(u)
    }
}
#[derive(Debug, Clone)]
pub struct Tool {
    pub name: String,
    pub description: String,
    pub schema: Value,
}
#[derive(Clone)]
pub struct Session {
    server: Server,
    client: Client,
    session: Option<String>,
    protocol: String,
}
/// An approval is a consuming typed object, constructed only by the explicit
/// user confirmation path in the app. It binds server, tool and exact arguments.
#[derive(Debug)]
pub struct ApprovedCall {
    server: Id,
    tool: String,
    arguments: Value,
}
pub fn approve(server: &Server, tool: &Tool, args: Value, explicit: bool) -> Result<ApprovedCall> {
    if !explicit {
        return Err(Error::Conflict);
    }
    if tool.name.is_empty()
        || tool.name.len() > 256
        || tool.name.chars().any(char::is_control)
        || !args.is_object()
        || serde_json::to_vec(&args)
            .map_err(|_| Error::Invalid("MCP arguments"))?
            .len()
            > 128 * 1024
    {
        return Err(Error::Invalid("MCP tool or arguments"));
    }
    Ok(ApprovedCall {
        server: server.id,
        tool: tool.name.clone(),
        arguments: args,
    })
}
impl Session {
    pub fn connect(server: Server) -> Result<Self> {
        server.validate()?;
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(60))
            .user_agent("Conclave MCP")
            .build()
            .map_err(|_| Error::Transport)?;
        let mut s = Self {
            server,
            client,
            session: None,
            protocol: "2025-03-26".into(),
        };
        let (reply,session)=s.post(Some("initialize"),Some(json!({"protocolVersion":s.protocol,"capabilities":{},"clientInfo":{"name":"Conclave","version":env!("CARGO_PKG_VERSION")}})))?;
        let protocol = reply
            .get("protocolVersion")
            .and_then(Value::as_str)
            .ok_or(Error::Protocol)?;
        if !matches!(protocol, "2025-03-26" | "2025-06-18" | "2025-11-25") {
            return Err(Error::Protocol);
        }
        s.protocol = protocol.into();
        s.session = session;
        s.notify_initialized()?;
        Ok(s)
    }
    pub fn server(&self) -> &Server {
        &self.server
    }
    fn request(&self, body: &Value, protocol: bool) -> Result<Response> {
        let url = self.server.validate()?;
        let mut r = self
            .client
            .post(url)
            .header("Accept", "application/json, text/event-stream")
            .json(body);
        if protocol {
            r = r.header("MCP-Protocol-Version", &self.protocol)
        }
        if let Some(session) = &self.session {
            r = r.header("Mcp-Session-Id", session)
        }
        let res = r.send().map_err(|_| Error::Transport)?;
        if !res.status().is_success() {
            return Err(Error::Http(res.status().as_u16()));
        }
        if res.content_length().is_some_and(|n| n > MAX as u64) {
            return Err(Error::Limit);
        }
        Ok(res)
    }
    fn post(&self, method: Option<&str>, params: Option<Value>) -> Result<(Value, Option<String>)> {
        let method = method.ok_or(Error::Invalid("MCP method"))?;
        let id = Uuid::new_v4().to_string();
        let body = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params.unwrap_or_else(||json!({}))});
        let res = self.request(&body, method != "initialize")?;
        let session = res
            .headers()
            .get("Mcp-Session-Id")
            .map(|v| v.to_str().map(str::to_owned).map_err(|_| Error::Protocol))
            .transpose()?;
        if session
            .as_ref()
            .is_some_and(|s| s.is_empty() || s.len() > 512 || s.chars().any(char::is_control))
        {
            return Err(Error::Protocol);
        }
        if self.session.is_some() && session.is_some() && self.session != session {
            return Err(Error::Protocol);
        }
        let is_sse = res
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|x| x.to_str().ok())
            .is_some_and(|s| s.starts_with("text/event-stream"));
        let mut data = vec![];
        res.take(MAX as u64 + 1)
            .read_to_end(&mut data)
            .map_err(|_| Error::Transport)?;
        if data.len() > MAX {
            return Err(Error::Limit);
        }
        let reply = if is_sse {
            let mut parser = crate::sse::Parser::default();
            let mut frames = parser.feed(&data)?;
            frames.extend(parser.flush()?);
            let mut found = None;
            for f in frames {
                if let Ok(v) = serde_json::from_str::<Value>(&f.data)
                    && v.get("id").and_then(Value::as_str) == Some(id.as_str())
                {
                    if found.is_some() {
                        return Err(Error::Protocol);
                    }
                    found = Some(v);
                }
            }
            found.ok_or(Error::Protocol)?
        } else {
            serde_json::from_slice::<Value>(&data).map_err(|_| Error::Protocol)?
        };
        if reply.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
            || reply.get("id").and_then(Value::as_str) != Some(id.as_str())
            || reply.get("error").is_some()
        {
            return Err(Error::Protocol);
        }
        Ok((
            reply.get("result").cloned().ok_or(Error::Protocol)?,
            session,
        ))
    }
    fn notify_initialized(&self) -> Result<()> {
        let res = self.request(
            &json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
            true,
        )?;
        if res.status() != reqwest::StatusCode::ACCEPTED
            && res.status() != reqwest::StatusCode::NO_CONTENT
            && res.status() != reqwest::StatusCode::OK
        {
            return Err(Error::Protocol);
        }
        Ok(())
    }
    pub fn list_tools(&self) -> Result<Vec<Tool>> {
        let (v, _) = self.post(Some("tools/list"), None)?;
        let rows = v
            .get("tools")
            .and_then(Value::as_array)
            .ok_or(Error::Protocol)?;
        if rows.len() > 256 {
            return Err(Error::Limit);
        }
        rows.iter()
            .map(|t| {
                let name = t
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or(Error::Protocol)?;
                if name.is_empty() || name.len() > 256 || name.chars().any(char::is_control) {
                    return Err(Error::Protocol);
                }
                let schema = t
                    .get("inputSchema")
                    .cloned()
                    .unwrap_or_else(|| json!({"type":"object"}));
                Ok(Tool {
                    name: name.into(),
                    description: t
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .chars()
                        .take(300)
                        .collect(),
                    schema,
                })
            })
            .collect()
    }
    pub fn call(&self, approved: ApprovedCall) -> Result<Value> {
        if approved.server != self.server.id {
            return Err(Error::Conflict);
        }
        let (v, _) = self.post(
            Some("tools/call"),
            Some(json!({"name":approved.tool,"arguments":approved.arguments})),
        )?;
        Ok(v)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn approval_and_endpoint_boundaries() {
        assert!(Server::new("x", "https://example.org/mcp").is_err());
        assert!(Server::new("x", "http://localhost:1/mcp").is_err());
        let s = Server::new("x", "http://127.0.0.1:8787/mcp").unwrap();
        let t = Tool {
            name: "read".into(),
            description: "".into(),
            schema: json!({}),
        };
        assert!(approve(&s, &t, json!({}), false).is_err());
        assert!(approve(&s, &t, json!("bad"), true).is_err());
        let c = approve(&s, &t, json!({"path":"approved"}), true).unwrap();
        assert_eq!(c.server, s.id);
        assert_eq!(c.arguments["path"], "approved");
    }

    #[test]
    fn real_loopback_initialize_list_and_approved_call() {
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
            thread,
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let worker = thread::spawn(move || {
            for (index, method) in [
                "initialize",
                "notifications/initialized",
                "tools/list",
                "tools/call",
            ]
            .into_iter()
            .enumerate()
            {
                let (mut sock, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(sock.try_clone().unwrap());
                let mut headers = vec![];
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" {
                        break;
                    }
                    assert!(!line.is_empty());
                    headers.push(line);
                }
                assert!(headers[0].starts_with("POST /mcp "));
                if index > 0 {
                    assert!(headers.iter().any(|h| {
                        h.to_ascii_lowercase()
                            .contains("mcp-session-id: fixture-session")
                    }));
                }
                let len = headers
                    .iter()
                    .find_map(|h| {
                        h.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .map(|n| n.trim().parse::<usize>().unwrap())
                    })
                    .unwrap();
                let mut bytes = vec![0; len];
                reader.read_exact(&mut bytes).unwrap();
                let v: Value = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(v["method"], method);
                if method == "notifications/initialized" {
                    write!(
                        sock,
                        "HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    )
                    .unwrap();
                    continue;
                }
                let result = match method {
                    "initialize" => {
                        json!({"protocolVersion":"2025-03-26","capabilities":{"tools":{}},"serverInfo":{"name":"fixture","version":"1"}})
                    }
                    "tools/list" => {
                        json!({"tools":[{"name":"echo","description":"fixture","inputSchema":{"type":"object"}}]})
                    }
                    "tools/call" => {
                        assert_eq!(
                            v["params"],
                            json!({"name":"echo","arguments":{"text":"approved"}})
                        );
                        json!({"content":[{"type":"text","text":"ok"}]})
                    }
                    _ => unreachable!(),
                };
                let body = json!({"jsonrpc":"2.0","id":v["id"],"result":result}).to_string();
                write!(sock,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nMcp-Session-Id: fixture-session\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
            }
        });
        let server = Server::new("fixture", &format!("http://{addr}/mcp")).unwrap();
        let session = Session::connect(server.clone()).unwrap();
        let tools = session.list_tools().unwrap();
        assert_eq!(tools.len(), 1);
        assert!(approve(&server, &tools[0], json!({"text":"unapproved"}), false).is_err());
        let approved = approve(&server, &tools[0], json!({"text":"approved"}), true).unwrap();
        assert_eq!(session.call(approved).unwrap()["content"][0]["text"], "ok");
        worker.join().unwrap();
    }
}

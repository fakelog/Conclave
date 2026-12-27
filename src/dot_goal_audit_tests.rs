//! Independent loopback validation for explicit goal clearing.
//! This module is only compiled under dot_goal.rs's #[cfg(test)] declaration;
//! no production endpoint override or credentials.
use super::*;
use std::{
    net::{TcpListener, TcpStream},
    sync::Arc,
    thread,
};
use tungstenite::{
    Message, WebSocket,
    handshake::server::{Request, Response},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scenario {
    Cleared,
    Stale,
    WrongThread,
    CancelBeforeClear,
    LostAcknowledgement,
    WrongReadback,
    ForeignAcknowledgement,
}

fn read_json(ws: &mut WebSocket<TcpStream>) -> Value {
    let incoming = ws.read().expect("expected exact request");
    serde_json::from_str(&incoming.into_text().expect("text request")).unwrap()
}
fn send_json(ws: &mut WebSocket<TcpStream>, response: Value) {
    ws.send(Message::Text(response.to_string().into()))
        .expect("loopback response");
}
fn assert_no_more_requests(ws: &mut WebSocket<TcpStream>) {
    // Rpc::drop closes the connection. A request (even a second goal/get)
    // after a terminal guard would be a failure, regardless of its method.
    let next = ws.read();
    assert!(
        matches!(
            next,
            Ok(Message::Close(_))
                | Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed)
                | Err(tungstenite::Error::Protocol(
                    tungstenite::error::ProtocolError::ResetWithoutClosingHandshake
                ))
        ),
        "unexpected request or missing terminal close: {next:?}"
    );
}

fn fixture(scenario: Scenario) -> Result<GoalObservation> {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let server_cancel = Arc::clone(&cancel);
    let worker = thread::spawn(move || {
        let (tcp, _) = listener.accept().unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        tcp.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut ws = tungstenite::accept_hdr_with_config(
            tcp,
            |req: &Request, mut response: Response| {
                assert_eq!(req.headers()["origin"], "https://chatgpt.com");
                assert_eq!(
                    req.headers()["sec-websocket-protocol"],
                    "codex-app-server, codex-client.browser, openai-bearer.fixture-token"
                );
                response.headers_mut().insert(
                    "sec-websocket-protocol",
                    "codex-app-server".parse().unwrap(),
                );
                Ok(response)
            },
            Some(crate::websocket::config()),
        )
        .unwrap();

        let init = read_json(&mut ws);
        assert_eq!(init["id"], 1);
        assert_eq!(init["method"], "initialize");
        send_json(&mut ws, json!({"jsonrpc":"2.0","id":1,"result":{}}));
        assert_eq!(
            read_json(&mut ws),
            json!({"jsonrpc":"2.0","method":"initialized"})
        );
        assert_eq!(
            read_json(&mut ws),
            json!({"jsonrpc":"2.0","id":2,"method":"thread/goal/get","params":{"threadId":"thread-clear"}})
        );

        let prior = match scenario {
            Scenario::Stale => json!({"threadId":"thread-clear","goal":"external edit"}),
            Scenario::WrongThread => json!({"threadId":"different-thread","goal":"prior"}),
            _ => json!({"threadId":"thread-clear","goal":"prior"}),
        };
        if scenario == Scenario::CancelBeforeClear {
            // Cancellation is set before response #2 becomes observable.
            // A correctly guarded client never sends mutation #3.
            server_cancel.store(true, Ordering::Release);
            let _ = ws.send(Message::Text(
                json!({"jsonrpc":"2.0","id":2,"result":prior})
                    .to_string()
                    .into(),
            ));
        } else {
            send_json(&mut ws, json!({"jsonrpc":"2.0","id":2,"result":prior}));
        }

        if matches!(
            scenario,
            Scenario::Stale | Scenario::WrongThread | Scenario::CancelBeforeClear
        ) {
            assert_no_more_requests(&mut ws);
            return;
        }

        // Exact clear is a distinct method with no fabricated goal value.
        assert_eq!(
            read_json(&mut ws),
            json!({"jsonrpc":"2.0","id":3,"method":"thread/goal/clear","params":{"threadId":"thread-clear"}})
        );

        if scenario == Scenario::LostAcknowledgement {
            // Uncertain write: the request arrived but no result was sent.
            // Terminate the one connection, then ensure no second connection
            // is already queued. Neither a clear nor a retry is authorized.
            drop(ws);
            thread::sleep(Duration::from_millis(50));
            listener.set_nonblocking(true).unwrap();
            assert!(
                listener.accept().is_err(),
                "client attempted a fresh connection after uncertain clear"
            );
            return;
        }
        let ack_id = if scenario == Scenario::ForeignAcknowledgement {
            99
        } else {
            3
        };
        send_json(&mut ws, json!({"jsonrpc":"2.0","id":ack_id,"result":{}}));
        if scenario == Scenario::ForeignAcknowledgement {
            assert_no_more_requests(&mut ws);
            return;
        }
        assert_eq!(
            read_json(&mut ws),
            json!({"jsonrpc":"2.0","id":4,"method":"thread/goal/get","params":{"threadId":"thread-clear"}})
        );
        let observed = if scenario == Scenario::WrongReadback {
            json!("")
        } else {
            Value::Null
        };
        send_json(
            &mut ws,
            json!({"jsonrpc":"2.0","id":4,"result":{"threadId":"thread-clear","goal":observed}}),
        );
        assert_no_more_requests(&mut ws);
    });

    let before = GoalObservation {
        profile: "profile-clear".into(),
        room: "room-clear".into(),
        thread: "thread-clear".into(),
        goal: Some("prior".into()),
    };
    let change = GoalChange::clear(before).unwrap();
    let socket = Socket::connect(Endpoint::dot_fixture(addr, "fixture-token"), None).unwrap();
    let result = Rpc::new(socket).change_goal(&change, &cancel);
    worker.join().unwrap();
    result
}

#[test]
fn real_clear_requires_exact_null_readback() {
    let observed = fixture(Scenario::Cleared).unwrap();
    assert_eq!(observed.profile, "profile-clear");
    assert_eq!(observed.room, "room-clear");
    assert_eq!(observed.thread, "thread-clear");
    assert!(observed.goal.is_none());
    assert!(matches!(
        fixture(Scenario::WrongReadback),
        Err(Error::Conflict)
    ));
}

#[test]
fn real_clear_stale_or_foreign_thread_never_mutates() {
    for scenario in [Scenario::Stale, Scenario::WrongThread] {
        assert!(matches!(fixture(scenario), Err(Error::Conflict)));
    }
}

#[test]
fn real_clear_cancel_and_uncertain_ack_never_retries() {
    assert!(matches!(
        fixture(Scenario::CancelBeforeClear),
        Err(Error::Cancelled)
    ));
    assert!(matches!(
        fixture(Scenario::LostAcknowledgement),
        Err(Error::Transport)
    ));
    assert!(matches!(
        fixture(Scenario::ForeignAcknowledgement),
        Err(Error::Conflict)
    ));
}

#[test]
fn clear_noop_and_null_vs_empty_are_distinct() {
    let null = GoalObservation {
        profile: "p".into(),
        room: "r".into(),
        thread: "t".into(),
        goal: None,
    };
    let empty = GoalObservation {
        goal: Some(String::new()),
        ..null.clone()
    };
    assert_ne!(null.fingerprint().unwrap(), empty.fingerprint().unwrap());
    assert!(matches!(GoalChange::clear(null), Err(Error::Conflict)));
    assert!(GoalChange::clear(empty).is_ok());
}

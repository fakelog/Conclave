//! Synthetic native MCP approval: only loopback initialize/list, never call.
use super::{Selection, View};
use conclave::{
    Snapshot, Store,
    mcp::{Server, Session},
};
use gpui_kit::{
    AppContext as _, Bounds, Entity, SharedString, WindowBounds, WindowOptions,
    component::{Theme, ThemeMode},
    px, size,
    test::TestWindowExt,
};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    rc::Rc,
    sync::Arc,
};

pub(super) fn fixture() -> (
    Server,
    Session,
    Vec<conclave::mcp::Tool>,
    Session,
    Vec<conclave::mcp::Tool>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let worker = std::thread::spawn(move || {
        for method in ["initialize", "notifications/initialized", "tools/list"]
            .into_iter()
            .cycle()
            .take(6)
        {
            let (mut socket, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(socket.try_clone().unwrap());
            let mut request = String::new();
            loop {
                let mut line = String::new();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" {
                    break;
                }
                request.push_str(&line);
            }
            assert!(request.starts_with("POST /mcp "));
            let len = request
                .lines()
                .find_map(|line| {
                    line.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .map(|n| n.trim().parse::<usize>().unwrap())
                })
                .unwrap();
            let mut body = vec![0; len];
            reader.read_exact(&mut body).unwrap();
            let v: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(v["method"], method);
            if method == "notifications/initialized" {
                write!(
                    socket,
                    "HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                )
                .unwrap();
                continue;
            }
            let result = if method == "initialize" {
                json!({"protocolVersion":"2025-03-26","capabilities":{"tools":{}},"serverInfo":{"name":"fixture","version":"1"}})
            } else {
                json!({"tools":[{"name":"echo","description":"fixture tool","inputSchema":{"type":"object"}}]})
            };
            let body = json!({"jsonrpc":"2.0","id":v["id"],"result":result}).to_string();
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nMcp-Session-Id: same-fixture-session\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
        }
    });
    let server = Server::new("Synthetic server", &format!("http://{addr}/mcp")).unwrap();
    let first = Session::connect(server.clone()).unwrap();
    let tools = first.list_tools().unwrap();
    let second = Session::connect(server.clone()).unwrap();
    let second_tools = second.list_tools().unwrap();
    worker.join().unwrap();
    assert_ne!(first.generation(), second.generation());
    (server, first, tools, second, second_tools)
}

#[test]
fn native_mcp_exact_review_stale_confirm_cancel_and_generation() {
    std::thread::Builder::new()
        .name("mcp-review-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise)
        .unwrap()
        .join()
        .unwrap();
}

fn exercise() {
    let (server, session, tools, replacement, replacement_tools) = fixture();
    let id = server.id;
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    data.mcp_servers.push(server);
    store.save(&data).unwrap();
    let bytes = std::fs::read(store.path()).unwrap();
    let cell = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = cell.clone();
    let mut cx = gpui_kit::HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(gpui_kit::assets::Assets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(gpui_kit::init);
    cx.update(|cx| Theme::change(ThemeMode::Light, None, cx));
    let opening = cx.update(move |cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Default::default(),
                    size: size(px(1440.), px(900.)),
                })),
                focus: false,
                show: false,
                ..Default::default()
            },
            cx,
            move |w, cx| {
                let v = cx.new(move |cx| View::new(store, data, w, cx));
                *capture.borrow_mut() = Some(v.clone());
                v
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|cx| cx.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("advanced-navigation", cx);
        w.click("mcp-workspace", cx);
        assert!(view.read(cx).selection == Selection::Mcp);
        view.update(cx, |v, cx| {
            v.mcp_sessions.insert(id, session);
            v.mcp_tools.insert(id, tools);
            cx.notify();
        });
        w.render_frame(cx);
        w.click(SharedString::from(format!("mcp-{id}")), cx);
        w.click("mcp-tool-echo", cx);
        w.click("mcp-prepare", cx);
        let first = view.read(cx).mcp_preview.as_ref().unwrap().id();
        assert_ne!(w.find("mcp-confirm").disabled(), Some(true));
        // Re-review identical content; old actions never consume the new one.
        w.click("mcp-prepare", cx);
        let second = view.read(cx).mcp_preview.as_ref().unwrap().id();
        assert_ne!(first, second);
        view.update(cx, |v, cx| {
            v.mcp_execute(first, w, cx);
            v.mcp_deny(first, w, cx);
            assert_eq!(v.mcp_preview.as_ref().unwrap().id(), second);
            assert!(v.busy.is_empty());
            v.mcp_args
                .update(cx, |i, cx| i.set_value(r#"{"x":1}"#, w, cx));
            // Even before observer/redraw, the exact changed input is rejected.
            v.mcp_execute(second, w, cx);
            assert!(v.busy.is_empty());
        });
        w.render_frame(cx);
        w.click("mcp-prepare", cx);
        let third = view.read(cx).mcp_preview.as_ref().unwrap().id();
        assert_ne!(second, third);
        view.update(cx, |v, cx| {
            // The server reuses its protocol session header, but the local
            // connection generation changed. No old confirmation can call it.
            v.mcp_sessions.insert(id, replacement);
            v.mcp_tools.insert(id, replacement_tools);
            v.mcp_execute(third, w, cx);
            assert!(v.busy.is_empty());
            assert_eq!(v.mcp_preview.as_ref().unwrap().id(), third);
            assert_eq!(std::fs::read(v.store.path()).unwrap(), bytes);
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(w.find("mcp-confirm").disabled(), Some(true));
        w.click("mcp-prepare", cx);
        let latest = view.read(cx).mcp_preview.as_ref().unwrap().id();
        assert_ne!(latest, third);
        view.update(cx, |v, cx| {
            v.mcp_deny(third, w, cx);
            assert_eq!(v.mcp_preview.as_ref().unwrap().id(), latest);
            assert!(v.busy.is_empty());
        });
        w.render_frame(cx);
        w.click("mcp-deny", cx);
        assert!(view.read(cx).mcp_preview.is_none());
        assert!(view.read(cx).busy.is_empty());
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), bytes);
    })
    .unwrap();
    cx.run_until_parked();
}

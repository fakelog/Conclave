use base64::{Engine as _, engine::general_purpose::STANDARD};
use conclave::{Account, Provider, Snapshot, Store};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    process::Command,
    thread,
    time::{Duration, Instant},
};
#[test]
fn explicit_image_hash_then_real_http_and_no_later_reupload() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let source = dir.path().join("private-name.png");
    image::RgbImage::from_pixel(2, 2, image::Rgb([1, 2, 3]))
        .save(&source)
        .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let a = Account::new(
        "fixture",
        Provider::OpenAiCompatible,
        &format!("http://{}/v1", listener.local_addr().unwrap()),
        "fixture",
    )
    .unwrap();
    let id = a.id.to_string();
    let mut state = Snapshot::default();
    state.add_account(a).unwrap();
    Store::new(path.clone())
        .lock()
        .unwrap()
        .save(&state)
        .unwrap();
    let cli = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_conclavectl"))
            .env("CONCLAVE_DATA_PATH", &path)
            .env("CONCLAVE_API_KEY", "fixture-key")
            .args(args)
            .output()
            .unwrap()
    };
    let root = dir.path().to_str().unwrap();
    let file = source.to_str().unwrap();
    let preview = cli(&["image-preview", root, file]);
    assert!(preview.status.success());
    let meta: conclave::attachment::ImageReceipt = serde_json::from_slice(&preview.stdout).unwrap();
    let rejected = cli(&["send-image", &id, root, file, "wrong", "inspect"]);
    assert!(!rejected.status.success());
    assert!(listener.accept().is_err());
    assert!(
        Store::new(path.clone())
            .lock()
            .unwrap()
            .load()
            .unwrap()
            .conversations
            .is_empty()
    );
    let expected = meta.clone();
    let worker = thread::spawn(move || {
        for first in [true, false] {
            let start = Instant::now();
            let mut socket = loop {
                match listener.accept() {
                    Ok((s, _)) => break s,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && start.elapsed() < Duration::from_secs(8) =>
                    {
                        thread::sleep(Duration::from_millis(10))
                    }
                    Err(e) => panic!("expected request: {e}"),
                }
            };
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(&mut socket);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert!(line.starts_with("POST /v1/chat/completions "));
            let mut len = 0;
            loop {
                line.clear();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                assert!(!line.is_empty());
                if let Some(raw) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    len = raw.trim().parse().unwrap();
                }
            }
            let mut bytes = vec![0; len];
            reader.read_exact(&mut bytes).unwrap();
            let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert!(!body.to_string().contains("private-name"));
            if first {
                assert_eq!(body["messages"][0]["content"][0]["text"], "inspect");
                let raw = body["messages"][0]["content"][1]["image_url"]["url"]
                    .as_str()
                    .unwrap()
                    .strip_prefix("data:image/png;base64,")
                    .unwrap();
                let png = STANDARD.decode(raw).unwrap();
                let actual: String = ring::digest::digest(&ring::digest::SHA256, &png)
                    .as_ref()
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect();
                assert_eq!(actual, expected.sha256);
            } else {
                assert!(!body.to_string().contains("data:image/"));
                assert!(
                    body["messages"][0]["content"]
                        .as_str()
                        .unwrap()
                        .contains("image pixels are not included")
                );
                assert_eq!(body["messages"][2]["content"], "later");
            }
            let reply = r#"{"choices":[{"message":{"content":"fixture answer"}}]}"#;
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",reply.len(),reply).unwrap();
        }
    });
    let sent = cli(&["send-image", &id, root, file, &meta.sha256, "inspect"]);
    assert!(
        sent.status.success(),
        "{}",
        String::from_utf8_lossy(&sent.stderr)
    );
    let next = cli(&["send", &id, "later"]);
    assert!(
        next.status.success(),
        "{}",
        String::from_utf8_lossy(&next.stderr)
    );
    worker.join().unwrap();
    let raw = std::fs::read_to_string(&path).unwrap();
    assert!(!raw.contains("data:image/") && !raw.contains("private-name"));
    let persisted = Store::new(path).lock().unwrap().load().unwrap();
    let messages = persisted.conversations.values().next().unwrap();
    assert_eq!(messages.messages[0].image.as_ref(), Some(&meta));
    assert_eq!(messages.messages.len(), 4);
}

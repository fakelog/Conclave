use super::*;
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    thread,
};

fn account() -> Account {
    let mut a = Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    a.remote_room = Some("room-fixture".into());
    a.remote_profile = Some("profile-fixture".into());
    a.dot_account_id = Some("workspace-fixture".into());
    a
}
fn draft(a: &Account, dir: &tempfile::TempDir) -> PreparedFiles {
    let root = crate::workspace::Scope::new(&[dir.path().to_owned()]).unwrap();
    let p = dir.path().join("private-original.txt");
    let q = dir.path().join("second-private.csv");
    std::fs::write(&p, b"fixture one").unwrap();
    std::fs::write(&q, b"a,b\n1,2\n").unwrap();
    PreparedFiles::open(
        &root,
        a,
        &[
            FileSelection {
                path: &p,
                name: "reviewed.txt",
                mime_type: "text/plain",
            },
            FileSelection {
                path: &q,
                name: "table.csv",
                mime_type: "text/csv",
            },
        ],
        true,
    )
    .unwrap()
}
fn message() -> Message {
    Message::new(Role::User, "review this".into(), None, Delivery::Sending).unwrap()
}
#[derive(Debug)]
struct Request {
    line: String,
    headers: String,
    body: Vec<u8>,
}
fn read(stream: &mut TcpStream) -> Request {
    stream
        .set_read_timeout(Some(Duration::from_secs(4)))
        .unwrap();
    let mut raw = Vec::new();
    while !raw.ends_with(b"\r\n\r\n") {
        let mut b = [0];
        stream.read_exact(&mut b).unwrap();
        raw.push(b[0]);
        assert!(raw.len() < 65536);
    }
    let header = String::from_utf8(raw).unwrap();
    let line = header.lines().next().unwrap().to_owned();
    let headers = header.to_ascii_lowercase();
    let n = headers
        .lines()
        .find_map(|line| {
            line.strip_prefix("content-length: ")
                .map(|s| s.parse::<usize>().unwrap())
        })
        .unwrap_or(0);
    let mut body = vec![0; n];
    stream.read_exact(&mut body).unwrap();
    Request {
        line,
        headers,
        body,
    }
}
fn response(s: &mut TcpStream, status: &str, val: Option<Value>) {
    let bytes = val.map(|v| v.to_string()).unwrap_or_default();
    write!(s,"HTTP/1.1 {status}\r\nContent-Length: {}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{}",bytes.len(),bytes).unwrap();
}
fn fixture(
    fail_finalize: bool,
    bad_ack: Option<&'static str>,
) -> (Url, thread::JoinHandle<Vec<Request>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let root = Url::parse(&format!("{origin}/backend-api")).unwrap();
    let join = thread::spawn(move || {
        let count = if fail_finalize { 3 } else { 7 };
        let mut requests = Vec::new();
        for i in 0..count {
            let (mut s, _) = listener.accept().unwrap();
            let req = read(&mut s);
            if i == 0 || i == 3 {
                let n = i / 3 + 1;
                response(
                    &mut s,
                    "200 OK",
                    Some(
                        json!({"file_id":format!("file-{n}"),"upload_url":format!("{origin}/storage-{n}?sig=mock-signature")}),
                    ),
                );
            } else if i == 1 || i == 4 {
                response(&mut s, "201 Created", None);
            } else if i == 2 || i == 5 {
                if fail_finalize {
                    response(&mut s, "500 Bad", None)
                } else {
                    response(&mut s, "204 No Content", None)
                }
            } else {
                let j: Value = serde_json::from_slice(&req.body).unwrap();
                let mut ack = json!({"id":"message-1","role":"user","room_id":"room-fixture","request_id":j["request_id"]});
                if let Some(bad) = bad_ack {
                    ack["idempotency_token"] = j["request_id"].clone();
                    if bad == "missing" {
                        ack.as_object_mut().unwrap().remove("request_id");
                    } else {
                        ack["request_id"] = json!(bad);
                    }
                }
                response(&mut s, "200 OK", Some(ack));
            }
            requests.push(req);
        }
        listener.set_nonblocking(true).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_millis(300);
        while std::time::Instant::now() < deadline {
            assert!(
                listener.accept().is_err(),
                "unexpected upload or message retry"
            );
            thread::sleep(Duration::from_millis(10));
        }
        requests
    });
    (root, join)
}
#[derive(Clone, Copy)]
enum RoomFixture {
    Success,
    StaleProfile,
    ForeignRoom,
    ForeignActor,
    BotActor,
    FirstHttp,
    CancelAfterFirst,
    SecondHttp,
    SecondForeignRoom,
    SecondDuplicate,
    FinalHttp,
    MissingFileId,
    MissingRequestEcho,
    WrongRequestEcho,
}
fn room_fixture(
    mode: RoomFixture,
    cancel: std::sync::Arc<AtomicBool>,
    caption: &'static str,
) -> (Url, thread::JoinHandle<Vec<Request>>) {
    room_fixture_expected(
        mode,
        cancel,
        caption,
        [
            ("reviewed.txt", "text/plain", b"fixture one".to_vec()),
            ("table.csv", "text/csv", b"a,b\n1,2\n".to_vec()),
        ],
    )
}
fn room_fixture_expected(
    mode: RoomFixture,
    cancel: std::sync::Arc<AtomicBool>,
    caption: &'static str,
    files: [(&'static str, &'static str, Vec<u8>); 2],
) -> (Url, thread::JoinHandle<Vec<Request>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let root = Url::parse(&format!(
        "http://{}/backend-api",
        listener.local_addr().unwrap()
    ))
    .unwrap();
    let worker = thread::spawn(move || {
        let count = match mode {
            RoomFixture::StaleProfile => 1,
            RoomFixture::ForeignRoom => 2,
            RoomFixture::FirstHttp | RoomFixture::MissingFileId | RoomFixture::CancelAfterFirst => {
                3
            }
            RoomFixture::SecondHttp
            | RoomFixture::SecondForeignRoom
            | RoomFixture::SecondDuplicate => 4,
            _ => 5,
        };
        let mut observed = Vec::new();
        for step in 0..count {
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            let mut socket = loop {
                match listener.accept() {
                    Ok((s, _)) => break s,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && std::time::Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(5))
                    }
                    Err(e) => panic!("room fixture {step}: {e}"),
                }
            };
            let req = read(&mut socket);
            assert!(
                req.headers
                    .contains("authorization: bearer fixture-room-token")
            );
            assert!(
                req.headers
                    .contains("chatgpt-account-id: workspace-fixture")
            );
            assert!(req.headers.contains("origin: https://chatgpt.com"));
            assert!(
                req.headers
                    .contains("x-openai-expected-account-id: workspace-fixture")
            );
            if step == 0 {
                assert_eq!(req.line, "GET /backend-api/tbo/profile-fixture HTTP/1.1");
                let mut proof = json!({"id":"profile-fixture","display_name":"Dot","messaging_room_id":"room-fixture","active_root_thread_id":"root-fixture","status":"active"});
                if matches!(mode, RoomFixture::StaleProfile) {
                    proof["messaging_room_id"] = json!("stale-room");
                }
                response(&mut socket, "200 OK", Some(proof));
                observed.push(req);
                continue;
            }
            if step == 1 {
                assert_eq!(
                    req.line,
                    "GET /backend-api/messaging/rooms/room-fixture HTTP/1.1"
                );
                let mut proof = json!({"type":"DM","app_source":"chatgpt:messaging","id":"room-fixture","aeon_id":"profile-fixture","members":[{"account_user_id":"fixture-dot","aeon_id":"profile-fixture"},{"account_user_id":"fixture-human"}]});
                if matches!(mode, RoomFixture::ForeignRoom) {
                    proof["aeon_id"] = json!("other-dot");
                }
                response(&mut socket, "200 OK", Some(proof));
                observed.push(req);
                continue;
            }
            let step = step - 2;
            if step < 2 {
                assert_eq!(
                    req.line,
                    "POST /backend-api/messaging/rooms/room-fixture/files HTTP/1.1"
                );
                assert!(
                    req.headers
                        .contains("content-type: multipart/form-data; boundary=")
                );
                let bytes = &req.body;
                let (name, mime, content) = &files[step];
                let header = String::from_utf8_lossy(bytes);
                assert!(header.contains(&format!("name=\"file\"; filename=\"{name}\"")));
                assert!(
                    header
                        .to_ascii_lowercase()
                        .contains(&format!("content-type: {mime}"))
                );
                let first_line = bytes.windows(2).position(|b| b == b"\r\n").unwrap();
                let body_at = bytes.windows(4).position(|b| b == b"\r\n\r\n").unwrap() + 4;
                let mut tail = b"\r\n".to_vec();
                tail.extend_from_slice(&bytes[..first_line]);
                tail.extend_from_slice(b"--\r\n");
                assert_eq!(
                    &bytes[body_at..bytes.len() - tail.len()],
                    content.as_slice()
                );
                assert_eq!(&bytes[bytes.len() - tail.len()..], tail.as_slice());
                assert!(
                    !header.contains("private-original")
                        && !header.contains("second-private")
                        && !header.contains("changed after review")
                );
                let failed = matches!(mode, RoomFixture::FirstHttp) && step == 0
                    || matches!(mode, RoomFixture::SecondHttp) && step == 1;
                if failed {
                    response(&mut socket, "500 Bad", None);
                } else {
                    let mut ack = if step == 0 {
                        json!({"id":"file-1","upload_url":"https://unused.invalid/never-request"})
                    } else {
                        json!({"id":"file-2","room_id":"room-fixture"})
                    };
                    match mode {
                        RoomFixture::MissingFileId => {
                            ack.as_object_mut().unwrap().remove("id");
                        }
                        RoomFixture::SecondForeignRoom if step == 1 => {
                            ack["room_id"] = json!("other-room")
                        }
                        RoomFixture::SecondDuplicate if step == 1 => ack["id"] = json!("file-1"),
                        _ => {}
                    }
                    if matches!(mode, RoomFixture::CancelAfterFirst) {
                        cancel.store(true, Ordering::Release);
                    }
                    response(&mut socket, "200 OK", Some(ack));
                }
            } else {
                assert_eq!(
                    req.line,
                    "POST /backend-api/messaging/rooms/room-fixture/messages HTTP/1.1"
                );
                let sent: Value = serde_json::from_slice(&req.body).unwrap();
                let rid = sent["request_id"].as_str().unwrap();
                assert_eq!(
                    sent,
                    json!({"content":{"text":caption,"attachments":[{"type":"file","file_id":"file-1"},{"type":"file","file_id":"file-2"}]},"request_id":rid,"idempotency_token":rid})
                );
                if matches!(mode, RoomFixture::FinalHttp) {
                    response(&mut socket, "503 Service Unavailable", None);
                    observed.push(req);
                    continue;
                }
                let mut ack = json!({"id":"room-message","room_id":"room-fixture","role":"user","request_id":rid,"account_user_id":"fixture-human"});
                if matches!(mode, RoomFixture::ForeignActor) {
                    ack["account_user_id"] = json!("foreign-human");
                }
                if matches!(mode, RoomFixture::BotActor) {
                    ack["account_user_id"] = json!("fixture-dot");
                }
                if matches!(mode, RoomFixture::WrongRequestEcho) {
                    ack["request_id"] = json!("other-request");
                }
                if matches!(mode, RoomFixture::MissingRequestEcho) {
                    ack.as_object_mut().unwrap().remove("request_id");
                    ack["idempotency_token"] = json!(rid);
                }
                response(&mut socket, "200 OK", Some(ack));
            }
            observed.push(req);
        }
        let deadline = std::time::Instant::now() + Duration::from_millis(300);
        while std::time::Instant::now() < deadline {
            assert!(
                listener.accept().is_err(),
                "unexpected fallback, retry or partial message"
            );
            thread::sleep(Duration::from_millis(10));
        }
        observed
    });
    (root, worker)
}
fn mixed_image() -> PreparedImage {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(3, 2, image::Rgb([13, 77, 123]))
        .write_to(&mut out, image::ImageFormat::Jpeg)
        .unwrap();
    PreparedImage::decode(out.get_ref()).unwrap()
}
fn mixed_setup() -> (tempfile::TempDir, Store, Snapshot, Account, Credentials) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut state = Snapshot::default();
    let a = account();
    state.add_account(a.clone()).unwrap();
    store.save(&state).unwrap();
    let mut credentials = Credentials::default();
    credentials.set(a.id, "fixture-room-token".into()).unwrap();
    (dir, store, state, a, credentials)
}
fn one_generic(a: &Account, dir: &tempfile::TempDir, name: &str, bytes: &[u8]) -> PreparedFiles {
    let p = dir.path().join("private-original.txt");
    std::fs::write(&p, bytes).unwrap();
    let root = crate::workspace::Scope::new(&[dir.path().to_owned()]).unwrap();
    PreparedFiles::open(
        &root,
        a,
        &[FileSelection {
            path: &p,
            name,
            mime_type: "text/plain",
        }],
        true,
    )
    .unwrap()
}
fn mixed_prepare(
    state: &Snapshot,
    credentials: &Credentials,
    a: &Account,
    dir: &tempfile::TempDir,
    caption: &str,
    image: PreparedImage,
) -> MixedPreparedFiles {
    MixedPreparedFiles::prepare(
        state,
        credentials,
        a.id,
        caption,
        vec![
            MixedAttachment::SanitizedImage {
                name: "screenshot.png".into(),
                image,
            },
            MixedAttachment::generic(one_generic(a, dir, "reviewed.txt", b"fixture one")),
        ],
        &BTreeSet::new(),
    )
    .unwrap()
}

#[test]
fn mixed_attachment_exact_sanitized_order_and_one_strict_message_no_fallback() {
    for mode in [
        RoomFixture::Success,
        RoomFixture::SecondDuplicate,
        RoomFixture::SecondHttp,
        RoomFixture::StaleProfile,
        RoomFixture::MissingRequestEcho,
    ] {
        let (dir, store, mut state, a, credentials) = mixed_setup();
        let image = mixed_image();
        let expected_png = image.png().to_vec();
        let prepared = mixed_prepare(
            &state,
            &credentials,
            &a,
            &dir,
            "mixed literal caption",
            image,
        );
        let receipts = prepared.receipts().to_vec();
        assert_eq!(receipts[0].mime_type, "image/png");
        assert_eq!(
            receipts[0].sanitized_image.as_ref().unwrap().sha256,
            hash(&expected_png)
        );
        assert!(receipts[1].sanitized_image.is_none());
        // Changing the original file after immutable local preparation has no
        // effect on the exact reviewed upload.
        std::fs::write(
            dir.path().join("private-original.txt"),
            b"changed after review",
        )
        .unwrap();
        let review = MixedBatchReview {
            caption: "mixed literal caption",
            receipts: &receipts,
            explicit_confirm: true,
            blocked: &BTreeSet::new(),
        };
        let claim = prepared
            .claim(&store, &mut state, &credentials, &review)
            .unwrap();
        let message = claim.message().clone();
        assert_eq!(state.messages(a.id).last(), Some(&message));
        let serialized = serde_json::to_string(&message).unwrap();
        assert!(!serialized.contains("private-original"));
        assert!(!serialized.contains("fixture-room-token"));
        assert!(!serialized.contains("upload_url"));
        let worker = claim
            .authorize(&state, &credentials, &BTreeSet::new())
            .unwrap();
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let (root, witness) = room_fixture_expected(
            mode,
            cancel.clone(),
            "mixed literal caption",
            [
                ("screenshot.png", "image/png", expected_png.clone()),
                ("reviewed.txt", "text/plain", b"fixture one".to_vec()),
            ],
        );
        let report = worker.send_fixture(&cancel, root);
        let requests = witness.join().unwrap();
        let successful = matches!(mode, RoomFixture::Success);
        let message_post = requests
            .iter()
            .any(|r| r.line.contains("/messages HTTP/1.1"));
        assert_eq!(
            message_post,
            successful || matches!(mode, RoomFixture::MissingRequestEcho)
        );
        assert_eq!(report.diagnostic().is_none(), successful);
        let result = store.finish_dot_file_report(&mut state, a.id, &message, report);
        assert_eq!(result.is_ok(), successful);
        assert_eq!(
            state.messages(a.id).last().unwrap().delivery,
            if successful {
                Delivery::Accepted
            } else {
                Delivery::Unknown
            }
        );
    }
}

#[test]
fn mixed_attachment_stale_scope_manifest_credential_and_raw_bypass_rejected() {
    let (dir, store, mut state, a, credentials) = mixed_setup();
    let original = std::fs::read(store.path()).unwrap();
    let make = || mixed_prepare(&state, &credentials, &a, &dir, "caption", mixed_image());
    let prepared = make();
    let receipts = prepared.receipts().to_vec();
    let mut bad = receipts.clone();
    bad.reverse();
    let empty = BTreeSet::new();
    let blocked = BTreeSet::from([a.id]);
    let review = MixedBatchReview {
        caption: "caption",
        receipts: &receipts,
        explicit_confirm: true,
        blocked: &empty,
    };
    assert!(prepared.matches_current(&state, &credentials, &review));
    assert!(!prepared.matches_current(
        &state,
        &credentials,
        &MixedBatchReview {
            caption: "new caption",
            ..review
        }
    ));
    assert!(!prepared.matches_current(
        &state,
        &credentials,
        &MixedBatchReview {
            receipts: &bad,
            ..review
        }
    ));
    assert!(!prepared.matches_current(
        &state,
        &credentials,
        &MixedBatchReview {
            blocked: &blocked,
            ..review
        }
    ));
    let mut changed = credentials.clone();
    changed.set(a.id, "fixture-replacement".into()).unwrap();
    assert!(!prepared.matches_current(&state, &changed, &review));
    // Typed sanitized metadata cannot be fabricated into the generic path.
    let png = mixed_image();
    let path = dir.path().join("hidden.png");
    std::fs::write(&path, png.png()).unwrap();
    let scope = crate::workspace::Scope::new(&[dir.path().to_owned()]).unwrap();
    for mime in ["image/png", "application/octet-stream"] {
        assert!(
            PreparedFiles::open(
                &scope,
                &a,
                &[FileSelection {
                    path: &path,
                    name: "hidden.png",
                    mime_type: mime
                }],
                true
            )
            .is_err()
        );
    }
    let mut forged = receipts[0].clone();
    forged.sanitized_image = None;
    assert!(forged.validate().is_err());
    forged.sanitized_image = receipts[0].sanitized_image.clone();
    forged.sha256 = "0".repeat(64);
    assert!(forged.validate().is_err());
    let mut changed_state = state.clone();
    changed_state.account_mut(a.id).unwrap().remote_room = Some("another-room".into());
    assert!(!prepared.matches_current(&changed_state, &credentials, &review));
    let mut grouped = state.clone();
    grouped
        .create_owned_room("Group", vec![a.id], crate::RoomMode::Manual)
        .unwrap();
    assert!(!prepared.matches_current(&grouped, &credentials, &review));
    assert!(
        prepared
            .claim(
                &store,
                &mut state,
                &credentials,
                &MixedBatchReview {
                    explicit_confirm: false,
                    ..review
                }
            )
            .is_err()
    );
    assert_eq!(std::fs::read(store.path()).unwrap(), original);

    let prepared = mixed_prepare(&state, &credentials, &a, &dir, "caption", mixed_image());
    let receipts = prepared.receipts().to_vec();
    let claim = prepared
        .claim(
            &store,
            &mut state,
            &credentials,
            &MixedBatchReview {
                receipts: &receipts,
                ..review
            },
        )
        .unwrap();
    let original_claim = claim.message().clone();
    assert!(claim.authorize(&state, &changed, &BTreeSet::new()).is_err());
    assert_eq!(state.messages(a.id).last(), Some(&original_claim));
    // No authorization or network occurred; settle original one-shot
    // journal as Unknown rather than silently falling back.
    assert!(
        store
            .finish_dot_file_message(&mut state, a.id, &original_claim, Err(Error::Conflict))
            .is_err()
    );
    assert_eq!(
        state.messages(a.id).last().unwrap().delivery,
        Delivery::Unknown
    );
}

#[test]
fn mixed_attachment_total_caps_and_legacy_generic_receipt_serialization() {
    let (dir, _store, state, a, credentials) = mixed_setup();
    let generic = one_generic(&a, &dir, "fixture.txt", b"abc");
    let receipt = generic.receipts()[0].clone();
    assert_eq!(
        serde_json::to_value(&receipt).unwrap(),
        json!({"name":"fixture.txt","mime_type":"text/plain","bytes":3,"sha256":hash(b"abc")})
    );
    let old_json = serde_json::to_string(&receipt).unwrap();
    assert_eq!(
        serde_json::from_str::<FileReceipt>(&old_json).unwrap(),
        receipt
    );
    let blocked = BTreeSet::new();
    assert!(
        MixedPreparedFiles::prepare(
            &state,
            &credentials,
            a.id,
            "",
            vec![MixedAttachment::generic(generic)],
            &blocked
        )
        .is_err()
    );
    let duplicates = vec![
        MixedAttachment::SanitizedImage {
            name: "same.png".into(),
            image: mixed_image(),
        },
        MixedAttachment::SanitizedImage {
            name: "same.png".into(),
            image: mixed_image(),
        },
    ];
    assert!(
        MixedPreparedFiles::prepare(&state, &credentials, a.id, "", duplicates, &blocked).is_err()
    );
    let too_many = (0..=MAX_FILES)
        .map(|i| MixedAttachment::SanitizedImage {
            name: format!("image-{i}.png"),
            image: mixed_image(),
        })
        .collect();
    assert!(matches!(
        MixedPreparedFiles::prepare(&state, &credentials, a.id, "", too_many, &blocked),
        Err(Error::Limit)
    ));
    let bytes = vec![b'x'; MAX_FILE_BYTES as usize];
    let first = one_generic(&a, &dir, "first.txt", &bytes);
    let second = one_generic(&a, &dir, "second.txt", &bytes);
    let parts = vec![
        MixedAttachment::generic(first),
        MixedAttachment::generic(second),
        MixedAttachment::SanitizedImage {
            name: "image.png".into(),
            image: mixed_image(),
        },
    ];
    assert!(matches!(
        MixedPreparedFiles::prepare(&state, &credentials, a.id, "", parts, &blocked),
        Err(Error::Limit)
    ));
    assert!(
        MixedPreparedFiles::prepare(
            &state,
            &credentials,
            a.id,
            "",
            vec![MixedAttachment::SanitizedImage {
                name: "wrong.jpeg".into(),
                image: mixed_image()
            }],
            &blocked
        )
        .is_err()
    );
}

#[test]
fn picker_exact_paths_multiple_folders_no_scope_widening() {
    let a = account();
    let one = tempfile::tempdir().unwrap();
    let two = tempfile::tempdir().unwrap();
    let p = one.path().join("a.txt");
    let q = two.path().join("b.csv");
    let hidden = two.path().join("not-selected.txt");
    std::fs::write(&p, b"one").unwrap();
    std::fs::write(&q, b"two").unwrap();
    std::fs::write(&hidden, b"private elsewhere").unwrap();
    let paths = vec![p.clone(), q.clone()];
    let selection = [
        FileSelection {
            path: &p,
            name: "chosen-a.txt",
            mime_type: "text/plain",
        },
        FileSelection {
            path: &q,
            name: "chosen-b.csv",
            mime_type: "text/csv",
        },
    ];
    assert!(PreparedFiles::open_picker_selection(&a, &selection, &paths, false).is_err());
    let reviewed = PreparedFiles::open_picker_selection(&a, &selection, &paths, true).unwrap();
    assert_eq!(reviewed.receipts().len(), 2);
    assert_eq!(reviewed.receipts()[0].sha256, hash(b"one"));
    assert_eq!(reviewed.receipts()[1].sha256, hash(b"two"));
    let swapped = [
        FileSelection {
            path: &q,
            name: "changed-b.csv",
            mime_type: "text/csv",
        },
        FileSelection {
            path: &p,
            name: "changed-a.txt",
            mime_type: "text/plain",
        },
    ];
    assert!(PreparedFiles::open_picker_selection(&a, &swapped, &paths, true).is_err());
    let changed = [
        FileSelection {
            path: &p,
            name: "changed-a.txt",
            mime_type: "text/plain",
        },
        FileSelection {
            path: &hidden,
            name: "changed-hidden.txt",
            mime_type: "text/plain",
        },
    ];
    assert!(PreparedFiles::open_picker_selection(&a, &changed, &paths, true).is_err());
    #[cfg(target_os = "linux")]
    {
        let link = one.path().join("link.txt");
        std::os::unix::fs::symlink(&hidden, &link).unwrap();
        let chosen = [link.clone()];
        let link_selection = [FileSelection {
            path: &link,
            name: "link.txt",
            mime_type: "text/plain",
        }];
        assert!(PreparedFiles::open_picker_selection(&a, &link_selection, &chosen, true).is_err());
    }
}
#[test]
fn room_multipart_exact_reviewed_bytes_and_one_message() {
    for caption in ["review this", "", " \t\n"] {
        let a = account();
        let dir = tempfile::tempdir().unwrap();
        let p = draft(&a, &dir);
        let receipts = p.receipts().to_vec();
        std::fs::write(
            dir.path().join("private-original.txt"),
            b"changed after review",
        )
        .unwrap();
        let journal = crate::DotFileJournal::new(&a, caption, &receipts).unwrap();
        let m = Message::new_dot_file(&a, caption.to_owned(), journal).unwrap();
        let mut state = crate::Snapshot::default();
        state.add_account(a.clone()).unwrap();
        let store = crate::Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store
            .claim_dot_file_message(&mut state, a.id, m.clone())
            .unwrap();
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let (root, worker) = room_fixture(RoomFixture::Success, cancel.clone(), caption);
        let result = p.approve(&a, &m, &receipts, true).unwrap().send_room_inner(
            &a,
            &m,
            Some("fixture-room-token"),
            &cancel,
            root,
        );
        assert!(
            matches!(&result,Ok(SendOutcome::Accepted{remote_id:Some(id)}) if id=="room-message")
        );
        store
            .finish_dot_file_message(&mut state, a.id, &m, result)
            .unwrap();
        assert_eq!(state.messages(a.id)[0].delivery, Delivery::Accepted);
        let restored = store.load().unwrap();
        assert_eq!(restored.messages(a.id)[0].text, caption);
        assert_eq!(
            restored.messages(a.id)[0].dot_file_upload,
            m.dot_file_upload
        );
        let requests = worker.join().unwrap();
        let sent: Value = serde_json::from_slice(&requests[4].body).unwrap();
        assert_eq!(sent["request_id"], m.id.to_string());
        assert_eq!(requests.len(), 5);
    }
}
#[test]
fn room_partial_uploads_and_uncorrelated_receipts_are_unknown_no_fallback() {
    for (mode, count) in [
        (RoomFixture::StaleProfile, 1),
        (RoomFixture::ForeignRoom, 2),
        (RoomFixture::FirstHttp, 3),
        (RoomFixture::CancelAfterFirst, 3),
        (RoomFixture::MissingFileId, 3),
        (RoomFixture::SecondHttp, 4),
        (RoomFixture::SecondForeignRoom, 4),
        (RoomFixture::SecondDuplicate, 4),
        (RoomFixture::FinalHttp, 5),
        (RoomFixture::MissingRequestEcho, 5),
        (RoomFixture::WrongRequestEcho, 5),
        (RoomFixture::ForeignActor, 5),
        (RoomFixture::BotActor, 5),
    ] {
        let a = account();
        let dir = tempfile::tempdir().unwrap();
        let p = draft(&a, &dir);
        let receipts = p.receipts().to_vec();
        let mut m = message();
        m.dot_file_upload = Some(crate::DotFileJournal::new(&a, &m.text, &receipts).unwrap());
        let mut state = crate::Snapshot::default();
        state.add_account(a.clone()).unwrap();
        let store = crate::Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store
            .claim_dot_file_message(&mut state, a.id, m.clone())
            .unwrap();
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let (root, worker) = room_fixture(mode, cancel.clone(), "review this");
        let report = p
            .approve(&a, &m, &receipts, true)
            .unwrap()
            .send_room_inner_report(&a, &m, Some("fixture-room-token"), &cancel, root);
        let diagnostic = *report.diagnostic().unwrap();
        let (phase, confirmed) = match mode {
            RoomFixture::StaleProfile | RoomFixture::ForeignRoom => (FileSendPhase::Preflight, 0),
            RoomFixture::FirstHttp | RoomFixture::MissingFileId => (FileSendPhase::Multipart, 0),
            RoomFixture::CancelAfterFirst
            | RoomFixture::SecondHttp
            | RoomFixture::SecondForeignRoom
            | RoomFixture::SecondDuplicate => (FileSendPhase::Multipart, 1),
            RoomFixture::FinalHttp => (FileSendPhase::MessagePost, 2),
            _ => (FileSendPhase::MessageReceipt, 2),
        };
        assert_eq!(
            (
                diagnostic.phase,
                diagnostic.confirmed_uploads,
                diagnostic.total_files
            ),
            (phase, confirmed, 2)
        );
        assert_eq!(diagnostic.message_may_have_been_attempted(), count == 5);
        if matches!(mode, RoomFixture::CancelAfterFirst) {
            assert_eq!(diagnostic.cause, FileFailureCause::Cancelled);
        }
        if matches!(mode, RoomFixture::FinalHttp) {
            assert_eq!(diagnostic.cause, FileFailureCause::Http(503));
        }
        let text = format!(
            "{} {}",
            diagnostic.label(),
            serde_json::to_string(&diagnostic).unwrap()
        );
        for forbidden in [
            "fixture-room-token",
            "workspace-fixture",
            "profile-fixture",
            "room-fixture",
            "reviewed.txt",
            "review this",
            "private-original",
            "https://",
            "file-1",
        ] {
            assert!(!text.contains(forbidden), "{forbidden} was exposed");
        }
        assert!(
            store
                .finish_dot_file_report(&mut state, a.id, &m, report)
                .is_err()
        );
        let restored = store.load().unwrap();
        let row = &restored.messages(a.id)[0];
        assert_eq!(row.delivery, Delivery::Unknown);
        assert!(row.remote_id.is_none());
        assert_eq!(
            row.dot_file_upload.as_ref().unwrap().last_failure,
            Some(diagnostic)
        );
        assert_eq!(
            restored.dot_outbox(a.id, 0, 10, false).unwrap().records[0]
                .files
                .as_ref()
                .unwrap()
                .last_failure,
            Some(diagnostic)
        );
        let mut invalid = restored;
        invalid.conversations.get_mut(&a.id).unwrap().messages[0]
            .dot_file_upload
            .as_mut()
            .unwrap()
            .last_failure
            .as_mut()
            .unwrap()
            .total_files = 3;
        assert!(invalid.validate().is_err());
        assert_eq!(worker.join().unwrap().len(), count);
    }
}
#[test]
fn file_only_message_requires_valid_nonempty_exact_journal() {
    let a = account();
    let dir = tempfile::tempdir().unwrap();
    let p = draft(&a, &dir);
    let receipts = p.receipts().to_vec();
    let empty = crate::DotFileJournal::new(&a, "", &receipts).unwrap();
    let whitespace = crate::DotFileJournal::new(&a, " ", &receipts).unwrap();
    assert_ne!(empty.approval_sha256, whitespace.approval_sha256);
    assert!(crate::DotFileJournal::new(&a, "", &[]).is_err());
    assert!(Message::new(Role::User, String::new(), None, Delivery::Sending).is_err());
    assert!(Message::new(Role::User, " ".into(), None, Delivery::Sending).is_err());
    assert!(Message::new_dot_file(&a, " ".into(), empty.clone()).is_err());
    let row = Message::new_dot_file(&a, String::new(), empty.clone()).unwrap();
    let mut state = crate::Snapshot::default();
    state.add_account(a.clone()).unwrap();
    let store = crate::Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    store
        .claim_dot_file_message(&mut state, a.id, row.clone())
        .unwrap();
    assert_eq!(store.load().unwrap().messages(a.id)[0].text, "");
    assert_eq!(
        store.load().unwrap().messages(a.id)[0].delivery,
        Delivery::Unknown
    );
    let mut bad = state.clone();
    bad.conversations.get_mut(&a.id).unwrap().messages[0].dot_file_upload = None;
    assert!(bad.validate().is_err());
    let mut bad = state.clone();
    bad.conversations.get_mut(&a.id).unwrap().messages[0].text = "unexpected caption".into();
    assert!(bad.validate().is_err());
    let mut bad = state.clone();
    bad.conversations.get_mut(&a.id).unwrap().messages[0]
        .dot_file_upload
        .as_mut()
        .unwrap()
        .files
        .clear();
    assert!(bad.validate().is_err());
}
#[test]
fn room_upload_stale_target_and_cancel_before_io() {
    let a = account();
    let dir = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let root = Url::parse(&format!(
        "http://{}/backend-api",
        listener.local_addr().unwrap()
    ))
    .unwrap();
    for stale in [false, true] {
        let p = draft(&a, &dir);
        let receipts = p.receipts().to_vec();
        let mut m = message();
        m.dot_file_upload = Some(crate::DotFileJournal::new(&a, &m.text, &receipts).unwrap());
        let approved = p.approve(&a, &m, &receipts, true).unwrap();
        let mut target = a.clone();
        if stale {
            target.remote_room = Some("changed-room".into());
        }
        let result = approved.send_room_inner(
            &target,
            &m,
            Some("fixture-room-token"),
            &AtomicBool::new(!stale),
            root.clone(),
        );
        if stale {
            assert!(matches!(result, Err(Error::Conflict)));
        } else {
            assert!(matches!(result, Err(Error::Cancelled)));
        }
        assert!(listener.accept().is_err());
    }
    for invalid in [
        json!({"id":"x","room_id":"other"}),
        json!({"file_id":"x"}),
        json!({"id":"x","file_id":"other"}),
        json!({"id":"../invalid"}),
        json!({"id":null}),
    ] {
        assert!(room_file_id(&invalid, "room-fixture").is_err());
    }
}
#[test]
fn exact_multi_file_protocol_over_localhost() {
    let a = account();
    let dir = tempfile::tempdir().unwrap();
    let p = draft(&a, &dir);
    let receipts = p.receipts().to_vec();
    // Ensure original file cannot be reread after review, even when changed.
    std::fs::write(
        dir.path().join("private-original.txt"),
        b"changed after review",
    )
    .unwrap();
    let mut m = message();
    m.dot_file_upload = Some(crate::DotFileJournal::new(&a, &m.text, &receipts).unwrap());
    let approved = p.approve(&a, &m, &receipts, true).unwrap();
    let (root, join) = fixture(false, None);
    let result = approved
        .send_inner(
            &a,
            &m,
            Some("test-bearer-fixture"),
            &AtomicBool::new(false),
            root.clone(),
            StoragePolicy::Fixture(root),
        )
        .unwrap();
    assert!(matches!(result,SendOutcome::Accepted{remote_id:Some(id)} if id=="message-1"));
    let requests = join.join().unwrap();
    for (offset, (name, mime, bytes)) in [
        ("reviewed.txt", "text/plain", b"fixture one".as_slice()),
        ("table.csv", "text/csv", b"a,b\n1,2\n".as_slice()),
    ]
    .into_iter()
    .enumerate()
    {
        let i = offset * 3;
        assert_eq!(requests[i].line, "POST /backend-api/files HTTP/1.1");
        let init: Value = serde_json::from_slice(&requests[i].body).unwrap();
        assert_eq!(
            init,
            json!({"file_name":name,"file_size":bytes.len(),"use_case":"my_files","timezone_offset_min":0})
        );
        let put = &requests[i + 1];
        assert_eq!(
            put.line,
            format!("PUT /storage-{}?sig=mock-signature HTTP/1.1", offset + 1)
        );
        assert_eq!(put.body, bytes);
        assert!(put.headers.contains(&format!("content-type: {mime}")));
        assert!(put.headers.contains("x-ms-blob-type: blockblob"));
        for header in [
            "authorization:",
            "chatgpt-account-id:",
            "x-openai-expected-account-id:",
            "cookie:",
            "referer:",
            "origin:",
        ] {
            assert!(!put.headers.contains(header));
        }
        assert_eq!(
            requests[i + 2].line,
            format!(
                "POST /backend-api/files/file-{}/uploaded HTTP/1.1",
                offset + 1
            )
        );
    }
    for i in [0, 2, 3, 5, 6] {
        assert!(
            requests[i]
                .headers
                .contains("authorization: bearer test-bearer-fixture")
        );
        assert!(
            requests[i]
                .headers
                .contains("chatgpt-account-id: workspace-fixture")
        );
        assert!(
            requests[i]
                .headers
                .contains("x-openai-expected-account-id: workspace-fixture")
        );
    }
    let sent = &requests[6];
    assert_eq!(
        sent.line,
        "POST /backend-api/messaging/rooms/room-fixture/messages HTTP/1.1"
    );
    let body: Value = serde_json::from_slice(&sent.body).unwrap();
    assert_eq!(body["request_id"], m.id.to_string());
    assert_eq!(body["idempotency_token"], m.id.to_string());
    assert_eq!(body["content"]["text"], m.text);
    let attachments = body["content"]["attachments"].as_array().unwrap();
    assert_eq!(attachments.len(), 2);
    assert_ne!(
        attachments[0]["attachment_id"],
        attachments[1]["attachment_id"]
    );
    for (i, item) in attachments.iter().enumerate() {
        let id = format!("file-{}", i + 1);
        assert_eq!(item["type"], "file");
        assert_eq!(item["file_id"], id);
        assert_eq!(item["file"]["id"], id);
        assert_eq!(item["file"]["name"], receipts[i].name);
        assert_eq!(item["file"]["size"], receipts[i].bytes);
        assert_eq!(item["file"]["mime_type"], receipts[i].mime_type);
    }
    assert!(!body.to_string().contains("private-original"));
}
#[test]
fn file_ack_without_exact_request_echo_is_unknown_and_never_retried() {
    for bad in ["missing", "wrong-request"] {
        let a = account();
        let dir = tempfile::tempdir().unwrap();
        let p = draft(&a, &dir);
        let receipts = p.receipts().to_vec();
        let mut m = message();
        m.dot_file_upload = Some(crate::DotFileJournal::new(&a, &m.text, &receipts).unwrap());
        let mut state = crate::Snapshot::default();
        state.add_account(a.clone()).unwrap();
        let store = crate::Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store
            .claim_dot_file_message(&mut state, a.id, m.clone())
            .unwrap();
        let (root, join) = fixture(false, Some(bad));
        let result = p.approve(&a, &m, &receipts, true).unwrap().send_inner(
            &a,
            &m,
            Some("synthetic-fixture"),
            &AtomicBool::new(false),
            root.clone(),
            StoragePolicy::Fixture(root),
        );
        assert!(matches!(result, Err(Error::Protocol)));
        assert!(matches!(
            store.finish_dot_file_message(&mut state, a.id, &m, result),
            Err(Error::Protocol)
        ));
        let row = state.messages(a.id).last().unwrap();
        assert_eq!(row.delivery, Delivery::Unknown);
        assert!(row.remote_id.is_none());
        let requests = join.join().unwrap();
        assert_eq!(requests.len(), 7);
        let request: Value = serde_json::from_slice(&requests[6].body).unwrap();
        assert_eq!(request["request_id"], m.id.to_string());
    }
}
#[test]
fn finalization_failure_does_not_send_partial_batch() {
    let a = account();
    let dir = tempfile::tempdir().unwrap();
    let p = draft(&a, &dir);
    let r = p.receipts().to_vec();
    let mut m = message();
    m.dot_file_upload = Some(crate::DotFileJournal::new(&a, &m.text, &r).unwrap());
    let (root, join) = fixture(true, None);
    assert!(matches!(
        p.approve(&a, &m, &r, true).unwrap().send_inner(
            &a,
            &m,
            Some("fixture"),
            &AtomicBool::new(false),
            root.clone(),
            StoragePolicy::Fixture(root)
        ),
        Err(Error::Http(500))
    ));
    assert_eq!(join.join().unwrap().len(), 3);
}
#[test]
fn no_unreviewed_files_or_changed_target_can_send() {
    let a = account();
    let dir = tempfile::tempdir().unwrap();
    let p = draft(&a, &dir);
    let mut r = p.receipts().to_vec();
    let mut m = message();
    m.dot_file_upload = Some(crate::DotFileJournal::new(&a, &m.text, &r).unwrap());
    r[0].sha256 = "0".repeat(64);
    assert!(p.approve(&a, &m, &r, true).is_err());
    let p = draft(&a, &dir);
    let r = p.receipts().to_vec();
    let mut changed = a.clone();
    changed.remote_room = Some("other-room".into());
    assert!(p.approve(&changed, &m, &r, true).is_err());
    let p = draft(&a, &dir);
    let r = p.receipts().to_vec();
    let approved = p.approve(&a, &m, &r, true).unwrap();
    let mut different = m.clone();
    different.text = "different text".into();
    assert!(matches!(
        approved.send(&a, &different, Some("fixture"), &AtomicBool::new(false)),
        Err(Error::Conflict)
    ));
    let root = crate::workspace::Scope::new(&[dir.path().to_owned()]).unwrap();
    let path = dir.path().join("private-original.txt");
    let file = FileSelection {
        path: &path,
        name: "safe.txt",
        mime_type: "text/plain",
    };
    assert!(PreparedFiles::open(&root, &a, &[file], false).is_err());
    let file = FileSelection {
        path: &path,
        name: "../path",
        mime_type: "text/plain",
    };
    assert!(PreparedFiles::open(&root, &a, &[file], true).is_err());
}
#[test]
fn strict_signed_storage_destinations() {
    for good in [
        "https://files.oaiusercontent.com/upload?sig=x",
        "https://sdmnt-example.oaiusercontent.com/a?sig=x",
        "https://store.blob.core.windows.net/a?sig=x",
    ] {
        assert!(
            signed_url(good, &StoragePolicy::Production).is_ok(),
            "{good}"
        );
    }
    for bad in [
        "http://files.oaiusercontent.com/upload?sig=x",
        "https://files.oaiusercontent.com.evil.invalid/a?sig=x",
        "https://files.oaiusercontent.com:444/a?sig=x",
        "https://foo@files.oaiusercontent.com/a?sig=x",
        "https://files.oaiusercontent.com/a?sig=x#fragment",
        "https://files.oaiusercontent.com/a",
        "https://127.0.0.1/a?sig=x",
        "https://a.b.blob.core.windows.net/a?sig=x",
        "https://cdn.oaiusercontent.com/a?sig=x",
    ] {
        assert!(
            signed_url(bad, &StoragePolicy::Production).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn file_diagnostic_is_bound_to_exact_claim_and_legacy_unknown_remains_unspecified() {
    let a = account();
    let dir = tempfile::tempdir().unwrap();
    let p = draft(&a, &dir);
    let files = p.receipts().to_vec();
    let journal = crate::DotFileJournal::new(&a, "same caption", &files).unwrap();
    let first = Message::new_dot_file(&a, "same caption".into(), journal.clone()).unwrap();
    let second = Message::new_dot_file(&a, "same caption".into(), journal.clone()).unwrap();
    assert_ne!(first.id, second.id);
    let mut state = crate::Snapshot::default();
    state.add_account(a.clone()).unwrap();
    let store = crate::Store::new(dir.path().join("state.json"))
        .lock()
        .unwrap();
    store
        .claim_dot_file_message(&mut state, a.id, second.clone())
        .unwrap();
    let report = p.approve(&a, &first, &files, true).unwrap().send_report(
        &a,
        &first,
        None,
        &AtomicBool::new(false),
    );
    assert_eq!(
        report.diagnostic().unwrap().cause,
        FileFailureCause::MissingCredential
    );
    assert!(matches!(
        store.finish_dot_file_report(&mut state, a.id, &second, report),
        Err(Error::Conflict)
    ));
    assert_eq!(state.messages(a.id), std::slice::from_ref(&second));
    // Legacy callers and interrupted recovery carry NO fabricated phase.
    assert!(
        store
            .finish_dot_file_message(&mut state, a.id, &second, Err(Error::Transport))
            .is_err()
    );
    let loaded = store.load().unwrap();
    let row = &loaded.messages(a.id)[0];
    assert_eq!(row.delivery, Delivery::Unknown);
    assert!(row.dot_file_upload.as_ref().unwrap().last_failure.is_none());
    assert!(
        serde_json::to_value(row.dot_file_upload.as_ref().unwrap())
            .unwrap()
            .get("last_failure")
            .is_none()
    );
}

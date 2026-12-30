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
    PostUploadStaleProfile,
    PostUploadForeignRoom,
    PostUploadHumanChanged,
    PostUploadDotChanged,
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
            RoomFixture::PostUploadStaleProfile => 5,
            RoomFixture::PostUploadForeignRoom
            | RoomFixture::PostUploadHumanChanged
            | RoomFixture::PostUploadDotChanged => 6,
            _ => 7,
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
            if step == 0 || step == 4 {
                assert_eq!(req.line, "GET /backend-api/tbo/profile-fixture HTTP/1.1");
                let mut proof = json!({"id":"profile-fixture","display_name":"Dot","messaging_room_id":"room-fixture","active_root_thread_id":"root-fixture","status":"active"});
                if (step == 0 && matches!(mode, RoomFixture::StaleProfile))
                    || (step == 4 && matches!(mode, RoomFixture::PostUploadStaleProfile))
                {
                    proof["messaging_room_id"] = json!("stale-room");
                }
                response(&mut socket, "200 OK", Some(proof));
                observed.push(req);
                continue;
            }
            if step == 1 || step == 5 {
                assert_eq!(
                    req.line,
                    "GET /backend-api/messaging/rooms/room-fixture HTTP/1.1"
                );
                let mut proof = json!({"type":"DM","app_source":"chatgpt:messaging","id":"room-fixture","aeon_id":"profile-fixture","members":[{"account_user_id":"fixture-dot","aeon_id":"profile-fixture"},{"account_user_id":"fixture-human"}]});
                if (step == 1 && matches!(mode, RoomFixture::ForeignRoom))
                    || (step == 5 && matches!(mode, RoomFixture::PostUploadForeignRoom))
                {
                    proof["aeon_id"] = json!("other-dot");
                }
                if step == 5 && matches!(mode, RoomFixture::PostUploadHumanChanged) {
                    proof["members"][1]["account_user_id"] = json!("different-human");
                }
                if step == 5 && matches!(mode, RoomFixture::PostUploadDotChanged) {
                    proof["members"][0]["account_user_id"] = json!("different-dot-member");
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
        RoomFixture::PostUploadHumanChanged,
        RoomFixture::PostUploadDotChanged,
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
        if matches!(
            mode,
            RoomFixture::PostUploadHumanChanged | RoomFixture::PostUploadDotChanged
        ) {
            let diagnostic = report.diagnostic().unwrap();
            assert_eq!(diagnostic.phase, FileSendPhase::BeforeMessage);
            assert_eq!(diagnostic.confirmed_uploads, 2);
            assert_eq!(diagnostic.cause, FileFailureCause::Conflict);
            assert!(!diagnostic.message_may_have_been_attempted());
            assert_eq!(requests.len(), 6);
        }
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
        let sent: Value = serde_json::from_slice(&requests[6].body).unwrap();
        assert_eq!(sent["request_id"], m.id.to_string());
        assert_eq!(requests.len(), 7);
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
        (RoomFixture::PostUploadStaleProfile, 5),
        (RoomFixture::PostUploadForeignRoom, 6),
        (RoomFixture::PostUploadHumanChanged, 6),
        (RoomFixture::PostUploadDotChanged, 6),
        (RoomFixture::FinalHttp, 7),
        (RoomFixture::MissingRequestEcho, 7),
        (RoomFixture::WrongRequestEcho, 7),
        (RoomFixture::ForeignActor, 7),
        (RoomFixture::BotActor, 7),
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
            RoomFixture::PostUploadStaleProfile
            | RoomFixture::PostUploadForeignRoom
            | RoomFixture::PostUploadHumanChanged
            | RoomFixture::PostUploadDotChanged => (FileSendPhase::BeforeMessage, 2),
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
        assert_eq!(diagnostic.message_may_have_been_attempted(), count == 7);
        if matches!(
            mode,
            RoomFixture::PostUploadStaleProfile
                | RoomFixture::PostUploadForeignRoom
                | RoomFixture::PostUploadHumanChanged
                | RoomFixture::PostUploadDotChanged
        ) {
            assert_eq!(diagnostic.cause, FileFailureCause::Conflict);
            assert!(
                diagnostic
                    .label()
                    .contains("Final message POST was not attempted by this client.")
            );
            assert!(diagnostic.label().contains("uploaded files may remain."));
        }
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
        let requests = worker.join().unwrap();
        assert_eq!(requests.len(), count);
        assert_eq!(
            requests
                .iter()
                .filter(|request| request.line.starts_with("POST ")
                    && request.line.contains("/messages HTTP/1.1"))
                .count(),
            usize::from(count == 7)
        );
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

#[derive(Clone, Copy)]
enum ReplyFilesFixture {
    Success,
    ChangedBeforeUpload,
    DeletedBeforeUpload,
    AliasBeforeUpload,
    PartialUpload,
    ChangedAfterUpload,
    ChangedMembersAfterUpload,
    ChangedDefaultScopeAfterUpload,
    MissingDefaultScopeAfterUpload,
    DefaultStableScope,
    MissingReplyEcho,
    WrongReplyEcho,
    SelfReplyRoot,
    MalformedReplyRoot,
    ExtraReplyField,
    WrongRequestEcho,
}
fn reply_files_fixture(
    mode: ReplyFilesFixture,
    caption: &'static str,
    request: Id,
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
            ReplyFilesFixture::ChangedBeforeUpload
            | ReplyFilesFixture::DeletedBeforeUpload
            | ReplyFilesFixture::AliasBeforeUpload => 3,
            ReplyFilesFixture::PartialUpload => 5,
            ReplyFilesFixture::ChangedMembersAfterUpload => 7,
            ReplyFilesFixture::ChangedAfterUpload
            | ReplyFilesFixture::ChangedDefaultScopeAfterUpload
            | ReplyFilesFixture::MissingDefaultScopeAfterUpload => 8,
            _ => 9,
        };
        let mut witnessed = Vec::new();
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
                    Err(e) => panic!("reply files fixture {step}: {e}"),
                }
            };
            let req = read(&mut socket);
            assert!(
                req.headers
                    .contains("authorization: bearer fixture-room-token")
            );
            let default_scope = matches!(
                mode,
                ReplyFilesFixture::ChangedDefaultScopeAfterUpload
                    | ReplyFilesFixture::MissingDefaultScopeAfterUpload
                    | ReplyFilesFixture::DefaultStableScope
            );
            if default_scope {
                assert!(!req.headers.contains("chatgpt-account-id:"));
                assert!(!req.headers.contains("x-openai-expected-account-id:"));
            } else {
                assert!(
                    req.headers
                        .contains("chatgpt-account-id: workspace-fixture")
                );
                assert!(
                    req.headers
                        .contains("x-openai-expected-account-id: workspace-fixture")
                );
            }
            match step {
                0 | 5 => {
                    assert_eq!(req.line, "GET /backend-api/tbo/profile-fixture HTTP/1.1");
                    response(
                        &mut socket,
                        "200 OK",
                        Some(
                            json!({"id":"profile-fixture","display_name":"Dot","messaging_room_id":"room-fixture","active_root_thread_id":"root-fixture","status":"active"}),
                        ),
                    );
                }
                1 | 6 => {
                    assert_eq!(
                        req.line,
                        "GET /backend-api/messaging/rooms/room-fixture HTTP/1.1"
                    );
                    let human = if step == 6
                        && matches!(mode, ReplyFilesFixture::ChangedMembersAfterUpload)
                    {
                        "different-human"
                    } else {
                        "fixture-human"
                    };
                    response(
                        &mut socket,
                        "200 OK",
                        Some(
                            json!({"type":"DM","app_source":"chatgpt:messaging","id":"room-fixture","aeon_id":"profile-fixture","members":[{"account_user_id":"fixture-dot","aeon_id":"profile-fixture"},{"account_user_id":human}]}),
                        ),
                    );
                }
                2 | 7 => {
                    assert_eq!(
                        req.line,
                        "GET /backend-api/messaging/rooms/room-fixture/messages?limit=32&around=reply-target-fixture HTTP/1.1"
                    );
                    let text = if step == 2
                        && matches!(mode, ReplyFilesFixture::ChangedBeforeUpload)
                        || step == 7 && matches!(mode, ReplyFilesFixture::ChangedAfterUpload)
                    {
                        "Changed source"
                    } else {
                        "Exact source text"
                    };
                    let mut row = json!({"id":"reply-target-fixture","room_id":"room-fixture","account_user_id":"fixture-dot","role":"assistant","content":{"text":text,"attachments":[]}});
                    if step == 2 && matches!(mode, ReplyFilesFixture::DeletedBeforeUpload) {
                        row["deleted_at"] = json!("2026-01-01T00:00:00Z");
                    }
                    let rows = if step == 2 && matches!(mode, ReplyFilesFixture::AliasBeforeUpload)
                    {
                        vec![
                            row,
                            json!({"id":"foreign","message_id":"reply-target-fixture","room_id":"room-fixture","account_user_id":"fixture-dot","content":{"text":"foreign"}}),
                        ]
                    } else {
                        vec![row]
                    };
                    let mut page = json!({"room_id":"room-fixture","items":rows});
                    if default_scope
                        && !(step == 7
                            && matches!(mode, ReplyFilesFixture::MissingDefaultScopeAfterUpload))
                    {
                        page["account_id"] = json!(if step == 7
                            && matches!(mode, ReplyFilesFixture::ChangedDefaultScopeAfterUpload)
                        {
                            "reported-other-scope"
                        } else {
                            "reported-default-scope"
                        });
                    }
                    response(&mut socket, "200 OK", Some(page));
                }
                3 | 4 => {
                    assert_eq!(
                        req.line,
                        "POST /backend-api/messaging/rooms/room-fixture/files HTTP/1.1"
                    );
                    assert!(
                        req.headers
                            .contains("content-type: multipart/form-data; boundary=")
                    );
                    let (name, mime, bytes) = if step == 3 {
                        ("reviewed.txt", "text/plain", b"fixture one".as_slice())
                    } else {
                        ("table.csv", "text/csv", b"a,b\n1,2\n".as_slice())
                    };
                    let first_line = req.body.windows(2).position(|b| b == b"\r\n").unwrap();
                    let body_at = req.body.windows(4).position(|b| b == b"\r\n\r\n").unwrap() + 4;
                    let header = String::from_utf8_lossy(&req.body[..body_at]);
                    assert!(header.contains(&format!("name=\"file\"; filename=\"{name}\"")));
                    assert!(
                        header
                            .to_ascii_lowercase()
                            .contains(&format!("content-type: {mime}"))
                    );
                    let mut tail = b"\r\n".to_vec();
                    tail.extend_from_slice(&req.body[..first_line]);
                    tail.extend_from_slice(b"--\r\n");
                    assert_eq!(&req.body[body_at..req.body.len() - tail.len()], bytes);
                    assert_eq!(&req.body[req.body.len() - tail.len()..], tail.as_slice());
                    if step == 4 && matches!(mode, ReplyFilesFixture::PartialUpload) {
                        response(&mut socket, "500 Bad", None);
                    } else {
                        response(
                            &mut socket,
                            "200 OK",
                            Some(json!({"id":format!("file-{}",step-2),"room_id":"room-fixture"})),
                        );
                    }
                }
                8 => {
                    assert_eq!(
                        req.line,
                        "POST /backend-api/messaging/rooms/room-fixture/messages HTTP/1.1"
                    );
                    let body: Value = serde_json::from_slice(&req.body).unwrap();
                    let rid = request.to_string();
                    assert_eq!(
                        body,
                        json!({"content":{"text":caption,"attachments":[{"type":"file","file_id":"file-1"},{"type":"file","file_id":"file-2"}]},"request_id":rid,"idempotency_token":rid,"reply_to":{"message_id":"reply-target-fixture"}})
                    );
                    let mut ack = json!({"id":"combined-reply-message","request_id":rid,"idempotency_token":rid,"room_id":"room-fixture","account_user_id":"fixture-human","role":"user","reply_to":{"message_id":"reply-target-fixture","room_id":"room-fixture"}});
                    match mode {
                        ReplyFilesFixture::MissingReplyEcho => {
                            ack.as_object_mut().unwrap().remove("reply_to");
                        }
                        ReplyFilesFixture::WrongReplyEcho => {
                            ack["reply_to"]["message_id"] = json!("wrong-source");
                        }
                        ReplyFilesFixture::SelfReplyRoot => {
                            ack["reply_root_message_id"] = json!("combined-reply-message");
                        }
                        ReplyFilesFixture::MalformedReplyRoot => {
                            ack["reply_root_message_id"] = json!(42);
                        }
                        ReplyFilesFixture::ExtraReplyField => {
                            ack["reply_to"]["quote"] = json!("unsupported");
                        }
                        ReplyFilesFixture::WrongRequestEcho => {
                            ack["request_id"] = json!("wrong-request");
                        }
                        _ => {}
                    }
                    response(&mut socket, "200 OK", Some(ack));
                }
                _ => unreachable!(),
            }
            witnessed.push(req);
        }
        let deadline = std::time::Instant::now() + Duration::from_millis(200);
        while std::time::Instant::now() < deadline {
            assert!(
                listener.accept().is_err(),
                "unexpected retry, fallback, or partial message"
            );
            thread::sleep(Duration::from_millis(5));
        }
        witnessed
    });
    (root, worker)
}
fn reply_files_setup() -> (tempfile::TempDir, Store, Snapshot, Account, Credentials, Id) {
    let (dir, store, mut state, a, credentials) = mixed_setup();
    let mut source = Message::new(
        Role::Assistant,
        "Exact source text".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    source.remote_id = Some("reply-target-fixture".into());
    let target = source.id;
    state.append(a.id, source).unwrap();
    store.save(&state).unwrap();
    (dir, store, state, a, credentials, target)
}
fn reply_files_prepared(
    dir: &tempfile::TempDir,
    state: &Snapshot,
    a: &Account,
    credentials: &Credentials,
    target: Id,
    caption: &str,
) -> ReplyFilePrepared {
    let reply =
        crate::dot_reply_send::ReplyDraft::prepare(state, credentials, a.id, target).unwrap();
    ReplyFilePrepared::prepare(
        state,
        credentials,
        reply,
        draft(a, dir),
        caption,
        &BTreeSet::new(),
    )
    .unwrap()
}
fn reply_files_claim(
    dir: &tempfile::TempDir,
    store: &Store,
    state: &mut Snapshot,
    a: &Account,
    credentials: &Credentials,
    target: Id,
    caption: &str,
) -> ReplyFileClaim {
    let prepared = reply_files_prepared(dir, state, a, credentials, target, caption);
    let receipts = prepared.receipts().to_vec();
    prepared
        .claim(
            store,
            state,
            credentials,
            &ReplyFileReview {
                target,
                caption,
                receipts: &receipts,
                explicit_confirm: true,
                blocked: &BTreeSet::new(),
            },
        )
        .unwrap()
}
#[test]
fn combined_reply_files_exact_one_post_and_two_fresh_target_proofs() {
    for caption in ["Literal reply caption", ""] {
        let (dir, store, mut state, a, credentials, target) = reply_files_setup();
        let claim = reply_files_claim(&dir, &store, &mut state, &a, &credentials, target, caption);
        let expected = claim.message().clone();
        let journal = expected.dot_file_upload.as_ref().unwrap();
        assert_eq!(journal.reply_intent.as_ref().unwrap().target_id(), target);
        assert_eq!(
            journal.reply_intent.as_ref().unwrap().remote_target(),
            "reply-target-fixture"
        );
        assert!(expected.dot_reply_send.is_none() && expected.image.is_none());
        let ordinary = DotFileJournal::new(&a, caption, &journal.files).unwrap();
        assert_ne!(ordinary.approval_sha256, journal.approval_sha256);
        assert!(
            serde_json::to_value(&ordinary)
                .unwrap()
                .get("reply_intent")
                .is_none()
        );
        assert!(
            draft(&a, &dir)
                .approve(&a, &expected, &journal.files, true)
                .is_err()
        );
        assert!(
            store
                .finish_dot_file_message(
                    &mut state,
                    a.id,
                    &expected,
                    Ok(SendOutcome::Accepted {
                        remote_id: Some("forged".into())
                    })
                )
                .is_err()
        );
        let raw = std::fs::read(store.path()).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("private-original"));
        assert!(!String::from_utf8_lossy(&raw).contains("fixture-room-token"));
        assert_eq!(
            store
                .load()
                .unwrap()
                .messages(a.id)
                .last()
                .unwrap()
                .delivery,
            Delivery::Unknown
        );
        assert_eq!(std::fs::read(store.path()).unwrap(), raw);
        let worker = claim
            .authorize(&state, &credentials, &BTreeSet::new())
            .ok()
            .unwrap();
        let (root, witness) = reply_files_fixture(ReplyFilesFixture::Success, caption, expected.id);
        let completion = worker.send_fixture(&AtomicBool::new(false), root);
        assert!(completion.diagnostic().is_none());
        assert_eq!(witness.join().unwrap().len(), 9);
        let accepted = store
            .finish_dot_reply_files(&mut state, &credentials, completion)
            .unwrap();
        assert!(
            matches!(accepted,SendOutcome::Accepted{remote_id:Some(ref remote)} if remote=="combined-reply-message")
        );
        let final_row = state.messages(a.id).last().unwrap();
        assert_eq!(final_row.delivery, Delivery::Accepted);
        assert_eq!(
            final_row.dot_file_upload.as_ref().unwrap().reply_intent,
            journal.reply_intent
        );
        assert_eq!(state.messages(a.id)[0].id, target);
        state.validate().unwrap();
    }
}
#[test]
fn combined_reply_files_rejects_stale_target_partial_upload_or_uncorrelated_ack_without_fallback() {
    for (mode, phase, uploads) in [
        (
            ReplyFilesFixture::ChangedBeforeUpload,
            FileSendPhase::Preflight,
            0,
        ),
        (
            ReplyFilesFixture::DeletedBeforeUpload,
            FileSendPhase::Preflight,
            0,
        ),
        (
            ReplyFilesFixture::AliasBeforeUpload,
            FileSendPhase::Preflight,
            0,
        ),
        (
            ReplyFilesFixture::PartialUpload,
            FileSendPhase::Multipart,
            1,
        ),
        (
            ReplyFilesFixture::ChangedAfterUpload,
            FileSendPhase::BeforeMessage,
            2,
        ),
        (
            ReplyFilesFixture::ChangedMembersAfterUpload,
            FileSendPhase::BeforeMessage,
            2,
        ),
        (
            ReplyFilesFixture::MissingReplyEcho,
            FileSendPhase::MessageReceipt,
            2,
        ),
        (
            ReplyFilesFixture::WrongReplyEcho,
            FileSendPhase::MessageReceipt,
            2,
        ),
        (
            ReplyFilesFixture::SelfReplyRoot,
            FileSendPhase::MessageReceipt,
            2,
        ),
        (
            ReplyFilesFixture::MalformedReplyRoot,
            FileSendPhase::MessageReceipt,
            2,
        ),
        (
            ReplyFilesFixture::ExtraReplyField,
            FileSendPhase::MessageReceipt,
            2,
        ),
        (
            ReplyFilesFixture::WrongRequestEcho,
            FileSendPhase::MessageReceipt,
            2,
        ),
    ] {
        let (dir, store, mut state, a, credentials, target) = reply_files_setup();
        let claim = reply_files_claim(
            &dir,
            &store,
            &mut state,
            &a,
            &credentials,
            target,
            "caption",
        );
        let expected = claim.message().clone();
        let worker = claim
            .authorize(&state, &credentials, &BTreeSet::new())
            .ok()
            .unwrap();
        let (root, witness) = reply_files_fixture(mode, "caption", expected.id);
        let result = worker.send_fixture(&AtomicBool::new(false), root);
        let diag = *result.diagnostic().unwrap();
        assert_eq!(diag.phase, phase);
        assert_eq!(diag.confirmed_uploads, uploads);
        witness.join().unwrap();
        assert!(
            store
                .finish_dot_reply_files(&mut state, &credentials, result)
                .is_err()
        );
        let row = state.messages(a.id).last().unwrap();
        assert_eq!(row.id, expected.id);
        assert_eq!(row.delivery, Delivery::Unknown);
        assert!(row.remote_id.is_none());
        assert_eq!(
            row.dot_file_upload.as_ref().unwrap().last_failure,
            Some(diag)
        );
        assert!(row.dot_file_upload.as_ref().unwrap().reply_intent.is_some());
        state.validate().unwrap();
    }
}
#[test]
fn combined_reply_files_review_generation_alias_and_ordinary_claim_fences() {
    let (dir, store, mut state, a, mut credentials, target) = reply_files_setup();
    let prepared = reply_files_prepared(&dir, &state, &a, &credentials, target, "caption");
    let files = prepared.receipts().to_vec();
    let blocked = BTreeSet::new();
    let review = ReplyFileReview {
        target,
        caption: "caption",
        receipts: &files,
        explicit_confirm: true,
        blocked: &blocked,
    };
    assert!(prepared.matches_current(&state, &credentials, &review));
    let before = std::fs::read(store.path()).unwrap();
    let mut changed = files.clone();
    changed.reverse();
    assert!(!prepared.matches_current(
        &state,
        &credentials,
        &ReplyFileReview {
            receipts: &changed,
            ..review
        }
    ));
    let mut alias =
        Account::new("idle alias", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    alias.remote_profile = a.remote_profile.clone();
    alias.remote_room = a.remote_room.clone();
    let mut aliased = state.clone();
    aliased.add_account(alias).unwrap();
    assert!(!prepared.matches_current(&aliased, &credentials, &review));
    credentials.set(a.id, "rotated-token".into()).unwrap();
    credentials.set(a.id, "fixture-room-token".into()).unwrap();
    assert!(!prepared.matches_current(&state, &credentials, &review));
    assert!(
        prepared
            .claim(&store, &mut state, &credentials, &review)
            .is_err()
    );
    assert_eq!(std::fs::read(store.path()).unwrap(), before);
    let claim = reply_files_claim(
        &dir,
        &store,
        &mut state,
        &a,
        &credentials,
        target,
        "caption",
    );
    let expected = claim.message().clone();
    credentials.set(a.id, "rotated-after-claim".into()).unwrap();
    let Err(completion) = claim.authorize(&state, &credentials, &BTreeSet::new()) else {
        panic!("stale claim authorized")
    };
    assert!(
        store
            .finish_dot_reply_files(&mut state, &credentials, *completion)
            .is_err()
    );
    assert_eq!(
        state.messages(a.id).last().unwrap().delivery,
        Delivery::Unknown
    );
    assert_eq!(state.messages(a.id).last().unwrap().id, expected.id);
    // No provider call or local reauthorization can reuse this completed row.
    assert!(
        store
            .claim_dot_file_message(&mut state, a.id, expected)
            .is_err()
    );
    state.validate().unwrap();
}

#[test]
fn combined_reply_files_default_scope_evidence_is_pinned_without_header_inference() {
    for (mode, success) in [
        (ReplyFilesFixture::DefaultStableScope, true),
        (ReplyFilesFixture::ChangedDefaultScopeAfterUpload, false),
        (ReplyFilesFixture::MissingDefaultScopeAfterUpload, false),
    ] {
        let (dir, store, source, a, credentials, target) = reply_files_setup();
        let mut a = a;
        a.dot_account_id = None;
        let mut state = Snapshot::default();
        state.add_account(a.clone()).unwrap();
        state
            .append(a.id, source.messages(a.id)[0].clone())
            .unwrap();
        store.save(&state).unwrap();
        let claim = reply_files_claim(
            &dir,
            &store,
            &mut state,
            &a,
            &credentials,
            target,
            "caption",
        );
        let request = claim.message().id;
        let worker = claim
            .authorize(&state, &credentials, &BTreeSet::new())
            .ok()
            .unwrap();
        let (root, witness) = reply_files_fixture(mode, "caption", request);
        let completion = worker.send_fixture(&AtomicBool::new(false), root);
        witness.join().unwrap();
        if success {
            assert!(
                store
                    .finish_dot_reply_files(&mut state, &credentials, completion)
                    .is_ok()
            );
            assert_eq!(
                state.messages(a.id).last().unwrap().delivery,
                Delivery::Accepted
            );
        } else {
            assert_eq!(
                completion.diagnostic().unwrap().phase,
                FileSendPhase::BeforeMessage
            );
            assert!(
                store
                    .finish_dot_reply_files(&mut state, &credentials, completion)
                    .is_err()
            );
            assert_eq!(
                state.messages(a.id).last().unwrap().delivery,
                Delivery::Unknown
            );
        }
        assert!(state.account(a.id).unwrap().dot_account_id.is_none());
    }
}

#[derive(Clone, Copy)]
enum SignedMode {
    Accepted,
    UnsafeStorage,
    DuplicateStorageUrl,
    DuplicateStoragePathNewSig,
    PutPartial,
    FinalizeEmpty204,
    FinalizeMalformed200,
    FinalizeWrongFile,
    FinalizeWrongScope,
    Finalize4xx,
    FinalizeFailed,
    ChangedDm,
    BadAck,
    ScopeMismatch,
}
fn signed_transport_fixture(
    mode: SignedMode,
    caption: &'static str,
) -> (Url, thread::JoinHandle<Vec<Request>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let root = Url::parse(&format!("{origin}/backend-api")).unwrap();
    let worker = thread::spawn(move || {
        let count = match mode {
            SignedMode::UnsafeStorage | SignedMode::ScopeMismatch => 3,
            SignedMode::PutPartial => 4,
            SignedMode::FinalizeMalformed200
            | SignedMode::FinalizeWrongFile
            | SignedMode::FinalizeWrongScope
            | SignedMode::Finalize4xx
            | SignedMode::FinalizeFailed => 5,
            SignedMode::DuplicateStorageUrl | SignedMode::DuplicateStoragePathNewSig => 6,
            SignedMode::ChangedDm => 10,
            _ => 11,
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
                    Err(e) => panic!("signed fixture {step}: {e}"),
                }
            };
            let req = read(&mut socket);
            if matches!(step, 3 | 6) {
                for header in [
                    "authorization:",
                    "chatgpt-account-id:",
                    "x-openai-expected-account-id:",
                    "origin:",
                    "referer:",
                    "cookie:",
                ] {
                    assert!(
                        !req.headers.contains(header),
                        "storage must not receive {header}"
                    );
                }
            } else {
                assert!(
                    req.headers
                        .contains("authorization: bearer fixture-room-token")
                );
                assert!(
                    req.headers
                        .contains("chatgpt-account-id: workspace-fixture")
                );
                assert!(
                    req.headers
                        .contains("x-openai-expected-account-id: workspace-fixture")
                );
            }
            match step {
                0 | 8 => {
                    assert_eq!(req.line, "GET /backend-api/tbo/profile-fixture HTTP/1.1");
                    response(
                        &mut socket,
                        "200 OK",
                        Some(
                            json!({"id":"profile-fixture","display_name":"Dot","messaging_room_id":"room-fixture","active_root_thread_id":"root-fixture","status":"active"}),
                        ),
                    );
                }
                1 | 9 => {
                    assert_eq!(
                        req.line,
                        "GET /backend-api/messaging/rooms/room-fixture HTTP/1.1"
                    );
                    let human = if step == 9 && matches!(mode, SignedMode::ChangedDm) {
                        "other-human"
                    } else {
                        "fixture-human"
                    };
                    response(
                        &mut socket,
                        "200 OK",
                        Some(
                            json!({"type":"DM","app_source":"chatgpt:messaging","id":"room-fixture","aeon_id":"profile-fixture","members":[{"account_user_id":"fixture-dot","aeon_id":"profile-fixture"},{"account_user_id":human}]}),
                        ),
                    );
                }
                2 | 5 => {
                    let i = if step == 2 { 0 } else { 1 };
                    assert_eq!(req.line, "POST /backend-api/files HTTP/1.1");
                    let value: Value = serde_json::from_slice(&req.body).unwrap();
                    let (name, size) = if i == 0 {
                        ("reviewed.txt", 11)
                    } else {
                        ("table.csv", 8)
                    };
                    assert_eq!(
                        value,
                        json!({"file_name":name,"file_size":size,"use_case":"my_files","timezone_offset_min":0})
                    );
                    let url = if matches!(mode, SignedMode::UnsafeStorage) {
                        "http://127.0.0.1:1/never?sig=bad".into()
                    } else if i == 1 && matches!(mode, SignedMode::DuplicateStorageUrl) {
                        format!("{origin}/storage/0?sig=synthetic")
                    } else if i == 1 && matches!(mode, SignedMode::DuplicateStoragePathNewSig) {
                        format!("{origin}/storage/0?sig=rotated")
                    } else {
                        format!("{origin}/storage/{i}?sig=synthetic")
                    };
                    let mut value = json!({"file_id":format!("file_signed_{i}"),"upload_url":url});
                    if matches!(mode, SignedMode::ScopeMismatch) {
                        value["workspace_id"] = json!("foreign-workspace");
                    }
                    response(&mut socket, "200 OK", Some(value));
                }
                3 | 6 => {
                    let i = if step == 3 { 0 } else { 1 };
                    assert_eq!(req.line, format!("PUT /storage/{i}?sig=synthetic HTTP/1.1"));
                    let (mime, body) = if i == 0 {
                        ("text/plain", b"fixture one".as_slice())
                    } else {
                        ("text/csv", b"a,b\n1,2\n".as_slice())
                    };
                    assert!(req.headers.contains(&format!("content-type: {mime}")));
                    assert!(req.headers.contains("x-ms-blob-type: blockblob"));
                    assert_eq!(req.body, body);
                    response(
                        &mut socket,
                        if matches!(mode, SignedMode::PutPartial) {
                            "206 Partial Content"
                        } else {
                            "201 Created"
                        },
                        None,
                    );
                }
                4 | 7 => {
                    let i = if step == 4 { 0 } else { 1 };
                    assert_eq!(
                        req.line,
                        format!("POST /backend-api/files/file_signed_{i}/uploaded HTTP/1.1")
                    );
                    assert_eq!(
                        serde_json::from_slice::<Value>(&req.body).unwrap(),
                        json!({})
                    );
                    match mode {
                        // BotArk's finalize response body is unused; the
                        // exact successful empty HTTP204 must remain valid.
                        SignedMode::FinalizeEmpty204 => socket.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n").unwrap(),
                        SignedMode::FinalizeMalformed200 => socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\nContent-Type: application/json\r\nConnection: close\r\n\r\nnot-json").unwrap(),
                        SignedMode::FinalizeWrongFile => response(&mut socket,"200 OK",Some(json!({"file_id":"file_other"}))),
                        SignedMode::FinalizeWrongScope => response(&mut socket,"200 OK",Some(json!({"workspace_id":"other-workspace"}))),
                        SignedMode::Finalize4xx => response(&mut socket,"409 Conflict",None),
                        SignedMode::FinalizeFailed => response(&mut socket,"500 Failure",Some(json!({}))),
                        _ => response(&mut socket,"200 OK",Some(json!({}))),
                    }
                }
                10 => {
                    assert_eq!(
                        req.line,
                        "POST /backend-api/messaging/rooms/room-fixture/messages HTTP/1.1"
                    );
                    let value: Value = serde_json::from_slice(&req.body).unwrap();
                    assert_eq!(value.pointer("/content/text"), Some(&json!(caption)));
                    let attachments = value
                        .pointer("/content/attachments")
                        .unwrap()
                        .as_array()
                        .unwrap();
                    assert_eq!(attachments.len(), 2);
                    for (i, row) in attachments.iter().enumerate() {
                        let (name, mime, size) = if i == 0 {
                            ("reviewed.txt", "text/plain", 11)
                        } else {
                            ("table.csv", "text/csv", 8)
                        };
                        let id = format!("file_signed_{i}");
                        assert_eq!(row["type"], json!("file"));
                        assert_eq!(row["file_id"], json!(id));
                        assert_eq!(
                            row["file"],
                            json!({"id":id,"name":name,"mime_type":mime,"size":size})
                        );
                        assert!(Id::parse_str(row["attachment_id"].as_str().unwrap()).is_ok());
                    }
                    assert_ne!(
                        attachments[0]["attachment_id"],
                        attachments[1]["attachment_id"]
                    );
                    assert_eq!(value["request_id"], value["idempotency_token"]);
                    assert!(value.get("reply_to").is_none());
                    let mut ack = json!({"id":"accepted-signed","room_id":"room-fixture","request_id":value["request_id"],"account_user_id":"fixture-human"});
                    if matches!(mode, SignedMode::BadAck) {
                        ack["request_id"] = json!("other");
                    }
                    response(&mut socket, "200 OK", Some(ack));
                }
                _ => unreachable!(),
            }
            observed.push(req);
        }
        // No retry/fallback traffic after any terminal result.
        let deadline = std::time::Instant::now() + Duration::from_millis(200);
        while std::time::Instant::now() < deadline {
            match listener.accept() {
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5))
                }
                Ok(_) => panic!("unexpected retry/fallback"),
                Err(e) => panic!("{e}"),
            }
        }
        observed
    });
    (root, worker)
}

#[test]
fn explicit_botark_signed_batches_exact_scope_bytes_and_no_fallback() {
    for (mode, expected_phase, confirmed) in [
        (SignedMode::Accepted, None, 2),
        (SignedMode::FinalizeEmpty204, None, 2),
        (
            SignedMode::FinalizeMalformed200,
            Some(FileSendPhase::SignedFinalize),
            0,
        ),
        (
            SignedMode::FinalizeWrongFile,
            Some(FileSendPhase::SignedFinalize),
            0,
        ),
        (
            SignedMode::FinalizeWrongScope,
            Some(FileSendPhase::SignedFinalize),
            0,
        ),
        (
            SignedMode::Finalize4xx,
            Some(FileSendPhase::SignedFinalize),
            0,
        ),
        (
            SignedMode::UnsafeStorage,
            Some(FileSendPhase::SignedInitialize),
            0,
        ),
        (
            SignedMode::ScopeMismatch,
            Some(FileSendPhase::SignedInitialize),
            0,
        ),
        (
            SignedMode::DuplicateStorageUrl,
            Some(FileSendPhase::SignedInitialize),
            1,
        ),
        (
            SignedMode::DuplicateStoragePathNewSig,
            Some(FileSendPhase::SignedInitialize),
            1,
        ),
        (
            SignedMode::PutPartial,
            Some(FileSendPhase::SignedStoragePut),
            0,
        ),
        (
            SignedMode::FinalizeFailed,
            Some(FileSendPhase::SignedFinalize),
            0,
        ),
        (SignedMode::ChangedDm, Some(FileSendPhase::BeforeMessage), 2),
        (SignedMode::BadAck, Some(FileSendPhase::MessageReceipt), 2),
    ] {
        let (dir, store, mut state, a, credentials) = mixed_setup();
        let prepared = SignedFilePrepared::prepare(
            &state,
            &credentials,
            draft(&a, &dir),
            "caption",
            &BTreeSet::new(),
        )
        .unwrap();
        let receipts = prepared.receipts().to_vec();
        let claim = prepared
            .claim(
                &store,
                &mut state,
                &credentials,
                &SignedFileReview {
                    caption: "caption",
                    receipts: &receipts,
                    explicit_signed_transport: true,
                    blocked: &BTreeSet::new(),
                },
            )
            .unwrap();
        let expected = claim.message().clone();
        let journal = expected.dot_file_upload.as_ref().unwrap();
        assert_eq!(journal.botark_signed_request, Some(expected.id));
        assert!(journal.reply_intent.is_none());
        assert_ne!(
            journal.approval_sha256,
            DotFileJournal::new(&a, "caption", &receipts)
                .unwrap()
                .approval_sha256
        );
        assert!(
            store
                .finish_dot_file_message(&mut state, a.id, &expected, Err(Error::Cancelled))
                .is_err()
        );
        let worker = claim
            .authorize(&state, &credentials, &BTreeSet::new())
            .ok()
            .unwrap();
        let (root, witness) = signed_transport_fixture(mode, "caption");
        let completion = worker.send_fixture(&AtomicBool::new(false), root);
        if let Some(phase) = expected_phase {
            let diagnostic = completion.diagnostic().unwrap();
            assert_eq!(diagnostic.phase, phase);
            assert_eq!(diagnostic.confirmed_uploads, confirmed);
        } else {
            assert!(completion.diagnostic().is_none());
        }
        let requests = witness.join().unwrap();
        assert_eq!(
            requests
                .iter()
                .filter(|r| r.line.contains("/messages "))
                .count(),
            usize::from(matches!(
                mode,
                SignedMode::Accepted | SignedMode::FinalizeEmpty204 | SignedMode::BadAck
            ))
        );
        if matches!(
            mode,
            SignedMode::DuplicateStorageUrl | SignedMode::DuplicateStoragePathNewSig
        ) {
            assert_eq!(requests.len(), 6);
            assert_eq!(
                requests
                    .iter()
                    .filter(|r| r.line.starts_with("PUT "))
                    .count(),
                1
            );
        }
        let accepted = store.finish_dot_signed_files(&mut state, &credentials, completion);
        assert_eq!(accepted.is_ok(), expected_phase.is_none());
        let row = state.messages(a.id).last().unwrap();
        assert_eq!(
            row.delivery,
            if expected_phase.is_none() {
                Delivery::Accepted
            } else {
                Delivery::Unknown
            }
        );
        assert_eq!(
            row.dot_file_upload.as_ref().unwrap().botark_signed_request,
            Some(expected.id)
        );
        state.validate().unwrap();
        let persisted = std::fs::read_to_string(store.path()).unwrap();
        assert!(!persisted.contains("/storage/") && !persisted.contains("sig="));
    }
}
#[test]
fn explicit_botark_signed_review_is_not_ordinary_multipart_and_stale_scope_refuses() {
    let (dir, store, mut state, a, mut credentials) = mixed_setup();
    let prepared =
        SignedFilePrepared::prepare(&state, &credentials, draft(&a, &dir), "", &BTreeSet::new())
            .unwrap();
    let receipts = prepared.receipts().to_vec();
    let blocked = BTreeSet::new();
    let review = SignedFileReview {
        caption: "",
        receipts: &receipts,
        explicit_signed_transport: true,
        blocked: &blocked,
    };
    assert!(prepared.matches_current(&state, &credentials, &review));
    assert!(!prepared.matches_current(
        &state,
        &credentials,
        &SignedFileReview {
            explicit_signed_transport: false,
            ..review
        }
    ));
    let mut reversed = receipts.clone();
    reversed.reverse();
    let review = SignedFileReview {
        caption: "",
        receipts: &receipts,
        explicit_signed_transport: true,
        blocked: &blocked,
    };
    assert!(!prepared.matches_current(
        &state,
        &credentials,
        &SignedFileReview {
            receipts: &reversed,
            ..review
        }
    ));
    let review = SignedFileReview {
        caption: "",
        receipts: &receipts,
        explicit_signed_transport: true,
        blocked: &blocked,
    };
    credentials
        .set(a.id, "replacement-synthetic".into())
        .unwrap();
    let baseline = std::fs::read(store.path()).unwrap();
    assert!(
        prepared
            .claim(&store, &mut state, &credentials, &review)
            .is_err()
    );
    assert_eq!(std::fs::read(store.path()).unwrap(), baseline);
    let prepared =
        SignedFilePrepared::prepare(&state, &credentials, draft(&a, &dir), "", &blocked).unwrap();
    let claim = prepared
        .claim(&store, &mut state, &credentials, &review)
        .unwrap();
    let expected = claim.message().clone();
    assert!(
        draft(&a, &dir)
            .approve(&a, &expected, &receipts, true)
            .is_err()
    );
    credentials.set(a.id, "newer-synthetic".into()).unwrap();
    let completion = claim
        .authorize(&state, &credentials, &blocked)
        .err()
        .unwrap();
    assert!(
        store
            .finish_dot_signed_files(&mut state, &credentials, *completion)
            .is_err()
    );
    assert_eq!(
        state.messages(a.id).last().unwrap().delivery,
        Delivery::Unknown
    );
    let original = DotFileJournal::new(&a, "", &receipts).unwrap();
    assert!(
        serde_json::to_value(original)
            .unwrap()
            .get("botark_signed_request")
            .is_none()
    );
}

#[test]
fn reviewed_plain_text_with_pnm_like_prefix_is_not_an_image_upload() {
    let a = account();
    let dir = tempfile::tempdir().unwrap();
    let scope = crate::workspace::Scope::new(&[dir.path().to_owned()]).unwrap();
    let first = dir.path().join("priority.txt");
    let second = dir.path().join("incident.csv");
    let payload_a = b"P1: incident report\nExact UTF-8 text; no image magic header.\n";
    let payload_b = b"P7: status,closed\n";
    for payload in [payload_a.as_slice(), payload_b.as_slice()] {
        assert_eq!(
            image::guess_format(payload).unwrap(),
            image::ImageFormat::Pnm
        );
        assert!(!requires_image_preparation(payload, "text/plain"));
        assert!(requires_image_preparation(
            payload,
            "application/octet-stream"
        ));
    }
    for bytes in [
        b"P1 1 1\n0\n".as_slice(),
        b"P6\n1 1\n255\n\x00\x00\x00",
        b"P7\nWIDTH 1\nHEIGHT 1\nDEPTH 1\nMAXVAL 255\nENDHDR\n\x00",
        b"P1# header\n1 1\n0",
        b"P1:\x00binary",
        b"P1:\xffbinary",
    ] {
        assert!(requires_image_preparation(bytes, "text/plain"));
    }
    std::fs::write(&first, payload_a).unwrap();
    std::fs::write(&second, payload_b).unwrap();
    let prepared = PreparedFiles::open(
        &scope,
        &a,
        &[
            FileSelection {
                path: &first,
                name: "priority.txt",
                mime_type: "text/plain",
            },
            FileSelection {
                path: &second,
                name: "incident.csv",
                mime_type: "text/csv",
            },
        ],
        true,
    )
    .unwrap();
    let receipts = prepared.receipts().to_vec();
    assert_eq!(receipts[0].sha256, hash(payload_a));
    assert_eq!(receipts[1].sha256, hash(payload_b));
    let caption = "Reviewed text files";
    let journal = DotFileJournal::new(&a, caption, &receipts).unwrap();
    let m = Message::new_dot_file(&a, caption.into(), journal).unwrap();
    let mut state = Snapshot::default();
    state.add_account(a.clone()).unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    store
        .claim_dot_file_message(&mut state, a.id, m.clone())
        .unwrap();
    let cancel = std::sync::Arc::new(AtomicBool::new(false));
    let (root, witness) = room_fixture_expected(
        RoomFixture::Success,
        cancel.clone(),
        caption,
        [
            ("priority.txt", "text/plain", payload_a.to_vec()),
            ("incident.csv", "text/csv", payload_b.to_vec()),
        ],
    );
    let result = prepared
        .approve(&a, &m, &receipts, true)
        .unwrap()
        .send_room_inner(&a, &m, Some("fixture-room-token"), &cancel, root);
    assert!(matches!(&result,Ok(SendOutcome::Accepted{remote_id:Some(id)})if id=="room-message"));
    assert_eq!(witness.join().unwrap().len(), 7);
    store
        .finish_dot_file_message(&mut state, a.id, &m, result)
        .unwrap();
    assert_eq!(state.messages(a.id)[0].delivery, Delivery::Accepted);
}

fn challenge_once(challenge: bool) -> (Url, thread::JoinHandle<Request>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let root = Url::parse(&format!(
        "http://{}/backend-api",
        listener.local_addr().unwrap()
    ))
    .unwrap();
    let handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let request = read(&mut stream);
        let marker = if challenge {
            "cf-mitigated: challenge\r\n"
        } else {
            ""
        };
        write!(
            stream,
            "HTTP/1.1 403 Forbidden\r\n{marker}Content-Length: 0\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        request
    });
    (root, handle)
}

#[test]
fn live_reply_file_challenge_evidence_is_exact_current_claim_only() {
    for challenge in [true, false] {
        let (dir, store, mut state, a, mut credentials, target) = reply_files_setup();
        let claim = reply_files_claim(
            &dir,
            &store,
            &mut state,
            &a,
            &credentials,
            target,
            "literal",
        );
        let expected = claim.message().clone();
        let worker = claim
            .authorize(&state, &credentials, &BTreeSet::new())
            .ok()
            .unwrap();
        let (root, witness) = challenge_once(challenge);
        let completion = worker.send_fixture(&AtomicBool::new(false), root);
        assert!(witness.join().unwrap().line.starts_with("GET "));
        assert_eq!(
            completion.report.reported_dot_challenge_for(&expected),
            challenge
        );
        assert_eq!(
            completion.current_dot_challenge_account(&state, &credentials),
            challenge.then_some(a.id)
        );
        let mut impossible = FileProgress::new(
            expected.dot_file_upload.as_ref().unwrap().files.len(),
            &expected,
        );
        impossible.phase = FileSendPhase::SignedStoragePut;
        assert!(
            !impossible
                .finish(Err(Error::DotChallenge))
                .reported_dot_challenge_for(&expected)
        );
        let mut changed = expected.clone();
        changed.id = Id::new_v4();
        assert!(!completion.report.reported_dot_challenge_for(&changed));
        changed = expected.clone();
        changed.delivery = Delivery::Unknown;
        assert!(!completion.report.reported_dot_challenge_for(&changed));
        let mut stale = state.clone();
        stale
            .conversations
            .get_mut(&a.id)
            .unwrap()
            .messages
            .last_mut()
            .unwrap()
            .text
            .push('!');
        assert_eq!(
            completion.current_dot_challenge_account(&stale, &credentials),
            None
        );
        let mut duplicate = state.clone();
        duplicate
            .conversations
            .get_mut(&a.id)
            .unwrap()
            .messages
            .push(expected.clone());
        assert_eq!(
            completion.current_dot_challenge_account(&duplicate, &credentials),
            None
        );
        credentials.set(a.id, "fixture-replaced".into()).unwrap();
        assert_eq!(
            completion.current_dot_challenge_account(&state, &credentials),
            None
        );
        assert!(
            store
                .finish_dot_reply_files(&mut state, &credentials, completion)
                .is_err()
        );
        assert_eq!(
            state.messages(a.id).last().unwrap().delivery,
            Delivery::Unknown
        );
    }
}

#[test]
fn live_signed_file_challenge_evidence_is_exact_current_claim_only() {
    for challenge in [true, false] {
        let (dir, store, mut state, a, mut credentials) = mixed_setup();
        let prepared = SignedFilePrepared::prepare(
            &state,
            &credentials,
            draft(&a, &dir),
            "caption",
            &BTreeSet::new(),
        )
        .unwrap();
        let receipts = prepared.receipts().to_vec();
        let claim = prepared
            .claim(
                &store,
                &mut state,
                &credentials,
                &SignedFileReview {
                    caption: "caption",
                    receipts: &receipts,
                    explicit_signed_transport: true,
                    blocked: &BTreeSet::new(),
                },
            )
            .unwrap();
        let worker = claim
            .authorize(&state, &credentials, &BTreeSet::new())
            .ok()
            .unwrap();
        let (root, witness) = challenge_once(challenge);
        let completion = worker.send_fixture(&AtomicBool::new(false), root);
        assert!(witness.join().unwrap().line.starts_with("GET "));
        assert_eq!(
            completion.current_dot_challenge_account(&state, &credentials),
            challenge.then_some(a.id)
        );
        let mut stale = state.clone();
        stale
            .conversations
            .get_mut(&a.id)
            .unwrap()
            .messages
            .last_mut()
            .unwrap()
            .delivery = Delivery::Unknown;
        assert_eq!(
            completion.current_dot_challenge_account(&stale, &credentials),
            None
        );
        credentials.set(a.id, "fixture-replaced".into()).unwrap();
        assert_eq!(
            completion.current_dot_challenge_account(&state, &credentials),
            None
        );
        assert!(
            store
                .finish_dot_signed_files(&mut state, &credentials, completion)
                .is_err()
        );
        assert_eq!(
            state.messages(a.id).last().unwrap().delivery,
            Delivery::Unknown
        );
    }
}

#[test]
fn reply_text_challenge_evidence_is_exact_current_claim_only() {
    for challenge in [true, false] {
        let (_dir, store, mut state, a, mut credentials, target) = reply_files_setup();
        let reply =
            crate::dot_reply_send::ReplyDraft::prepare(&state, &credentials, a.id, target).unwrap();
        let claim = store
            .claim_dot_reply(&mut state, &credentials, reply, "literal".into(), false)
            .unwrap();
        let completion = claim.complete_fixture(Err(if challenge {
            Error::DotChallenge
        } else {
            Error::Http(403)
        }));
        assert_eq!(
            completion.current_dot_challenge_account(&state, &credentials),
            challenge.then_some(a.id)
        );
        let mut stale = state.clone();
        stale
            .conversations
            .get_mut(&a.id)
            .unwrap()
            .messages
            .last_mut()
            .unwrap()
            .delivery = Delivery::Unknown;
        assert_eq!(
            completion.current_dot_challenge_account(&stale, &credentials),
            None
        );
        credentials.set(a.id, "fixture-replaced".into()).unwrap();
        assert_eq!(
            completion.current_dot_challenge_account(&state, &credentials),
            None
        );
        assert_eq!(
            store
                .finish_dot_reply(&mut state, &credentials, completion)
                .unwrap(),
            Delivery::Unknown
        );
    }
}

#[test]
fn stale_file_report_downgrade_preserves_original_failure_and_never_accepts() {
    let (dir, store, mut state, a, _credentials) = mixed_setup();
    // Build a genuine immutable approval without transport.
    let prepared = draft(&a, &dir);
    let mut expected = message();
    expected.dot_file_upload =
        Some(DotFileJournal::new(&a, &expected.text, prepared.receipts()).unwrap());
    state.append(a.id, expected.clone()).unwrap();
    store.save(&state).unwrap();
    let count = prepared.receipts().len();
    let receipt = FileProgress::new(count, &expected).finish(Ok(SendOutcome::Accepted {
        remote_id: Some("fixture-accepted".into()),
    }));
    let downgraded = receipt.invalidate_route();
    assert!(downgraded.matches(&expected));
    assert!(downgraded.diagnostic().is_none());
    assert!(matches!(
        store.finish_dot_file_report(&mut state, a.id, &expected, downgraded),
        Err(Error::Conflict)
    ));
    assert_eq!(
        state.messages(a.id).last().unwrap().delivery,
        Delivery::Unknown
    );
    for error in [Error::DotChallenge, Error::Http(403), Error::Cancelled] {
        let is_challenge = matches!(&error, Error::DotChallenge);
        let report = FileProgress::new(count, &expected).finish(Err(error));
        let diagnostic = *report.diagnostic().unwrap();
        let downgraded = report.invalidate_route();
        assert_eq!(downgraded.diagnostic(), Some(&diagnostic));
        assert_eq!(
            downgraded.reported_dot_challenge_for(&expected),
            is_challenge
        );
        assert!(downgraded.matches(&expected));
    }
}

fn attachment_challenge_setup() -> (
    tempfile::TempDir,
    Store,
    Snapshot,
    Account,
    Credentials,
    crate::active_route::WorkerRoutePin,
    std::sync::Arc<AtomicBool>,
    Id,
    Id,
) {
    let (dir, store, mut state, a, creds) = mixed_setup();
    let mut other = a.clone();
    other.id = Id::new_v4();
    other.remote_room = Some("fixture-challenge-other-room".into());
    state.add_account(other.clone()).unwrap();
    let first = state
        .add_schedule(
            crate::schedule::Schedule::new(a.clone(), "first", "prompt", 0, 1, Some(10)).unwrap(),
        )
        .unwrap();
    let second = state
        .add_schedule(
            crate::schedule::Schedule::new(other, "other", "prompt", 0, 1, Some(10)).unwrap(),
        )
        .unwrap();
    store.save(&state).unwrap();
    let pin = crate::active_route::WorkerRoutePin::capture(
        &state,
        &creds,
        a.id,
        crate::active_route::RouteUse::Direct,
    )
    .unwrap();
    let lease = pin.cancellation();
    (dir, store, state, a, creds, pin, lease, first, second)
}

#[test]
fn atomic_file_challenge_actual_loopback_and_generic_403_control() {
    for challenge in [true, false] {
        let (dir, store, mut state, a, creds, pin, lease, first, other) =
            attachment_challenge_setup();
        let prepared = draft(&a, &dir);
        let receipts = prepared.receipts().to_vec();
        let journal = DotFileJournal::new(&a, "literal", &receipts).unwrap();
        let expected = Message::new_dot_file(&a, "literal".into(), journal).unwrap();
        let approved = prepared.approve(&a, &expected, &receipts, true).unwrap();
        store
            .claim_dot_file_message(&mut state, a.id, expected.clone())
            .unwrap();
        let (root, witness) = challenge_once(challenge);
        let report = approved.send_room_inner_report(
            &a,
            &expected,
            Some("fixture-room-token"),
            &lease,
            root,
        );
        assert!(witness.join().unwrap().line.starts_with("GET "));
        let bytes = std::fs::read(store.path()).unwrap();
        let result = store.finish_dot_file_challenge(
            &mut state,
            &creds,
            &pin,
            Some(&lease),
            &expected,
            &report,
        );
        if challenge {
            assert_eq!(result.unwrap(), 1);
            let row = state.messages(a.id).last().unwrap();
            assert_eq!(row.delivery, Delivery::Unknown);
            assert_eq!(
                row.dot_file_upload.as_ref().unwrap().last_failure.as_ref(),
                report.diagnostic()
            );
            assert_eq!(
                row.dot_file_upload
                    .as_ref()
                    .unwrap()
                    .last_failure
                    .as_ref()
                    .unwrap()
                    .cause,
                FileFailureCause::Challenge
            );
            assert!(
                state
                    .schedules
                    .iter()
                    .find(|s| s.id == first)
                    .unwrap()
                    .next_at_ms
                    .is_none()
            );
            let durable: Snapshot =
                serde_json::from_slice(&std::fs::read(store.path()).unwrap()).unwrap();
            assert_eq!(durable.messages(a.id), state.messages(a.id));
            assert_eq!(durable.schedules, state.schedules);
        } else {
            assert!(matches!(result, Err(Error::Conflict)));
            assert_eq!(std::fs::read(store.path()).unwrap(), bytes);
            assert_eq!(
                state.messages(a.id).last().unwrap().delivery,
                Delivery::Sending
            );
            assert!(
                state
                    .schedules
                    .iter()
                    .find(|s| s.id == first)
                    .unwrap()
                    .next_at_ms
                    .is_some()
            );
        }
        assert!(
            state
                .schedules
                .iter()
                .find(|s| s.id == other)
                .unwrap()
                .next_at_ms
                .is_some()
        );
    }
}

#[test]
fn atomic_attachment_challenge_rejects_stale_row_lease_credential_and_prior() {
    for mode in [
        "image-current",
        "image-generic",
        "file-current",
        "file-lease",
        "file-creds",
        "file-row",
        "file-duplicate",
        "file-cancel",
        "file-disk",
    ] {
        let (dir, store, mut state, a, mut creds, pin, lease, first, other) =
            attachment_challenge_setup();
        let is_image = mode.starts_with("image");
        let expected = if is_image {
            let message =
                Message::new_dot_image(&a, "literal".into(), mixed_image().receipt().clone())
                    .unwrap();
            store
                .claim_dot_image_message(&mut state, a.id, message.clone())
                .unwrap();
            message
        } else {
            let prepared = draft(&a, &dir);
            let journal = DotFileJournal::new(&a, "literal", prepared.receipts()).unwrap();
            let message = Message::new_dot_file(&a, "literal".into(), journal).unwrap();
            store
                .claim_dot_file_message(&mut state, a.id, message.clone())
                .unwrap();
            message
        };
        let foreign = std::sync::Arc::new(AtomicBool::new(false));
        if mode == "file-creds" {
            creds.set(a.id, "fixture-replacement".into()).unwrap();
        }
        if mode == "file-row" {
            state
                .conversations
                .get_mut(&a.id)
                .unwrap()
                .messages
                .last_mut()
                .unwrap()
                .text
                .push('!');
        }
        if mode == "file-duplicate" {
            state
                .conversations
                .get_mut(&a.id)
                .unwrap()
                .messages
                .push(expected.clone());
        }
        if mode == "file-cancel" {
            lease.store(true, std::sync::atomic::Ordering::Release);
        }
        if mode == "file-disk" {
            let mut disk: Snapshot =
                serde_json::from_slice(&std::fs::read(store.path()).unwrap()).unwrap();
            disk.schedules
                .iter_mut()
                .find(|s| s.id == first)
                .unwrap()
                .name = "changed fixture".into();
            std::fs::write(store.path(), serde_json::to_vec(&disk).unwrap()).unwrap();
        }
        let bytes = std::fs::read(store.path()).unwrap();
        let result = if is_image {
            let result = Err(if mode == "image-generic" {
                Error::Http(403)
            } else {
                Error::DotChallenge
            });
            store.finish_dot_image_challenge(
                &mut state,
                &creds,
                &pin,
                Some(&lease),
                &expected,
                &result,
            )
        } else {
            let report = FileProgress::new(
                expected.dot_file_upload.as_ref().unwrap().files.len(),
                &expected,
            )
            .finish(Err(Error::DotChallenge));
            store.finish_dot_file_challenge(
                &mut state,
                &creds,
                &pin,
                Some(if mode == "file-lease" {
                    &foreign
                } else {
                    &lease
                }),
                &expected,
                &report,
            )
        };
        if mode.ends_with("current") {
            assert_eq!(result.unwrap(), 1);
            assert_eq!(
                state.messages(a.id).last().unwrap().delivery,
                Delivery::Unknown
            );
            assert!(
                state
                    .schedules
                    .iter()
                    .find(|s| s.id == first)
                    .unwrap()
                    .next_at_ms
                    .is_none()
            );
        } else {
            assert!(result.is_err(), "{mode}");
            assert_eq!(std::fs::read(store.path()).unwrap(), bytes);
            assert!(
                state
                    .schedules
                    .iter()
                    .find(|s| s.id == first)
                    .unwrap()
                    .next_at_ms
                    .is_some()
            );
        }
        assert!(
            state
                .schedules
                .iter()
                .find(|s| s.id == other)
                .unwrap()
                .next_at_ms
                .is_some()
        );
    }
}

#[test]
fn atomic_ordinary_file_challenge_does_not_reinterpret_signed_or_reply_intent() {
    for mode in ["signed", "reply"] {
        let (dir, store, mut state, a, creds, pin, lease, first, _) = attachment_challenge_setup();
        let expected = if mode == "signed" {
            let prepared = SignedFilePrepared::prepare(
                &state,
                &creds,
                draft(&a, &dir),
                "caption",
                &BTreeSet::new(),
            )
            .unwrap();
            let receipts = prepared.receipts().to_vec();
            prepared
                .claim(
                    &store,
                    &mut state,
                    &creds,
                    &SignedFileReview {
                        caption: "caption",
                        receipts: &receipts,
                        explicit_signed_transport: true,
                        blocked: &BTreeSet::new(),
                    },
                )
                .unwrap()
                .message()
                .clone()
        } else {
            let mut source = Message::new(
                Role::Assistant,
                "fixture source".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap();
            source.remote_id = Some("fixture-target".into());
            let target = source.id;
            state.append(a.id, source).unwrap();
            store.save(&state).unwrap();
            reply_files_claim(&dir, &store, &mut state, &a, &creds, target, "caption")
                .message()
                .clone()
        };
        let report = FileProgress::new(
            expected.dot_file_upload.as_ref().unwrap().files.len(),
            &expected,
        )
        .finish(Err(Error::DotChallenge));
        let prior = std::fs::read(store.path()).unwrap();
        assert!(report.reported_dot_challenge_for(&expected));
        assert!(matches!(
            store.finish_dot_file_challenge(
                &mut state,
                &creds,
                &pin,
                Some(&lease),
                &expected,
                &report
            ),
            Err(Error::Conflict)
        ));
        assert_eq!(std::fs::read(store.path()).unwrap(), prior);
        assert!(
            state
                .schedules
                .iter()
                .find(|s| s.id == first)
                .unwrap()
                .next_at_ms
                .is_some()
        );
    }
}

#[test]
fn atomic_typed_signed_and_reply_file_challenge_exact_current_or_no_write() {
    enum Completion {
        Signed(Box<SignedFileCompletion>),
        Reply(Box<ReplyFileCompletion>),
    }
    for transport in ["signed", "reply"] {
        for mode in [
            "current",
            "generic403",
            "foreign-lease",
            "cancelled",
            "credential",
            "stale-row",
            "stale-disk",
        ] {
            let (dir, store, mut state, a, mut creds, pin, lease, first, other) =
                attachment_challenge_setup();
            let blocked = BTreeSet::new();
            let (root, witness) = challenge_once(mode != "generic403");
            let (completion, expected) = if transport == "signed" {
                let prepared = SignedFilePrepared::prepare(
                    &state,
                    &creds,
                    draft(&a, &dir),
                    "caption",
                    &blocked,
                )
                .unwrap();
                let receipts = prepared.receipts().to_vec();
                let claim = prepared
                    .claim(
                        &store,
                        &mut state,
                        &creds,
                        &SignedFileReview {
                            caption: "caption",
                            receipts: &receipts,
                            explicit_signed_transport: true,
                            blocked: &blocked,
                        },
                    )
                    .unwrap();
                let expected = claim.message().clone();
                let worker = claim.authorize(&state, &creds, &blocked).ok().unwrap();
                (
                    Completion::Signed(Box::new(worker.send_fixture(&lease, root))),
                    expected,
                )
            } else {
                let mut source = Message::new(
                    Role::Assistant,
                    "fixture source".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap();
                source.remote_id = Some("fixture-typed-target".into());
                let target = source.id;
                state.append(a.id, source).unwrap();
                store.save(&state).unwrap();
                let claim =
                    reply_files_claim(&dir, &store, &mut state, &a, &creds, target, "caption");
                let expected = claim.message().clone();
                let worker = claim.authorize(&state, &creds, &blocked).ok().unwrap();
                (
                    Completion::Reply(Box::new(worker.send_fixture(&lease, root))),
                    expected,
                )
            };
            assert!(witness.join().unwrap().line.starts_with("GET "));
            let diagnostic = match &completion {
                Completion::Signed(completion) => completion.diagnostic(),
                Completion::Reply(completion) => completion.diagnostic(),
            }
            .copied()
            .unwrap();
            assert_eq!(
                diagnostic.cause,
                if mode == "generic403" {
                    FileFailureCause::Http(403)
                } else {
                    FileFailureCause::Challenge
                }
            );
            if mode == "cancelled" {
                lease.store(true, std::sync::atomic::Ordering::Release);
            }
            if mode == "credential" {
                creds.set(a.id, "replacement-fixture-token".into()).unwrap();
            }
            if mode == "stale-row" {
                state
                    .conversations
                    .get_mut(&a.id)
                    .unwrap()
                    .messages
                    .last_mut()
                    .unwrap()
                    .text
                    .push('!');
            }
            if mode == "stale-disk" {
                let mut disk: Snapshot =
                    serde_json::from_slice(&std::fs::read(store.path()).unwrap()).unwrap();
                disk.schedules
                    .iter_mut()
                    .find(|s| s.id == first)
                    .unwrap()
                    .name = "external fixture".into();
                std::fs::write(store.path(), serde_json::to_vec(&disk).unwrap()).unwrap();
            }
            let foreign = std::sync::Arc::new(AtomicBool::new(false));
            let current_lease = if mode == "foreign-lease" {
                &foreign
            } else {
                &lease
            };
            let finish = |state: &mut Snapshot| match &completion {
                Completion::Signed(completion) => store.finish_dot_signed_file_challenge(
                    state,
                    &creds,
                    &pin,
                    Some(current_lease),
                    completion,
                ),
                Completion::Reply(completion) => store.finish_dot_reply_file_challenge(
                    state,
                    &creds,
                    &pin,
                    Some(current_lease),
                    completion,
                ),
            };
            let before = std::fs::read(store.path()).unwrap();
            let result = finish(&mut state);
            if mode == "current" {
                assert_eq!(result.unwrap(), 1);
                let row = state.messages(a.id).last().unwrap();
                assert_eq!(row.delivery, Delivery::Unknown);
                assert_eq!(row.id, expected.id);
                let mut original_journal = expected.dot_file_upload.clone().unwrap();
                original_journal.last_failure = Some(diagnostic);
                assert_eq!(row.dot_file_upload, Some(original_journal));
                assert!(
                    state
                        .schedules
                        .iter()
                        .find(|s| s.id == first)
                        .unwrap()
                        .next_at_ms
                        .is_none()
                );
                let committed = std::fs::read(store.path()).unwrap();
                let disk: Snapshot = serde_json::from_slice(&committed).unwrap();
                assert_eq!(disk.messages(a.id), state.messages(a.id));
                assert_eq!(disk.schedules, state.schedules);
                assert!(finish(&mut state).is_err());
                assert_eq!(std::fs::read(store.path()).unwrap(), committed);
            } else {
                assert!(result.is_err(), "{transport}/{mode}");
                assert_eq!(std::fs::read(store.path()).unwrap(), before);
                assert!(
                    state
                        .schedules
                        .iter()
                        .find(|s| s.id == first)
                        .unwrap()
                        .next_at_ms
                        .is_some()
                );
            }
            assert!(
                state
                    .schedules
                    .iter()
                    .find(|s| s.id == other)
                    .unwrap()
                    .next_at_ms
                    .is_some()
            );
        }
    }
}

#[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
#[test]
fn desktop_reply_challenge_fixture_requires_designated_synthetic_claim() {
    for changed in [
        None,
        Some("name"),
        Some("profile"),
        Some("room"),
        Some("workspace"),
        Some("credential"),
        Some("proxy"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut state = Snapshot::default();
        let mut account = Account::new(
            if changed == Some("name") {
                "other-fixture"
            } else {
                "fixture-reply-challenge"
            },
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some(
            if changed == Some("profile") {
                "other-profile"
            } else {
                "fixture-reply-challenge-profile"
            }
            .into(),
        );
        account.remote_room = Some(
            if changed == Some("room") {
                "other-room"
            } else {
                "fixture-reply-challenge-room"
            }
            .into(),
        );
        account.dot_account_id = Some(
            if changed == Some("workspace") {
                "other-workspace"
            } else {
                "fixture-reply-challenge-workspace"
            }
            .into(),
        );
        if changed == Some("proxy") {
            account.proxy = Some("http://127.0.0.1:1".into());
        }
        state.add_account(account.clone()).unwrap();
        let mut source =
            Message::new(Role::Assistant, "source".into(), None, Delivery::Accepted).unwrap();
        source.remote_id = Some("remote-fixture-source".into());
        let target = source.id;
        state.append(account.id, source).unwrap();
        store.save(&state).unwrap();
        let mut credentials = Credentials::default();
        credentials
            .set(
                account.id,
                if changed == Some("credential") {
                    "other-token"
                } else {
                    "synthetic-reply-challenge-token"
                }
                .into(),
            )
            .unwrap();
        let draft =
            crate::dot_reply_send::ReplyDraft::prepare(&state, &credentials, account.id, target)
                .unwrap();
        let claim = store
            .claim_dot_reply(&mut state, &credentials, draft, "literal".into(), false)
            .unwrap();
        let completion = claim.challenge_before_transport_fixture();
        if changed.is_none() {
            let completion = completion.unwrap();
            assert_eq!(
                completion.current_dot_challenge_account(&state, &credentials),
                Some(account.id)
            );
            assert_eq!(
                store
                    .finish_dot_reply(&mut state, &credentials, completion)
                    .unwrap(),
                Delivery::Unknown
            );
        } else {
            assert!(matches!(completion, Err(Error::Conflict)));
            assert_eq!(
                state.messages(account.id).last().unwrap().delivery,
                Delivery::Sending
            );
        }
    }
}

#[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
fn desktop_file_challenge_setup(
    changed: Option<&str>,
) -> (tempfile::TempDir, Store, Snapshot, Account, Credentials, Id) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut account = Account::new(
        if changed == Some("name") {
            "other-fixture"
        } else {
            "fixture-file-challenge"
        },
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    account.remote_profile = Some(
        if changed == Some("profile") {
            "other-profile"
        } else {
            "fixture-file-challenge-profile"
        }
        .into(),
    );
    account.remote_room = Some(
        if changed == Some("room") {
            "other-room"
        } else {
            "fixture-file-challenge-room"
        }
        .into(),
    );
    account.dot_account_id = Some(
        if changed == Some("workspace") {
            "other-workspace"
        } else {
            "fixture-file-challenge-workspace"
        }
        .into(),
    );
    if changed == Some("proxy") {
        account.proxy = Some("http://127.0.0.1:1".into());
    }
    let mut state = Snapshot::default();
    state.add_account(account.clone()).unwrap();
    let mut source = Message::new(
        Role::Assistant,
        "fixture source".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    source.remote_id = Some("fixture-file-challenge-source".into());
    let target = source.id;
    state.append(account.id, source).unwrap();
    store.save(&state).unwrap();
    let mut credentials = Credentials::default();
    credentials
        .set(
            account.id,
            if changed == Some("credential") {
                "other-token"
            } else {
                "synthetic-file-challenge-token"
            }
            .into(),
        )
        .unwrap();
    (dir, store, state, account, credentials, target)
}

#[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
fn assert_desktop_file_challenge_diagnostic(diagnostic: Option<&FileSendDiagnostic>, count: usize) {
    assert_eq!(
        diagnostic,
        Some(&FileSendDiagnostic {
            phase: FileSendPhase::Preflight,
            confirmed_uploads: 0,
            total_files: count,
            cause: FileFailureCause::Challenge,
        })
    );
}

#[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
#[test]
fn desktop_raw_file_challenge_fixture_requires_exact_designated_synthetic_claim() {
    for changed in [
        None,
        Some("name"),
        Some("profile"),
        Some("room"),
        Some("workspace"),
        Some("credential"),
        Some("proxy"),
        Some("expected"),
        Some("account"),
    ] {
        let (dir, store, mut state, a, creds, _) = desktop_file_challenge_setup(changed);
        let prepared = draft(&a, &dir);
        let receipts = prepared.receipts().to_vec();
        let journal = DotFileJournal::new(&a, "literal", &receipts).unwrap();
        let expected = Message::new_dot_file(&a, "literal".into(), journal).unwrap();
        let approved = prepared.approve(&a, &expected, &receipts, true).unwrap();
        store
            .claim_dot_file_message(&mut state, a.id, expected.clone())
            .unwrap();
        let mut supplied = expected.clone();
        if changed == Some("expected") {
            supplied.text.push('!');
        }
        let mut supplied_account = a.clone();
        if changed == Some("account") {
            supplied_account.base_url = "https://example.invalid".into();
        }
        let secret = creds.get(a.id).unwrap();
        let result = approved.challenge_before_transport_fixture(
            &supplied_account,
            &supplied,
            secret.as_str(),
        );
        if changed.is_none() {
            let report = result.unwrap();
            assert!(report.reported_dot_challenge_for(&expected));
            assert_desktop_file_challenge_diagnostic(report.diagnostic(), receipts.len());
            assert!(matches!(
                store.finish_dot_file_report(&mut state, a.id, &expected, report),
                Err(Error::DotChallenge)
            ));
            assert_eq!(
                state.messages(a.id).last().unwrap().delivery,
                Delivery::Unknown
            );
        } else {
            assert!(matches!(result, Err(Error::Conflict)));
            assert_eq!(
                state.messages(a.id).last().unwrap().delivery,
                Delivery::Sending
            );
        }
    }
}

#[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
#[test]
fn desktop_admitted_file_challenge_fixtures_require_exact_synthetic_credential() {
    for changed in [None, Some("credential"), Some("profile")] {
        for mode in ["mixed", "signed", "reply"] {
            let (dir, store, mut state, a, creds, target) = desktop_file_challenge_setup(changed);
            let blocked = BTreeSet::new();
            match mode {
                "mixed" => {
                    let prepared =
                        mixed_prepare(&state, &creds, &a, &dir, "caption", mixed_image());
                    let receipts = prepared.receipts().to_vec();
                    let claim = prepared
                        .claim(
                            &store,
                            &mut state,
                            &creds,
                            &MixedBatchReview {
                                caption: "caption",
                                receipts: &receipts,
                                explicit_confirm: true,
                                blocked: &blocked,
                            },
                        )
                        .unwrap();
                    let expected = claim.message().clone();
                    let worker = claim.authorize(&state, &creds, &blocked).unwrap();
                    let result = worker.challenge_before_transport_fixture();
                    if changed.is_none() {
                        let report = result.unwrap();
                        assert!(report.reported_dot_challenge_for(&expected));
                        assert_desktop_file_challenge_diagnostic(
                            report.diagnostic(),
                            receipts.len(),
                        );
                        assert!(matches!(
                            store.finish_dot_file_report(&mut state, a.id, &expected, report),
                            Err(Error::DotChallenge)
                        ));
                    } else {
                        assert!(matches!(result, Err(Error::Conflict)));
                    }
                }
                "signed" => {
                    let prepared = SignedFilePrepared::prepare(
                        &state,
                        &creds,
                        draft(&a, &dir),
                        "caption",
                        &blocked,
                    )
                    .unwrap();
                    let receipts = prepared.receipts().to_vec();
                    let claim = prepared
                        .claim(
                            &store,
                            &mut state,
                            &creds,
                            &SignedFileReview {
                                caption: "caption",
                                receipts: &receipts,
                                explicit_signed_transport: true,
                                blocked: &blocked,
                            },
                        )
                        .unwrap();
                    let worker = claim.authorize(&state, &creds, &blocked).ok().unwrap();
                    let result = worker.challenge_before_transport_fixture();
                    if changed.is_none() {
                        let completion = result.unwrap();
                        assert_eq!(
                            completion.current_dot_challenge_account(&state, &creds),
                            Some(a.id)
                        );
                        assert_desktop_file_challenge_diagnostic(
                            completion.diagnostic(),
                            receipts.len(),
                        );
                        assert!(matches!(
                            store.finish_dot_signed_files(&mut state, &creds, completion),
                            Err(Error::DotChallenge)
                        ));
                    } else {
                        assert!(matches!(result, Err(Error::Conflict)));
                    }
                }
                "reply" => {
                    let claim =
                        reply_files_claim(&dir, &store, &mut state, &a, &creds, target, "caption");
                    let count = claim
                        .message()
                        .dot_file_upload
                        .as_ref()
                        .unwrap()
                        .files
                        .len();
                    let worker = claim.authorize(&state, &creds, &blocked).ok().unwrap();
                    let result = worker.challenge_before_transport_fixture();
                    if changed.is_none() {
                        let completion = result.unwrap();
                        assert_eq!(
                            completion.current_dot_challenge_account(&state, &creds),
                            Some(a.id)
                        );
                        assert_desktop_file_challenge_diagnostic(completion.diagnostic(), count);
                        assert!(matches!(
                            store.finish_dot_reply_files(&mut state, &creds, completion),
                            Err(Error::DotChallenge)
                        ));
                    } else {
                        assert!(matches!(result, Err(Error::Conflict)));
                    }
                }
                _ => unreachable!(),
            }
            assert_eq!(
                state.messages(a.id).last().unwrap().delivery,
                if changed.is_none() {
                    Delivery::Unknown
                } else {
                    Delivery::Sending
                }
            );
        }
    }
}

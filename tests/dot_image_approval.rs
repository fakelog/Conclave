//! Local image-only durable approval and receipt guards; no provider I/O.
use conclave::{
    Account, Delivery, DotImageApproval, Error, Message, Provider, Role, SendOutcome, Snapshot,
    Store, attachment::PreparedImage,
};

fn fixture() -> (Account, PreparedImage) {
    let mut account =
        Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    account.remote_profile = Some("profile".into());
    account.remote_room = Some("room".into());
    let mut raw = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(2, 3, image::Rgb([5, 50, 100]))
        .write_to(&mut raw, image::ImageFormat::Png)
        .unwrap();
    (account, PreparedImage::decode(&raw.into_inner()).unwrap())
}

#[test]
fn empty_dot_image_requires_exact_authorization_and_persists_literal_caption() {
    let (a, image) = fixture();
    let receipt = image.receipt().clone();
    assert!(Message::new(Role::User, String::new(), None, Delivery::Sending).is_err());
    assert!(Message::new(Role::User, " ".into(), None, Delivery::Sending).is_err());
    let non_dot = Account::new(
        "fixture",
        Provider::OpenAiCompatible,
        Provider::OpenAiCompatible.default_url(),
        "model",
    )
    .unwrap();
    assert!(Message::new_dot_image(&non_dot, String::new(), receipt.clone()).is_err());
    let empty = Message::new_dot_image(&a, String::new(), receipt.clone()).unwrap();
    let whitespace = Message::new_dot_image(&a, " \t\n".into(), receipt.clone()).unwrap();
    assert_ne!(empty.dot_image_approval, whitespace.dot_image_approval);
    assert_eq!(empty.text, "");
    assert_eq!(whitespace.text, " \t\n");
    assert_eq!(empty.image.as_ref(), Some(&receipt));
    let approval = empty.dot_image_approval.as_ref().unwrap();
    assert_eq!(approval.approval_sha256().len(), 64);
    assert!(approval.matches(&a, "", &receipt).unwrap());
    assert!(!approval.matches(&a, "changed", &receipt).unwrap());

    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut state = Snapshot::default();
    state.add_account(a.clone()).unwrap();
    let mut legacy =
        Message::new(Role::User, "legacy caption".into(), None, Delivery::Unknown).unwrap();
    legacy.image = Some(receipt.clone());
    state.append(a.id, legacy).unwrap();
    store.save(&state).unwrap();
    assert_eq!(store.load().unwrap().messages(a.id).len(), 1);

    store
        .claim_dot_image_message(&mut state, a.id, empty.clone())
        .unwrap();
    assert!(
        store
            .claim_dot_image_message(&mut state, a.id, whitespace.clone())
            .is_err()
    );
    let loaded = store.load().unwrap();
    let row = loaded.messages(a.id).last().unwrap();
    assert_eq!(row.delivery, Delivery::Unknown); // crash recovery, no resend
    assert_eq!(row.text, "");
    assert_eq!(row.dot_image_approval, empty.dot_image_approval);

    for mutate in [
        |m: &mut Message| m.text = "tampered caption".into(),
        |m: &mut Message| m.image.as_mut().unwrap().width = 9,
        |m: &mut Message| m.dot_image_approval = None,
        |m: &mut Message| m.image = None,
    ] {
        let mut bad = state.clone();
        mutate(
            bad.conversations
                .get_mut(&a.id)
                .unwrap()
                .messages
                .last_mut()
                .unwrap(),
        );
        assert!(bad.validate().is_err());
    }

    assert!(matches!(
        store.finish_dot_image_message(
            &mut state,
            a.id,
            &empty,
            Ok(SendOutcome::Accepted {
                remote_id: Some("remote-image".into())
            })
        ),
        Ok(SendOutcome::Accepted { .. })
    ));
    assert_eq!(state.messages(a.id).last().unwrap().text, "");
    store
        .claim_dot_image_message(&mut state, a.id, whitespace.clone())
        .unwrap();
    // A duplicate/ambiguous ACK is not accepted and not silently retried.
    assert!(matches!(
        store.finish_dot_image_message(
            &mut state,
            a.id,
            &whitespace,
            Ok(SendOutcome::Accepted {
                remote_id: Some("remote-image".into())
            })
        ),
        Err(Error::Protocol)
    ));
    let row = state.messages(a.id).last().unwrap();
    assert_eq!(row.delivery, Delivery::Unknown);
    assert_eq!(row.text, " \t\n");
    assert!(row.remote_id.is_none());
    let stored = std::fs::read_to_string(store.path()).unwrap();
    assert!(stored.contains("dot_image_approval"));
    assert!(!stored.contains("data:image/png;base64"));
    assert!(!stored.contains("fixture.png"));
}

#[test]
fn image_approval_rejects_wrong_route_receipt_and_legacy_empty() {
    let (a, image) = fixture();
    let receipt = image.receipt().clone();
    let mut other = a.clone();
    other.remote_room = Some("other-room".into());
    let approval = DotImageApproval::new(&a, "", &receipt).unwrap();
    assert!(!approval.matches(&other, "", &receipt).unwrap());
    let mut wrong = receipt.clone();
    wrong.sha256 = "0".repeat(64);
    assert!(!approval.matches(&a, "", &wrong).unwrap());
    let mut state = Snapshot::default();
    state.add_account(a.clone()).unwrap();
    let mut legacy = Message::new(Role::User, "caption".into(), None, Delivery::Unknown).unwrap();
    legacy.image = Some(receipt);
    legacy.text.clear();
    state.append(a.id, legacy).unwrap();
    assert!(state.validate().is_err());
}

#[test]
fn dot_approved_image_cannot_be_reused_by_non_dot_adapter() {
    let (a, image) = fixture();
    let row = Message::new_dot_image(&a, String::new(), image.receipt().clone()).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
    let other = Account::new("other", Provider::OpenAiCompatible, &endpoint, "model").unwrap();
    let adapter = conclave::Adapter::for_account(&other).unwrap();
    let result = adapter.send_image(
        &other,
        Some("synthetic-local-fixture"),
        std::slice::from_ref(&row),
        image.approve(&image.receipt().sha256).unwrap(),
        row.id,
        &std::sync::atomic::AtomicBool::new(false),
    );
    assert!(matches!(result, Err(Error::Conflict)));
    assert!(listener.accept().is_err());
}

//! Synthetic exact send claims and callback evidence, no transport.
use super::*;
use conclave::{
    active_route::{RouteUse, WorkerRoutePin},
    dot_reply_send::ReplyDraft,
    schedule::Schedule,
};
use gpui::test::TestWindowExt;
use gpui_kit::TestAppContext;
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    Current,
    Generic403,
    PauseFailure,
    Replacement,
    Rekey,
    WrongImage,
}
#[::core::prelude::v1::test]
fn native_image_send_reported_challenge_exact_worker_and_failed_pause() {
    for case in [
        Case::Current,
        Case::Generic403,
        Case::PauseFailure,
        Case::Replacement,
        Case::Rekey,
        Case::WrongImage,
    ] {
        std::thread::Builder::new()
            .name(format!("image-challenge-{case:?}"))
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise(false, case))
            .unwrap()
            .join()
            .unwrap();
    }
}
#[::core::prelude::v1::test]
fn native_reply_send_reported_challenge_exact_worker_and_failed_pause() {
    for case in [
        Case::Current,
        Case::PauseFailure,
        Case::Replacement,
        Case::Rekey,
    ] {
        std::thread::Builder::new()
            .name(format!("reply-challenge-{case:?}"))
            .stack_size(64 * 1024 * 1024)
            .spawn(move || exercise(true, case))
            .unwrap()
            .join()
            .unwrap();
    }
}
fn fixture_image() -> conclave::attachment::PreparedImage {
    use image::ImageEncoder as _;
    let mut bytes = Vec::new();
    image::codecs::png::PngEncoder::new(&mut bytes)
        .write_image(&[20, 60, 100, 128], 1, 1, image::ExtendedColorType::Rgba8)
        .unwrap();
    conclave::attachment::PreparedImage::decode(&bytes).unwrap()
}
fn exercise(reply: bool, case: Case) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workspace.json");
    let store = Store::new(path.clone()).lock().unwrap();
    // The image and unrelated account have an unaccepted private proxy.
    // The Reply fixture is designated by the core sealed synthetic claim,
    // has no transport invocation at all, and forbids GUI dispatch.
    let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    proxy.set_nonblocking(true).unwrap();
    let make = |name: &str| {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(format!("{name}-profile"));
        a.remote_room = Some(format!("{name}-room"));
        a.dot_account_id = Some(format!("{name}-workspace"));
        a.proxy = Some(format!("http://{}", proxy.local_addr().unwrap()));
        a
    };
    let mut a = make(if reply {
        "fixture-reply-challenge"
    } else {
        "fixture-image-challenge"
    });
    if reply {
        a.proxy = None;
    }
    let b = make("fixture-other-challenge");
    let aid = a.id;
    let bid = b.id;
    let mut data = Snapshot::default();
    data.add_account(a.clone()).unwrap();
    data.add_account(b.clone()).unwrap();
    let mut source = Message::new(
        Role::Assistant,
        "Exact referenced row".into(),
        None,
        Delivery::Accepted,
    )
    .unwrap();
    source.remote_id = Some("synthetic-remote-reply-source".into());
    let target = source.id;
    data.append(aid, source).unwrap();
    let now = conclave::now_ms();
    let first = data
        .add_schedule(
            Schedule::new(a.clone(), "first", "saved first prompt", now, 20, Some(20)).unwrap(),
        )
        .unwrap();
    let second = data
        .add_schedule(
            Schedule::new(
                a.clone(),
                "second",
                "saved second prompt",
                now,
                40,
                Some(40),
            )
            .unwrap(),
        )
        .unwrap();
    let other = data
        .add_schedule(Schedule::new(b, "other", "unrelated prompt", now, 120, Some(120)).unwrap())
        .unwrap();
    let other_original = data
        .schedules
        .iter()
        .find(|s| s.id == other)
        .unwrap()
        .clone();
    let original_schedules = data.schedules.clone();
    store.save(&data).unwrap();
    let cell = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = cell.clone();
    let mut app = TestAppContext::build(
        gpui_kit::TestDispatcher::new(0),
        Some("exact-send-challenge"),
    );
    app.update(gpui_kit::init);
    let opening = app.update(move |cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Default::default(),
                    size: if matches!(case, Case::Current | Case::Generic403) {
                        size(px(1440.), px(900.))
                    } else {
                        size(px(1024.), px(768.))
                    },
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
    app.run_until_parked();
    let window = app.update(|cx| cx.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    app.update_window(window, |_, w, cx| {
        view.update(cx, |v, cx| {
            v.reply_test_forbid_dispatch = true;
            v.stop_dot_watch();
            v.set_group_watch(None);
            v.credentials
                .set(
                    aid,
                    if reply {
                        "synthetic-reply-challenge-token"
                    } else {
                        "synthetic-image-challenge-token"
                    }
                    .into(),
                )
                .unwrap();
            // Same original preclaim route and actual registered lease as
            // the production dispatch path, without constructing transport.
            let pin =
                WorkerRoutePin::capture(&v.data, &v.credentials, aid, RouteUse::Direct).unwrap();
            let lease = pin.cancellation();
            let (row, completion) = if reply {
                let draft = ReplyDraft::prepare(&v.data, &v.credentials, aid, target).unwrap();
                let claim = v
                    .store
                    .claim_dot_reply(
                        &mut v.data,
                        &v.credentials,
                        draft,
                        "exact reply".into(),
                        false,
                    )
                    .unwrap();
                let row = v.data.messages(aid).last().unwrap().clone();
                let completion = claim.challenge_before_transport_fixture().unwrap();
                (row, Some(completion))
            } else {
                let prepared = fixture_image();
                let row =
                    Message::new_dot_image(&a, "exact caption".into(), prepared.receipt().clone())
                        .unwrap();
                v.store
                    .claim_dot_image_message(&mut v.data, aid, row.clone())
                    .unwrap();
                (row, None)
            };
            assert_eq!(row.delivery, Delivery::Sending);
            v.busy.insert(aid, lease.clone());
            let raw = std::fs::read(&path).unwrap();
            let replacement = Arc::new(AtomicBool::new(false));
            match case {
                Case::Replacement => {
                    v.busy.insert(aid, replacement.clone());
                }
                Case::Rekey => {
                    v.credentials
                        .set(aid, "synthetic-rotated-token".into())
                        .unwrap();
                }
                Case::PauseFailure => {
                    std::fs::write(&path, b"invalid synthetic durable prior").unwrap();
                }
                _ => {}
            }
            if let Some(completion) = completion {
                v.finish_dot_reply_worker(&pin, completion, cx);
            } else {
                let mut expected = row.clone();
                if case == Case::WrongImage {
                    expected.text.push_str("wrong");
                }
                let result = Err(if case == Case::Generic403 {
                    Error::Http(403)
                } else {
                    Error::DotChallenge
                });
                v.finish_dot_image_worker(&pin, &expected, result, cx);
            }
            let current = v
                .data
                .messages(aid)
                .iter()
                .find(|m| m.id == row.id)
                .unwrap();
            assert!(current.remote_id.is_none());
            assert!(!v.dot_challenge_holds.blocks_automatic(bid));
            assert_eq!(
                v.data.schedules.iter().find(|s| s.id == other).unwrap(),
                &other_original
            );
            match case {
                Case::Current => {
                    assert!(v.busy.is_empty());
                    assert!(v.dot_challenge_holds.blocks_automatic(aid));
                    assert!(v.dot_challenge_holds.blocks_schedule(aid));
                    assert!(!v.dot_challenge_holds.schedule_pause_pending(aid));
                    assert_eq!(current.delivery, Delivery::Unknown);
                    assert!(v.status.contains("No retry"));
                    assert!(
                        v.data
                            .schedules
                            .iter()
                            .filter(|s| s.target.id == aid)
                            .all(|s| s.next_at_ms.is_none())
                    );
                    let disk: Snapshot =
                        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                    assert_eq!(
                        disk.messages(aid)
                            .iter()
                            .find(|m| m.id == row.id)
                            .unwrap()
                            .delivery,
                        Delivery::Unknown
                    );
                    assert!(
                        disk.schedules
                            .iter()
                            .filter(|s| s.target.id == aid)
                            .all(|s| s.next_at_ms.is_none())
                    );
                    assert_eq!(
                        disk.schedules.iter().find(|s| s.id == other).unwrap(),
                        &other_original
                    );
                }
                Case::PauseFailure => {
                    assert!(
                        v.busy
                            .get(&aid)
                            .is_some_and(|current| Arc::ptr_eq(current, &lease))
                    );
                    assert_eq!(current, &row);
                    assert!(v.dot_challenge_holds.blocks_automatic(aid));
                    assert!(v.dot_challenge_holds.schedule_pause_pending(aid));
                    assert!(
                        v.status.contains("before closing or restarting")
                            && v.status.contains("No retry")
                    );
                    assert_eq!(v.data.schedules, original_schedules);
                    assert_eq!(
                        std::fs::read(&path).unwrap(),
                        b"invalid synthetic durable prior"
                    );
                    // The real explicit Pause path must remain available
                    // despite the retained send lease; no reply/image retry.
                    std::fs::write(&path, &raw).unwrap();
                    v.navigate(Selection::Schedules, w, cx);
                    assert!(v.selection == Selection::Schedules);
                    for sid in [first, second] {
                        let schedule = v
                            .data
                            .schedules
                            .iter()
                            .find(|s| s.id == sid)
                            .unwrap()
                            .clone();
                        let action = v
                            .schedule_toggle_pin(&schedule)
                            .expect("explicit Pause despite in-flight lease");
                        v.execute_schedule_row_action(&action, w, cx);
                        assert!(
                            v.data
                                .schedules
                                .iter()
                                .find(|s| s.id == sid)
                                .unwrap()
                                .next_at_ms
                                .is_none()
                        );
                        assert!(
                            v.busy
                                .get(&aid)
                                .is_some_and(|current| Arc::ptr_eq(current, &lease))
                        );
                        assert_eq!(
                            v.dot_challenge_holds.schedule_pause_pending(aid),
                            sid == first
                        );
                    }
                    let disk: Snapshot =
                        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                    assert_eq!(
                        disk.messages(aid).iter().find(|m| m.id == row.id).unwrap(),
                        &row
                    );
                    assert!(
                        disk.schedules
                            .iter()
                            .filter(|s| s.target.id == aid)
                            .all(|s| s.next_at_ms.is_none())
                    );
                    assert_eq!(
                        disk.schedules.iter().find(|s| s.id == other).unwrap(),
                        &other_original
                    );
                }
                Case::Replacement => {
                    assert!(
                        v.busy
                            .get(&aid)
                            .is_some_and(|current| Arc::ptr_eq(current, &replacement))
                    );
                    assert_eq!(current, &row);
                    assert!(!v.dot_challenge_holds.blocks_automatic(aid));
                    assert_eq!(v.data.schedules, original_schedules);
                    assert_eq!(std::fs::read(&path).unwrap(), raw);
                }
                Case::Generic403 | Case::Rekey => {
                    assert!(v.busy.is_empty());
                    assert!(!v.dot_challenge_holds.blocks_automatic(aid));
                    assert_eq!(current.delivery, Delivery::Unknown);
                    assert_eq!(v.data.schedules, original_schedules);
                    let disk: Snapshot =
                        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                    assert_eq!(
                        disk.messages(aid)
                            .iter()
                            .find(|m| m.id == row.id)
                            .unwrap()
                            .delivery,
                        Delivery::Unknown
                    );
                    assert_eq!(disk.schedules, original_schedules);
                }
                Case::WrongImage => {
                    assert!(v.busy.is_empty());
                    assert_eq!(current, &row);
                    assert!(!v.dot_challenge_holds.blocks_automatic(aid));
                    assert_eq!(v.data.schedules, original_schedules);
                    assert_eq!(std::fs::read(&path).unwrap(), raw);
                }
            }
            // No operation has sent or synthesized an incoming reply.
            assert_eq!(v.data.messages(aid).len(), 2);
            assert_eq!(v.data.messages(aid)[0].id, target);
            assert!(v.data.messages(bid).is_empty());
            v.credentials.remove(aid);
            v.stop_dot_watch();
            v.set_group_watch(None);
            cx.notify();
        });
        w.render_frame(cx);
    })
    .unwrap();
    assert_eq!(
        proxy.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    app.run_until_parked();
    app.quit();
    app.run_until_parked();
}

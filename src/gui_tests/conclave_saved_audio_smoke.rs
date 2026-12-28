//! Actual native pointer admission witness for immutable saved WAV. No
//! Probe/Play action is sent to a real daemon, socket or device.
use super::{DotPane, DotSavedPreview, View};
use conclave::{
    Account, Credentials, Provider, Snapshot, Store,
    dot::{downloaded_audio_for_desktop_fixture, normalize_message_for_desktop_fixture},
    download_preview::SavedPreview,
    export::PinnedOutput,
};
use gpui_kit::{
    AppContext as _, Bounds, Entity, ScrollDelta, SharedString, WindowBounds, WindowOptions,
    component::{Theme, ThemeMode},
    point, px, size,
    test::TestWindowExt,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[test]
fn saved_audio_native_pointer_open_requires_probe_review_and_closes_stale_scope() {
    // Match the existing saved-image/Markdown native fixture stack. The
    // offscreen GPUI view tree requires more than the libtest default.
    std::thread::Builder::new()
        .name("saved-audio-native-pointer".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise)
        .unwrap()
        .join()
        .unwrap();
}

fn exercise() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let mut account = Account::new(
        "Synthetic WAV Dot",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    account.remote_profile = Some("fixture-dot".into());
    account.remote_room = Some("fixture-room".into());
    let id = account.id;
    data.add_account(account.clone()).unwrap();
    let row = normalize_message_for_desktop_fixture(
        &serde_json::json!({"id":"audio-message","room_id":"fixture-room","role":"assistant",
            "content":{"attachments":[{"file_id":"fixture-audio"}]}}),
        "fixture-room",
    )
    .unwrap();
    data.append(id, row).unwrap();
    store.save(&data).unwrap();
    let mut credentials = Credentials::default();
    credentials.set(id, "synthetic-audio-token".into()).unwrap();
    let target = data
        .dot_download_target(id, "audio-message", "fixture-audio")
        .unwrap();
    let scope = target.capture_media_scope(&data, &credentials).unwrap();
    let output_path = dir.path().join("immutable.wav");
    let output = PinnedOutput::prepare(&output_path).unwrap();
    // One silent PCM16 frame, only an immutable fixture. No audio plays.
    let bytes = [
        b'R', b'I', b'F', b'F', 38, 0, 0, 0, b'W', b'A', b'V', b'E', b'f', b'm', b't', b' ', 16, 0,
        0, 0, 1, 0, 1, 0, 64, 31, 0, 0, 128, 62, 0, 0, 2, 0, 16, 0, b'd', b'a', b't', b'a', 2, 0,
        0, 0, 0, 0,
    ]
    .to_vec();
    let downloaded = downloaded_audio_for_desktop_fixture(&target, &credentials, bytes).unwrap();
    let candidate = downloaded
        .save_pinned_with_scoped_audio_candidate(&output, scope)
        .unwrap()
        .unwrap();
    std::fs::write(&output_path, b"replacement must not be read").unwrap();
    let slot = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = slot.clone();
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
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = slot.borrow_mut().take().unwrap();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(SharedString::from(format!("account-{id}")), cx);
        if w.try_find("dot-pane-Media").is_none() {
            w.click("workbench-category-Pages", cx);
        }
        crate::reveal_inspector_section(w, "dot-pane-Media", cx);
        crate::open_inspector_section(w, "dot-pane-Media", cx);
        assert!(view.read(cx).dot_pane == DotPane::Media);
        view.update(cx, |v, cx| {
            v.credentials = credentials;
            v.dot_saved_preview = Some(DotSavedPreview::new(
                account,
                SavedPreview::Audio(Box::new(candidate)),
            ));
            cx.notify();
        });
        w.render_frame(cx);
        for _ in 0..12 {
            if w.try_find("dot-saved-audio-open")
                .is_some_and(|e| e.visible())
            {
                break;
            }
            w.scroll(
                "workbench-scroll",
                ScrollDelta::Pixels(point(px(0.), px(-140.))),
                cx,
            );
        }
        assert!(w.find("dot-saved-audio-open").visible());
        w.click("dot-saved-audio-open", cx);
        assert!(w.find("dot-saved-audio-probe").visible());
        assert_eq!(w.find("dot-saved-audio-play").disabled(), Some(true));
        assert_eq!(
            w.find("dot-saved-audio-review-button").disabled(),
            Some(true)
        );
        assert_eq!(w.find("dot-saved-audio-stop").disabled(), Some(true));
        assert!(w.try_find("dot-saved-audio-output-list").is_none());
        assert!(w.try_find("dot-saved-audio-review").is_none());
        // Opening does not probe, choose output, review or play.
        // Inject only the explicitly inert test catalogue; this is not a
        // device observation. Review uses actual source and selection logic.
        let roster_id = view.update(cx, |v, cx| {
            let id = v
                .saved_document
                .as_mut()
                .unwrap()
                .install_inert_audio_fixture_probe()
                .unwrap();
            cx.notify();
            id
        });
        w.render_frame(cx);
        let first = SharedString::from(format!("dot-saved-audio-output-{roster_id}-1"));
        let second = SharedString::from(format!("dot-saved-audio-output-{roster_id}-2"));
        assert_eq!(w.find(first.clone()).selected(), Some(false));
        assert_eq!(w.find(second.clone()).selected(), Some(false));
        assert_eq!(
            w.find("dot-saved-audio-review-button").disabled(),
            Some(true)
        );
        w.click(second.clone(), cx);
        assert_eq!(w.find(second.clone()).selected(), Some(true));
        assert_eq!(w.find(first.clone()).selected(), Some(false));
        assert_eq!(w.find("dot-saved-audio-play").disabled(), Some(true));
        // A previous painted Review action captured output index 0, not
        // the newly selected second output. The real handler must reject it.
        view.update(cx, |v, cx| v.audio_test_review_action(roster_id, 0, cx));
        assert!(view.read(cx).audio_test_review_id().is_none());
        w.click("dot-saved-audio-review-button", cx);
        assert!(w.find("dot-saved-audio-review").visible());
        // A stock enabled GPUI Kit button may omit the disabled semantic
        // state (None), unlike an explicitly disabled button (Some(true)).
        let play = w.find("dot-saved-audio-play");
        assert!(play.visible());
        assert_ne!(play.disabled(), Some(true));
        let old_review = view.read(cx).audio_test_review_id().unwrap();
        // Reselect/re-review the same exact source/output: review UUID is
        // renewed. A stale painted Play callback cannot consume the new pin.
        w.click(second.clone(), cx);
        w.click("dot-saved-audio-review-button", cx);
        let current_review = view.read(cx).audio_test_review_id().unwrap();
        assert_ne!(old_review, current_review);
        view.update(cx, |v, cx| v.audio_test_play_action(old_review, cx));
        assert_eq!(view.read(cx).audio_test_review_id(), Some(current_review));

        // Actual explicit Play consumes this inert review. Supervisor
        // refuses it before environment/socket/helper discovery.
        w.click("dot-saved-audio-play", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.try_find("dot-saved-audio-review").is_none());
        assert_eq!(w.find("dot-saved-audio-play").disabled(), Some(true));
        assert!(
            gpui_kit::base::test_support::texts(w)
                .iter()
                .any(|t| t.text() == "Local audio playback is unavailable")
        );
        w.click("dot-saved-document-close", cx);
        assert!(view.read(cx).saved_document.is_none());
        w.click("dot-saved-audio-open", cx);
        assert!(w.find("dot-saved-audio-probe").visible());
        view.update(cx, |v, cx| {
            v.credentials
                .set(id, "replacement-synthetic-token".into())
                .unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        assert!(view.read(cx).saved_document.is_none());
        assert!(w.try_find("dot-saved-audio-open").is_none());
        assert!(w.try_find("dot-saved-audio-document").is_none());
    })
    .unwrap();
}

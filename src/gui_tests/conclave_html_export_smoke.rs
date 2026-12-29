//! Real GPUI pointer and WGPU fixture for local transcript export. Synthetic
//! histories and files only, never install credentials or call a provider.
use super::{DotPane, Selection, View};
use conclave::{
    Account, Delivery, Message, Provider, Role, RoomMode, Snapshot, Store,
    export_html::{HtmlExportSummary, TranscriptTarget},
};
use gpui_kit::{
    AppContext as _, Bounds, Entity, SharedString, WindowBounds, WindowOptions,
    component::{Theme, ThemeMode},
    px, size,
    test::{TestQueryExt, TestWindowExt},
};
use std::{cell::RefCell, os::unix::fs::PermissionsExt, path::Path, rc::Rc, sync::Arc};

#[test]
fn private_html_export_review_offscreen_window() {
    std::thread::Builder::new()
        .name("conclave-html-review-fixture".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise_html_export)
        .expect("HTML fixture thread")
        .join()
        .expect("HTML fixture completed");
}
fn exercise_html_export() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let direct_path = dir.path().join("direct.html");
    let changed_path = dir.path().join("changed.html");
    let group_path = dir.path().join("group.html");
    let mut data = Snapshot::default();
    let mut ids = Vec::new();
    for (name, suffix) in [
        ("Fixture private direct", "direct"),
        ("Fixture grouped agent", "member"),
    ] {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(format!("fixture-profile-{suffix}"));
        a.remote_room = Some(format!("fixture-room-{suffix}"));
        ids.push(a.id);
        data.add_account(a).unwrap();
    }
    let (direct, member) = (ids[0], ids[1]);
    let direct_text =
        "Synthetic DIRECT content <script>alert('inert')</script> https://example.invalid";
    let retained_text = "Synthetic RETAINED PRIVATE MEMBER DM never included in export";
    let group_text = "Synthetic GROUP visible message <img src=\"https://example.invalid/pixel\">";
    data.append(
        direct,
        Message::new(
            Role::Assistant,
            direct_text.into(),
            None,
            Delivery::Accepted,
        )
        .unwrap(),
    )
    .unwrap();
    data.append(
        member,
        Message::new(
            Role::Assistant,
            retained_text.into(),
            None,
            Delivery::Accepted,
        )
        .unwrap(),
    )
    .unwrap();
    let owner = data
        .create_owned_room("Fixture owned group", vec![member], RoomMode::Manual)
        .unwrap();
    data.rooms
        .iter_mut()
        .find(|r| r.id == owner)
        .unwrap()
        .messages
        .push(
            Message::new(
                Role::Assistant,
                group_text.into(),
                Some(member),
                Delivery::Accepted,
            )
            .unwrap(),
        );
    store.save(&data).unwrap();
    let baseline = std::fs::read(store.path()).unwrap();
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
                    size: size(px(1400.), px(1800.)),
                })),
                focus: false,
                show: false,
                ..Default::default()
            },
            cx,
            move |window, cx| {
                let view = cx.new(move |cx| View::new(store, data, window, cx));
                *capture.borrow_mut() = Some(view.clone());
                view
            },
        )
    });
    cx.run_until_parked();
    let handle = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = cell.borrow_mut().take().unwrap();
    let set_path = |path: &Path, window: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
        view.update(cx, |v, cx| {
            v.export_path.update(cx, |i, cx| {
                i.set_value(path.display().to_string(), window, cx)
            });
            cx.notify();
        });
    };
    let check_review = |target: TranscriptTarget,
                        title: &str,
                        count: usize,
                        path: &Path,
                        window: &gpui_kit::Window,
                        cx: &gpui_kit::App|
     -> HtmlExportSummary {
        let v = view.read(cx);
        let review = v.html_export_review.as_ref().expect("exact local review");
        let summary = review.summary();
        assert_eq!(summary.target, target);
        assert_eq!(summary.title, title);
        assert_eq!(summary.message_count, count);
        assert_eq!(summary.destination, path);
        assert_eq!(summary.bytes, review.html().len());
        assert_eq!(summary.approval_sha256.len(), 64);
        assert!(
            summary
                .approval_sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        );
        assert!(
            window.find("confirm-transcript-html").visible(),
            "review confirm must be visibly rendered"
        );
        // GPUI Fast may retain text nodes between frames. The exact review
        // summary is asserted above; actual WGPU captures below show the
        // rendered title/count/path/SHA and confirmation controls.
        assert!(!path.exists(), "review must not write a file");
        assert!(v.status.contains("Nothing saved or shared yet"));
        summary.clone()
    };
    let mut old_review = None;
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click(SharedString::from(format!("account-{direct}")), cx);
        w.render_frame(cx);
        if w.try_find("dot-pane-Chat").is_none() {
            w.click("workbench-category-Overview", cx);
        }
        crate::open_inspector_section(w, "dot-pane-Chat", cx);
        w.render_frame(cx);
        assert!(view.read(cx).selection == Selection::Account(direct));
        assert!(view.read(cx).dot_pane == DotPane::Chat);
        assert!(w.try_find("confirm-transcript-html").is_none());
        w.click("workbench-export", cx);
        w.render_frame(cx);
        assert!(
            view.read(cx).workbench_tool.is_none(),
            "header opens menu, not a dialog"
        );
        let html = w
            .find_all_by_label("Review private HTML export")
            .into_iter()
            .find(|item| item.role() == Some(gpui_kit::Role::MenuItem))
            .expect("exact HTML menu item");
        assert!(html.visible());
        w.within("popup-menu")
            .click(html.path().last().unwrap().clone(), cx);
        w.render_frame(cx);
        set_path(&direct_path, w, cx);
        w.render_frame(cx);
        assert!(w.find("review-transcript-html").visible());
        w.click("review-transcript-html", cx);
        w.render_frame(cx);
        old_review = Some(check_review(
            TranscriptTarget::DirectAccount(direct),
            "Fixture private direct",
            1,
            &direct_path,
            w,
            cx,
        ));
        set_path(&changed_path, w, cx);
        w.render_frame(cx);
        w.click("confirm-transcript-html", cx);
        w.render_frame(cx);
        assert!(view.read(cx).status.contains("target/path changed"));
        assert!(view.read(cx).html_export_review.is_none());
        assert!(!direct_path.exists() && !changed_path.exists());
        set_path(&direct_path, w, cx);
        w.render_frame(cx);
        w.click("review-transcript-html", cx);
        w.render_frame(cx);
        let same = check_review(
            TranscriptTarget::DirectAccount(direct),
            "Fixture private direct",
            1,
            &direct_path,
            w,
            cx,
        );
        assert_eq!(
            same.approval_sha256,
            old_review.as_ref().unwrap().approval_sha256
        );
        view.update(cx, |v, cx| {
            v.data
                .append(
                    direct,
                    Message::new(
                        Role::User,
                        "Synthetic SOURCE CHANGED".into(),
                        None,
                        Delivery::Accepted,
                    )
                    .unwrap(),
                )
                .unwrap();
            cx.notify();
        });
        w.render_frame(cx);
        w.click("confirm-transcript-html", cx);
        w.render_frame(cx);
        assert!(view.read(cx).status.contains("HTML export not saved"));
        assert!(view.read(cx).html_export_review.is_none());
        assert!(!direct_path.exists());
        w.click("review-transcript-html", cx);
        w.render_frame(cx);
        let new = check_review(
            TranscriptTarget::DirectAccount(direct),
            "Fixture private direct",
            2,
            &direct_path,
            w,
            cx,
        );
        assert_ne!(
            new.approval_sha256,
            old_review.as_ref().unwrap().approval_sha256
        );
    })
    .unwrap();
    let capture_screen = |cx: &mut gpui_kit::HeadlessAppContext, key: &str| {
        cx.run_until_parked();
        let image = cx
            .capture_screenshot(handle)
            .expect("real WGPU offscreen export review");
        assert!(image.pixels().any(|p| p.0 != image.get_pixel(0, 0).0));
        if let Some(p) = std::env::var_os(key) {
            image.save(p).unwrap();
        }
        image.dimensions()
    };
    capture_screen(&mut cx, "CONCLAVE_HTML_DIRECT_SMOKE_SCREENSHOT");
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let expected = view
            .read(cx)
            .html_export_review
            .as_ref()
            .unwrap()
            .html()
            .to_string();
        w.click("confirm-transcript-html", cx);
        w.render_frame(cx);
        let actual = std::fs::read_to_string(&direct_path).unwrap();
        assert_eq!(actual, expected);
        assert_eq!(
            std::fs::metadata(&direct_path)
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        assert!(actual.contains("&lt;script&gt;alert(&#39;inert&#39;)&lt;/script&gt;"));
        assert!(actual.contains("Synthetic SOURCE CHANGED"));
        assert!(
            !actual.contains("<script")
                && !actual.contains(retained_text)
                && !actual.contains("Synthetic GROUP visible message")
        );
        assert!(view.read(cx).status.contains("Nothing uploaded"));
        assert!(view.read(cx).html_export_review.is_none());
        // Existing output cannot become a new confirmed review.
        w.click("review-transcript-html", cx);
        w.render_frame(cx);
        assert!(view.read(cx).html_export_review.is_none());
        assert!(view.read(cx).status.contains("unavailable"));
        assert_eq!(std::fs::read_to_string(&direct_path).unwrap(), actual);
        view.update(cx, |v, cx| v.navigate(Selection::Room(owner), w, cx));
    })
    .unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(view.read(cx).selection == Selection::Room(owner));
        assert!(
            view.read(cx)
                .data
                .group_private_history(owner, member)
                .unwrap()
                .iter()
                .any(|m| m.text == retained_text)
        );
        assert!(
            w.try_find(SharedString::from(format!("account-{member}")))
                .is_none()
        );
        w.click("workbench-export", cx);
        w.render_frame(cx);
        let copy = w.find_by_label("Copy as Markdown");
        w.within("popup-menu")
            .click(copy.path().last().unwrap().clone(), cx);
        w.render_frame(cx);
        assert!(view.read(cx).workbench_tool.is_none());
        assert!(view.read(cx).status.contains("copied as Markdown"));
        let markdown = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap();
        assert!(
            markdown.contains(group_text)
                && !markdown.contains(retained_text)
                && !markdown.contains(direct_text)
        );
    })
    .unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("workbench-export", cx);
        w.render_frame(cx);
        assert!(
            view.read(cx).workbench_tool.is_none(),
            "header opens menu, not a dialog"
        );
        let html = w
            .find_all_by_label("Review private HTML export")
            .into_iter()
            .find(|item| item.role() == Some(gpui_kit::Role::MenuItem))
            .expect("exact HTML menu item");
        assert!(html.visible());
        w.within("popup-menu")
            .click(html.path().last().unwrap().clone(), cx);
        w.render_frame(cx);
        set_path(&group_path, w, cx);
        w.render_frame(cx);
        w.click("review-transcript-html", cx);
        w.render_frame(cx);
        check_review(
            TranscriptTarget::Group(owner),
            "Fixture owned group",
            1,
            &group_path,
            w,
            cx,
        );
        // Navigation invalidates the group approval even if destination input
        // remains set. No file may appear without a fresh group review.
        view.update(cx, |v, cx| v.navigate(Selection::Account(direct), w, cx));
        w.render_frame(cx);
        assert!(view.read(cx).selection == Selection::Account(direct));
        assert!(view.read(cx).html_export_review.is_none());
        assert!(w.try_find("confirm-transcript-html").is_none());
        assert!(!group_path.exists());
        view.update(cx, |v, cx| v.navigate(Selection::Room(owner), w, cx));
    })
    .unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("workbench-export", cx);
        w.render_frame(cx);
        assert!(
            view.read(cx).workbench_tool.is_none(),
            "header opens menu, not a dialog"
        );
        let html = w
            .find_all_by_label("Review private HTML export")
            .into_iter()
            .find(|item| item.role() == Some(gpui_kit::Role::MenuItem))
            .expect("exact HTML menu item");
        assert!(html.visible());
        w.within("popup-menu")
            .click(html.path().last().unwrap().clone(), cx);
        w.render_frame(cx);
        set_path(&group_path, w, cx);
        w.render_frame(cx);
        w.click("review-transcript-html", cx);
        w.render_frame(cx);
        check_review(
            TranscriptTarget::Group(owner),
            "Fixture owned group",
            1,
            &group_path,
            w,
            cx,
        );
    })
    .unwrap();
    let dimensions = capture_screen(&mut cx, "CONCLAVE_HTML_GROUP_SMOKE_SCREENSHOT");
    cx.update_window(handle,|_,w,cx|{
        w.render_frame(cx);
        let expected=view.read(cx).html_export_review.as_ref().unwrap().html().to_string();
        w.click("confirm-transcript-html",cx);
        w.render_frame(cx);
        let actual=std::fs::read_to_string(&group_path).unwrap();
        assert_eq!(actual,expected);
        assert_eq!(std::fs::metadata(&group_path).unwrap().permissions().mode()&0o777,0o600);
        assert!(actual.contains("Synthetic GROUP visible message &lt;img src=&quot;https://example.invalid/pixel&quot;&gt;"));
        assert!(!actual.contains(retained_text)&&!actual.contains("Synthetic DIRECT content")&&!actual.contains("<img"));
        assert!(actual.contains("script-src 'none'")&&actual.contains("connect-src 'none'")&&actual.contains("img-src 'none'"));
        let v=view.read(cx);
        assert!(v.status.contains("Nothing uploaded"));
        assert!(v.html_export_review.is_none());
        assert!(!v.credentials.contains(direct)&&!v.credentials.contains(member));
        assert!(v.data.native_journal.records().is_empty());
        assert!(v.busy.is_empty()&&v.dot_live.is_none()&&v.dot_watch.is_none());
        assert_eq!(std::fs::read(v.store.path()).unwrap(),baseline,"export must not mutate persisted workspace");
    }).unwrap();
    cx.update_window(handle, |_, w, cx| {
        w.click("workbench-tool-close", cx);
        assert!(view.read(cx).workbench_tool.is_none());
    })
    .unwrap();
    cx.advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("workbench-export", cx);
        w.render_frame(cx);
        let json = w.find_by_label("Export as JSON (.json)");
        w.within("popup-menu")
            .click(json.path().last().unwrap().clone(), cx);
        w.render_frame(cx);
        let json_path = dir.path().join("group.json");
        set_path(&json_path, w, cx);
        w.render_frame(cx);
        w.click("review-transcript-json", cx);
        w.render_frame(cx);
        let review = view.read(cx).json_export_review.as_ref().unwrap();
        assert_eq!(review.summary().target, TranscriptTarget::Group(owner));
        let expected = review.json().to_owned();
        assert!(!json_path.exists());
        w.click("confirm-transcript-json", cx);
        w.render_frame(cx);
        let actual = std::fs::read_to_string(&json_path).unwrap();
        assert_eq!(actual, expected);
        let doc: serde_json::Value = serde_json::from_str(&actual).unwrap();
        assert_eq!(doc["messages"][0]["text"], group_text);
        assert_eq!(doc["kind"], "room");
        assert!(!actual.contains(retained_text) && !actual.contains(direct_text));
        assert_eq!(
            std::fs::metadata(&json_path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
    })
    .unwrap();
    println!(
        "Private HTML export: actual direct/group Review + Confirm pointer controls, exact review title/count/path/SHA, stale path/source/target refused, exclusive mode0600 files equal reviewed bytes, escaped inert markup, retained member DM excluded; physical {dimensions:?}; no credentials/network/upload."
    );
}

#[test]
fn native_full_transcript_system_save_choices_and_stale_scope() {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let mut cx = gpui_kit::TestAppContext::build(
                gpui_kit::TestDispatcher::new(0),
                Some("full-transcript-system-save"),
            );
            exercise_full_transcript_chooser(&mut cx);
            cx.run_until_parked();
            cx.quit();
            cx.run_until_parked();
        })
        .unwrap()
        .join()
        .unwrap();
}

fn exercise_full_transcript_chooser(cx: &mut gpui_kit::TestAppContext) {
    use super::{TranscriptExportMode as Mode, TranscriptExportScope};
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let mut data = Snapshot::default();
    let mut ids = Vec::new();
    for suffix in ["direct", "member"] {
        let mut a = Account::new(suffix, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(format!("fixture-profile-{suffix}"));
        a.remote_room = Some(format!("fixture-room-{suffix}"));
        ids.push(a.id);
        data.add_account(a).unwrap();
    }
    let (direct, member) = (ids[0], ids[1]);
    let direct_text = "Synthetic DIRECT Ω";
    let private_text = "Retained PRIVATE GROUP DM";
    let group_text = "Synthetic GROUP public Ω";
    for (id, body) in [(direct, direct_text), (member, private_text)] {
        data.append(
            id,
            Message::new(Role::Assistant, body.into(), None, Delivery::Accepted).unwrap(),
        )
        .unwrap();
    }
    let group = data
        .create_owned_room("Public group", vec![member], RoomMode::Manual)
        .unwrap();
    data.rooms
        .iter_mut()
        .find(|r| r.id == group)
        .unwrap()
        .messages
        .push(
            Message::new(
                Role::Assistant,
                group_text.into(),
                Some(member),
                Delivery::Accepted,
            )
            .unwrap(),
        );
    store.save(&data).unwrap();
    let baseline = std::fs::read(store.path()).unwrap();
    let expected_md = conclave::export::markdown_current(
        &data,
        TranscriptTarget::DirectAccount(direct),
        "direct",
        data.messages(direct),
        &data
            .accounts
            .iter()
            .map(|a| (a.id, a.name.clone()))
            .collect(),
    )
    .unwrap();
    let slot = Rc::new(RefCell::new(None::<Entity<View>>));
    let capture = slot.clone();
    cx.update(gpui_kit::init);
    let opening = cx.update(move |cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Default::default(),
                    size: size(px(1400.), px(1800.)),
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
    let window = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let view = slot.borrow_mut().take().unwrap();
    let open = |cx: &mut gpui_kit::TestAppContext, mode, selection| {
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate(selection, w, cx);
                let scope = TranscriptExportScope::capture(&v.data, selection).unwrap();
                v.open_transcript_export(scope, mode, w, cx);
            });
            w.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    let set_path = |cx: &mut gpui_kit::TestAppContext, path: &Path| {
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.export_path
                    .update(cx, |i, cx| i.set_value(path.to_str().unwrap(), w, cx));
            });
        })
        .unwrap();
        cx.run_until_parked();
    };
    let assert_path = |cx: &mut gpui_kit::TestAppContext, value: &str, status: &str| {
        cx.update(|cx| {
            let v = view.read(cx);
            assert_eq!(v.export_path.read(cx).value().as_ref(), value);
            assert!(v.transcript_export_chooser.is_none());
            assert!(v.transcript_export_chooser_status.unwrap().contains(status));
        });
    };
    let choose = |cx: &mut gpui_kit::TestAppContext, mode| {
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click("transcript-export-choose-destination", cx);
            w.render_frame(cx);
            let v = view.read(cx);
            assert!(v.transcript_export_chooser.is_some());
            assert_eq!(
                w.find(match mode {
                    Mode::Markdown => "save-transcript",
                    Mode::Json => "review-transcript-json",
                    Mode::Html => "review-transcript-html",
                })
                .disabled(),
                Some(true)
            );
            view.update(cx, |v, cx| {
                v.save_markdown_export(cx);
                v.prepare_json_export(cx);
                v.confirm_json_export(cx);
                v.prepare_html_export(cx);
                v.confirm_html_export(cx);
                assert!(v.html_export_review.is_none() && v.json_export_review.is_none());
            });
        })
        .unwrap();
        cx.run_until_parked();
    };
    let answer = |cx: &mut gpui_kit::TestAppContext, path: Option<std::path::PathBuf>| {
        cx.simulate_new_path_selection(|_| path);
        cx.run_until_parked();
    };
    let old = dir.path().join("old-destination");
    let stale = dir.path().join("stale-destination");
    let edited = dir.path().join("edited-destination");
    open(cx, Mode::Markdown, Selection::Account(direct));
    set_path(cx, &old);
    choose(cx, Mode::Markdown);
    set_path(cx, &edited);
    set_path(cx, &old);
    answer(cx, Some(stale.clone()));
    assert_path(cx, old.to_str().unwrap(), "changed");
    assert!(!stale.exists());
    choose(cx, Mode::Markdown);
    open(cx, Mode::Markdown, Selection::Account(direct));
    answer(cx, Some(stale.clone()));
    cx.update(|cx| {
        let v = view.read(cx);
        assert!(v.export_path.read(cx).value().is_empty());
        assert!(v.transcript_export_chooser.is_none());
    });
    set_path(cx, &old);
    choose(cx, Mode::Markdown);
    cx.update_window(window, |_, w, cx| {
        let pin = view.read(cx).transcript_export_chooser.clone().unwrap();
        view.update(cx, |v, cx| {
            v.finish_transcript_export_destination(&pin, Err(()), w, cx)
        });
    })
    .unwrap();
    answer(cx, None);
    assert_path(cx, old.to_str().unwrap(), "XDG desktop portal");
    choose(cx, Mode::Markdown);
    answer(cx, Some("relative.md".into()));
    assert_path(cx, old.to_str().unwrap(), "absolute");
    assert!(!old.exists());

    for (mode, selection, ext) in [
        (Mode::Markdown, Selection::Account(direct), "md"),
        (Mode::Json, Selection::Room(group), "json"),
        (Mode::Html, Selection::Room(group), "html"),
    ] {
        assert_eq!(mode.suggested_filename(), format!("conversation.{ext}"));
        open(cx, mode, selection);
        set_path(cx, &old);
        choose(cx, mode);
        answer(cx, None);
        assert_path(cx, old.to_str().unwrap(), "cancelled");
        choose(cx, mode);
        let destination = dir.path().join(format!("conversation-東京 Ω.{ext}"));
        answer(cx, Some(destination.clone()));
        assert_path(cx, destination.to_str().unwrap(), "selected");
        assert!(!destination.exists() && !old.exists());
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            let expected = match mode {
                Mode::Markdown => {
                    w.click("save-transcript", cx);
                    expected_md.clone()
                }
                Mode::Json => {
                    w.click("review-transcript-json", cx);
                    w.render_frame(cx);
                    let expected = view
                        .read(cx)
                        .json_export_review
                        .as_ref()
                        .unwrap()
                        .json()
                        .to_owned();
                    assert!(!destination.exists());
                    w.click("confirm-transcript-json", cx);
                    expected
                }
                Mode::Html => {
                    w.click("review-transcript-html", cx);
                    w.render_frame(cx);
                    let expected = view
                        .read(cx)
                        .html_export_review
                        .as_ref()
                        .unwrap()
                        .html()
                        .to_owned();
                    assert!(!destination.exists());
                    w.click("confirm-transcript-html", cx);
                    expected
                }
            };
            let actual = std::fs::read_to_string(&destination).unwrap();
            assert_eq!(actual, expected);
            assert_eq!(
                std::fs::metadata(&destination)
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
            assert!(actual.contains(if mode == Mode::Markdown {
                direct_text
            } else {
                group_text
            }));
            assert!(!actual.contains(private_text));
            assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
        })
        .unwrap();
        choose(cx, mode);
        answer(cx, Some(destination.clone()));
        let before = std::fs::read(&destination).unwrap();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click(
                match mode {
                    Mode::Markdown => "save-transcript",
                    Mode::Json => "review-transcript-json",
                    Mode::Html => "review-transcript-html",
                },
                cx,
            );
            assert_eq!(std::fs::read(&destination).unwrap(), before);
            assert!(
                view.read(cx).html_export_review.is_none()
                    && view.read(cx).json_export_review.is_none()
            );
        })
        .unwrap();
    }
    assert!(!old.exists() && !stale.exists() && !edited.exists());
    println!(
        "Full transcript chooser: three modes, exact Unicode output, private DM excluded, cancel/error/invalid/ABA/reopen fenced, existing output unchanged, workspace unchanged."
    );
}

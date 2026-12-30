//! One reviewed public-group URI. Owns only a local modal and its cancellation.
use super::*;
use crate::direct_reader::reader_link_open::{web_link_open_status, web_link_review_literal};
#[cfg(all(test, feature = "desktop-smoke"))]
use conclave::portal_web_link::WebLinkOpenWorker;
use conclave::{
    group_web_links::GroupWebLinkOpenReview,
    portal_web_link::{WebLinkOpenCancellation, WebLinkOpenOutcome},
};

type FindScope = Option<(Id, SharedString, Option<Id>)>;
pub(super) struct GroupLinkExternal {
    allowed: Vec<bool>,
    origins: Vec<String>,
    management: Id,
    find: FindScope,
    valid: bool,
    open_generation: Id,
    child: Option<Child>,
}
impl GroupLinkExternal {
    pub(super) fn capture(view: &View, review: &GroupWebLinks, cx: &App) -> Self {
        Self {
            allowed: review
                .external_allowed(&view.data, &view.credentials)
                .unwrap_or_default(),
            origins: view
                .data
                .accounts
                .iter()
                .map(|a| a.base_url.clone())
                .collect(),
            management: view.account_fact_scope_generation,
            find: view.group_external_find_scope(cx),
            valid: true,
            open_generation: Id::new_v4(),
            child: None,
        }
    }
    fn source_current(&self, view: &View, dialog: &GroupLinksDialog) -> bool {
        self.valid
            && self.management == view.account_fact_scope_generation
            && self.origins.iter().map(String::as_str).eq(view
                .data
                .accounts
                .iter()
                .map(|a| a.base_url.as_str()))
            && dialog.scope.current(view)
            && dialog.review.current(&view.data, &view.credentials)
    }
    fn current(&self, view: &View, dialog: &GroupLinksDialog, cx: &App) -> bool {
        self.source_current(view, dialog)
            && self.find == view.group_external_find_scope(cx)
            && !view.group_find_query.read(cx).is_composing()
    }
}
#[derive(Clone)]
struct OpenAction {
    pin: GroupLinksCopyPin,
    generation: Id,
}
enum Phase {
    Review(Box<GroupWebLinkOpenReview>),
    Loading(WebLinkOpenCancellation),
    Done(WebLinkOpenOutcome),
    Expired,
}
struct Child {
    id: Id,
    handle: DialogId,
    focus: FocusHandle,
    url_scroll: ScrollHandle,
    pin: GroupLinksCopyPin,
    phase: Phase,
}
impl Child {
    fn cancel(&self) {
        if let Phase::Loading(cancel) = &self.phase {
            cancel.cancel();
        }
    }
}
#[cfg(all(test, feature = "desktop-smoke"))]
pub(crate) struct GroupLinkOpenTestPending {
    id: Id,
    worker: WebLinkOpenWorker,
}

impl View {
    pub(super) fn group_external_open_button(
        &self,
        pin: &GroupLinksCopyPin,
        cx: &mut Context<Self>,
    ) -> Option<Button> {
        let d = self.group_links_dialog.as_ref()?;
        if !d.external.valid || !d.external.allowed.get(pin.slot).copied().unwrap_or(false) {
            return None;
        }
        let action = OpenAction {
            pin: pin.clone(),
            generation: d.external.open_generation,
        };
        let slot = pin.slot;
        Some(
            Button::new(SharedString::from(format!("group-link-open-{}", slot)))
                .small()
                .ghost()
                .compact()
                .label("Open…")
                .accessibility_label(format!("Review opening public group web link {}", slot + 1))
                .tooltip("Review exact URL before opening separately in system app")
                .disabled(d.external.child.is_some())
                .on_click(cx.listener(move |v, _, w, cx| {
                    v.open_group_external(&action, w, cx);
                })),
        )
    }
    fn group_external_current(&self, pin: &GroupLinksCopyPin, cx: &App) -> bool {
        let Some(d) = self.group_links_dialog.as_ref() else {
            return false;
        };
        d.handle == pin.handle
            && d.id == pin.dialog
            && d.external.current(self, d, cx)
            && d.review.candidates().get(pin.slot) == Some(&pin.candidate)
            && d.external.allowed.get(pin.slot).copied().unwrap_or(false)
            && self.group_public_row_in_viewport(d.review.group(), d.review.message())
    }
    fn group_external_child_current(&self, id: Id, cx: &App) -> bool {
        self.group_links_dialog
            .as_ref()
            .and_then(|d| d.external.child.as_ref())
            .is_some_and(|child| child.id == id && self.group_external_current(&child.pin, cx))
    }
    fn open_group_external(
        &mut self,
        action: &OpenAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let pin = &action.pin;
        if !self.group_external_current(pin, cx)
            || !w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || w.has_active_prompt()
        {
            return false;
        }
        let Some(parent) = self.group_links_dialog.as_ref().filter(|d| {
            d.external.child.is_none()
                && d.external.open_generation == action.generation
                && d.focus.contains_focused(w, cx)
        }) else {
            return false;
        };
        let Ok(review) =
            parent
                .review
                .prepare_open(&self.data, &self.credentials, pin.slot, &pin.candidate)
        else {
            return false;
        };
        let id = Id::new_v4();
        let weak = cx.weak_entity();
        let previous = w.focused(cx);
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let body = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    if !v.group_external_child_current(id, cx) {
                        return div().into_any_element();
                    }
                    v.group_external_body(id, cx).into_any_element()
                })
            });
            let close = weak.clone();
            dialog
                .title("Open web link?")
                .width((window.viewport_size().width - px(48.)).clamp(px(280.), px(560.)))
                .overlay_closable(false)
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _, app| {
                    let _ = close.update(app, |v, cx| {
                        if let Some(d) = v.group_links_dialog.as_mut().filter(|d| {
                            d.external
                                .child
                                .as_ref()
                                .is_some_and(|child| child.id == id)
                        }) {
                            if let Some(child) = d.external.child.take() {
                                child.cancel();
                            }
                            d.external.open_generation = Id::new_v4();
                            cx.notify();
                        }
                    });
                })
        });
        let Some(focus) = w.focused(cx).filter(|f| previous.as_ref() != Some(f)) else {
            w.close_dialog_by_id(handle, cx);
            return false;
        };
        let external = &mut self
            .group_links_dialog
            .as_mut()
            .expect("current group Links")
            .external;
        external.open_generation = Id::new_v4();
        external.child = Some(Child {
            id,
            handle,
            focus,
            url_scroll: ScrollHandle::new(),
            pin: pin.clone(),
            phase: Phase::Review(Box::new(review)),
        });
        cx.notify();
        true
    }
    fn group_external_body(&self, id: Id, cx: &mut Context<Self>) -> impl IntoElement {
        let child = self
            .group_links_dialog
            .as_ref()
            .and_then(|d| d.external.child.as_ref())
            .expect("current group Open");
        let literal = child.pin.candidate.destination().to_owned();
        let review = match &child.phase {
            Phase::Review(r) => Some(r.id()),
            _ => None,
        };
        let mut body = web_link_review_literal(
            literal,
            &child.url_scroll,
            "group-open-url",
            "group-open-literal",
            cx,
        );
        let status = match &child.phase {
            Phase::Review(_) => None,
            Phase::Loading(_) => Some(
                "Waiting for the system to handle the request. Cancelling cannot recall an already-started request.",
            ),
            Phase::Expired => Some("Link review expired. No open request started."),
            Phase::Done(outcome) => Some(web_link_open_status(*outcome)),
        };
        if let Some(status) = status {
            body = body.child(
                div()
                    .id("group-open-status")
                    .text_sm()
                    .child(status.test_text(status))
                    .test_support(),
            );
        }
        body.child(
            h_flex()
                .gap_2()
                .justify_end()
                .flex_wrap()
                .child(
                    Button::new("group-open-close")
                        .outline()
                        .label(
                            if matches!(child.phase, Phase::Review(_) | Phase::Loading(_)) {
                                "Cancel"
                            } else {
                                "Close"
                            },
                        )
                        .on_click(
                            cx.listener(move |v, _, w, cx| v.close_group_external(id, true, w, cx)),
                        ),
                )
                .when_some(review, |p, review| {
                    p.child(
                        Button::new("group-open-confirm")
                            .primary()
                            .label("Open in system app")
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.confirm_group_external(id, review, w, cx);
                            })),
                    )
                }),
        )
    }
    fn confirm_group_external(
        &mut self,
        id: Id,
        review_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.group_external_child_current(id, cx)
            || !w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || w.has_active_prompt()
        {
            return false;
        }
        let Some(child) = self
            .group_links_dialog
            .as_mut()
            .and_then(|d| d.external.child.as_mut())
            .filter(|child| {
                child.focus.contains_focused(w, cx)
                    && matches!(&child.phase,Phase::Review(r) if r.id()==review_id)
            })
        else {
            return false;
        };
        let Phase::Review(review) = std::mem::replace(&mut child.phase, Phase::Expired) else {
            return false;
        };
        let Ok((cancel, worker)) = review.confirm(&self.data, &self.credentials, review_id, true)
        else {
            cx.notify();
            return false;
        };
        child.phase = Phase::Loading(cancel);
        #[cfg(all(test, feature = "desktop-smoke"))]
        {
            self.group_open_test_pending = Some(GroupLinkOpenTestPending { id, worker });
        }
        #[cfg(all(test, not(feature = "desktop-smoke")))]
        {
            drop(worker);
            self.finish_group_external(id, WebLinkOpenOutcome::Unavailable, w, cx);
        }
        #[cfg(not(test))]
        {
            let job = cx
                .background_executor()
                .spawn(async move { worker.open().await });
            cx.spawn_in(w, async move |weak, cx| {
                let outcome = job.await;
                let _ = weak.update_in(cx, |v, w, cx| v.finish_group_external(id, outcome, w, cx));
            })
            .detach();
        }
        cx.notify();
        true
    }
    fn group_external_covered(&self, id: Id, w: &mut Window, cx: &mut Context<Self>) -> bool {
        self.group_links_dialog
            .as_ref()
            .and_then(|d| d.external.child.as_ref())
            .is_some_and(|child| {
                child.id == id
                    && (!w.has_active_dialog(cx)
                        || w.has_active_sheet(cx)
                        || w.has_active_prompt()
                        || (w.focused(cx).is_some() && !child.focus.contains_focused(w, cx)))
            })
    }
    fn finish_group_external(
        &mut self,
        id: Id,
        outcome: WebLinkOpenOutcome,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.group_external_child_current(id, cx) || self.group_external_covered(id, w, cx) {
            self.close_group_external(id, false, w, cx);
            return;
        }
        if let Some(child) = self
            .group_links_dialog
            .as_mut()
            .and_then(|d| d.external.child.as_mut())
            .filter(|child| child.id == id && matches!(child.phase, Phase::Loading(_)))
        {
            child.phase = Phase::Done(outcome);
            cx.notify();
        }
    }
    fn close_group_external(
        &mut self,
        id: Id,
        explicit: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(parent) = self.group_links_dialog.as_mut().filter(|d| {
            d.external
                .child
                .as_ref()
                .is_some_and(|child| child.id == id)
        }) else {
            return;
        };
        let Some(child) = parent.external.child.take() else {
            return;
        };
        child.cancel();
        parent.external.open_generation = Id::new_v4();
        if explicit && matches!(child.phase, Phase::Loading(_)) {
            self.status =
                "Stopped waiting for the system. An already-started request may still complete."
                    .into();
        }
        w.close_dialog_by_id(child.handle, cx);
        cx.notify();
    }
    pub(super) fn close_group_link_child(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self
            .group_links_dialog
            .as_ref()
            .and_then(|d| d.external.child.as_ref())
            .map(|c| c.id)
        {
            self.close_group_external(id, false, w, cx);
        }
    }
    pub(crate) fn cancel_group_link_worker(&mut self) {
        if let Some(d) = self.group_links_dialog.as_mut() {
            d.external.valid = false;
            d.external.open_generation = Id::new_v4();
            if let Some(child) = d.external.child.as_ref() {
                child.cancel();
            }
        }
    }
    pub(crate) fn cancel_group_link_if_source_changed(&mut self) {
        if self
            .group_links_dialog
            .as_ref()
            .is_some_and(|d| !d.external.source_current(self, d))
        {
            self.cancel_group_link_worker();
        }
    }
    pub(crate) fn cancel_group_link_if_find_changed(&mut self, cx: &App) {
        if self.group_links_dialog.as_ref().is_some_and(|d| {
            d.external.find != self.group_external_find_scope(cx)
                || self.group_find_query.read(cx).is_composing()
        }) {
            self.cancel_group_link_worker();
        }
    }
    pub(super) fn invalidate_group_link_open(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.cancel_group_link_if_source_changed();
        self.cancel_group_link_if_find_changed(cx);
        if let Some(id) = self
            .group_links_dialog
            .as_ref()
            .and_then(|d| d.external.child.as_ref())
            .map(|c| c.id)
            && (!self.group_external_child_current(id, cx)
                || self.group_external_covered(id, w, cx))
        {
            self.close_group_external(id, false, w, cx);
        }
    }
}

#[cfg(all(test, feature = "desktop-smoke"))]
mod tests {
    use super::*;
    use conclave::{
        RoomMode,
        dot_celsius::{CelsiusEvent, CelsiusObservation},
        room_async_projection::RoomProjection,
    };
    use gpui_kit::{base::test_support::texts, test::TestWindowExt};
    use std::{cell::RefCell, rc::Rc, time::Duration};
    #[::core::prelude::v1::test]
    fn native_group_external_open_exact_public_review_and_cancellation() {
        for (width, height, retained) in [(1440., 900., false), (1024., 768., true)] {
            std::thread::Builder::new()
                .name(format!("group-external-open-{width}"))
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise(width, height, retained))
                .unwrap()
                .join()
                .unwrap();
        }
    }
    fn exercise(width: f32, height: f32, retained: bool) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut account = Account::new(
            "Fixture Dot",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some("group-links-profile".into());
        account.remote_room = Some("group-links-room".into());
        let member = account.id;
        data.add_account(account.clone()).unwrap();
        let make = |remote: &str, text: &str| {
            conclave::dot::verified_message_for_desktop_fixture(&account,&serde_json::json!({
            "id":remote,"room_id":"group-links-room","account_user_id":"fixture-dot-member","created_at":"2026-01-02T00:00:10Z","content":{"text":text}
        })).unwrap()
        };
        let private = data
            .append(
                member,
                make("private", "https://example.invalid/private-only"),
            )
            .unwrap();
        let group = data
            .create_owned_room("Public links fixture", vec![member], RoomMode::Manual)
            .unwrap();
        data.rooms[0]
            .member_epochs
            .get_mut(&member)
            .unwrap()
            .joined_at_ms = 1;
        let projection = RoomProjection::capture(&data, member, group, 1).unwrap();
        let literal = format!("https://example.invalid/{}tail-witness", "x".repeat(1700));
        let public_body = format!("[long example]({literal}) https://chatgpt.com/local");
        projection
            .merge_celsius(
                &mut data,
                CelsiusObservation {
                    account: member,
                    profile: "group-links-profile".into(),
                    room: "group-links-room".into(),
                    event: CelsiusEvent::Message {
                        message: Box::new(make("public", &public_body)),
                        update: false,
                    },
                },
            )
            .unwrap();
        let public = data.rooms[0].messages[0].id;
        let source = data.rooms[0].projection_provenance[&public].source_id;
        for i in 0..if retained {
            conclave::group_timeline::VIRTUAL_GROUP_THRESHOLD
        } else {
            25
        } {
            data.rooms[0].messages.push(
                Message::new(
                    Role::System,
                    format!("Public filler {i}"),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            );
        }
        store.save(&data).unwrap();
        let baseline = std::fs::read(&path).unwrap();
        let cell = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = cell.clone();
        let mut app = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        app.update(gpui_kit::init);
        let open = app.update(move |cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(px(width), px(height)),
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
        drop(open);
        let view = cell.borrow_mut().take().unwrap();
        let button = SharedString::from(format!("group-links-{public}"));
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate(Selection::Room(group), w, cx);
                v.set_group_watch(None);
                v.room_history_limits.insert(member, 20);
                v.composer
                    .update(cx, |i, cx| i.set_value("Draft stays local", w, cx));
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(view.read(cx).virtual_group.is_some(), retained);
            view.update(cx, |v, cx| {
                v.request_group_reveal(group, public, virtual_group::GroupReveal::Goal);
                cx.notify();
            });
            w.render_frame(cx);
        })
        .unwrap();
        app.run_until_parked();
        let show_parent = |app: &mut gpui_kit::HeadlessAppContext| {
            app.advance_clock(Duration::from_secs(1));
            app.run_until_parked();
            app.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                assert!(view.read(cx).group_public_row_in_viewport(group, public));
                // The test probe's visible flag permits a clipped edge;
                // the real click targets its centre. Center the actual
                // measured footer in the stock transcript viewport.
                let bounds = w.find(button.clone()).bounds();
                view.update(cx, |v, cx| {
                    if let Some(t) = v.virtual_group.as_ref() {
                        let state = t.state();
                        state.scroll_by(bounds.center().y - state.viewport_bounds().center().y);
                    } else {
                        let scroll = &v.group_find_scroll;
                        scroll.set_offset(point(
                            px(0.),
                            scroll.offset().y - (bounds.center().y - scroll.bounds().center().y),
                        ));
                    }
                    cx.notify();
                });
                w.render_frame(cx);
            })
            .unwrap();
            app.run_until_parked();
            app.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                let actual = w.find(button.clone());
                let bounds = actual.bounds();
                let v = view.read(cx);
                let viewport = v
                    .virtual_group
                    .as_ref()
                    .map(|t| t.state().viewport_bounds())
                    .unwrap_or_else(|| v.group_find_scroll.bounds());
                let center = bounds.center();
                assert!(
                    actual.visible()
                        && center.x > viewport.left()
                        && center.x < viewport.right()
                        && center.y > viewport.top()
                        && center.y < viewport.bottom(),
                    "public footer {:?} outside transcript {:?}",
                    bounds,
                    viewport
                );
                assert!(
                    w.try_find(SharedString::from(format!("group-links-{private}")))
                        .is_none()
                );
                assert!(!w.has_active_dialog(cx));
                w.click(button.clone(), cx);
                w.render_frame(cx);
                assert!(
                    view.read(cx).group_links_dialog.is_some(),
                    "actual public button {:?} in {:?} did not open; state status {:?}",
                    bounds,
                    viewport,
                    view.read(cx).status
                );
                assert!(w.find("group-links-dialog-body").visible());
                assert!(w.find("group-link-open-0").visible());
                assert!(w.try_find("group-link-open-1").is_none());
                assert!(w.find("group-link-copy-1").visible());
            })
            .unwrap();
        };
        let show_child = |app: &mut gpui_kit::HeadlessAppContext| {
            app.advance_clock(Duration::from_secs(1));
            app.run_until_parked();
            app.update_window(window, |_, w, cx| {
                w.click("group-link-open-0", cx);
                w.render_frame(cx);
                assert!(w.find("group-open-confirm").visible());
                let child = view
                    .read(cx)
                    .group_links_dialog
                    .as_ref()
                    .unwrap()
                    .external
                    .child
                    .as_ref()
                    .unwrap();
                assert!(matches!(child.phase, Phase::Review(_)));
                assert!(texts(w).iter().any(|t| t.text() == literal.as_str()));
                assert!(child.url_scroll.max_offset().y > px(0.));
                let id = child.id;
                let scroll = child.url_scroll.clone();
                scroll.set_offset(point(px(0.), -scroll.max_offset().y));
                w.render_frame(cx);
                assert_eq!(scroll.offset().y, -scroll.max_offset().y);
                let viewport = w.find("group-open-url").bounds();
                let end = w.find("group-open-literal").bounds();
                assert!(
                    end.bottom() <= viewport.bottom() + px(2.) && end.bottom() > viewport.top()
                );
                id
            })
            .unwrap()
        };
        let confirm = |app: &mut gpui_kit::HeadlessAppContext, id: Id| {
            app.update_window(window, |_, w, cx| {
                w.click("group-open-confirm", cx);
                w.render_frame(cx);
                assert!(w.find("group-open-status").visible());
                assert!(w.try_find("group-open-confirm").is_none());
                view.update(cx, |v, _| {
                    let pending = v.group_open_test_pending.take().unwrap();
                    assert_eq!(pending.id, id);
                    assert!(!pending.worker.cancelled_for_desktop_fixture());
                    pending
                })
            })
            .unwrap()
        };
        show_parent(&mut app);
        app.update_window(window, |_, w, cx| {
            w.click("group-link-copy-1", cx);
            assert_eq!(
                cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                Some("https://chatgpt.com/local")
            );
            cx.write_to_clipboard(ClipboardItem::new_string("open-sentinel".into()));
        })
        .unwrap();
        // An app-owned cover is observed by the rendered modal stack.
        // No explicit confirmation can be delivered to a retired child.
        let covered = show_child(&mut app);
        app.update_window(window, |_, w, cx| {
            let review = match &view
                .read(cx)
                .group_links_dialog
                .as_ref()
                .unwrap()
                .external
                .child
                .as_ref()
                .unwrap()
                .phase
            {
                Phase::Review(r) => r.id(),
                _ => panic!("review phase"),
            };
            let cover = w.open_dialog(cx, |d, _, _| {
                d.title("Cover fixture").child(div().child("Covered"))
            });
            w.render_frame(cx);
            view.update(cx, |v, cx| {
                assert!(!v.confirm_group_external(covered, review, w, cx));
                assert!(v.group_open_test_pending.is_none());
            });
            assert!(
                view.read(cx)
                    .group_links_dialog
                    .as_ref()
                    .unwrap()
                    .external
                    .child
                    .is_none()
            );
            w.close_dialog_by_id(cover, cx);
            w.render_frame(cx);
        })
        .unwrap();
        let covered = show_child(&mut app);
        let cover_pending = confirm(&mut app, covered);
        app.update_window(window, |_, w, cx| {
            let cover = w.open_dialog(cx, |d, _, _| {
                d.title("Cover fixture").child(div().child("Covered"))
            });
            w.render_frame(cx);
            assert!(cover_pending.worker.cancelled_for_desktop_fixture());
            view.update(cx, |v, cx| {
                v.finish_group_external(covered, WebLinkOpenOutcome::PortalAccepted, w, cx)
            });
            assert!(
                view.read(cx)
                    .group_links_dialog
                    .as_ref()
                    .unwrap()
                    .external
                    .child
                    .is_none()
            );
            w.close_dialog_by_id(cover, cx);
            w.render_frame(cx);
        })
        .unwrap();
        drop(cover_pending);
        let stale_action = app
            .update_window(window, |_, _w, cx| {
                let d = view.read(cx).group_links_dialog.as_ref().unwrap();
                OpenAction {
                    pin: GroupLinksCopyPin {
                        handle: d.handle,
                        dialog: d.id,
                        slot: 0,
                        candidate: d.review.candidates()[0].clone(),
                    },
                    generation: d.external.open_generation,
                }
            })
            .unwrap();
        let first = show_child(&mut app);
        let pending = confirm(&mut app, first);
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.finish_group_external(first, WebLinkOpenOutcome::PortalAccepted, w, cx)
            });
            w.render_frame(cx);
            assert!(
                texts(w)
                    .iter()
                    .any(|t| t.text() == web_link_open_status(WebLinkOpenOutcome::PortalAccepted))
            );
            w.click("group-open-close", cx);
            view.update(cx, |v, cx| {
                assert!(!v.open_group_external(&stale_action, w, cx))
            });
            w.render_frame(cx);
            assert!(w.find("group-link-copy-1").visible());
        })
        .unwrap();
        drop(pending);
        for outcome in [
            WebLinkOpenOutcome::CancelledBeforeRequest,
            WebLinkOpenOutcome::Unavailable,
            WebLinkOpenOutcome::PortalCancelled,
            WebLinkOpenOutcome::NotConfirmed,
        ] {
            let id = show_child(&mut app);
            let pending = confirm(&mut app, id);
            app.update_window(window, |_, w, cx| {
                view.update(cx, |v, cx| v.finish_group_external(id, outcome, w, cx));
                w.render_frame(cx);
                assert!(
                    texts(w)
                        .iter()
                        .any(|t| t.text() == web_link_open_status(outcome))
                );
                w.click("group-open-close", cx);
                w.render_frame(cx);
            })
            .unwrap();
            drop(pending);
        }
        let old = show_child(&mut app);
        let pending = confirm(&mut app, old);
        app.update_window(window, |_, w, cx| {
            // Change source then restore original before any render; a commit
            // seam must irreversibly cancel the original worker.
            view.update(cx, |v, cx| {
                let row = v
                    .data
                    .conversations
                    .get_mut(&member)
                    .unwrap()
                    .messages
                    .iter_mut()
                    .find(|r| r.id == source)
                    .unwrap();
                let metadata = row.dot_observation.as_mut().unwrap();
                let original = metadata.turn_metadata_observed;
                metadata.turn_metadata_observed = !original;
                v.save();
                assert!(pending.worker.cancelled_for_desktop_fixture());
                assert_ne!(std::fs::read(&path).unwrap(), baseline);
                v.data
                    .conversations
                    .get_mut(&member)
                    .unwrap()
                    .messages
                    .iter_mut()
                    .find(|r| r.id == source)
                    .unwrap()
                    .dot_observation
                    .as_mut()
                    .unwrap()
                    .turn_metadata_observed = original;
                v.save();
                assert_eq!(std::fs::read(&path).unwrap(), baseline);
                cx.notify();
            });
            w.render_frame(cx);
            assert!(
                view.read(cx)
                    .group_links_dialog
                    .as_ref()
                    .unwrap()
                    .external
                    .child
                    .is_none()
            );
            w.click("group-links-close", cx);
            w.render_frame(cx);
        })
        .unwrap();
        drop(pending);
        show_parent(&mut app);
        let replacement = show_child(&mut app);
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.finish_group_external(old, WebLinkOpenOutcome::PortalAccepted, w, cx)
            });
            w.render_frame(cx);
            assert!(
                view.read(cx)
                    .group_links_dialog
                    .as_ref()
                    .unwrap()
                    .external
                    .child
                    .as_ref()
                    .is_some_and(|c| c.id == replacement && matches!(c.phase, Phase::Review(_)))
            );
        })
        .unwrap();
        let pending = confirm(&mut app, replacement);
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.request_group_reveal(group, public, virtual_group::GroupReveal::Goal);
                assert!(pending.worker.cancelled_for_desktop_fixture());
                cx.notify();
            });
            w.render_frame(cx);
            assert!(view.read(cx).group_links_dialog.is_none());
        })
        .unwrap();
        drop(pending);
        app.run_until_parked();
        show_parent(&mut app);
        let route_id = show_child(&mut app);
        let route_pending = confirm(&mut app, route_id);
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.invalidate_profile_switch_route();
                assert!(route_pending.worker.cancelled_for_desktop_fixture());
                cx.notify();
            });
            w.render_frame(cx);
            assert!(view.read(cx).group_links_dialog.is_none());
            view.update(cx, |v, cx| {
                v.request_group_reveal(group, public, virtual_group::GroupReveal::Goal);
                cx.notify();
            });
            w.render_frame(cx);
        })
        .unwrap();
        drop(route_pending);
        app.run_until_parked();
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.keyboard_open_group_find(group, w, cx);
                v.group_find_query
                    .update(cx, |i, cx| i.set_value("long example", w, cx));
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(view.read(cx).group_find_selected(group), Some(public));
        })
        .unwrap();
        app.run_until_parked();
        show_parent(&mut app);
        let find_id = show_child(&mut app);
        let find_pending = confirm(&mut app, find_id);
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.group_find_query
                    .update(cx, |i, cx| i.set_value("Public filler 24", w, cx));
            });
        })
        .unwrap();
        app.update_window(window, |_, w, cx| {
            assert!(find_pending.worker.cancelled_for_desktop_fixture());
            w.render_frame(cx);
            assert!(
                view.read(cx)
                    .group_links_dialog
                    .as_ref()
                    .is_none_or(|d| d.external.child.is_none())
            );
            view.update(cx, |v, cx| {
                v.close_group_links(w, cx);
                v.group_find_query
                    .update(cx, |i, cx| i.set_value("long example", w, cx));
                v.request_group_reveal(group, public, virtual_group::GroupReveal::Goal);
                cx.notify();
            });
            w.render_frame(cx);
        })
        .unwrap();
        drop(find_pending);
        app.run_until_parked();
        show_parent(&mut app);
        let id = show_child(&mut app);
        let pending = confirm(&mut app, id);
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.open_app_settings(w, cx);
                assert!(pending.worker.cancelled_for_desktop_fixture());
            });
            w.render_frame(cx);
            assert!(view.read(cx).group_links_dialog.is_none());
            assert_eq!(
                cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                Some("open-sentinel")
            );
            assert_eq!(
                view.read(cx).composer.read(cx).value().as_str(),
                "Draft stays local"
            );
        })
        .unwrap();
        drop(pending);
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
    }
}

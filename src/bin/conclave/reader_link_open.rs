//! One explicit, locally reviewed plain web link. No provider session,
//! clipboard mutation, hidden browsing, or alternate launcher.
use super::*;
#[cfg(all(test, feature = "desktop-smoke"))]
use conclave::portal_web_link::WebLinkOpenWorker;
use conclave::portal_web_link::{
    WebLinkOpenCancellation, WebLinkOpenOutcome, WebLinkOpenReview, external_candidate,
};

pub(crate) fn web_link_review_literal(
    literal: String,
    scroll: &ScrollHandle,
    viewport_id: &'static str,
    literal_id: &'static str,
    cx: &App,
) -> Div {
    v_flex().gap_3().w_full().min_w_0()
            .child(div().text_sm().child("Exact URL to open (scroll if needed):"))
            .child(div().id(viewport_id).w_full().min_w_0().max_h(px(180.)).overflow_y_scroll().track_scroll(scroll)
                .child(div().id(literal_id).w_full().min_w_0()
                    .font_family("monospace").text_sm().whitespace_normal()
                    .child(literal.clone().test_text(literal)).test_support()).test_support())
            .child(div().text_xs().text_color(cx.theme().muted_foreground)
                .child("The system app may use its own cookies. Conclave does not pass a bot session. The URL path may be sensitive; the destination is not verified."))
}

pub(crate) fn web_link_open_status(outcome: WebLinkOpenOutcome) -> &'static str {
    match outcome {
        WebLinkOpenOutcome::CancelledBeforeRequest => {
            "Cancelled before an open request was started."
        }
        WebLinkOpenOutcome::Unavailable => {
            "System OpenURI portal unavailable. No alternate launcher was used."
        }
        WebLinkOpenOutcome::PortalCancelled => {
            "The system reported cancellation. No open confirmed."
        }
        WebLinkOpenOutcome::PortalAccepted => {
            "System accepted open request. Page load not verified."
        }
        WebLinkOpenOutcome::NotConfirmed => {
            "Open request not confirmed. It may have reached the system. No automatic retry."
        }
    }
}

#[derive(Clone)]
pub(super) struct LinkOpenAction {
    link: ReaderLinkAction,
    row: DirectCopyPin,
    epoch: Id,
    management_revision: Id,
    lifecycle: Option<Id>,
    search: Option<(Id, bool, SharedString)>,
}
enum Phase {
    Review(Box<WebLinkOpenReview>),
    Loading(WebLinkOpenCancellation),
    Done(WebLinkOpenOutcome),
    Expired,
}
pub(super) struct LinkOpenDialog {
    pub(crate) id: Id,
    pub(crate) handle: DialogId,
    focus: FocusHandle,
    url_scroll: ScrollHandle,
    action: LinkOpenAction,
    phase: Phase,
}
impl LinkOpenDialog {
    pub(super) fn cancel(&self) {
        if let Phase::Loading(cancel) = &self.phase {
            cancel.cancel();
        }
    }
}
#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
pub(crate) struct LinkOpenTestPending {
    id: Id,
    worker: WebLinkOpenWorker,
}
impl View {
    pub(super) fn reader_open_origins(&self) -> Vec<String> {
        self.data
            .accounts
            .iter()
            .map(|a| a.base_url.clone())
            .collect()
    }
    pub(super) fn reader_open_search(&self, id: Id, cx: &App) -> Option<(Id, bool, SharedString)> {
        self.direct_search
            .as_ref()
            .filter(|s| s.account.id == id)
            .map(|s| {
                (
                    s.session,
                    s.filter,
                    self.direct_search_query.read(cx).value(),
                )
            })
    }
    pub(super) fn reader_link_open_action(
        &self,
        reader: &DirectReader,
        link: ReaderLinkAction,
        cx: &App,
    ) -> Option<LinkOpenAction> {
        let aid = reader.pin.account_id();
        if !reader.open_allowed.get(link.slot).copied().unwrap_or(false) {
            return None;
        }
        Some(LinkOpenAction {
            link,
            row: reader.pin.clone(),
            epoch: reader.open_generation,
            management_revision: self.account_fact_scope_generation,
            lifecycle: self.data.account_lifecycle_revision(aid).ok()?,
            search: self.reader_open_search(aid, cx),
        })
    }
    fn reader_link_open_scope_current(&self, action: &LinkOpenAction, cx: &App) -> bool {
        let aid = action.row.account_id();
        let Some(reader) = self.direct_reader.as_ref().filter(|r| {
            r.id == action.link.origin.reader
                && r.pin == action.row
                && r.exporting.is_none()
                && r.export_generation == action.link.origin.generation
                && r.open_generation == action.epoch
                && r.links.get(action.link.slot) == Some(&action.link.candidate)
        }) else {
            return false;
        };
        if self.profile_switch_route_generation != action.link.origin.navigation
            || self.account_fact_scope_generation != action.management_revision
            || self.data.account_lifecycle_revision(aid).ok() != Some(action.lifecycle)
            || self.workbench_page != WorkbenchPage::Chat
            || self.reader_open_search(aid, cx) != action.search
            || self.direct_search_query.read(cx).is_composing()
        {
            return false;
        }
        let mode_current = match action.link.origin.expanded {
            Some(handle) => reader.expanded.as_ref().is_some_and(|e| {
                e.handle == handle
                    && e.navigation == action.link.origin.navigation
                    && e.mode == ReaderMode::Links
                    && e.links_generation == action.link.generation
            }),
            None => {
                reader.expanded.is_none()
                    && reader.mode == ReaderMode::Links
                    && reader.links_generation == action.link.generation
            }
        };
        mode_current
            && self
                .resolve_current_direct_row(&action.row, cx)
                .is_some_and(|message| {
                    external_candidate(&self.data, &message.text, &action.link.candidate)
                })
    }
    fn link_open_dialog_current(&self, id: Id, cx: &App) -> bool {
        self.direct_reader
            .as_ref()
            .and_then(|r| r.opening_link.as_ref())
            .is_some_and(|d| d.id == id && self.reader_link_open_scope_current(&d.action, cx))
    }
    fn link_open_action_current(&self, id: Id, w: &mut Window, cx: &mut Context<Self>) -> bool {
        self.link_open_dialog_current(id, cx)
            && w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
            && !w.has_active_prompt()
            && self
                .direct_reader
                .as_ref()
                .and_then(|r| r.opening_link.as_ref())
                .is_some_and(|d| d.focus.contains_focused(w, cx))
    }
    // Do not mistake an external system application's ask dialog/OS focus
    // loss for an app-owned cover. A foreign *logical* GPUI focus, sheet or
    // prompt is a cover, and a current callback must not present into it.
    fn link_open_covered(&self, id: Id, w: &mut Window, cx: &mut Context<Self>) -> bool {
        self.direct_reader
            .as_ref()
            .and_then(|r| r.opening_link.as_ref())
            .is_some_and(|d| {
                d.id == id
                    && (!w.has_active_dialog(cx)
                        || w.has_active_sheet(cx)
                        || w.has_active_prompt()
                        || (w.focused(cx).is_some() && !d.focus.contains_focused(w, cx)))
            })
    }
    pub(super) fn owns_reader_link_dialog(&self) -> bool {
        self.direct_reader
            .as_ref()
            .is_some_and(|r| r.opening_link.is_some())
    }
    pub(super) fn open_reader_link(
        &mut self,
        action: &LinkOpenAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.owns_reader_link_dialog()
            || !self.reader_link_open_scope_current(action, cx)
            || !self.reader_export_source_current(action.link.origin, &action.row, w, cx)
        {
            return false;
        }
        let Some(source) = self
            .resolve_current_direct_row(&action.row, cx)
            .map(|m| m.text.as_str())
        else {
            return false;
        };
        let Ok(review) = WebLinkOpenReview::prepare(&self.data, source, &action.link.candidate)
        else {
            return false;
        };
        let id = Id::new_v4();
        let weak = cx.weak_entity();
        let previous = w.focused(cx);
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let body = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    if !v.link_open_dialog_current(id, cx) {
                        return div().into_any_element();
                    }
                    v.reader_link_open_body(id, cx).into_any_element()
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
                        if let Some(r) = v
                            .direct_reader
                            .as_mut()
                            .filter(|r| r.opening_link.as_ref().is_some_and(|d| d.id == id))
                        {
                            r.opening_link = None;
                            r.open_generation = Id::new_v4();
                            cx.notify();
                        }
                    });
                })
        });
        let Some(focus) = w.focused(cx).filter(|f| previous.as_ref() != Some(f)) else {
            w.close_dialog_by_id(handle, cx);
            return false;
        };
        self.direct_reader
            .as_mut()
            .expect("current reader")
            .opening_link = Some(LinkOpenDialog {
            id,
            handle,
            focus,
            url_scroll: ScrollHandle::new(),
            action: action.clone(),
            phase: Phase::Review(Box::new(review)),
        });
        cx.notify();
        true
    }
    fn reader_link_open_body(&self, id: Id, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self
            .direct_reader
            .as_ref()
            .and_then(|r| r.opening_link.as_ref())
            .expect("current link dialog");
        let literal = state.action.link.candidate.destination().to_owned();
        let review = match &state.phase {
            Phase::Review(r) => Some(r.id()),
            _ => None,
        };
        let mut body = web_link_review_literal(
            literal,
            &state.url_scroll,
            "reader-open-url",
            "reader-open-literal",
            cx,
        );
        let status = match &state.phase {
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
                    .id("reader-open-status")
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
                    Button::new("reader-open-close")
                        .outline()
                        .label(
                            if matches!(state.phase, Phase::Review(_) | Phase::Loading(_)) {
                                "Cancel"
                            } else {
                                "Close"
                            },
                        )
                        .on_click(cx.listener(move |v, _, w, cx| {
                            v.close_reader_link_open(id, true, w, cx)
                        })),
                )
                .when_some(review, |p, review| {
                    p.child(
                        Button::new("reader-open-confirm")
                            .primary()
                            .label("Open in system app")
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.confirm_reader_link_open(id, review, w, cx);
                            })),
                    )
                }),
        )
    }
    fn confirm_reader_link_open(
        &mut self,
        id: Id,
        review_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.link_open_action_current(id, w, cx) {
            return false;
        }
        let Some(d) = self
            .direct_reader
            .as_mut()
            .and_then(|r| r.opening_link.as_mut())
            .filter(|d| matches!(&d.phase,Phase::Review(r) if r.id()==review_id))
        else {
            return false;
        };
        let row = d.action.row.clone();
        let Phase::Review(review) = std::mem::replace(&mut d.phase, Phase::Expired) else {
            return false;
        };
        let Some(source) = self
            .resolve_current_direct_row(&row, cx)
            .map(|m| m.text.as_str())
        else {
            cx.notify();
            return false;
        };
        let Ok((cancel, worker)) = review.confirm(&self.data, source, review_id, true) else {
            cx.notify();
            return false;
        };
        self.direct_reader
            .as_mut()
            .and_then(|r| r.opening_link.as_mut())
            .expect("current link dialog")
            .phase = Phase::Loading(cancel);
        #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
        {
            // The desktop test executable has no production portal fallback.
            self.reader_open_test_pending = Some(LinkOpenTestPending { id, worker });
        }
        #[cfg(all(test, not(feature = "desktop-smoke")))]
        {
            drop(worker);
            self.finish_reader_link_open(id, WebLinkOpenOutcome::Unavailable, w, cx);
        }
        #[cfg(not(test))]
        {
            let job = cx
                .background_executor()
                .spawn(async move { worker.open().await });
            cx.spawn_in(w, async move |weak, cx| {
                let outcome = job.await;
                let _ =
                    weak.update_in(cx, |v, w, cx| v.finish_reader_link_open(id, outcome, w, cx));
            })
            .detach();
        }
        cx.notify();
        true
    }
    fn finish_reader_link_open(
        &mut self,
        id: Id,
        outcome: WebLinkOpenOutcome,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.link_open_dialog_current(id, cx) || self.link_open_covered(id, w, cx) {
            self.close_reader_link_open(id, false, w, cx);
            return;
        }
        let Some(d) = self
            .direct_reader
            .as_mut()
            .and_then(|r| r.opening_link.as_mut())
            .filter(|d| d.id == id && matches!(d.phase, Phase::Loading(_)))
        else {
            return;
        };
        d.phase = Phase::Done(outcome);
        cx.notify();
    }
    fn close_reader_link_open(
        &mut self,
        id: Id,
        explicit: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(reader) = self
            .direct_reader
            .as_mut()
            .filter(|r| r.opening_link.as_ref().is_some_and(|d| d.id == id))
        else {
            return;
        };
        let Some(dialog) = reader.opening_link.take() else {
            return;
        };
        reader.open_generation = Id::new_v4();
        dialog.cancel();
        if explicit && matches!(dialog.phase, Phase::Loading(_)) {
            self.status =
                "Stopped waiting for the system. An already-started request may still complete."
                    .into();
        }
        w.close_dialog_by_id(dialog.handle, cx);
        cx.notify();
    }
    pub(crate) fn cancel_reader_link_worker(&mut self) {
        if let Some(r) = self.direct_reader.as_mut() {
            r.open_generation = Id::new_v4();
            if let Some(d) = r.opening_link.as_ref() {
                d.cancel();
            }
        }
    }
    pub(crate) fn cancel_reader_link_if_scope_changed(&mut self, cx: &App) {
        let Some(reader) = self.direct_reader.as_ref() else {
            return;
        };
        let next = self.reader_open_search(reader.pin.account_id(), cx);
        let changed = reader.open_search != next
            || reader
                .opening_link
                .as_ref()
                .is_some_and(|d| !self.reader_link_open_scope_current(&d.action, cx));
        if changed {
            self.cancel_reader_link_worker();
            if let Some(r) = self.direct_reader.as_mut() {
                r.open_search = next;
            }
        }
    }
    pub(crate) fn cancel_reader_link_scope(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self
            .direct_reader
            .as_ref()
            .and_then(|r| r.opening_link.as_ref())
            .map(|d| d.id)
        {
            self.close_reader_link_open(id, false, w, cx);
        }
        self.cancel_reader_link_worker();
    }
    pub(crate) fn cancel_reader_link_if_source_changed(&mut self) {
        let stale = self.direct_reader.as_ref().is_some_and(|r| {
            r.pin.resolve(&self.data).is_none()
                || !r.open_origins.iter().map(String::as_str).eq(self
                    .data
                    .accounts
                    .iter()
                    .map(|a| a.base_url.as_str()))
        });
        if stale {
            self.cancel_reader_link_worker();
        }
    }
    pub(super) fn update_reader_open_candidates(&mut self) {
        let changed = self.direct_reader.as_ref().is_some_and(|r| {
            !r.open_origins.iter().map(String::as_str).eq(self
                .data
                .accounts
                .iter()
                .map(|a| a.base_url.as_str()))
        });
        if !changed {
            return;
        }
        self.cancel_reader_link_worker();
        let origins = self.reader_open_origins();
        let Some(r) = self.direct_reader.as_mut() else {
            return;
        };
        r.open_allowed = match r.pin.resolve(&self.data) {
            Some(message) => r
                .links
                .iter()
                .map(|c| external_candidate(&self.data, &message.text, c))
                .collect(),
            None => vec![false; r.links.len()],
        };
        r.open_origins = origins;
    }
    pub(super) fn invalidate_reader_link_open(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.update_reader_open_candidates();
        self.cancel_reader_link_if_scope_changed(cx);
        if let Some(id) = self
            .direct_reader
            .as_ref()
            .and_then(|r| r.opening_link.as_ref())
            .map(|d| d.id)
            && (!self.link_open_dialog_current(id, cx) || self.link_open_covered(id, w, cx))
        {
            self.close_reader_link_open(id, false, w, cx);
        }
    }
}

#[cfg(all(test, feature = "desktop-smoke"))]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc, thread, time::Duration};
    fn action(view: &View, expanded: bool, slot: usize, cx: &App) -> LinkOpenAction {
        let reader = view.direct_reader.as_ref().unwrap();
        let (handle, generation) = if expanded {
            let modal = reader.expanded.as_ref().unwrap();
            (Some(modal.handle), modal.links_generation)
        } else {
            (None, reader.links_generation)
        };
        view.reader_link_open_action(
            reader,
            ReaderLinkAction {
                origin: ReaderExportOrigin {
                    reader: reader.id,
                    expanded: handle,
                    navigation: view.profile_switch_route_generation,
                    generation: reader.export_generation,
                },
                generation,
                slot,
                candidate: reader.links[slot].clone(),
            },
            cx,
        )
        .unwrap()
    }
    fn dialog(view: &View) -> &LinkOpenDialog {
        view.direct_reader
            .as_ref()
            .unwrap()
            .opening_link
            .as_ref()
            .unwrap()
    }
    fn nonce(view: &View) -> (Id, Id) {
        let d = dialog(view);
        let Phase::Review(review) = &d.phase else {
            panic!("expected explicit URL review");
        };
        (d.id, review.id())
    }
    #[::core::prelude::v1::test]
    fn native_reader_open_link_explicit_local_review_and_stale_scope() {
        for (width, height, retained) in [(1440., 900., false), (1024., 768., true)] {
            thread::Builder::new()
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
        let mut a = Account::new(
            "Reader fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        a.remote_profile = Some("fixture-reader-profile".into());
        a.remote_room = Some("fixture-reader-room".into());
        let aid = a.id;
        data.add_account(a).unwrap();
        if retained {
            for i in 0..600 {
                data.append(
                    aid,
                    Message::new(
                        Role::User,
                        format!("Earlier local row {i}"),
                        None,
                        Delivery::Accepted,
                    )
                    .unwrap(),
                )
                .unwrap();
            }
        }
        let literal = format!("https://example.invalid/{}/manual", "x".repeat(1700));
        let source = format!(
            "# Exact local report\n\n[External reference]({literal})\n\n[Platform reference](https://chatgpt.com/local)\n\n[Signed](https://example.invalid/path?signature=synthetic)\n\n{}",
            "Literal source text.\n".repeat(60)
        );
        let row = data
            .append(
                aid,
                Message::new(Role::Assistant, source.clone(), None, Delivery::Accepted).unwrap(),
            )
            .unwrap();
        store.save(&data).unwrap();
        let baseline = std::fs::read(&path).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
        let mut app = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        app.update(gpui_kit::init);
        let opening = app.update(move |cx| {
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
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        let read = SharedString::from(format!("direct-read-message-{row}"));
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate_inner_with_mode(
                    Selection::Account(aid),
                    false,
                    NavigationMode::LocalHistory,
                    w,
                    cx,
                );
                v.inspector = false;
            });
            w.render_frame(cx);
            if retained {
                view.update(cx, |v, cx| {
                    v.virtual_direct
                        .as_ref()
                        .unwrap()
                        .state()
                        .update(cx, |state, cx| state.scroll_to_end(cx))
                });
                w.render_frame(cx);
            }
            for _ in 0..12 {
                if w.try_find(read.clone()).is_some_and(|e| e.visible()) {
                    break;
                }
                w.scroll(
                    "messages",
                    ScrollDelta::Pixels(point(px(0.), px(-400.))),
                    cx,
                );
                w.render_frame(cx);
            }
            assert!(w.find(read.clone()).visible());
            w.click(read.clone(), cx);
            w.render_frame(cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click("direct-reader-links", cx);
            w.render_frame(cx);
            assert!(w.find("direct-reader-link-copy-0").visible());
            assert!(w.find("direct-reader-link-copy-1").visible());
            assert!(w.find("direct-reader-link-open-0").visible());
            assert!(w.try_find("direct-reader-link-open-1").is_none());
            assert!(w.try_find("direct-reader-link-copy-2").is_none());
            assert!(view.read(cx).reader_open_test_pending.is_none());
            // Open eligibility and Copy stay independent.
            cx.write_to_clipboard(ClipboardItem::new_string("sentinel".into()));
            w.click("direct-reader-link-copy-1", cx);
            assert_eq!(
                cx.read_from_clipboard().and_then(|s| s.text()).as_deref(),
                Some("https://chatgpt.com/local")
            );
            cx.write_to_clipboard(ClipboardItem::new_string("untouched".into()));
            let stale = action(view.read(cx), false, 0, cx);
            w.click("direct-reader-link-open-0", cx);
            w.render_frame(cx);
            assert!(w.find("reader-open-url").visible());
            assert!(
                gpui_kit::base::test_support::texts(w)
                    .iter()
                    .any(|t| t.text() == literal)
            );
            // The unbroken literal is wrapped in the tracked, bounded
            // stock scroll viewport; its final glyph region is reachable.
            let viewport = w.find("reader-open-url").bounds();
            let content = w.find("reader-open-literal").bounds();
            assert!(content.size.height > viewport.size.height);
            let scroll = dialog(view.read(cx)).url_scroll.clone();
            let max = scroll.max_offset().y;
            assert!(max > px(0.));
            scroll.set_offset(point(px(0.), -max));
            w.render_frame(cx);
            assert_eq!(scroll.offset().y, -max);
            let viewport = w.find("reader-open-url").bounds();
            let end = w.find("reader-open-literal").bounds();
            assert!(end.bottom() <= viewport.bottom() + px(2.) && end.bottom() > viewport.top());
            assert!(
                gpui_kit::base::test_support::texts(w)
                    .iter()
                    .any(|t| t.visible() && t.text() == literal)
            );
            assert!(view.read(cx).reader_open_test_pending.is_none());
            view.update(cx, |v, cx| assert!(!v.copy_reader_link(&stale.link, w, cx)));
            assert_eq!(
                cx.read_from_clipboard().and_then(|s| s.text()).as_deref(),
                Some("untouched")
            );
            w.click("reader-open-close", cx);
            w.render_frame(cx);
            assert!(
                view.read(cx)
                    .direct_reader
                    .as_ref()
                    .unwrap()
                    .opening_link
                    .is_none()
            );
            assert!(view.read(cx).reader_open_test_pending.is_none());
            view.update(cx, |v, cx| assert!(!v.open_reader_link(&stale, w, cx)));
        })
        .unwrap();
        app.advance_clock(Duration::from_secs(1));
        app.run_until_parked();
        // Mode ABA: old paint action never revives after Links is selected again.
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            let stale = action(view.read(cx), false, 0, cx);
            w.click("direct-reader-source", cx);
            w.render_frame(cx);
            w.click("direct-reader-links", cx);
            w.render_frame(cx);
            view.update(cx, |v, cx| assert!(!v.open_reader_link(&stale, w, cx)));
            let stale_find = action(view.read(cx), false, 0, cx);
            view.update(cx, |v, cx| {
                v.toggle_direct_search(aid, w, cx);
                v.toggle_direct_search_filter(cx);
                v.toggle_direct_search_filter(cx);
                v.toggle_direct_search(aid, w, cx);
                assert!(!v.open_reader_link(&stale_find, w, cx));
                v.direct_reader.as_ref().unwrap().focus.focus(w, cx);
            });
            w.render_frame(cx);
            w.click("direct-reader-link-open-0", cx);
            w.render_frame(cx);
            let (id, review) = nonce(view.read(cx));
            let cover = w.open_dialog(cx, |d, _, _| d.title("Synthetic cover before Open"));
            view.update(cx, |v, cx| {
                assert!(!v.confirm_reader_link_open(id, review, w, cx))
            });
            assert!(view.read(cx).reader_open_test_pending.is_none());
            w.close_dialog_by_id(cover, cx);
            // Close the exact old review without ever consuming it.
            view.update(cx, |v, cx| v.close_reader_link_open(id, false, w, cx));
        })
        .unwrap();
        app.advance_clock(Duration::from_secs(1));
        app.run_until_parked();
        // Genuine stock expanded reader and nested link review, five mock
        // outcomes. The consumed workers are opaque and never call open().
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click("direct-reader-expand", cx);
            w.render_frame(cx);
            assert!(w.find("expanded-reader-links").visible());
        })
        .unwrap();
        app.advance_clock(Duration::from_secs(1));
        app.run_until_parked();
        for (outcome, expected) in [
            (
                WebLinkOpenOutcome::PortalAccepted,
                "System accepted open request. Page load not verified.",
            ),
            (
                WebLinkOpenOutcome::PortalCancelled,
                "The system reported cancellation. No open confirmed.",
            ),
            (
                WebLinkOpenOutcome::CancelledBeforeRequest,
                "Cancelled before an open request was started.",
            ),
            (
                WebLinkOpenOutcome::Unavailable,
                "System OpenURI portal unavailable. No alternate launcher was used.",
            ),
            (
                WebLinkOpenOutcome::NotConfirmed,
                "Open request not confirmed. It may have reached the system. No automatic retry.",
            ),
        ] {
            app.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                assert!(w.find("expanded-reader-link-open-0").visible());
                w.click("expanded-reader-link-open-0", cx);
                w.render_frame(cx);
                assert!(view.read(cx).reader_open_test_pending.is_none());
                let (id, review) = nonce(view.read(cx));
                w.click("reader-open-confirm", cx);
                w.render_frame(cx);
                view.update(cx, |v, cx| {
                    assert!(matches!(dialog(v).phase, Phase::Loading(_)));
                    assert!(!v.confirm_reader_link_open(id, review, w, cx));
                    let pending = v.reader_open_test_pending.take().unwrap();
                    assert_eq!(pending.id, id);
                    assert!(!pending.worker.cancelled_for_desktop_fixture());
                    v.finish_reader_link_open(id, outcome, w, cx);
                    assert!(pending.worker.cancelled_for_desktop_fixture());
                    assert!(matches!(dialog(v).phase,Phase::Done(found) if found==outcome));
                });
                w.render_frame(cx);
                assert!(
                    gpui_kit::base::test_support::texts(w)
                        .iter()
                        .any(|t| t.visible() && t.text() == expected)
                );
                assert!(w.try_find("reader-open-confirm").is_none());
                w.click("reader-open-close", cx);
                w.render_frame(cx);
                assert!(
                    view.read(cx)
                        .direct_reader
                        .as_ref()
                        .unwrap()
                        .expanded
                        .is_some()
                );
            })
            .unwrap();
            app.advance_clock(Duration::from_secs(1));
            app.run_until_parked();
        }
        // Exact source ABA before another draw: two actual synthetic local
        // saves, the first changed source permanently retires this worker and
        // painted Open epoch even though the second restores identical bytes.
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            let stale = action(view.read(cx), true, 0, cx);
            w.click("expanded-reader-link-open-0", cx);
            w.render_frame(cx);
            w.click("reader-open-confirm", cx);
            let pending = view.update(cx, |v, cx| {
                let pending = v.reader_open_test_pending.take().unwrap();
                assert!(!pending.worker.cancelled_for_desktop_fixture());
                v.data
                    .conversations
                    .get_mut(&aid)
                    .unwrap()
                    .messages
                    .iter_mut()
                    .find(|m| m.id == row)
                    .unwrap()
                    .text
                    .push_str(" changed");
                v.save();
                assert!(pending.worker.cancelled_for_desktop_fixture());
                v.data
                    .conversations
                    .get_mut(&aid)
                    .unwrap()
                    .messages
                    .iter_mut()
                    .find(|m| m.id == row)
                    .unwrap()
                    .text = source.clone();
                v.save();
                assert!(!v.open_reader_link(&stale, w, cx));
                pending
            });
            w.render_frame(cx);
            assert!(
                view.read(cx)
                    .direct_reader
                    .as_ref()
                    .unwrap()
                    .opening_link
                    .is_none()
            );
            w.click("expanded-reader-link-open-0", cx);
            w.render_frame(cx);
            let replacement = dialog(view.read(cx)).id;
            assert_ne!(replacement, pending.id);
            view.update(cx, |v, cx| {
                v.finish_reader_link_open(pending.id, WebLinkOpenOutcome::PortalAccepted, w, cx);
                assert_eq!(dialog(v).id, replacement);
                assert!(matches!(dialog(v).phase, Phase::Review(_)));
            });
            w.click("reader-open-close", cx);
        })
        .unwrap();
        app.advance_clock(Duration::from_secs(1));
        app.run_until_parked();
        // A covering app dialog cancels a pending worker on draw and stale
        // completion never steals its focus or resurrects an Open review.
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click("expanded-reader-link-open-0", cx);
            w.render_frame(cx);
            w.click("reader-open-confirm", cx);
            let pending = view.update(cx, |v, _| v.reader_open_test_pending.take().unwrap());
            let cover = w.open_dialog(cx, |d, _, _| d.title("Synthetic cover while waiting"));
            let focus = w.focused(cx).unwrap();
            w.render_frame(cx);
            assert!(pending.worker.cancelled_for_desktop_fixture());
            view.update(cx, |v, cx| {
                v.finish_reader_link_open(pending.id, WebLinkOpenOutcome::PortalAccepted, w, cx)
            });
            assert!(focus.contains_focused(w, cx));
            assert!(!view.read(cx).owns_reader_link_dialog());
            w.close_dialog_by_id(cover, cx);
        })
        .unwrap();
        app.advance_clock(Duration::from_secs(1));
        app.run_until_parked();
        // A controllable Settings entry signals the worker before the next
        // paint; its typed stale result cannot resurrect the reader there.
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            if view
                .read(cx)
                .direct_reader
                .as_ref()
                .unwrap()
                .expanded
                .is_none()
            {
                view.update(cx, |v, cx| {
                    v.direct_reader.as_ref().unwrap().focus.focus(w, cx)
                });
                w.click("direct-reader-expand", cx);
                w.render_frame(cx);
            }
            w.click("expanded-reader-link-open-0", cx);
            w.render_frame(cx);
            w.click("reader-open-confirm", cx);
            let pending = view.update(cx, |v, cx| {
                let pending = v.reader_open_test_pending.take().unwrap();
                v.open_app_settings(w, cx);
                assert!(pending.worker.cancelled_for_desktop_fixture());
                pending
            });
            view.update(cx, |v, cx| {
                v.finish_reader_link_open(pending.id, WebLinkOpenOutcome::PortalAccepted, w, cx)
            });
            w.render_frame(cx);
            assert!(view.read(cx).app_settings_open);
            assert!(!view.read(cx).owns_reader_link_dialog());
            assert_eq!(
                cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                Some("untouched")
            );
        })
        .unwrap();
        // Stored source and ordinary Copy state were untouched by mock opens.
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        app.update(|cx| {
            let v = view.read(cx);
            assert!(v.credentials.is_empty() && v.busy.is_empty());
            assert!(v.dot_live.is_none() && v.dot_watch.is_none());
        });
    }
}

//! One explicit, locally reviewed plain web link. No provider session,
//! clipboard mutation, hidden browsing, or alternate launcher.
use super::*;
#[cfg(all(test, feature = "desktop-smoke"))]
use conclave::portal_web_link::WebLinkOpenWorker;
use conclave::portal_web_link::{
    WebLinkOpenCancellation, WebLinkOpenOutcome, WebLinkOpenReview, external_candidate,
};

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
        let mut body=v_flex().gap_3().w_full().min_w_0()
            .child(div().text_sm().child("Exact URL to open (scroll if needed):"))
            .child(div().id("reader-open-url").w_full().min_w_0().max_h(px(180.)).overflow_y_scroll().track_scroll(&state.url_scroll)
                .child(div().id("reader-open-literal").w_full().min_w_0()
                    .font_family("monospace").text_sm().whitespace_normal()
                    .child(literal.clone().test_text(literal)).test_support()).test_support())
            .child(div().text_xs().text_color(cx.theme().muted_foreground)
                .child("The system app may use its own cookies. Conclave does not pass a bot session. The URL path may be sensitive; the destination is not verified."));
        let status = match &state.phase {
            Phase::Review(_) => None,
            Phase::Loading(_) => Some(
                "Waiting for the system to handle the request. Cancelling cannot recall an already-started request.",
            ),
            Phase::Expired => Some("Link review expired. No open request started."),
            Phase::Done(outcome) => Some(match outcome {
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
            }),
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

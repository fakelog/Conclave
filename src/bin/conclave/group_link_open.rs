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

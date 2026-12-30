//! Explicit reply selection and text-only commit. Ordinary composer, uploads
//! and queue are fenced; combined generic files use the separate reviewed path.
use super::direct_copy::DirectCopyPin;
use super::*;
use conclave::dot_reply_send::ReplyDraft;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::WindowExt as _;

#[derive(Clone)]
pub(super) struct ReplyRowAction {
    pub(super) owner: WeakEntity<View>,
    pub(super) generation: Id,
    pub(super) enabled: bool,
}
impl View {
    pub(super) fn reply_route_idle(&self, id: Id, cx: &App) -> bool {
        self.selection == Selection::Account(id)
            && !self.group_management
            && !self.app_settings_open
            && !self.adding
            && !self.room_creating
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.saved_document.is_none()
            && self.dot_pane != DotPane::Native
            && !self.native.has_draft(cx)
            && self.data.require_direct_owner(id).is_ok()
            && self.data.account(id).is_ok_and(|a| {
                a.provider == Provider::Dot
                    && a.remote_profile.is_some()
                    && a.remote_room.is_some()
                    && !self
                        .data
                        .accounts
                        .iter()
                        .filter(|other| conclave::room_dispatch_fence::dot_alias(a, other))
                        .any(|other| {
                            self.proxy_locked(other.id)
                                || self.dot_watch_leases.contains_key(&other.id)
                                || self
                                    .dot_live
                                    .as_ref()
                                    .is_some_and(|(t, _)| t.id == other.id)
                        })
            })
            && self.credentials.contains(id)
            && !self.proxy_locked(id)
            && self.dot_watch.is_none()
            && !self.dot_watch_leases.contains_key(&id)
            && self.dot_live.is_none()
            && !self.attachment_draft_pending(cx)
            && !self.generic_files_pending(cx)
            && self.prompt_fill.is_none()
            && !self.restored_draft_stale()
    }
    pub(super) fn begin_dot_reply(
        &mut self,
        pin: &DirectCopyPin,
        generation: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = pin.account_id();
        if self.reply_intent_pending()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || !self.reply_route_idle(id, cx)
            || self.credentials.generation(id) != Some(generation)
            || self.resolve_current_reply_row(pin, cx).is_none()
        {
            return;
        }
        match ReplyDraft::prepare(&self.data, &self.credentials, id, pin.message_id()) {
            Ok(draft) => {
                self.dot_reply_draft = Some(draft);
                self.dot_reply_review = Some(Id::new_v4());
                self.status="Reply target selected locally. Review text and choose Send reply; nothing sent.".into();
                self.composer.read(cx).focus_handle(cx).focus(w, cx);
            }
            Err(e) => self.status = format!("Reply target unavailable: {e}"),
        }
        cx.notify();
    }
    /// The composer owns this shortcut only for its exact painted reply.
    /// Capture before Input's Escape: stock Input unmarks IME and propagates,
    /// so cancelling from the bubble phase would consume that first Escape.
    pub(super) fn keyboard_cancel_dot_reply(
        &mut self,
        id: Id,
        review: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.selection != Selection::Account(id)
            || self.group_management
            || self.dot_pane == DotPane::Native
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.vault_busy
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || self.direct_reader.is_some()
            || self.prompt_fill.is_some()
            || self.data.require_direct_owner(id).is_err()
            || !self
                .data
                .account(id)
                .is_ok_and(|a| a.provider == Provider::Dot)
            || !self.reply_intent_pending()
            || self.dot_reply_review != Some(review)
            || self.reply_files_local_active()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || w.has_active_prompt()
            || self.has_mention_suggestions(cx)
            || self.has_slash_suggestions(cx)
        {
            return false;
        }
        let input = self.composer.read(cx);
        if input.is_composing()
            || input.selections().len() != 1
            || !input.focus_handle(cx).is_focused(w)
        {
            return false;
        }
        // Cancellation intentionally remains available for a stale reply
        // selection. It is not send admission and must not modify the text.
        self.cancel_dot_reply(Some(review), w, cx);
        !self.reply_intent_pending()
    }

    pub(super) fn cancel_dot_reply(
        &mut self,
        review: Option<Id>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.reply_intent_pending()
            || self.reply_files_local_active()
            || self.dot_reply_review != review
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
        {
            return;
        }
        self.dot_reply_review = None;
        self.dot_reply_blocked = false;
        self.dot_reply_draft = None;
        self.status = "Reply selection cancelled. Draft text unchanged; nothing sent.".into();
        cx.notify();
    }
    pub(super) fn reply_confirmation_current(
        &self,
        id: Id,
        review: Option<Id>,
        caption: [u8; 32],
        cx: &App,
    ) -> bool {
        review.is_some()
            && !self.reply_files_local_active()
            && self.dot_reply_review == review
            && reply_caption_digest(&self.composer.read(cx).value()) == caption
            && !self.composer.read(cx).value().trim().is_empty()
            && self.reply_route_idle(id, cx)
            && self
                .dot_reply_draft
                .as_ref()
                .is_some_and(|d| d.account_id() == id && d.current(&self.data, &self.credentials))
    }
    pub(super) fn send_dot_reply(
        &mut self,
        id: Id,
        review: Option<Id>,
        caption: [u8; 32],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.reply_confirmation_current(id, review, caption, cx)
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || !self.restored_draft_send_ok(cx)
        {
            return;
        }
        // Native regression fixtures forbid all dispatch before the durable
        // claim, even if an obsolete approval wrongly passes admission.
        #[cfg(test)]
        assert!(
            !self.reply_test_forbid_dispatch,
            "fixture must not dispatch a reply"
        );
        let text = self.composer.read(cx).value().to_string();
        if text.trim().is_empty() {
            return;
        }
        // This witness is captured before the durable claim and its
        // cancellation Arc is the actual transport/UI lease below.
        let Ok(pin) = conclave::active_route::WorkerRoutePin::capture(
            &self.data,
            &self.credentials,
            id,
            conclave::active_route::RouteUse::Direct,
        ) else {
            self.status = "Exact reply route changed. Review again; nothing sent.".into();
            cx.notify();
            return;
        };
        let Some(draft) = self.dot_reply_draft.take() else {
            return;
        };
        let claim =
            match self
                .store
                .claim_dot_reply(&mut self.data, &self.credentials, draft, text, false)
            {
                Ok(claim) => claim,
                Err(e) => {
                    // Do not silently turn a failed claim into ordinary text.
                    // Keep an explicit stale intent by preparing the same target
                    // if it still exists; otherwise block with a cancelled marker.
                    self.status = format!("Reply claim blocked: {e}. Review again; nothing sent.");
                    self.dot_reply_blocked = true;
                    cx.notify();
                    return;
                }
            };
        self.dot_reply_blocked = false;
        self.dot_reply_review = None;
        self.restored_draft = None;
        self.composer
            .update(cx, |input, cx| input.set_value("", w, cx));
        self.stop_dot_watch();
        let flag = pin.cancellation();
        let worker_flag = flag.clone();
        self.busy.insert(id, flag);
        self.status = "Verifying exact room and live reply target before one message POST…".into();
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { claim.send(&worker_flag) });
        cx.spawn(async move |weak, cx| {
            let completion = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.finish_dot_reply_worker(&pin, completion, cx);
            });
        })
        .detach();
    }
    /// The typed completion proves the exact local reply journal and actual
    /// provider error. Pair it with the original transport lease; never
    /// recapture a route after the response.
    pub(super) fn finish_dot_reply_worker(
        &mut self,
        pin: &conclave::active_route::WorkerRoutePin,
        completion: conclave::dot_reply_send::ReplyCompletion,
        cx: &mut Context<Self>,
    ) {
        let id = pin.account().id;
        let lease = self.busy.get(&id).cloned();
        if !pin.owns_lease(lease.as_ref()) {
            return;
        }
        let challenged = completion.current_dot_challenge_account(&self.data, &self.credentials)
            == Some(id)
            && self.dot_challenge_holds.observe_worker(
                &self.data,
                &self.credentials,
                pin,
                lease.as_ref(),
                &Error::DotChallenge,
            );
        if challenged {
            self.stop_challenged_observations(id, lease.as_ref());
            self.schedule_row_action_generation = Id::new_v4();
            self.invalidate_paused_schedule_run_review();
            match self.store.finish_dot_reply_challenge(
                &mut self.data,
                &self.credentials,
                pin,
                lease.as_ref(),
                &completion,
            ) {
                Ok(_) => {
                    self.dot_challenge_holds.schedule_pause_committed(id);
                    let _ = pin.retire_callback(&self.data, &self.credentials, &mut self.busy);
                    self.status = "Dot challenge reported. Reply delivery unconfirmed; automatic observation and schedules paused. Complete verification on the official ChatGPT site if requested. No retry or ordinary-text fallback.".into();
                }
                Err(_) => {
                    // Exact atomic receipt/pause failed. Preserve the owned
                    // Sending claim and lease; never fall back to a legacy save.
                    self.status = "Dot challenge reported. Reply delivery unconfirmed; schedule pause not saved. Automatically scheduled work is blocked this session. Pause all affected enabled schedules before closing or restarting. No retry or ordinary-text fallback.".into();
                }
            }
            cx.notify();
            return;
        }
        // Existing exact typed finalizer remains the sole receipt authority
        // for other outcomes, including its accepted ACK after cancellation.
        self.busy.remove(&id);
        let result = self
            .store
            .finish_dot_reply(&mut self.data, &self.credentials, completion);
        self.status = match result {
            Ok(Delivery::Accepted) => {
                "Provider accepted exact referenced reply. Refresh history for responses.".into()
            }
            Ok(_) => "Reply delivery unconfirmed. No retry or ordinary-text fallback.".into(),
            Err(e) => format!("Reply receipt could not be finalized: {e}. Do not resend."),
        };
        cx.notify();
    }
    pub(super) fn reply_intent_pending(&self) -> bool {
        self.dot_reply_draft.is_some() || self.dot_reply_blocked
    }
    pub(super) fn reply_panel(&self, id: Id, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self
            .dot_reply_draft
            .as_ref()
            .filter(|d| d.account_id() == id && d.current(&self.data, &self.credentials));
        let review = self.dot_reply_review;
        let caption = reply_caption_digest(&self.composer.read(cx).value());
        v_flex().id("dot-reply-composer").w_full().min_w_0().gap_1().p_2().border_1().border_color(cx.theme().color_tokens().border).rounded_md()
            .child(div().text_xs().font_weight(FontWeight::MEDIUM).child("Reply to a message"))
            .child(div().text_xs().child("Uses the selected Dot room and exact message reference. Generic files require a separate explicit review. No queue or ordinary-text fallback."))
            .when_some(current,|p,draft|{
                let quote=draft.preview();
                p.child(div().id("dot-reply-preview").text_sm().child(quote.clone().test_text(quote)).test_support())
            })
            .when(current.is_none(),|p|p.child(div().text_xs().child("Reply selection changed or claim was blocked. Cancel and select again.")))
            .child(h_flex().gap_2().flex_wrap()
                .child(Button::new("dot-reply-cancel").small().label("Cancel reply").disabled(self.reply_files_local_active()).on_click(cx.listener(move|this,_,w,cx|this.cancel_dot_reply(review,w,cx))))
                .child(Button::new("dot-reply-send").small().primary().label("Send reply")
                    .disabled(current.is_none()||self.reply_files_local_active()||!self.reply_route_idle(id,cx)||self.composer.read(cx).value().trim().is_empty())
                    .on_click(cx.listener(move|this,_,w,cx|this.send_dot_reply(id,review,caption,w,cx))))
                .child(self.reply_files_button(id,cx)))
            .test_support()
    }
}

/// Fingerprint only; the rendered callback never retains another copy of the draft.
pub(super) fn reply_caption_digest(text: &str) -> [u8; 32] {
    ring::digest::digest(&ring::digest::SHA256, text.as_bytes())
        .as_ref()
        .try_into()
        .expect("SHA256 digest length")
}

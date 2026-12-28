//! One exact non-selected profile pause/resume review. Preserve the existing
//! global local-mutation freeze and core fresh roster/profile readback.
use super::*;
use conclave::{
    active_route::{RouteUse, WorkerRoutePin},
    dot::{OtherProfileRuntimeDraft, Profile},
};
use gpui_kit::component::WindowExt as _;

#[derive(Clone, PartialEq, Eq)]
struct OtherRuntimeScope {
    account: Account,
    roster: Vec<Profile>,
    credential_generation: Id,
    navigation: Id,
    settings: Id,
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct OtherRuntimeRowPin {
    scope: OtherRuntimeScope,
    row: Profile,
    action_generation: Id,
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct OtherRuntimeReviewPin {
    id: Id,
    row: OtherRuntimeRowPin,
}
pub(super) struct OtherRuntimePending {
    id: Id,
    review: OtherRuntimeReviewPin,
    cancel: Arc<AtomicBool>,
}

impl View {
    fn other_runtime_scope(&self, id: Id) -> Option<OtherRuntimeScope> {
        if !self.other_profile_runtime_route(id)
            || self.workbench_page != WorkbenchPage::Chat
            || self.workbench_section_closed.is_some()
            || self.direct_reader.is_some()
            || self.vault_busy
        {
            return None;
        }
        let a = self
            .data
            .active_account(id, RouteUse::Direct)
            .ok()?
            .account();
        if a.provider != Provider::Dot {
            return None;
        }
        Some(OtherRuntimeScope {
            account: a.clone(),
            roster: self.dots.get(&id)?.clone(),
            credential_generation: self.credentials.generation(id)?,
            navigation: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
        })
    }
    fn other_runtime_row_content_current(&self, pin: &OtherRuntimeRowPin) -> bool {
        let id = pin.scope.account.id;
        if self.other_runtime_scope(id).as_ref() != Some(&pin.scope)
            || self
                .data
                .check_unpinned_profile_runtime(&pin.scope.account, &pin.row)
                .is_err()
        {
            return false;
        }
        let mut rows = pin.scope.roster.iter().filter(|row| row.id == pin.row.id);
        rows.next() == Some(&pin.row) && rows.next().is_none()
    }
    fn other_runtime_busy(&self, id: Id) -> bool {
        self.outbound_session_busy(id, false)
            || !self.busy.is_empty()
            || self.other_profile_runtime_pending.is_some()
            || self.other_profile_runtime_in_flight
    }
    pub(super) fn other_profile_runtime_row_pin(
        &self,
        id: Id,
        profile: &Profile,
    ) -> Option<OtherRuntimeRowPin> {
        if self.other_runtime_busy(id) {
            return None;
        }
        let pin = OtherRuntimeRowPin {
            scope: self.other_runtime_scope(id)?,
            row: profile.clone(),
            action_generation: self.other_profile_runtime_action_generation,
        };
        self.other_runtime_row_content_current(&pin).then_some(pin)
    }
    pub(super) fn clear_other_profile_runtime_review(&mut self) {
        self.other_profile_runtime_action_generation = Id::new_v4();
        self.other_profile_runtime_ui_pin = None;
        self.other_profile_runtime_draft = None;
        self.other_profile_runtime_generation = None;
    }
    pub(super) fn invalidate_other_profile_runtime_scope(&mut self) {
        self.clear_other_profile_runtime_review();
        // Do not release the global mutation freeze or its exact busy lease
        // until the original worker actually returns.
        if let Some(pending) = self.other_profile_runtime_pending.as_ref() {
            pending.cancel.store(true, Ordering::Release);
        }
    }
    pub(super) fn reconcile_other_profile_runtime_scope(&mut self) {
        if let Some(p) = self.other_profile_runtime_pending.as_ref()
            && !self.other_runtime_row_content_current(&p.review.row)
        {
            p.cancel.store(true, Ordering::Release);
        }
        if self.other_profile_runtime_ui_pin.is_some()
            && !self.other_profile_runtime_review_current()
        {
            self.clear_other_profile_runtime_review();
        }
    }
    pub(super) fn preview_other_profile_runtime(
        &mut self,
        pin: &OtherRuntimeRowPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = pin.scope.account.id;
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.other_profile_runtime_row_pin(id, &pin.row).as_ref() != Some(pin)
        {
            return;
        }
        let Some(secret) = self.credentials.get(id) else {
            return;
        };
        self.clear_other_profile_runtime_review();
        self.dot_delete_draft = None;
        self.clear_profile_create_review();
        match OtherProfileRuntimeDraft::new(&self.data, id, &pin.row, secret.as_str()) {
            Ok(draft) => {
                self.other_profile_runtime_generation = Some(pin.scope.credential_generation);
                self.other_profile_runtime_ui_pin = Some(OtherRuntimeReviewPin {
                    id: Id::new_v4(),
                    row: pin.clone(),
                });
                self.other_profile_runtime_draft = Some(draft);
                self.status =
                    "Review this exact non-selected Dot runtime change; no request sent.".into();
            }
            Err(error) => self.status = error.to_string(),
        }
        cx.notify();
    }
    fn review_matches(&self, review: &OtherRuntimeReviewPin) -> bool {
        self.other_profile_runtime_ui_pin.as_ref() == Some(review)
            && self.other_runtime_row_content_current(&review.row)
            && self.other_profile_runtime_generation == Some(review.row.scope.credential_generation)
            && self
                .other_profile_runtime_draft
                .as_ref()
                .is_some_and(|draft| {
                    draft.account_id() == review.row.scope.account.id
                        && draft.before() == &review.row.row
                        && review
                            .row
                            .row
                            .paused
                            .is_some_and(|paused| draft.desired_paused() != paused)
                        && self
                            .credentials
                            .get(draft.account_id())
                            .is_some_and(|secret| draft.current(&self.data, secret.as_str()))
                })
    }
    pub(super) fn other_profile_runtime_review_current(&self) -> bool {
        self.other_profile_runtime_ui_pin
            .as_ref()
            .is_some_and(|r| self.review_matches(r))
    }
    pub(super) fn other_profile_runtime_review_pin(&self) -> Option<OtherRuntimeReviewPin> {
        self.other_profile_runtime_ui_pin
            .as_ref()
            .filter(|r| self.review_matches(r))
            .cloned()
    }
    pub(super) fn discard_other_profile_runtime(
        &mut self,
        pin: &OtherRuntimeReviewPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !w.has_active_dialog(cx) && !w.has_active_sheet(cx) && self.review_matches(pin) {
            self.clear_other_profile_runtime_review();
            cx.notify();
        }
    }
    /// Only invalidate the original retained roster; a replacement account,
    /// credential or newer roster observation is never erased by this callback.
    fn clear_original_other_runtime_roster(&mut self, scope: &OtherRuntimeScope) {
        let id = scope.account.id;
        if self.data.account(id).ok() == Some(&scope.account)
            && self.credentials.generation(id) == Some(scope.credential_generation)
            && self.dots.get(&id) == Some(&scope.roster)
        {
            self.dots.remove(&id);
            self.roomless_dots.remove(&id);
        }
    }
    pub(super) fn apply_other_profile_runtime(
        &mut self,
        review: &OtherRuntimeReviewPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = review.row.scope.account.id;
        // Freeze any local profile/account changes for the exact one-shot
        // remote operation, just as the previous implementation did.
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.other_runtime_busy(id)
            || !self.review_matches(review)
        {
            return;
        }
        let Ok(worker) =
            WorkerRoutePin::capture(&self.data, &self.credentials, id, RouteUse::Direct)
        else {
            return;
        };
        let Ok(Some(secret)) = worker.credential(&self.data, &self.credentials) else {
            return;
        };
        let Some(draft) = self.other_profile_runtime_draft.take() else {
            return;
        };
        self.clear_other_profile_runtime_review();
        let state = self.data.clone();
        let desired = draft.desired_paused();
        let operation = Id::new_v4();
        let cancel = worker.cancellation();
        self.other_profile_runtime_in_flight = true;
        self.other_profile_runtime_pending = Some(OtherRuntimePending {
            id: operation,
            review: review.clone(),
            cancel: cancel.clone(),
        });
        self.busy.insert(id, cancel.clone());
        self.status = "Rechecking exact profile, then applying one reviewed runtime change…".into();
        cx.notify();
        #[cfg(test)]
        {
            self.other_runtime_fixture_attempts += 1;
            self.other_runtime_fixture_last = Some((draft.before().id.clone(), desired));
        }
        let review = review.clone();
        let task = cx.background_executor().spawn(async move {
            #[cfg(test)]
            let result: conclave::Result<Profile> = {
                drop(state);
                drop(secret);
                drop(draft);
                cancel.store(true, Ordering::Release);
                Err(Error::Cancelled)
            };
            #[cfg(not(test))]
            let result: conclave::Result<Profile> = worker.adapter().and_then(|adapter| {
                adapter.dot_change_other_profile_runtime(&state, secret.as_str(), draft, &cancel)
            });
            (worker, result)
        });
        cx.spawn_in(w,async move|weak,cx|{
            let (worker,result)=task.await;
            let _=weak.update_in(cx,|this,w,cx|{
                let Some(current)=worker.retire_callback(&this.data,&this.credentials,&mut this.busy) else{return;};
                if !this.other_profile_runtime_pending.as_ref().is_some_and(|pending|
                    pending.id==operation&&pending.review==review&&worker.owns_lease(Some(&pending.cancel))){
                    cx.notify();return;
                }
                this.other_profile_runtime_pending=None;
                this.other_profile_runtime_in_flight=false;
                if current.is_err()||!this.other_runtime_row_content_current(&review.row)
                    ||w.has_active_dialog(cx)||w.has_active_sheet(cx)
                {
                    this.clear_original_other_runtime_roster(&review.row.scope);
                    this.status="Profile runtime not confirmed in current scope; refresh the original account roster. No automatic retry.".into();
                    cx.notify();return;
                }
                let before=&review.row.row;
                this.status=match result{
                    Ok(observed) if observed.id==before.id&&observed.room==before.room
                        &&observed.thread==before.thread&&observed.primary==before.primary
                        &&observed.paused==Some(desired)=>{
                        // Scope matched the complete roster, so only this
                        // exact readback row can replace its prior value.
                        if let Some(row)=this.dots.get_mut(&id).and_then(|rows|rows.iter_mut().find(|row|row.id==observed.id)){
                            *row=observed.clone();
                        }
                        this.other_profile_runtime_action_generation=Id::new_v4();
                        format!("{} confirmed by exact profile readback: {}. Selected chat unchanged.",if desired{"Pause"}else{"Resume"},observed.name)
                    }
                    Ok(_)=>{
                        this.clear_original_other_runtime_roster(&review.row.scope);
                        "Profile runtime readback not confirmed. Refresh roster; no automatic retry.".into()
                    }
                    Err(error)=>{
                        this.clear_original_other_runtime_roster(&review.row.scope);
                        format!("Profile runtime change not confirmed: {error}. Refresh roster; no automatic retry.")
                    }
                };
                cx.notify();
            });
        }).detach();
    }
    pub(super) fn other_profile_runtime_review_view(
        &self,
        id: Id,
        draft: &OtherProfileRuntimeDraft,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let before = draft.before();
        let confirm = self.other_profile_runtime_review_pin();
        let cancel = confirm.clone();
        v_flex().id("other-profile-runtime-review").test_support().gap_2()
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(format!("{} {}",if draft.desired_paused(){"Pause"}else{"Resume"},before.name)))
            .child(div().text_xs().child(format!("Exact profile {} · room {} · {} → {}",before.id,before.room,if before.paused==Some(true){"paused"}else{"not paused"},if draft.desired_paused(){"paused"}else{"not paused"})))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Changes that remote runtime once. Does not select it, cancel a turn, or change local schedules. Provider state will be rechecked."))
            .child(h_flex().gap_1().flex_wrap()
                .child(Button::new("other-profile-runtime-confirm").small().primary()
                    .label(if draft.desired_paused(){"Pause reviewed Dot"}else{"Resume reviewed Dot"})
                    .disabled(confirm.is_none()||self.other_runtime_busy(id))
                    .on_click(cx.listener(move|this,_,w,cx|if let Some(pin)=confirm.as_ref(){this.apply_other_profile_runtime(pin,w,cx)})))
                .child(Button::new("other-profile-runtime-cancel").small().label("Cancel")
                    .on_click(cx.listener(move|this,_,w,cx|if let Some(pin)=cancel.as_ref(){this.discard_other_profile_runtime(pin,w,cx)}))))
    }
}

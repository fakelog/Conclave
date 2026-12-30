//! Exact account-wide Dot creation review; real wire semantics remain in dot.
use super::*;
use conclave::{
    MemberEpoch,
    active_route::{RouteUse, WorkerRoutePin},
    dot::{ProfileCreateDraft, ProfileCreateReceipt},
    room_ownership::RoomOwner,
};
use gpui_kit::component::WindowExt as _;

#[derive(Clone, PartialEq, Eq)]
struct ProfileCreateScope {
    account: Account,
    owner: RoomOwner,
    epoch: Option<MemberEpoch>,
    credential_generation: Id,
    navigation: Id,
    settings: Id,
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct ProfileCreateFormPin {
    scope: ProfileCreateScope,
    revision: Id,
    preview_generation: Id,
    literal_name: String,
    literal_color: String,
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct ProfileCreateReviewPin {
    id: Id,
    form: ProfileCreateFormPin,
    observed_count: usize,
}
pub(super) struct ProfileCreateReview {
    pin: ProfileCreateReviewPin,
    draft: ProfileCreateDraft,
}
impl ProfileCreateReview {
    pub(super) fn account_id(&self) -> Id {
        self.draft.account_id()
    }
}

struct ProfileCreatePending {
    id: Id,
    scope: ProfileCreateScope,
    cancel: Arc<AtomicBool>,
    /// A preview must still match its exact edited form; after an explicit
    /// mutation claim, changing an empty/new form does not change the claim.
    preview: Option<ProfileCreateFormPin>,
}
pub(super) struct ProfileCreatePreviewCompletion {
    worker: WorkerRoutePin,
    scope: ProfileCreateScope,
    operation: Id,
    form: ProfileCreateFormPin,
    result: conclave::Result<ProfileCreateDraft>,
}

pub(super) struct ProfileCreateEditor {
    revision: Id,
    literal_name: String,
    literal_color: String,
    preview_generation: Id,
    pending: Option<ProfileCreatePending>,
}
impl ProfileCreateEditor {
    pub(super) fn lifecycle_work_pending(&self) -> bool {
        self.pending.is_some()
    }
}
impl Default for ProfileCreateEditor {
    fn default() -> Self {
        Self {
            revision: Id::new_v4(),
            literal_name: String::new(),
            literal_color: String::new(),
            preview_generation: Id::new_v4(),
            pending: None,
        }
    }
}
impl View {
    fn profile_create_scope(&self, id: Id) -> Option<ProfileCreateScope> {
        if self.selection != Selection::Account(id)
            || self.dot_pane != DotPane::Profiles
            || !self.details_visible()
            || self.workbench_page != WorkbenchPage::Chat
            || self.workbench_section_closed.is_some()
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || self.direct_reader.is_some()
            || self.vault_busy
        {
            return None;
        }
        let active = self.data.active_account(id, RouteUse::Management).ok()?;
        let a = active.account();
        if a.provider != Provider::Dot || !self.observed_roomless_profiles(a).is_empty() {
            return None;
        }
        let epoch = match active.owner() {
            RoomOwner::Direct if !self.group_management => None,
            RoomOwner::Group(room) if self.group_management => Some(
                self.data
                    .rooms
                    .iter()
                    .find(|r| r.id == room)?
                    .member_epoch(id)
                    .ok()?,
            ),
            _ => return None,
        };
        Some(ProfileCreateScope {
            account: a.clone(),
            owner: active.owner(),
            epoch,
            credential_generation: self.credentials.generation(id)?,
            navigation: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
        })
    }
    pub(super) fn clear_profile_create_review(&mut self) {
        self.profile_create_editor.preview_generation = Id::new_v4();
        self.dot_create_draft = None;
    }
    pub(super) fn invalidate_profile_create_scope(&mut self) {
        self.clear_profile_create_review();
        if let Some(p) = self.profile_create_editor.pending.take() {
            p.cancel.store(true, Ordering::Release);
        }
    }
    pub(super) fn profile_create_form_changed(&mut self, cx: &App) {
        let name = self.dot_create_name.read(cx).value().to_string();
        let color = self.dot_create_color.read(cx).value().to_string();
        if self.profile_create_editor.literal_name != name
            || self.profile_create_editor.literal_color != color
        {
            self.profile_create_editor.literal_name = name;
            self.profile_create_editor.literal_color = color;
            self.profile_create_editor.revision = Id::new_v4();
            self.clear_profile_create_review();
            if self
                .profile_create_editor
                .pending
                .as_ref()
                .is_some_and(|p| p.preview.is_some())
                && let Some(p) = self.profile_create_editor.pending.take()
            {
                p.cancel.store(true, Ordering::Release);
            }
        }
    }
    pub(super) fn reconcile_profile_create_scope(&mut self) {
        if self
            .profile_create_editor
            .pending
            .as_ref()
            .is_some_and(|p| {
                self.profile_create_scope(p.scope.account.id).as_ref() != Some(&p.scope)
            })
        {
            self.invalidate_profile_create_scope();
        } else if self.dot_create_draft.as_ref().is_some_and(|r| {
            self.profile_create_scope(r.account_id()).as_ref() != Some(&r.pin.form.scope)
        }) {
            self.clear_profile_create_review();
        }
    }
    pub(super) fn profile_create_form_pin(&self, id: Id, cx: &App) -> Option<ProfileCreateFormPin> {
        Some(ProfileCreateFormPin {
            scope: self.profile_create_scope(id)?,
            revision: self.profile_create_editor.revision,
            preview_generation: self.profile_create_editor.preview_generation,
            literal_name: self.dot_create_name.read(cx).value().to_string(),
            literal_color: self.dot_create_color.read(cx).value().to_string(),
        })
    }
    fn profile_create_form_content_current(&self, pin: &ProfileCreateFormPin, cx: &App) -> bool {
        self.profile_create_scope(pin.scope.account.id).as_ref() == Some(&pin.scope)
            && self.profile_create_editor.revision == pin.revision
            && self.dot_create_name.read(cx).value().as_ref() == pin.literal_name.as_str()
            && self.dot_create_color.read(cx).value().as_ref() == pin.literal_color.as_str()
    }
    fn profile_create_busy(&self, id: Id) -> bool {
        self.outbound_session_busy(id, false) || self.profile_create_editor.pending.is_some()
    }
    fn begin_profile_create_worker(
        &mut self,
        worker: &WorkerRoutePin,
        scope: ProfileCreateScope,
        preview: Option<ProfileCreateFormPin>,
    ) -> Id {
        let id = Id::new_v4();
        let cancel = worker.cancellation();
        self.busy.insert(scope.account.id, cancel.clone());
        self.profile_create_editor.pending = Some(ProfileCreatePending {
            id,
            scope,
            cancel,
            preview,
        });
        id
    }
    fn retire_profile_create_worker(
        &mut self,
        worker: &WorkerRoutePin,
        scope: &ProfileCreateScope,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(current) = worker.retire_callback(&self.data, &self.credentials, &mut self.busy)
        else {
            return false;
        };
        if !self
            .profile_create_editor
            .pending
            .as_ref()
            .is_some_and(|p| p.id == id && p.scope == *scope && worker.owns_lease(Some(&p.cancel)))
        {
            cx.notify();
            return false;
        }
        let pending = self
            .profile_create_editor
            .pending
            .take()
            .expect("exact pending worker");
        if current.is_err()
            || self.profile_create_scope(scope.account.id).as_ref() != Some(scope)
            || pending
                .preview
                .as_ref()
                .is_some_and(|p| !self.profile_create_form_content_current(p, cx))
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
        {
            self.status="Dot creation operation no longer current. Discover profiles before another review; no retry.".into();
            cx.notify();
            return false;
        }
        true
    }
    pub(super) fn preview_dot_creation(
        &mut self,
        form: &ProfileCreateFormPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let scope = form.scope.clone();
        let id = scope.account.id;
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.profile_create_busy(id)
            || self.profile_create_form_pin(id, cx).as_ref() != Some(form)
        {
            return;
        }
        let Ok(worker) =
            WorkerRoutePin::capture(&self.data, &self.credentials, id, RouteUse::Management)
        else {
            return;
        };
        let Ok(Some(secret)) = worker.credential(&self.data, &self.credentials) else {
            return;
        };
        self.clear_profile_create_review();
        self.dot_delete_draft = None;
        let operation =
            self.begin_profile_create_worker(&worker, scope.clone(), Some(form.clone()));
        self.status = "Reading exact account roster…".into();
        cx.notify();
        let form = form.clone();
        let name = form.literal_name.clone();
        let color = form.literal_color.clone();
        let cancel = worker.cancellation();
        #[cfg(all(test, feature = "desktop-smoke"))]
        let fixture = self.profile_create_fixture_roster.clone();
        #[cfg(all(test, feature = "desktop-smoke"))]
        if self.profile_create_fixture_hold {
            let result = fixture.ok_or(Error::Unsupported).and_then(|value| {
                conclave::dot::profile_create_draft_for_desktop_fixture(
                    worker.account(),
                    secret.as_str(),
                    &name,
                    Some(&color),
                    &value,
                )
            });
            self.profile_create_fixture_held = Some(ProfileCreatePreviewCompletion {
                worker,
                scope,
                operation,
                form,
                result,
            });
            return;
        }
        let task = cx.background_executor().spawn(async move {
            #[cfg(all(test, feature = "desktop-smoke"))]
            let result = {
                if cancel.load(Ordering::Acquire) {
                    Err(Error::Cancelled)
                } else {
                    fixture.ok_or(Error::Unsupported).and_then(|value| {
                        conclave::dot::profile_create_draft_for_desktop_fixture(
                            worker.account(),
                            secret.as_str(),
                            &name,
                            Some(&color),
                            &value,
                        )
                    })
                }
            };
            #[cfg(all(test, not(feature = "desktop-smoke")))]
            let result: conclave::Result<ProfileCreateDraft> = {
                drop((secret, name, color, cancel));
                Err(Error::Unsupported)
            };
            #[cfg(not(test))]
            let result = worker.adapter().and_then(|adapter| {
                adapter.dot_preview_create_profile_color(
                    worker.account(),
                    Some(secret.as_str()),
                    &name,
                    Some(&color),
                    &cancel,
                )
            });
            (worker, result)
        });
        cx.spawn_in(w, async move |weak, cx| {
            let (worker, result) = task.await;
            let _ = weak.update_in(cx, |this, w, cx| {
                this.finish_profile_create_preview(
                    ProfileCreatePreviewCompletion {
                        worker,
                        scope,
                        operation,
                        form,
                        result,
                    },
                    w,
                    cx,
                );
            });
        })
        .detach();
    }
    fn finish_profile_create_preview(
        &mut self,
        completion: ProfileCreatePreviewCompletion,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ProfileCreatePreviewCompletion {
            worker,
            scope,
            operation,
            form,
            result,
        } = completion;
        if matches!(&result, Err(Error::DotChallenge)) {
            // This preview reads the currently authenticated account's
            // roster; the proposed name/color is not a remote account or
            // route. Require the exact original pending read and form.
            let id = scope.account.id;
            let lease = self.busy.get(&id).cloned();
            if !worker.owns_lease(lease.as_ref()) {
                return;
            }
            let same = self
                .profile_create_editor
                .pending
                .as_ref()
                .is_some_and(|p| {
                    p.id == operation
                        && p.scope == scope
                        && worker.owns_lease(Some(&p.cancel))
                        && p.preview.as_ref() == Some(&form)
                });
            if same
                && worker.account() == &scope.account
                && form.scope == scope
                && self.profile_create_form_content_current(&form, cx)
                && !w.has_active_dialog(cx)
                && !w.has_active_sheet(cx)
                && !w.has_active_prompt()
                && self.record_dot_challenge(&worker, lease.as_ref(), &Error::DotChallenge)
            {
                self.status = if self.dot_challenge_holds.schedule_pause_pending(id) {
                    "Dot challenge reported. New Dot preview unconfirmed; no creation sent. Schedule pause not saved. Automatic scheduled work stays blocked this session. Explicitly pause all enabled schedules for this account before closing or restarting Conclave. Complete verification on the official ChatGPT site if requested. No retry.".into()
                } else {
                    "Dot challenge reported. New Dot preview unconfirmed; no creation sent. Automatic observation and schedules paused. Complete verification on the official ChatGPT site if requested. No retry.".into()
                };
            }
            if same {
                self.profile_create_editor.pending = None;
            }
            let _ = worker.retire_callback(&self.data, &self.credentials, &mut self.busy);
            cx.notify();
            return;
        }
        if !self.retire_profile_create_worker(&worker, &scope, operation, w, cx) {
            return;
        }
        self.status = match result.and_then(|draft| {
            if !draft.matches(&scope.account)
                || !draft.matches_inputs(&form.literal_name, Some(&form.literal_color))
                || !self.profile_create_form_content_current(&form, cx)
            {
                return Err(Error::Conflict);
            }
            let pin = ProfileCreateReviewPin {
                id: Id::new_v4(),
                form,
                observed_count: draft.existing_count(),
            };
            Ok(ProfileCreateReview { pin, draft })
        }) {
            Ok(review) => {
                self.dot_create_draft = Some(review);
                "Review new Dot. No mutation sent.".into()
            }
            Err(e) => format!("Could not preview creation: {e}"),
        };
        cx.notify();
    }
    #[cfg(all(test, feature = "desktop-smoke"))]
    pub(super) fn finish_held_profile_create_preview(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(held) = self.profile_create_fixture_held.take() {
            self.finish_profile_create_preview(held, w, cx);
        }
    }
    fn profile_create_review_current(&self, pin: &ProfileCreateReviewPin, cx: &App) -> bool {
        self.profile_create_form_content_current(&pin.form, cx)
            && self.dot_create_draft.as_ref().is_some_and(|r| {
                r.pin == *pin
                    && r.draft.matches(&pin.form.scope.account)
                    && r.draft
                        .matches_inputs(&pin.form.literal_name, Some(&pin.form.literal_color))
                    && r.draft.existing_count() == pin.observed_count
            })
    }
    pub(super) fn profile_create_review_pin(&self, cx: &App) -> Option<ProfileCreateReviewPin> {
        self.dot_create_draft
            .as_ref()
            .filter(|r| self.profile_create_review_current(&r.pin, cx))
            .map(|r| r.pin.clone())
    }
    pub(super) fn discard_profile_create_review(
        &mut self,
        pin: &ProfileCreateReviewPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
            && self.profile_create_review_current(pin, cx)
        {
            self.clear_profile_create_review();
            cx.notify();
        }
    }
    pub(super) fn apply_dot_creation(
        &mut self,
        expected: &ProfileCreateReviewPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let scope = expected.form.scope.clone();
        let id = scope.account.id;
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.profile_create_busy(id)
            || !self.profile_create_review_current(expected, cx)
        {
            return;
        }
        let Ok(worker) =
            WorkerRoutePin::capture(&self.data, &self.credentials, id, RouteUse::Management)
        else {
            return;
        };
        let Ok(Some(secret)) = worker.credential(&self.data, &self.credentials) else {
            return;
        };
        let Some(review) = self.dot_create_draft.take() else {
            return;
        };
        self.clear_profile_create_review();
        self.dot_create_name
            .update(cx, |i, cx| i.set_value("", w, cx));
        self.dot_create_color
            .update(cx, |i, cx| i.set_value("", w, cx));
        self.profile_create_form_changed(cx);
        self.dots.remove(&id);
        self.roomless_dots.remove(&id);
        let operation = self.begin_profile_create_worker(&worker, scope.clone(), None);
        self.status = "Rechecking roster then one reviewed creation…".into();
        cx.notify();
        let draft = review.draft;
        let cancel = worker.cancellation();
        #[cfg(test)]
        {
            self.profile_create_fixture_attempts += 1;
            self.profile_create_fixture_last = Some((
                draft.name().to_owned(),
                draft.color().map(str::to_owned),
                draft.existing_count(),
            ));
        }
        let task = cx.background_executor().spawn(async move {
            #[cfg(test)]
            let result: conclave::Result<ProfileCreateReceipt> = {
                drop(secret);
                drop(draft);
                cancel.store(true, Ordering::Release);
                Err(Error::Cancelled)
            };
            #[cfg(not(test))]
            let result: conclave::Result<ProfileCreateReceipt> =
                worker.adapter().and_then(|adapter| {
                    adapter.dot_create_profile(
                        worker.account(),
                        Some(secret.as_str()),
                        draft,
                        &cancel,
                    )
                });
            (worker, result)
        });
        cx.spawn_in(w,async move|weak,cx|{
            let (worker,result)=task.await;
            let _=weak.update_in(cx,|this,w,cx|{
                if !this.retire_profile_create_worker(&worker,&scope,operation,w,cx){return;}
                this.status=match result{
                    Ok(r)=>format!("Dot creation acknowledged: {} • {} • requested color {:?}, observed {:?}. Discover profiles then select explicitly.",r.id,r.observed_name,r.requested_color,r.observed_color),
                    Err(e)=>format!("Creation not confirmed: {e}. Discover profiles before retrying manually; no automatic retry."),
                };
                cx.notify();
            });
        }).detach();
    }
    pub(super) fn profile_create_panel(&self, id: Id, cx: &mut Context<Self>) -> impl IntoElement {
        let form = self.profile_create_form_pin(id, cx);
        let review = self.profile_create_review_pin(cx);
        let cancel = review.clone();
        let busy = self.profile_create_busy(id);
        v_flex().gap_1()
            .child(Input::new(&self.dot_create_name))
            .child(Input::new(&self.dot_create_color))
            .child(Button::new("dot-create-preview").label("Review new Dot").disabled(busy||form.is_none())
                .on_click(cx.listener(move|this,_,w,cx|if let Some(form)=form.as_ref(){this.preview_dot_creation(form,w,cx)})))
            .when_some(self.dot_create_draft.as_ref().filter(|r|self.profile_create_review_current(&r.pin,cx)),|panel,r|panel
                .child(div().text_xs().child(format!("Requested color: {:?}",r.draft.color())))
                .child(div().text_xs().child(format!("Create Dot {:?} in this account, workspace {:?}; {} currently observed profiles. Remote profile/thread initialized; existing selection unchanged.",r.draft.name(),r.pin.form.scope.account.dot_account_id.as_deref().unwrap_or("credential default"),r.draft.existing_count())))
                .child(Button::new("dot-create-confirm").primary().label("Create reviewed Dot once").disabled(busy||review.is_none())
                    .on_click(cx.listener(move|this,_,w,cx|if let Some(pin)=review.as_ref(){this.apply_dot_creation(pin,w,cx)})))
                .child(Button::new("dot-create-cancel").label("Discard review")
                    .on_click(cx.listener(move|this,_,w,cx|if let Some(pin)=cancel.as_ref(){this.discard_profile_create_review(pin,w,cx)}))))
    }
}

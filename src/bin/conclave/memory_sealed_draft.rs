//! Explicit separate local passphrase-encrypted memory-editor drafts.
use super::*;
use conclave::dot_memory_snapshot::{
    LocalMemorySourceSummary, MemoryDraftSealForm, MemoryDraftSealReview, MemoryDraftUnlockPlan,
    SealedMemoryDraftArtifact, UnlockedMemoryDraftReview,
};
use gpui_kit::component::WindowExt as _;
use std::path::PathBuf;
use zeroize::Zeroizing;

#[derive(Clone, PartialEq, Eq)]
struct EditorStamp {
    account: Account,
    generation: Id,
    route_generation: Id,
    settings_generation: Id,
    source: Option<LocalMemorySourceSummary>,
    source_text: String,
    edited_sha: [u8; 32],
    path: PathBuf,
}
struct Review<T> {
    stamp: EditorStamp,
    review: T,
}
struct Pending {
    id: Id,
    stamp: EditorStamp,
}
pub(super) struct SealedMemoryUi {
    path: Entity<InputState>,
    passphrase: Entity<InputState>,
    seal: Option<Review<MemoryDraftSealReview>>,
    unlocked: Option<Review<UnlockedMemoryDraftReview>>,
    pending: Option<Pending>,
    // A cancelled KDF is still running until its own callback retires it.
    // No second 64 MiB Argon2 operation can start in the meantime.
    worker: Option<Id>,
    clear_passphrase: bool,
}
impl SealedMemoryUi {
    pub(super) fn new(w: &mut Window, cx: &mut Context<View>) -> Self {
        let path = cx.new(|cx| InputState::new(w, cx).placeholder("Absolute .cdraft path"));
        let passphrase = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder("Local draft passphrase (12+ characters)")
                .masked(true)
        });
        cx.observe(&path, |this, _, cx| {
            this.reconcile_sealed_memory_form(cx);
            cx.notify();
        })
        .detach();
        cx.observe(&passphrase, |_, _, cx| cx.notify()).detach();
        Self {
            path,
            passphrase,
            seal: None,
            unlocked: None,
            pending: None,
            worker: None,
            clear_passphrase: false,
        }
    }
    pub(super) fn lifecycle_work_pending(&self, cx: &App) -> bool {
        self.worker.is_some() || self.has_scope(cx)
    }
    pub(super) fn has_scope(&self, cx: &App) -> bool {
        self.seal.is_some()
            || self.unlocked.is_some()
            || self.pending.is_some()
            || !self.path.read(cx).value().is_empty()
            || !self.passphrase.read(cx).value().is_empty()
    }
}
impl EditorStamp {
    fn capture(v: &View, id: Id, cx: &App) -> Option<Self> {
        if !v.sealed_memory_route(id) {
            return None;
        }
        let account = v
            .data
            .active_account(id, conclave::active_route::RouteUse::Direct)
            .ok()?
            .account()
            .clone();
        let generation = v.credentials.generation(id)?;
        let edited = v.dot_memory_edit_text.read(cx).value();
        let edited_sha = ring::digest::digest(&ring::digest::SHA256, edited.as_bytes())
            .as_ref()
            .try_into()
            .ok()?;
        Some(Self {
            account,
            generation,
            route_generation: v.profile_switch_route_generation,
            settings_generation: v.app_settings_scope_generation,
            source: v
                .dot_memory_draft_origin
                .as_ref()
                .map(|o| o.summary().clone()),
            source_text: v.dot_memory_source_path.read(cx).value().to_string(),
            edited_sha,
            path: PathBuf::from(v.sealed_memory.path.read(cx).value().to_string()),
        })
    }
    fn scope_current(&self, v: &View) -> bool {
        let id = self.account.id;
        v.sealed_memory_route(id)
            && v.data.account(id).ok() == Some(&self.account)
            && v.credentials.generation(id) == Some(self.generation)
            && v.profile_switch_route_generation == self.route_generation
            && v.app_settings_scope_generation == self.settings_generation
    }
    fn current(&self, v: &View, cx: &App) -> bool {
        self.scope_current(v) && Self::capture(v, self.account.id, cx).as_ref() == Some(self)
    }
}
impl View {
    fn sealed_memory_route(&self, id: Id) -> bool {
        self.dot_memory_edit_allowed(id)
            && self.credentials.contains(id)
            && self.workbench_page == WorkbenchPage::Chat
            && self.workbench_section_closed.is_none()
            && !self.room_creating
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.saved_document.is_none()
            && self.direct_reader.is_none()
            && self.memory_migration_dialog.is_none()
    }
    fn sealed_memory_empty_editor(&self, cx: &App) -> bool {
        self.dot_memory_draft_origin.is_none()
            && self.dot_memory_source_review.is_none()
            && self.dot_memory_save_review.is_none()
            && self.dot_memory_edit_text.read(cx).value().is_empty()
            && self.dot_memory_source_path.read(cx).value().is_empty()
    }
    fn sealed_memory_available(&self, id: Id, w: &mut Window, cx: &mut Context<Self>) -> bool {
        self.sealed_memory_route(id)
            && self.sealed_memory.worker.is_none()
            && !w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
    }
    fn sealed_memory_operation_id(&self) -> Option<Id> {
        self.sealed_memory
            .seal
            .as_ref()
            .map(|r| r.review.review_id())
            .or_else(|| {
                self.sealed_memory
                    .unlocked
                    .as_ref()
                    .map(|r| r.review.review_id())
            })
            .or_else(|| self.sealed_memory.pending.as_ref().map(|r| r.id))
    }
    fn discard_sealed_memory_review(
        &mut self,
        expected: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sealed_memory_operation_id() != Some(expected) {
            return;
        }
        self.clear_sealed_memory_review();
        self.reconcile_sealed_memory_render(w, cx);
        cx.notify();
    }
    fn sealed_memory_password_valid(&self, cx: &App) -> bool {
        let value = self.sealed_memory.passphrase.read(cx).value();
        value.len() <= 1024 && value.chars().count() >= 12
    }
    fn clear_sealed_memory_review(&mut self) {
        self.sealed_memory.seal = None;
        self.sealed_memory.unlocked = None;
        self.sealed_memory.pending = None;
        self.sealed_memory.clear_passphrase = true;
    }
    pub(super) fn reconcile_sealed_memory_scope(&mut self) {
        let stale = self
            .sealed_memory
            .seal
            .as_ref()
            .is_some_and(|r| !r.stamp.scope_current(self))
            || self
                .sealed_memory
                .unlocked
                .as_ref()
                .is_some_and(|r| !r.stamp.scope_current(self))
            || self
                .sealed_memory
                .pending
                .as_ref()
                .is_some_and(|r| !r.stamp.scope_current(self));
        if stale {
            self.clear_sealed_memory_review();
        }
    }
    pub(super) fn reconcile_sealed_memory_form(&mut self, cx: &App) {
        self.reconcile_sealed_memory_scope();
        let stale = self
            .sealed_memory
            .seal
            .as_ref()
            .is_some_and(|r| !r.stamp.current(self, cx))
            || self.sealed_memory.unlocked.as_ref().is_some_and(|r| {
                !r.stamp.current(self, cx) || !self.sealed_memory_empty_editor(cx)
            })
            || self
                .sealed_memory
                .pending
                .as_ref()
                .is_some_and(|r| !r.stamp.current(self, cx));
        if stale {
            self.clear_sealed_memory_review();
        }
    }
    pub(super) fn reconcile_sealed_memory_render(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reconcile_sealed_memory_form(cx);
        if std::mem::take(&mut self.sealed_memory.clear_passphrase) {
            self.sealed_memory
                .passphrase
                .update(cx, |input, cx| input.set_value("", w, cx));
        }
    }
    pub(super) fn clear_sealed_memory_scope(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.clear_sealed_memory_review();
        self.sealed_memory.clear_passphrase = false;
        self.sealed_memory
            .path
            .update(cx, |input, cx| input.set_value("", w, cx));
        self.sealed_memory
            .passphrase
            .update(cx, |input, cx| input.set_value("", w, cx));
    }
    fn take_sealed_memory_password(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Zeroizing<String> {
        let password = Zeroizing::new(self.sealed_memory.passphrase.read(cx).value().to_string());
        self.sealed_memory
            .passphrase
            .update(cx, |input, cx| input.set_value("", w, cx));
        password
    }
    fn prepare_memory_seal(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if !self.sealed_memory_available(id, w, cx) {
            return;
        }
        let result = (|| -> conclave::Result<_> {
            let stamp = EditorStamp::capture(self, id, cx).ok_or(Error::Conflict)?;
            let origin = self
                .dot_memory_draft_origin
                .as_ref()
                .ok_or(Error::Conflict)?;
            let edited = self.dot_memory_edit_text.read(cx).value();
            let review = MemoryDraftSealReview::prepare(
                &self.data,
                &self.credentials,
                &MemoryDraftSealForm {
                    origin,
                    edited: &edited,
                    destination: &stamp.path,
                },
            )?;
            Ok(Review { stamp, review })
        })();
        self.clear_sealed_memory_review();
        self.status = match result {
            Ok(review) => {
                self.sealed_memory.seal = Some(review);
                "Review the exact encrypted destination and current editor revision. Nothing saved."
                    .into()
            }
            Err(e) => format!("Draft not reviewed for sealing: {e}"),
        };
        cx.notify();
    }
    fn confirm_memory_seal(&mut self, expected: Id, w: &mut Window, cx: &mut Context<Self>) {
        let Some(r) = self.sealed_memory.seal.as_ref() else {
            return;
        };
        let id = r.stamp.account.id;
        if r.review.review_id() != expected
            || !r.stamp.current(self, cx)
            || !self.sealed_memory_available(id, w, cx)
            || !self.sealed_memory_password_valid(cx)
        {
            return;
        }
        let Some(r) = self.sealed_memory.seal.take() else {
            return;
        };
        let password = self.take_sealed_memory_password(w, cx);
        self.sealed_memory.pending = Some(Pending {
            id: expected,
            stamp: r.stamp,
        });
        self.sealed_memory.worker = Some(expected);
        self.status =
            "Encrypting the exact local draft; no file written until current scope is checked."
                .into();
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { r.review.encrypt(password.as_str()) });
        cx.spawn_in(w, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, w, cx| {
                this.finish_memory_seal(expected, result, w, cx)
            });
        })
        .detach();
    }
    fn retire_sealed_memory_worker(&mut self, expected: Id) -> Option<EditorStamp> {
        if self.sealed_memory.worker != Some(expected) {
            return None;
        }
        self.sealed_memory.worker = None;
        self.sealed_memory
            .pending
            .take()
            .filter(|p| p.id == expected)
            .map(|p| p.stamp)
    }
    fn finish_memory_seal(
        &mut self,
        expected: Id,
        result: conclave::Result<SealedMemoryDraftArtifact>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(stamp) = self.retire_sealed_memory_worker(expected) else {
            cx.notify();
            return;
        };
        let applied = (|| -> conclave::Result<()> {
            if !stamp.current(self, cx) || w.has_active_dialog(cx) || w.has_active_sheet(cx) {
                return Err(Error::Conflict);
            }
            let origin = self
                .dot_memory_draft_origin
                .as_ref()
                .ok_or(Error::Conflict)?;
            let edited = self.dot_memory_edit_text.read(cx).value();
            result?.commit(
                &self.data,
                &self.credentials,
                &MemoryDraftSealForm {
                    origin,
                    edited: &edited,
                    destination: &stamp.path,
                },
                expected,
            )
        })();
        self.status=match applied{
            Ok(())=>"Encrypted local draft written to the reviewed new .cdraft file. No upload or migration.".into(),
            Err(e)=>format!("Encrypted draft not written: {e}"),
        };
        cx.notify();
    }
    fn start_memory_unlock(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if !self.sealed_memory_available(id, w, cx)
            || !self.sealed_memory_empty_editor(cx)
            || self.sealed_memory.unlocked.is_some()
            || !self.sealed_memory_password_valid(cx)
        {
            return;
        }
        let Some(stamp) = EditorStamp::capture(self, id, cx) else {
            return;
        };
        let plan =
            match MemoryDraftUnlockPlan::prepare(&self.data, &self.credentials, id, &stamp.path) {
                Ok(plan) => plan,
                Err(e) => {
                    drop(self.take_sealed_memory_password(w, cx));
                    self.status = format!("Sealed draft not opened: {e}");
                    cx.notify();
                    return;
                }
            };
        let expected = plan.review_id();
        let password = self.take_sealed_memory_password(w, cx);
        self.sealed_memory.unlocked = None;
        self.sealed_memory.pending = Some(Pending {
            id: expected,
            stamp,
        });
        self.sealed_memory.worker = Some(expected);
        self.status = "Unlocking selected encrypted draft for local review only.".into();
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { plan.unlock(password.as_str()) });
        cx.spawn_in(w, async move |weak, cx| {
            let result = task.await;
            let _ = weak.update_in(cx, |this, w, cx| {
                this.finish_memory_unlock(expected, result, w, cx)
            });
        })
        .detach();
    }
    fn finish_memory_unlock(
        &mut self,
        expected: Id,
        result: conclave::Result<UnlockedMemoryDraftReview>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(stamp) = self.retire_sealed_memory_worker(expected) else {
            cx.notify();
            return;
        };
        self.status = match result {
            Ok(review)
                if stamp.current(self, cx)
                    && self.sealed_memory_empty_editor(cx)
                    && !w.has_active_dialog(cx)
                    && !w.has_active_sheet(cx) =>
            {
                self.sealed_memory.unlocked = Some(Review { stamp, review });
                "Review unlocked local text. Nothing inserted into the editor.".into()
            }
            Ok(_) => "Unlocked draft discarded because the exact editor scope changed.".into(),
            Err(e) => format!("Sealed draft not unlocked: {e}"),
        };
        cx.notify();
    }
    fn restore_unlocked_memory(&mut self, expected: Id, w: &mut Window, cx: &mut Context<Self>) {
        let Some(r) = self.sealed_memory.unlocked.as_ref() else {
            return;
        };
        let id = r.stamp.account.id;
        if r.review.review_id() != expected
            || !r.stamp.current(self, cx)
            || !self.sealed_memory_empty_editor(cx)
            || !self.sealed_memory_available(id, w, cx)
        {
            return;
        }
        let Some(r) = self.sealed_memory.unlocked.take() else {
            return;
        };
        self.status =
            match r
                .review
                .restore(&self.data, &self.credentials, id, &r.stamp.path, expected)
            {
                Ok((origin, text)) => {
                    let source = origin.summary().source.to_string_lossy().into_owned();
                    self.dot_memory_source_path
                        .update(cx, |i, cx| i.set_value(source, w, cx));
                    self.dot_memory_edit_text
                        .update(cx, |i, cx| i.set_value(text.as_str(), w, cx));
                    self.dot_memory_draft_origin = Some(origin);
                    self.dot_memory_edit_feedback = Some((
                        "Exact encrypted draft restored to the local editor. Nothing sent.".into(),
                        false,
                    ));
                    "Local draft restored explicitly. No network or migration.".into()
                }
                Err(e) => format!("Draft not restored: {e}"),
            };
        cx.notify();
    }
    pub(super) fn sealed_memory_panel(&self, id: Id, cx: &mut Context<Self>) -> impl IntoElement {
        let available = self.sealed_memory_route(id) && self.sealed_memory.worker.is_none();
        let password_valid = self.sealed_memory_password_valid(cx);
        let muted = cx.theme().muted_foreground;
        v_flex().gap_2().border_t_1().border_color(cx.theme().border).pt_2()
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Encrypted editor draft"))
            .child(div().text_xs().text_color(muted).child("Explicit passphrase encryption in a separate owner-only .cdraft file. Same selected account, credential and original source bytes are required to restore. No autosave or plaintext fallback. Discard clears local review; the encrypted file remains."))
            .child(Input::new(&self.sealed_memory.path).id("sealed-memory-path").aria_label("Absolute encrypted draft .cdraft path"))
            .when(self.dot_memory_draft_origin.is_some(),|p|p.child(Button::new("sealed-memory-review").label("Review seal current draft").disabled(!available)
                .on_click(cx.listener(move|this,_,w,cx|this.prepare_memory_seal(id,w,cx)))))
            .when(self.dot_memory_draft_origin.is_none()||self.sealed_memory.seal.is_some(),|p|p.child(Input::new(&self.sealed_memory.passphrase).id("sealed-memory-passphrase").aria_label("Separate local draft passphrase")))
            .when(self.dot_memory_draft_origin.is_none(),|p|p.child(Button::new("sealed-memory-unlock").label("Unlock sealed draft for review").disabled(!available||!password_valid||self.sealed_memory.unlocked.is_some()||!self.sealed_memory_empty_editor(cx))
                .on_click(cx.listener(move|this,_,w,cx|this.start_memory_unlock(id,w,cx)))))
            .when_some(self.sealed_memory.seal.as_ref(),|p,r|{
                let expected=r.review.review_id();
                p.child(div().text_xs().child(format!("Seal {} edited bytes to {}",r.review.edited_bytes(),r.review.destination().display())))
                    .child(Button::new("sealed-memory-confirm").primary().label("Seal reviewed local draft").disabled(!available||!password_valid||!r.stamp.current(self,cx))
                        .on_click(cx.listener(move|this,_,w,cx|this.confirm_memory_seal(expected,w,cx))))
            })
            .when_some(self.sealed_memory.unlocked.as_ref(),|p,r|{
                let expected=r.review.review_id();let text=r.review.preview();let end=text.floor_char_boundary(text.len().min(8192));
                let preview=SharedString::from(text[..end].to_owned());
                p.child(div().text_xs().child(format!("Original source: {} · {} edited bytes",r.review.source().source.display(),text.len())))
                    .child(div().text_xs().text_color(muted).child(if end<text.len(){"Preview first 8 KiB; restore exact full text."}else{"Complete local text preview"}))
                    .child(div().id("sealed-memory-preview").max_h(px(156.)).overflow_y_scroll().child(div().text_xs().child(preview.clone()).test_text(preview)).test_support())
                    .child(Button::new("sealed-memory-restore").primary().label("Restore reviewed local editor draft").disabled(!available||!r.stamp.current(self,cx)||!self.sealed_memory_empty_editor(cx))
                        .on_click(cx.listener(move|this,_,w,cx|this.restore_unlocked_memory(expected,w,cx))))
            })
            .when_some(self.sealed_memory_operation_id(),|p,expected|p
                .child(Button::new("sealed-memory-discard").small().label("Discard sealed-draft review").on_click(cx.listener(move|this,_,w,cx|this.discard_sealed_memory_review(expected,w,cx)))))
    }
}

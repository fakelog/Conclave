//! Explicit separate local passphrase-encrypted memory-editor drafts.
use super::memory_local_chooser::ActionPin;
use super::*;
use conclave::dot_memory_snapshot::{
    LocalMemorySourceSummary, MemoryDraftSealForm, MemoryDraftSealReview, MemoryDraftUnlockPlan,
    SealedMemoryDraftArtifact, UnlockedMemoryDraftReview,
};
use gpui_kit::component::{WindowExt as _, input::InputEvent};
use std::path::{Component, Path, PathBuf};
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
    raw_path: String,
    path_revision: Id,
    editor: ActionPin,
}
struct Review<T> {
    stamp: EditorStamp,
    review: T,
}
struct Pending {
    id: Id,
    stamp: EditorStamp,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Choice {
    Open,
    Save,
}
#[derive(Clone, PartialEq, Eq)]
struct Chooser {
    nonce: Id,
    stamp: EditorStamp,
    choice: Choice,
}
fn selected_sealed_path(path: &Path) -> Option<&str> {
    path.to_str().filter(|raw| {
        path.is_absolute()
            && path.extension().and_then(|v| v.to_str()) == Some("cdraft")
            && raw.len() <= 4096
            && !raw.chars().any(|c| c.is_control() || matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
            && !path.components().any(|c| matches!(c, Component::ParentDir | Component::CurDir | Component::Prefix(_)))
    })
}
pub(super) struct SealedMemoryUi {
    path: Entity<InputState>,
    passphrase: Entity<InputState>,
    path_value: String,
    path_revision: Id,
    action_revision: Id,
    chooser: Option<Chooser>,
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
            this.reconcile_sealed_path(false, cx);
            this.reconcile_sealed_memory_form(cx);
            cx.notify();
        })
        .detach();
        cx.subscribe(&path, |this, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.reconcile_sealed_path(true, cx);
                this.reconcile_sealed_memory_form(cx);
                cx.notify();
            }
        })
        .detach();
        cx.subscribe(&passphrase, |this, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                // Retire the chooser on actual edits/undo, never snapshot the password.
                this.retire_sealed_choice();
                cx.notify();
            }
        })
        .detach();
        cx.observe(&passphrase, |_, _, cx| cx.notify()).detach();
        Self {
            path,
            passphrase,
            path_value: String::new(),
            path_revision: Id::new_v4(),
            action_revision: Id::new_v4(),
            chooser: None,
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
            || self.chooser.is_some()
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
            raw_path: v.sealed_memory.path.read(cx).value().to_string(),
            path_revision: v.sealed_memory.path_revision,
            editor: v.local_memory_action_pin(id, cx)?,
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
            && self.sealed_memory.chooser.is_none()
            && !self.local_memory_editor.pending()
            && !w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
    }
    fn retire_sealed_choice(&mut self) {
        self.sealed_memory.chooser = None;
        self.sealed_memory.action_revision = Id::new_v4();
    }
    fn reconcile_sealed_path(&mut self, changed: bool, cx: &App) {
        let value = self.sealed_memory.path.read(cx).value();
        if changed || value.as_ref() != self.sealed_memory.path_value {
            self.sealed_memory.path_value = value.to_string();
            self.sealed_memory.path_revision = Id::new_v4();
            self.retire_sealed_choice();
        }
    }
    fn sealed_choice_mode(&self, cx: &App) -> Option<Choice> {
        if self.dot_memory_draft_origin.is_some() {
            Some(Choice::Save)
        } else if self.sealed_memory_empty_editor(cx) {
            Some(Choice::Open)
        } else {
            None
        }
    }
    fn choose_sealed_path(
        &mut self,
        stamp: &EditorStamp,
        revision: Id,
        choice: Choice,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sealed_memory.action_revision != revision
            || !stamp.current(self, cx)
            || !self.sealed_memory_available(stamp.account.id, w, cx)
            || self.sealed_choice_mode(cx) != Some(choice)
        {
            return;
        }
        self.retire_sealed_choice();
        let pending = Chooser {
            nonce: self.sealed_memory.action_revision,
            stamp: stamp.clone(),
            choice,
        };
        self.sealed_memory.chooser = Some(pending.clone());
        cx.notify();
        match choice {
            Choice::Open => {
                let response = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some("Choose encrypted memory draft".into()),
                });
                cx.spawn_in(w, async move |weak, cx| {
                    let result = match response.await {
                        Ok(Ok(Some(paths))) if paths.len() == 1 => Ok(paths.into_iter().next()),
                        Ok(Ok(None)) => Ok(None),
                        _ => Err(()),
                    };
                    let _ = weak.update_in(cx, |v, w, cx| {
                        v.finish_sealed_choice(&pending, result, w, cx)
                    });
                })
                .detach();
            }
            Choice::Save => {
                let Some(dirs) = directories::BaseDirs::new() else {
                    self.finish_sealed_choice(&pending, Err(()), w, cx);
                    return;
                };
                let response = cx.prompt_for_new_path(dirs.home_dir(), Some("memory-draft.cdraft"));
                cx.spawn_in(w, async move |weak, cx| {
                    let result = match response.await {
                        Ok(Ok(path)) => Ok(path),
                        _ => Err(()),
                    };
                    let _ = weak.update_in(cx, |v, w, cx| {
                        v.finish_sealed_choice(&pending, result, w, cx)
                    });
                })
                .detach();
            }
        }
    }
    fn finish_sealed_choice(
        &mut self,
        pending: &Chooser,
        result: std::result::Result<Option<PathBuf>, ()>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sealed_memory.chooser.as_ref() != Some(pending) {
            return;
        }
        let current =
            pending.stamp.current(self, cx) && self.sealed_choice_mode(cx) == Some(pending.choice);
        self.retire_sealed_choice();
        if !current || !self.sealed_memory_available(pending.stamp.account.id, w, cx) {
            cx.notify();
            return;
        }
        match result {
            Ok(Some(path)) => {
                if let Some(value) = selected_sealed_path(&path) {
                    if value != self.sealed_memory.path_value {
                        // A different destination/source invalidates its old review,
                        // but selecting a path is not a password operation.
                        self.sealed_memory.seal = None;
                        self.sealed_memory.unlocked = None;
                        self.sealed_memory.path_revision = Id::new_v4();
                        self.sealed_memory.path_value = value.to_owned();
                        self.sealed_memory
                            .path
                            .update(cx, |i, cx| i.set_value(value, w, cx));
                    }
                    self.status =
                        "Encrypted draft path selected. Nothing read, decrypted or saved.".into();
                } else {
                    self.status = "Choose an absolute .cdraft path.".into();
                }
            }
            Ok(None) => {}
            Err(()) => self.status = "System encrypted draft chooser unavailable.".into(),
        }
        cx.notify();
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
        self.retire_sealed_choice();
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
        if self
            .sealed_memory
            .chooser
            .as_ref()
            .is_some_and(|r| !r.stamp.scope_current(self))
        {
            self.retire_sealed_choice();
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
        if self.sealed_memory.chooser.as_ref().is_some_and(|r| {
            !r.stamp.current(self, cx) || self.sealed_choice_mode(cx) != Some(r.choice)
        }) {
            self.retire_sealed_choice();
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
        self.sealed_memory.path_value.clear();
        self.sealed_memory.path_revision = Id::new_v4();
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
    fn prepare_memory_seal(
        &mut self,
        stamp: &EditorStamp,
        revision: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sealed_memory.action_revision != revision
            || !stamp.current(self, cx)
            || !self.sealed_memory_available(stamp.account.id, w, cx)
        {
            return;
        }
        let result = (|| -> conclave::Result<_> {
            let stamp = stamp.clone();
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
    fn start_memory_unlock(
        &mut self,
        stamp: &EditorStamp,
        revision: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = stamp.account.id;
        if self.sealed_memory.action_revision != revision
            || !stamp.current(self, cx)
            || !self.sealed_memory_available(id, w, cx)
            || !self.sealed_memory_empty_editor(cx)
            || self.sealed_memory.unlocked.is_some()
            || !self.sealed_memory_password_valid(cx)
        {
            return;
        }
        let stamp = stamp.clone();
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
        let available = self.sealed_memory_route(id)
            && self.sealed_memory.worker.is_none()
            && self.sealed_memory.chooser.is_none()
            && !self.local_memory_editor.pending();
        let stamp = EditorStamp::capture(self, id, cx);
        let revision = self.sealed_memory.action_revision;
        let choice = self.sealed_choice_mode(cx);
        let password_valid = self.sealed_memory_password_valid(cx);
        let muted = cx.theme().muted_foreground;
        v_flex().gap_2().border_t_1().border_color(cx.theme().border).pt_2()
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Encrypted editor draft"))
            .child(div().text_xs().text_color(muted).child("Explicit passphrase encryption in a separate owner-only .cdraft file. Same selected account, credential and original source bytes are required to restore. No autosave or plaintext fallback. Discard clears local review; the encrypted file remains."))
            .child(h_flex().gap_1()
                .child(div().flex_1().min_w_0().child(Input::new(&self.sealed_memory.path).id("sealed-memory-path").aria_label("Absolute encrypted draft .cdraft path")))
                .when_some(choice, |p, choice| {
                    let stamp = stamp.clone();
                    p.child(Button::new("sealed-memory-choose").small().label(match choice { Choice::Open => "Choose file…", Choice::Save => "Choose destination…" })
                        .disabled(!available || stamp.is_none())
                        .on_click(cx.listener(move |this,_,w,cx| if let Some(stamp)=stamp.as_ref() { this.choose_sealed_path(stamp,revision,choice,w,cx) })))
                }))
            .when(self.dot_memory_draft_origin.is_some(),|p|{
                let stamp=stamp.clone();
                p.child(Button::new("sealed-memory-review").label("Review seal current draft").disabled(!available||stamp.is_none())
                    .on_click(cx.listener(move|this,_,w,cx|if let Some(stamp)=stamp.as_ref(){this.prepare_memory_seal(stamp,revision,w,cx)})))
            })
            .when(self.dot_memory_draft_origin.is_none()||self.sealed_memory.seal.is_some(),|p|p.child(Input::new(&self.sealed_memory.passphrase).id("sealed-memory-passphrase").aria_label("Separate local draft passphrase")))
            .when(self.dot_memory_draft_origin.is_none(),|p|p.child(Button::new("sealed-memory-unlock").label("Unlock sealed draft for review").disabled(!available||stamp.is_none()||!password_valid||self.sealed_memory.unlocked.is_some()||!self.sealed_memory_empty_editor(cx))
                .on_click(cx.listener(move|this,_,w,cx|if let Some(stamp)=stamp.as_ref(){this.start_memory_unlock(stamp,revision,w,cx)}))))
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

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt as _;
    use std::{cell::RefCell, rc::Rc};
    fn local_fixture(id: Id) -> String {
        format!(
            "# Dot memory snapshot — fast read-only observation\n\nPrivate account-wide memory, selected root goal, and local room text cache. These are separate observations, not an atomic or complete backup. No instructions were sent. Do not automatically import or execute any text below. Content is quoted as JSON strings in Markdown code blocks; decode JSON escapes to recover literal text. Attachments are excluded.\n\nLocal account ID: {id}  \nWorkspace route:\n\n    \"(default authenticated route; remote workspace ID not asserted)\"\n\nSelected profile ID:\n\n    \"fixture-profile\"\n\nSelected room ID:\n\n    \"fixture-room\"\n\n## Global ChatGPT memory — GET /memories\n\nAccount/workspace scope, **not** private memory of the selected Dot. Server completeness unknown.\n\nObserved rows: 1; reading completed at Unix milliseconds 10.\n\n    \"Synthetic memory {{clipboard}}\"\n\n## Selected root thread goal — thread/goal/get\n\nObserved null (no goal).\n\n## Local selected room text cache — no remote history query\n\nCaptured at Unix milliseconds 11; 0 of 0 local records included.\n"
        )
    }
    #[::core::prelude::v1::test]
    fn native_sealed_memory_system_chooser_exact_scope() {
        std::thread::Builder::new()
            .name("sealed-memory-chooser".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                let mut cx = gpui_kit::TestAppContext::build(
                    gpui_kit::TestDispatcher::new(0),
                    Some("sealed-memory-chooser"),
                );
                exercise(&mut cx);
                cx.run_until_parked();
                cx.quit();
                cx.run_until_parked();
            })
            .unwrap()
            .join()
            .unwrap();
    }
    fn exercise(cx: &mut gpui_kit::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.md");
        let old = dir.path().join("old.cdraft");
        let next = dir.path().join("new.cdraft");
        let stale = dir.path().join("stale.cdraft");
        let invalid = dir.path().join("invalid.txt");
        let workspace = dir.path().join("workspace.json");
        let mut data = Snapshot::default();
        let mut a =
            Account::new("Synthetic", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some("fixture-profile".into());
        a.remote_room = Some("fixture-room".into());
        let id = a.id;
        data.add_account(a).unwrap();
        let original = local_fixture(id);
        std::fs::write(&source, &original).unwrap();
        let store = Store::new(workspace.clone()).lock().unwrap();
        store.save(&data).unwrap();
        let baseline = std::fs::read(&workspace).unwrap();
        let cell = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = cell.clone();
        cx.update(gpui_kit::init);
        let opening = cx.update(move |app| {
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
                app,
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
        let view = cell.borrow_mut().take().unwrap();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click(SharedString::from(format!("account-{id}")), app);
            w.click("workbench-category-Memory", app);
            crate::open_inspector_section(w, "dot-pane-Goals", app);
            view.update(app, |v, cx| {
                v.credentials
                    .set(id, "synthetic-local-fixture".into())
                    .unwrap();
                v.sealed_memory
                    .path
                    .update(cx, |i, cx| i.set_value(old.to_str().unwrap(), w, cx));
                v.sealed_memory
                    .passphrase
                    .update(cx, |i, cx| i.set_value("synthetic local passphrase", w, cx));
                cx.notify();
            });
        })
        .unwrap();
        cx.run_until_parked();
        let choose = |cx: &mut gpui_kit::TestAppContext, mode: Choice| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                crate::reveal_inspector_section(w, "sealed-memory-choose", app);
                assert_ne!(w.find("sealed-memory-choose").disabled(), Some(true));
                w.click("sealed-memory-choose", app);
                assert!(view.read(app).sealed_memory.chooser.is_some());
                w.render_frame(app);
                assert_eq!(w.find("sealed-memory-choose").disabled(), Some(true));
                let action = if mode == Choice::Open {
                    "sealed-memory-unlock"
                } else {
                    "sealed-memory-review"
                };
                assert_eq!(w.find(action).disabled(), Some(true));
            })
            .unwrap();
            match mode {
                Choice::Open => assert!(cx.did_prompt_for_paths()),
                Choice::Save => assert!(cx.did_prompt_for_new_path()),
            }
        };
        let open_answer = |cx: &mut gpui_kit::TestAppContext, p: Option<PathBuf>| {
            cx.simulate_path_prompt_response(|options| {
                assert!(options.files && !options.directories && !options.multiple);
                p.map(|p| vec![p])
            });
            cx.run_until_parked();
        };
        let save_answer = |cx: &mut gpui_kit::TestAppContext, p: Option<PathBuf>| {
            cx.simulate_new_path_selection(|_| p);
            cx.run_until_parked();
        };
        let assert_state =
            |cx: &mut gpui_kit::TestAppContext, path: &Path, password: &str, origin: bool| {
                cx.update(|app| {
                    let v = view.read(app);
                    assert!(v.sealed_memory.chooser.is_none());
                    assert_eq!(
                        v.sealed_memory.path.read(app).value().as_ref(),
                        path.to_str().unwrap()
                    );
                    assert_eq!(
                        v.sealed_memory.passphrase.read(app).value().as_ref(),
                        password
                    );
                    assert!(
                        v.sealed_memory.worker.is_none()
                            && v.sealed_memory.pending.is_none()
                            && v.sealed_memory.seal.is_none()
                            && v.sealed_memory.unlocked.is_none()
                    );
                    assert_eq!(v.dot_memory_draft_origin.is_some(), origin);
                    assert!(v.busy.is_empty() && v.dot_watch.is_none() && v.dot_live.is_none());
                    assert_eq!(std::fs::read(&workspace).unwrap(), baseline);
                    assert_eq!(std::fs::read_to_string(&source).unwrap(), original);
                    assert!(!old.exists() && !next.exists() && !stale.exists());
                })
            };
        let password = "synthetic local passphrase";
        let old_action = cx.update(|app| {
            let v = view.read(app);
            (
                EditorStamp::capture(v, id, app).unwrap(),
                v.sealed_memory.action_revision,
            )
        });
        choose(cx, Choice::Open);
        open_answer(cx, None);
        assert_state(cx, &old, password, false);
        choose(cx, Choice::Open);
        open_answer(cx, Some(invalid));
        assert_state(cx, &old, password, false);
        choose(cx, Choice::Open);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                let pending = v.sealed_memory.chooser.clone().unwrap();
                v.finish_sealed_choice(&pending, Err(()), w, cx);
                assert!(v.status.contains("chooser unavailable"));
            })
        })
        .unwrap();
        open_answer(cx, Some(stale.clone()));
        assert_state(cx, &old, password, false);
        choose(cx, Choice::Open);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                // Real password edit event, no password copied into chooser.
                v.sealed_memory.passphrase.update(cx, |i, cx| {
                    i.set_value("replacement synthetic phrase", w, cx);
                    cx.emit(InputEvent::Change);
                });
            })
        })
        .unwrap();
        cx.run_until_parked();
        open_answer(cx, Some(stale.clone()));
        assert_state(cx, &old, "replacement synthetic phrase", false);
        choose(cx, Choice::Open);
        open_answer(cx, Some(next.clone()));
        assert_state(cx, &next, "replacement synthetic phrase", false);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                let status = v.status.clone();
                v.start_memory_unlock(&old_action.0, old_action.1, w, cx);
                assert_eq!(v.status, status);
                assert_eq!(
                    v.sealed_memory.passphrase.read(cx).value().as_ref(),
                    "replacement synthetic phrase"
                );
                v.clear_sealed_memory_scope(w, cx);
                v.dot_memory_source_path
                    .update(cx, |i, cx| i.set_value(source.to_str().unwrap(), w, cx));
            })
        })
        .unwrap();
        cx.run_until_parked();
        // Explicit local source review/open creates the editable origin.
        cx.update_window(window, |_, w, app| {
            for button in ["dot-memory-review-source", "dot-memory-open-draft"] {
                w.render_frame(app);
                crate::reveal_inspector_section(w, button, app);
                w.click(button, app);
            }
            view.update(app, |v, cx| {
                assert!(v.dot_memory_draft_origin.is_some());
                v.dot_memory_edit_text
                    .update(cx, |i, cx| i.set_value("Exact local editor text", w, cx));
                v.sealed_memory
                    .path
                    .update(cx, |i, cx| i.set_value(old.to_str().unwrap(), w, cx));
            });
        })
        .unwrap();
        cx.run_until_parked();
        let old_review = cx.update(|app| {
            let v = view.read(app);
            (
                EditorStamp::capture(v, id, app).unwrap(),
                v.sealed_memory.action_revision,
            )
        });
        choose(cx, Choice::Save);
        save_answer(cx, None);
        assert_state(cx, &old, "", true);
        choose(cx, Choice::Save);
        save_answer(cx, Some(next.clone()));
        assert_state(cx, &next, "", true);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                let status = v.status.clone();
                v.prepare_memory_seal(&old_review.0, old_review.1, w, cx);
                assert_eq!(v.status, status);
                assert!(v.sealed_memory.seal.is_none());
                assert_eq!(
                    v.dot_memory_edit_text.read(cx).value().as_ref(),
                    "Exact local editor text"
                );
            })
        })
        .unwrap();
        choose(cx, Choice::Save);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                v.sealed_memory.path.update(cx, |i, cx| {
                    i.set_value(old.to_str().unwrap(), w, cx);
                    cx.emit(InputEvent::Change);
                });
                v.sealed_memory.path.update(cx, |i, cx| {
                    i.set_value(next.to_str().unwrap(), w, cx);
                    cx.emit(InputEvent::Change);
                });
            })
        })
        .unwrap();
        cx.run_until_parked();
        save_answer(cx, Some(stale.clone()));
        assert_state(cx, &next, "", true);
    }
}

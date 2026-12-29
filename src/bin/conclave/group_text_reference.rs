//! Local preparation and explicitly reviewed ordered-recipient queue admission.
//! No dispatch, automatic observation, clipboard action, remote upload or network.
use super::*;
use conclave::group_text_reference::{
    self as core, OutboundReferenceInput, OutboundReferenceReview, PreparedReferences,
    ReferenceScope, SkipReason, TextReference,
};
use gpui_kit::component::{WindowExt as _, dialog::DialogId};
use std::{
    path::{Path, PathBuf},
    rc::Rc,
};
use zeroize::Zeroizing;

#[derive(Clone, PartialEq, Eq)]
struct Pin {
    group: Id,
    recipients: Rc<GroupRecipients>,
    scope: ReferenceScope,
    generations: BTreeMap<Id, Option<Id>>,
    draft_sha: [u8; 32],
    draft_bytes: usize,
}
struct Row {
    path: PathBuf,
    name: String,
    mime: &'static str,
}
struct Choice {
    id: Id,
    rows: Vec<Row>,
}
struct Pending {
    id: Id,
    cancel: Arc<AtomicBool>,
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
pub(super) struct GroupTextDialog {
    id: Id,
    handle: DialogId,
    focus: FocusHandle,
    pin: Pin,
    chooser: Option<Id>,
    choice: Option<Choice>,
    pending: Option<Pending>,
    prepared: Option<PreparedReferences>,
    selected: Option<Id>,
    review_generation: Id,
    outbound: Option<OutboundReferenceReview>,
    status: String,
}
struct OutboundInputs {
    caption: Zeroizing<String>,
    targets: Vec<Id>,
    explicit_selected_target: bool,
    reference_ids: Vec<Id>,
    busy: BTreeSet<Id>,
}
impl OutboundInputs {
    fn borrow<'a>(&'a self, credentials: &'a Credentials) -> OutboundReferenceInput<'a> {
        OutboundReferenceInput {
            caption: self.caption.as_str(),
            targets: &self.targets,
            explicit_selected_target: self.explicit_selected_target,
            reference_ids: &self.reference_ids,
            credentials,
            busy: &self.busy,
        }
    }
}
fn mime_hint(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("md" | "markdown") => "text/markdown",
        Some("csv") => "text/csv",
        Some("tsv") => "text/tab-separated-values",
        Some("json") => "application/json",
        Some("xml") => "application/xml",
        Some("yaml" | "yml") => "application/yaml",
        Some("html" | "htm") => "text/html",
        Some("css") => "text/css",
        Some("js" | "jsx") => "text/javascript",
        _ => "text/plain",
    }
}
fn safe_display(s: &str) -> bool {
    !s.is_empty()&&s.len()<=4096&&!s.chars().any(|c|c.is_control()||
        matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}
fn selected_rows(paths: Vec<PathBuf>) -> conclave::Result<Choice> {
    if paths.is_empty()
        || paths.len() > core::MAX_ATTACHMENTS_PER_PICK
        || paths.iter().collect::<BTreeSet<_>>().len() != paths.len()
    {
        return Err(Error::Limit);
    }
    let mut rows = Vec::with_capacity(paths.len());
    for path in paths {
        // Only selected path strings are inspected. No stat/open/read here.
        if !path.is_absolute()
            || path.components().any(|c| {
                matches!(
                    c,
                    std::path::Component::ParentDir | std::path::Component::CurDir
                )
            })
            || !path.to_str().is_some_and(safe_display)
        {
            return Err(Error::Invalid("selected file path"));
        }
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| safe_display(name) && name.len() <= 256)
            .ok_or(Error::Invalid("selected filename"))?
            .to_owned();
        let mime = mime_hint(&path);
        rows.push(Row { path, name, mime });
    }
    Ok(Choice {
        id: Id::new_v4(),
        rows,
    })
}
fn reason(reason: SkipReason) -> &'static str {
    match reason {
        SkipReason::TooLarge => "Too large (200,000-byte limit)",
        SkipReason::Empty => "Empty text",
        SkipReason::Binary => "Not usable text",
        SkipReason::ReadFailed => "Could not read exact regular file",
        SkipReason::TooMany => "Too many references",
        SkipReason::InvalidMetadata => "Invalid reviewed name or MIME",
    }
}
fn encoding(value: core::Encoding) -> &'static str {
    match value {
        core::Encoding::Utf8 => "UTF-8",
        core::Encoding::Utf8Bom => "UTF-8 BOM",
        core::Encoding::Utf16LeBom => "UTF-16LE BOM",
        core::Encoding::Utf16BeBom => "UTF-16BE BOM",
        core::Encoding::Utf16LeHeuristic => "UTF-16LE heuristic",
        core::Encoding::Utf16BeHeuristic => "UTF-16BE heuristic",
    }
}
impl View {
    fn group_text_base_ready(&self, group: Id, cx: &App) -> bool {
        self.selection == Selection::Room(group)
            && !self.group_management
            && !self.app_settings_open
            && !self.adding
            && !self.room_creating
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.saved_document.is_none()
            && self.rename_dialog.is_none()
            && self.clear_account_dialog.is_none()
            && self.remove_unused_dialog.is_none()
            && self.sections_dialog.is_none()
            && self.install_account_dialog.is_none()
            && self.metadata_dialog.is_none()
            && self.dot_batch_dialog.is_none()
            && self.group_final_dialog.is_none()
            && self.room_caps_dialog.is_none()
            && self.room_rename_dialog.is_none()
            && self.room_move_dialog.is_none()
            && self.room_notes_dialog.is_none()
            && self.room_note_prompt_dialog.is_none()
            && self.room_remove_empty_dialog.is_none()
            && self.memory_migration_dialog.is_none()
            && !self.vault_busy
            && !self.ownership_busy_ids().contains(&group)
            && self.group_forward.is_none()
            && self.prompt_fill.is_none()
            && !self.reply_intent_pending()
            && !self.restored_draft_stale()
            && !self.attachment_draft_pending(cx)
            && !self.native.has_draft(cx)
    }
    fn group_text_pin(&self, group: Id, cx: &App) -> Option<Pin> {
        if !self.group_text_base_ready(group, cx) {
            return None;
        }
        let recipients = Rc::new(
            GroupRecipients::presented(&self.data, group, self.group_recipients.as_ref()).ok()?,
        );
        let generations = recipients
            .roster
            .keys()
            .map(|id| (*id, self.credentials.generation(*id)))
            .collect();
        let scope = ReferenceScope::capture(&self.data, group).ok()?;
        let value = self.composer.read(cx).value();
        let draft_sha = ring::digest::digest(&ring::digest::SHA256, value.as_bytes())
            .as_ref()
            .try_into()
            .ok()?;
        Some(Pin {
            group,
            recipients,
            scope,
            generations,
            draft_sha,
            draft_bytes: value.len(),
        })
    }
    fn group_text_current(&self, id: Id, cx: &App) -> bool {
        self.group_text_dialog.as_ref().is_some_and(|dialog| {
            dialog.id == id
                && self.group_text_pin(dialog.pin.group, cx).as_ref() == Some(&dialog.pin)
                && dialog
                    .prepared
                    .as_ref()
                    .is_none_or(|prepared| prepared.matches_current(&self.data, 0))
        })
    }
    pub(super) fn group_text_reference_button(
        &self,
        group: Id,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        use gpui_kit::assets::IconName;
        let pin = self.group_text_pin(group, cx);
        Button::new("group-text-reference-open")
            .icon(IconName::Plus)
            .small()
            .ghost()
            .rounded(px(16.))
            .w(px(32.))
            .h(px(32.))
            .tooltip("Prepare local text file references")
            .accessibility_label("Prepare local text file references")
            .disabled(pin.is_none() || self.group_text_reference_active())
            .on_click(cx.listener(move |this, _, w, cx| {
                if let Some(pin) = &pin {
                    this.open_group_text_reference(pin, w, cx)
                }
            }))
    }
    fn open_group_text_reference(&mut self, pin: &Pin, w: &mut Window, cx: &mut Context<Self>) {
        if self.group_text_reference_active()
            || self.group_text_pin(pin.group, cx).as_ref() != Some(pin)
            || !self.group_forward_action_visible(pin.group, w, cx)
        {
            return;
        }
        let id = Id::new_v4();
        let previous_focus = w.focused(cx);
        let weak = cx.weak_entity();
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let body = weak.upgrade().map(|entity| {
                entity.update(app, |view, cx| {
                    if !view.group_text_current(id, cx) {
                        return div().into_any_element();
                    }
                    let Some(state) = view.group_text_dialog.as_ref() else {
                        return div().into_any_element();
                    };
                    view.group_text_body(state, window.viewport_size().height, cx)
                        .into_any_element()
                })
            });
            let footer = weak.upgrade().map(|entity| {
                entity.update(app, |view, cx| {
                    if !view.group_text_current(id, cx) {
                        return div().into_any_element();
                    }
                    let state = view.group_text_dialog.as_ref().unwrap();
                    view.group_text_footer(state, cx).into_any_element()
                })
            });
            let closing = weak.clone();
            dialog
                .title("Local text references")
                .width((window.viewport_size().width - px(48.)).clamp(px(300.), px(760.)))
                .overlay_closable(false)
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .footer(footer.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _, app| {
                    let _ = closing.update(app, |v, cx| {
                        if v.group_text_dialog
                            .as_ref()
                            .is_some_and(|state| state.id == id)
                        {
                            v.group_text_dialog = None;
                            cx.notify();
                        }
                    });
                })
        });
        let Some(focus) = w.focused(cx).filter(|f| previous_focus.as_ref() != Some(f)) else {
            w.close_dialog_by_id(handle, cx);
            return;
        };
        self.group_text_dialog = Some(GroupTextDialog {
            id,
            handle,
            focus,
            pin: pin.clone(),
            chooser: None,
            choice: None,
            pending: None,
            prepared: None,
            selected: None,
            review_generation: Id::new_v4(),
            outbound: None,
            status: "Choose up to 8 files. Nothing is read, inserted or sent.".into(),
        });
        cx.notify();
    }
    /// A cancelled read retains its worker lease until actual completion.
    /// Other local topology/modal actions must not race that lease.
    pub(super) fn group_text_reference_active(&self) -> bool {
        self.group_text_dialog.is_some() || self.group_text_worker.is_some()
    }
    /// Successful navigation discards this ephemeral review synchronously,
    /// before any route can change A→B→A without an intervening frame.
    pub(super) fn close_current_group_text_reference(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.group_text_dialog.as_ref().map(|state| state.id) {
            self.close_group_text_reference(id, w, cx);
        }
    }
    fn close_group_text_reference(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if self.group_text_dialog.as_ref().is_some_and(|d| d.id == id)
            && let Some(state) = self.group_text_dialog.take()
        {
            let handle = state.handle;
            drop(state); // Signal cancellation before closing the surface.
            w.close_dialog_by_id(handle, cx);
            cx.notify();
        }
    }
    pub(super) fn invalidate_group_text_reference(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .group_text_dialog
            .as_ref()
            .is_some_and(|state| !self.group_text_current(state.id, cx))
            && let Some(state) = self.group_text_dialog.take()
        {
            let handle = state.handle; // Drop cancellation before deferred close.
            drop(state);
            w.defer(cx, move |w, cx| {
                w.close_dialog_by_id(handle, cx);
            });
        }
    }
    fn choose_group_text_paths(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if !self.group_text_current(id, cx) || self.group_text_worker.is_some() {
            return;
        }
        let Some(state) = self.group_text_dialog.as_mut() else {
            return;
        };
        if state.chooser.is_some() || state.pending.is_some() || state.prepared.is_some() {
            return;
        }
        let token = Id::new_v4();
        state.chooser = Some(token);
        state.choice = None;
        state.status = "Choose local text files. Contents are not read yet.".into();
        let response = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Choose up to 8 text files".into()),
        });
        cx.notify();
        cx.spawn_in(w, async move |weak, cx| {
            let result = response.await;
            let _ = weak.update_in(cx, |view, _, cx| {
                if !view.group_text_current(id, cx) {
                    return;
                }
                match result {
                    Ok(Ok(Some(paths))) => view.apply_group_text_choice(id, token, Some(paths), cx),
                    Ok(Ok(None)) => view.apply_group_text_choice(id, token, None, cx),
                    _ => {
                        if let Some(state) = view
                            .group_text_dialog
                            .as_mut()
                            .filter(|s| s.id == id && s.chooser == Some(token))
                        {
                            state.chooser = None;
                            state.status =
                                system_chooser_failure_status(SystemChooserFailure::Read);
                            cx.notify();
                        }
                    }
                }
            });
        })
        .detach();
    }
    fn apply_group_text_choice(
        &mut self,
        id: Id,
        token: Id,
        paths: Option<Vec<PathBuf>>,
        cx: &mut Context<Self>,
    ) {
        if !self.group_text_current(id, cx) {
            return;
        }
        let Some(state) = self
            .group_text_dialog
            .as_mut()
            .filter(|s| s.id == id && s.chooser == Some(token))
        else {
            return;
        };
        state.chooser = None;
        state.choice = None;
        match paths.map(selected_rows) {
            Some(Ok(choice)) => {
                state.choice = Some(choice);
                state.status="Review exact selected paths, names and MIME hints, then Prepare locally. Size checked only on Prepare.".into();
            }
            Some(Err(_)) => {
                state.status =
                    "Selection refused. Choose 1–8 distinct safe paths; no file read.".into()
            }
            None => state.status = "Chooser cancelled. No file read.".into(),
        }
        cx.notify();
    }
    fn prepare_group_text_reference(&mut self, id: Id, choice_id: Id, cx: &mut Context<Self>) {
        if !self.group_text_current(id, cx) || self.group_text_worker.is_some() {
            return;
        }
        let Some(state) = self.group_text_dialog.as_mut() else {
            return;
        };
        if state.pending.is_some() || state.chooser.is_some() || state.prepared.is_some() {
            return;
        }
        let Some(choice) = state.choice.as_ref().filter(|c| c.id == choice_id) else {
            return;
        };
        let paths = choice
            .rows
            .iter()
            .map(|row| row.path.clone())
            .collect::<Vec<_>>();
        let rows = choice
            .rows
            .iter()
            .map(|row| (row.name.clone(), row.mime))
            .collect::<Vec<_>>();
        let scope = state.pin.scope.clone(); // Never clone a Snapshot/history into worker.
        let nonce = Id::new_v4();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        self.group_text_worker = Some(nonce);
        state.pending = Some(Pending { id: nonce, cancel });
        state.status = "Reading only the reviewed local files…".into();
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let selected = paths
                .iter()
                .zip(&rows)
                .map(|(path, (name, mime))| core::Selection::new(path, name, mime))
                .collect::<Vec<_>>();
            PreparedReferences::open_picker_selection_with_scope(
                scope,
                &selected,
                &paths,
                0,
                true,
                &worker_cancel,
            )
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |view, cx| {
                if view.group_text_worker != Some(nonce) {
                    return;
                }
                view.group_text_worker = None;
                cx.notify();
                if !view.group_text_current(id, cx) {
                    return;
                }
                let Some(state) = view.group_text_dialog.as_mut().filter(|s| {
                    s.choice.as_ref().is_some_and(|c| c.id == choice_id)
                        && s.pending
                            .as_ref()
                            .is_some_and(|p| p.id == nonce && !p.cancel.load(Ordering::Acquire))
                }) else {
                    return;
                };
                state.pending = None;
                match result {
                    Ok(prepared) if prepared.matches_current(&view.data, 0) => {
                        state.status = format!(
                            "{} prepared, {} skipped. Local only; nothing inserted or sent.",
                            prepared.added().len(),
                            prepared.skipped().len()
                        );
                        state.prepared = Some(prepared);
                        state.selected = None;
                    }
                    _ => {
                        state.status = "Preparation not confirmed. No references published.".into()
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn select_group_text_candidate(&mut self, id: Id, candidate: Id, cx: &mut Context<Self>) {
        if !self.group_text_current(id, cx) {
            return;
        }
        if let Some(state) = self.group_text_dialog.as_mut()
            && state.outbound.is_none()
            && state
                .prepared
                .as_ref()
                .is_some_and(|p| p.added().iter().any(|r| r.id() == candidate))
        {
            state.selected = Some(candidate);
            cx.notify();
        }
    }
    fn remove_group_text_candidate(&mut self, id: Id, candidate: Id, cx: &mut Context<Self>) {
        if !self.group_text_current(id, cx) {
            return;
        }
        if let Some(state) = self.group_text_dialog.as_mut()
            && state.outbound.is_none()
            && let Some(prepared) = state.prepared.as_mut()
            && prepared.remove(candidate)
        {
            if state.selected == Some(candidate) {
                state.selected = None;
            }
            state.review_generation = Id::new_v4();
            state.status = "Exact local candidate removed. Nothing inserted or sent.".into();
            cx.notify();
        }
    }
    fn group_text_outbound_size(&self, state: &GroupTextDialog, cx: &App) -> Option<(usize, bool)> {
        let prepared = state.prepared.as_ref()?;
        let ids = prepared
            .added()
            .iter()
            .map(TextReference::id)
            .collect::<Vec<_>>();
        let caption = self.composer.read(cx).value();
        let explicit_selected_target = !group_text_has_explicit_recipient(caption.as_ref())
            && !state.pin.recipients.selected.is_empty();
        let bytes = prepared
            .outbound_body_bytes(caption.as_ref(), &ids, explicit_selected_target)
            .ok()?;
        Some((
            bytes,
            bytes > conclave::MAX_TEXT || caption.len() > conclave::MAX_TEXT,
        ))
    }
    fn group_text_targets(
        &self,
        state: &GroupTextDialog,
        caption: &str,
    ) -> conclave::Result<Vec<Id>> {
        // The existing composer owns selection and ordering. Never resolve
        // mentions in a compiled reference body, or choose an unselected bot.
        composer_group_targets(
            &self.data,
            state.pin.group,
            caption,
            Some(state.pin.recipients.as_ref()),
        )
    }
    fn outbound_inputs(&self, id: Id, cx: &App) -> conclave::Result<OutboundInputs> {
        if !self.group_text_current(id, cx)
            || self.group_text_worker.is_some()
            || self.group_watch.is_some()
            || !self.group_observation_leases.is_empty()
        {
            return Err(Error::Conflict);
        }
        let state = self.group_text_dialog.as_ref().ok_or(Error::NotFound)?;
        let prepared = state.prepared.as_ref().ok_or(Error::NotFound)?;
        let caption = Zeroizing::new(self.composer.read(cx).value().to_string());
        // Only the already-painted original caption participates in routing.
        // Never pass a compiled reference body to the mention resolver.
        let targets = self.group_text_targets(state, caption.as_str())?;
        let explicit_selected_target = !group_text_has_explicit_recipient(caption.as_str())
            && !state.pin.recipients.selected.is_empty();
        Ok(OutboundInputs {
            caption,
            targets,
            explicit_selected_target,
            reference_ids: prepared.added().iter().map(TextReference::id).collect(),
            busy: self.ownership_busy_ids(),
        })
    }
    fn stop_group_text_observation(&mut self, id: Id, generation: Id, cx: &mut Context<Self>) {
        if !self.group_text_current(id, cx) {
            return;
        }
        let Some(state) = self
            .group_text_dialog
            .as_ref()
            .filter(|s| s.outbound.is_none())
        else {
            return;
        };
        if self
            .group_watch
            .is_some_and(|(room, _, _, g)| room == state.pin.group && g == generation)
        {
            // Explicit user command, not part of review/confirm.
            self.set_group_watch(None);
            if let Some(state) = self.group_text_dialog.as_mut() {
                state.status =
                    "Group observation stopped. Wait for existing reads to return before review."
                        .into();
            }
            cx.notify();
        }
    }
    fn group_text_review_window_current(&self, id: Id, w: &mut Window, cx: &mut App) -> bool {
        w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
            && !w.has_active_prompt()
            && self
                .group_text_dialog
                .as_ref()
                .is_some_and(|state| state.id == id && state.focus.contains_focused(w, cx))
    }
    fn review_group_text_outbound(
        &mut self,
        id: Id,
        generation: Id,
        painted_ids: &[Id],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.group_text_review_window_current(id, w, cx) || !self.group_text_current(id, cx) {
            return;
        }
        let result = (|| -> conclave::Result<OutboundReferenceReview> {
            let input = self.outbound_inputs(id, cx)?;
            let state = self.group_text_dialog.as_ref().ok_or(Error::NotFound)?;
            if state.outbound.is_some()
                || state.review_generation != generation
                || input.reference_ids != painted_ids
            {
                return Err(Error::Conflict);
            }
            OutboundReferenceReview::prepare(
                &self.data,
                state.prepared.as_ref().ok_or(Error::NotFound)?,
                &input.borrow(&self.credentials),
            )
        })();
        if let Some(state) = self
            .group_text_dialog
            .as_mut()
            .filter(|s| s.id == id && s.review_generation == generation && s.outbound.is_none())
        {
            match result {
                Ok(review) => {
                    state.outbound = Some(review);
                    state.status = "Exact outgoing body reviewed locally. Nothing queued or sent.".into();
                }
                Err(Error::Limit) => state.status = "Recipient count exceeds the group turn limit or text exceeds the local 262,144-byte limit. Choose fewer recipients, remove references or shorten caption. No additional truncation or queueing.".into(),
                Err(_) => state.status = "Review unavailable. Choose one or more current Dot recipients in a manual group, each with a credential, within the turn limit; stop observation, wait for all work and keep the total within the text limit. Nothing queued.".into(),
            }
            cx.notify();
        }
    }
    fn back_group_text_outbound(&mut self, id: Id, review_id: Id, cx: &mut Context<Self>) {
        if !self.group_text_current(id, cx) {
            return;
        }
        if let Some(state) = self.group_text_dialog.as_mut()
            && state
                .outbound
                .as_ref()
                .is_some_and(|review| review.id() == review_id)
        {
            state.outbound = None;
            state.review_generation = Id::new_v4();
            state.status =
                "Outbound review discarded. Local candidates and composer unchanged.".into();
            cx.notify();
        }
    }
    fn confirm_group_text_outbound(
        &mut self,
        id: Id,
        review_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.group_text_review_window_current(id, w, cx)
            || !self.group_text_current(id, cx)
            || !self.group_text_dialog.as_ref().is_some_and(|state| {
                state
                    .outbound
                    .as_ref()
                    .is_some_and(|review| review.id() == review_id)
            })
        {
            return;
        }
        let result = (|| -> conclave::Result<usize> {
            let inputs = self.outbound_inputs(id, cx)?;
            let state = self.group_text_dialog.as_mut().ok_or(Error::NotFound)?;
            let prepared = state.prepared.as_ref().ok_or(Error::NotFound)?;
            let review = state.outbound.take().ok_or(Error::Conflict)?;
            state.review_generation = Id::new_v4();
            let input = inputs.borrow(&self.credentials);
            let candidate = review.confirm(review_id, &self.data, prepared, &input, true)?;
            let count = candidate.targets().len();
            // The Store revalidates the consumed review and atomically admits
            // one public body and every exact ordered local target, or none.
            // It does not start observation or dispatch.
            self.store
                .enqueue_group_text_reference(&mut self.data, candidate, prepared, &input)?;
            Ok(count)
        })();
        match result {
            Ok(count) => {
                self.close_group_text_reference(id, w, cx);
                self.restored_draft = None;
                self.composer.update(cx, |i, cx| i.set_value("", w, cx));
                self.group_recipients = None;
                self.status = if count == 1 {
                    "Exact reviewed text queued locally once. Use Send next to dispatch; observation remains stopped.".into()
                } else {
                    format!(
                        "Exact reviewed text queued locally for {count} recipients. Use Send next separately for each; observation remains stopped."
                    )
                };
            }
            Err(_) => {
                if let Some(state) = self.group_text_dialog.as_mut().filter(|s| s.id == id) {
                    state.outbound = None;
                    state.review_generation = Id::new_v4();
                    state.status = "Queue change not confirmed. Draft and local references preserved; verify workspace before reviewing again.".into();
                }
            }
        }
        cx.notify();
    }
    fn group_text_footer(
        &self,
        state: &GroupTextDialog,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let id = state.id;
        let choice = state.choice.as_ref().map(|c| c.id);
        let generation = state.review_generation;
        let ids = state
            .prepared
            .as_ref()
            .map(|p| p.added().iter().map(TextReference::id).collect::<Vec<_>>());
        let mut footer = h_flex().gap_2().flex_wrap().child(
            Button::new("group-text-close")
                .label("Discard / Close")
                .on_click(
                    cx.listener(move |this, _, w, cx| this.close_group_text_reference(id, w, cx)),
                ),
        );
        if let Some(review) = &state.outbound {
            let review_id = review.id();
            let count = review.targets().len();
            return footer
                .child(
                    Button::new("group-text-outbound-back")
                        .label("Back to references")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.back_group_text_outbound(id, review_id, cx)
                        })),
                )
                .child(
                    Button::new("group-text-queue-confirm")
                        .primary()
                        .label(if count == 1 {
                            "Queue text for recipient".into()
                        } else {
                            format!("Queue text for {count} recipients")
                        })
                        .disabled(
                            self.group_watch.is_some() || !self.group_observation_leases.is_empty(),
                        )
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.confirm_group_text_outbound(id, review_id, w, cx)
                        })),
                );
        }
        footer = footer.child(
            Button::new("group-text-prepare")
                .primary()
                .label("Prepare selected files")
                .disabled(
                    choice.is_none()
                        || state.pending.is_some()
                        || state.chooser.is_some()
                        || state.prepared.is_some()
                        || self.group_text_worker.is_some(),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(choice) = choice {
                        this.prepare_group_text_reference(id, choice, cx)
                    }
                })),
        );
        if let Some(ids) = ids {
            footer = footer.child(
                Button::new("group-text-outbound-review")
                    .label("Review text to send")
                    .disabled(
                        ids.is_empty()
                            || self
                                .group_text_outbound_size(state, cx)
                                .is_none_or(|(_, over)| over)
                            || self
                                .group_text_targets(state, self.composer.read(cx).value().as_ref())
                                .is_err()
                            || self.group_watch.is_some()
                            || !self.group_observation_leases.is_empty(),
                    )
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.review_group_text_outbound(id, generation, &ids, w, cx)
                    })),
            );
        }
        footer
    }
    fn group_text_outbound_body(
        &self,
        state: &GroupTextDialog,
        review: &OutboundReferenceReview,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let count = review.targets().len();
        let bytes = format!("{} UTF-8 bytes", review.body().len());
        let body = review.body().to_owned();
        let recipient_rows = review.targets().enumerate().map(|(index, target)| {
            let name = if count == 1 {
                format!("Recipient: {} (Dot)", target.name)
            } else {
                format!("{}. {} (Dot)", index + 1, target.name)
            };
            let route = format!(
                "Profile: {} · Room: {}",
                target.remote_profile.as_deref().unwrap_or_default(),
                target.remote_room.as_deref().unwrap_or_default()
            );
            v_flex()
                .id(SharedString::from(format!(
                    "group-text-reviewed-target-{}",
                    target.id
                )))
                .flex_shrink_0()
                .gap_1()
                .child(div().text_sm().child(name.clone().test_text(name)))
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(route.clone().test_text(route)),
                )
                .test_support()
        });
        v_flex().id("group-text-dialog").gap_2().min_w_0()
            .child(div().text_sm().child("Review exact outgoing text"))
            .when(count > 1,|panel|{
                let heading=format!("Recipients ({count}) in dispatch order");
                panel.child(div().text_sm().child(heading.clone().test_text(heading)))
            })
            .child(v_flex().id("group-text-reviewed-targets").gap_1()
                .max_h(if count==1 {height*0.16} else {height*0.22}).overflow_y_scroll()
                .children(recipient_rows).test_support())
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(bytes.clone().test_text(bytes)))
            .child(div().text_sm().child(if count==1 {
                "Queueing saves the full body in local group history and a pending turn. Send next separately dispatches it and records the outgoing journal. Restart clears pending turns and pauses the group; no automatic resend. Observation remains stopped.".to_owned()
            } else {
                format!("Queueing saves one full body in local group history and {count} pending turns. Send next separately dispatches each exact recipient and records the outgoing journal. Restart clears pending turns and pauses the group; no automatic resend. Observation remains stopped.")
            }))
            .child(div().id("group-text-outbound-scroll").max_h(if count==1{height*0.52}else{height*0.40}).overflow_y_scroll()
                .child(div().id("group-text-outbound-body").font_family("monospace").text_sm()
                    .child(body.clone().test_text(body)).test_support()).test_support())
            .child(div().id("group-text-status").text_xs().text_color(cx.theme().muted_foreground)
                .child(state.status.clone().test_text(state.status.clone())).test_support())
            .test_support().into_any_element()
    }
    fn group_text_body(
        &self,
        state: &GroupTextDialog,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(review) = state.outbound.as_ref() {
            return self.group_text_outbound_body(state, review, height, cx);
        }
        let id = state.id;
        let size = self.group_text_outbound_size(state, cx);
        let targets = self
            .group_text_targets(state, self.composer.read(cx).value().as_ref())
            .ok();
        let selected = state
            .prepared
            .as_ref()
            .and_then(|p| p.added().iter().find(|r| Some(r.id()) == state.selected));
        v_flex().id("group-text-dialog").min_w_0().gap_2()
            .child(div().text_sm().child("Preparation alone does not insert or send anything. Reference text, including @mentions, stays literal. Review text to send and Queue text are separate actions."))
            .child(Button::new("group-text-choose").small().label("Choose text files…")
                .disabled(state.pending.is_some()||state.chooser.is_some()||state.prepared.is_some()||self.group_text_worker.is_some())
                .on_click(cx.listener(move|this,_,w,cx|this.choose_group_text_paths(id,w,cx))))
            .child(div().id("group-text-status").text_xs().text_color(cx.theme().muted_foreground).child(state.status.clone().test_text(state.status.clone())).test_support())
            .when_some(self.group_watch.filter(|(room, _, _, _)| *room == state.pin.group), |panel, (_, _, _, generation)| {
                panel.child(div().text_xs().text_color(cx.theme().muted_foreground)
                    .child("Stop group observation before an outbound review; local preparation does not require this."))
                    .child(Button::new("group-text-stop-observation").small().label("Stop group observation")
                        .on_click(cx.listener(move |this, _, _, cx| this.stop_group_text_observation(id, generation, cx))))
            })
            .when(self.group_watch.is_none() && !self.group_observation_leases.is_empty(), |panel| panel.child(div().text_xs().child("Waiting for existing observation reads before outgoing review.")))
            .when(state.prepared.as_ref().is_some_and(|p| !p.added().is_empty()), |panel| panel.child(div().text_xs().text_color(cx.theme().muted_foreground)
                .child("Review includes all retained files in this order. Remove a candidate to exclude it.")))
            .when_some(targets.as_ref(),|panel,targets|{
                let label=format!("{} explicit recipient{} from the group composer; review shows exact dispatch order.",targets.len(),if targets.len()==1{""}else{"s"});
                panel.child(div().id("group-text-recipient-count").text_xs().text_color(cx.theme().muted_foreground).child(label.clone().test_text(label)).test_support())
            })
            .when(targets.is_none(),|panel|panel.child(div().text_xs().text_color(cx.theme().muted_foreground).child("Choose recipients in the group composer before reviewing outgoing text.")))
            .when_some(size, |panel, (bytes, over)| {
                let label = format!("Text to send: {bytes} / {} UTF-8 bytes", conclave::MAX_TEXT);
                panel.child(div().id("group-text-outbound-size").text_xs()
                    .child(label.clone().test_text(label)).test_support())
                    .when(over, |panel| {
                        let reason = "Over local text limit. Remove one or more references or shorten caption. No additional truncation.";
                        panel.child(div().id("group-text-outbound-over-limit").text_sm()
                            .text_color(cx.theme().danger).child(reason.test_text(reason)).test_support())
                    })
            })
            .child(v_flex().gap_1().id("group-text-scroll").max_h(height*0.42).overflow_y_scroll()
                .when_some(state.choice.as_ref().filter(|_|state.prepared.is_none()),|list,choice|{
                    list.children(choice.rows.iter().map(|row|{
                        let path = row.path.display().to_string();
                        let mime = format!("Declared MIME hint: {} · size checked on Prepare",row.mime);
                        v_flex().gap_1()
                            .child(div().text_sm().child(row.name.clone().test_text(row.name.clone())))
                            .child(div().text_xs().child(path.clone().test_text(path)))
                            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(mime.clone().test_text(mime)))
                    }))
                })
                .when_some(state.prepared.as_ref(),|list,prepared|{
                    list.children(prepared.added().iter().map(|reference|{
                        let candidate=reference.id();
                        v_flex().gap_1().child(h_flex().gap_1().items_center()
                            .child(div().flex_1().min_w_0().text_sm().truncate().child(reference.name().to_owned()))
                            .child(Button::new(SharedString::from(format!("group-text-preview-{candidate}"))).small().label("Read literal")
                                .aria_selected(state.selected==Some(candidate))
                                .on_click(cx.listener(move|this,_,_,cx|this.select_group_text_candidate(id,candidate,cx))))
                            .child(Button::new(SharedString::from(format!("group-text-remove-{candidate}"))).small().label("Remove")
                                .on_click(cx.listener(move|this,_,_,cx|this.remove_group_text_candidate(id,candidate,cx)))))
                            .child(reference_metadata(reference,cx))
                    })).children(prepared.skipped().iter().map(|s|{
                        let label = format!("{}: {}",s.name(),reason(s.reason()));
                        div().text_xs().child(label.clone().test_text(label))
                    }))
                }).test_support())
            .when_some(selected,|panel,reference|panel.child(div().id("group-text-literal-scroll").max_h(height*0.35).overflow_y_scroll()
                .child(div().id("group-text-literal-body").text_sm().font_family("monospace").child(reference.text().to_owned().test_text(reference.text().to_owned())).test_support()).test_support()))
            .test_support().into_any_element()
    }
}
fn reference_metadata(reference: &TextReference, cx: &App) -> impl IntoElement {
    v_flex()
        .gap_1()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(div().child(format!(
            "{} · {} bytes · {} · {} UTF-16 units · {} omitted · {} replacement units",
            reference.declared_mime(),
            reference.source_bytes(),
            encoding(reference.encoding()),
            reference.decoded_units(),
            reference.omitted_units(),
            reference.replacement_units()
        )))
        .child(div().child(format!("Source SHA-256: {}", reference.source_sha256())))
        .child(div().child(format!(
            "Retained text SHA-256: {}",
            reference.retained_sha256()
        )))
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
impl View {
    /// Inject only synthetic chooser results; actual preparation action
    /// still reads pinned fixture files and uses production core.
    pub(super) fn group_text_fixture_choice(
        &mut self,
        paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if let Some(state) = self.group_text_dialog.as_mut() {
            let (id, token) = (state.id, Id::new_v4());
            state.chooser = Some(token);
            self.apply_group_text_choice(id, token, Some(paths), cx);
        }
    }
    pub(super) fn group_text_fixture_outbound_ids(&self) -> Option<(Id, Id)> {
        let state = self.group_text_dialog.as_ref()?;
        Some((state.id, state.outbound.as_ref()?.id()))
    }
    pub(super) fn group_text_fixture_confirm(
        &mut self,
        id: Id,
        review: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.confirm_group_text_outbound(id, review, w, cx);
    }
    pub(super) fn group_text_fixture_ids(&self) -> Vec<Id> {
        self.group_text_dialog
            .as_ref()
            .and_then(|state| state.prepared.as_ref())
            .map(|prepared| prepared.added().iter().map(TextReference::id).collect())
            .unwrap_or_default()
    }
}

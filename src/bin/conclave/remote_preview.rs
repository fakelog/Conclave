//! Explicit room-file, canonical Library-file and typed URL-only Library
//! preview. No output path, alternate lookup or automatic fetch.
use super::media_paint_rows::{MediaPaintRows, observed_row};
use super::*;
use conclave::{
    active_route::{RouteUse, WorkerRoutePin},
    dot::{
        DownloadTarget, LibraryNode, LibraryRoster, LibraryUrlOnlyPreview,
        LibraryUrlOnlyPreviewPlan, RemoteAttachment,
    },
    download_preview::{SavedMediaScope, SavedPreview},
};
use gpui_kit::component::{WindowExt as _, dialog::DialogId};
#[path = "room_file_save.rs"]
mod room_file_save;
#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
pub(crate) use room_file_save::RoomFileSaveTestCompletion;
pub(crate) use room_file_save::{RoomFileSavePicker, RoomFileSaveReview, RoomFileSaveWorker};

#[derive(Clone, PartialEq, Eq)]
enum Source {
    Room {
        local: Id,
        remote: String,
        file: String,
        attachment: RemoteAttachment,
        revision: [u8; 32],
    },
    Library {
        observation: Id,
        node: LibraryNode,
    },
    LibraryUrlOnly {
        observation: Id,
        node: LibraryNode,
    },
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct PreviewPin {
    account: Account,
    generation: Id,
    route_generation: Id,
    settings_generation: Id,
    source: Source,
}
impl PreviewPin {
    pub(super) fn literal_text_only(&self) -> bool {
        matches!(self.source, Source::LibraryUrlOnly { .. })
    }
    pub(super) fn title(&self) -> &str {
        match &self.source {
            Source::Room {
                attachment, file, ..
            } => attachment.name.as_deref().unwrap_or(file),
            Source::Library { node, .. } | Source::LibraryUrlOnly { node, .. } => &node.title,
        }
    }
    fn detail(&self) -> String {
        match &self.source {
            Source::Room { remote, file, .. } => {
                format!("Exact room message: {remote} · File: {file}")
            }
            Source::Library { node, .. } => format!(
                "Exact Library node: {} · File: {}",
                node.id,
                node.file_id.as_deref().unwrap_or("")
            ),
            Source::LibraryUrlOnly { node, .. } => format!(
                "Exact Library node: {} · URL-only source (no file ID)",
                node.id
            ),
        }
    }
}
#[derive(Clone, Copy)]
enum LibraryPreviewKind {
    Known,
    UrlOnly,
}
struct LibraryPreviewBase {
    account: Account,
    generation: Id,
    route_generation: Id,
    settings_generation: Id,
    observation: Id,
}
impl LibraryPreviewBase {
    fn pin(
        &self,
        roster: &LibraryRoster,
        node: &LibraryNode,
        kind: LibraryPreviewKind,
    ) -> Option<PreviewPin> {
        if roster.observation_id() != self.observation
            || roster.items.iter().filter(|n| n.id == node.id).count() != 1
            || !roster.items.contains(node)
        {
            return None;
        }
        // Preserve exact capability/target checks for each distinct kind.
        // An observed URL-only row never becomes a fabricated file ID.
        let source = match kind {
            LibraryPreviewKind::Known => {
                roster
                    .download_target(&self.account, &node.id, node.file_id.as_deref()?)
                    .ok()?;
                Source::Library {
                    observation: self.observation,
                    node: node.clone(),
                }
            }
            LibraryPreviewKind::UrlOnly => {
                if node.file_id.is_some() || !node.url_only_downloadable {
                    return None;
                }
                roster.url_only_target(&self.account, &node.id).ok()?;
                Source::LibraryUrlOnly {
                    observation: self.observation,
                    node: node.clone(),
                }
            }
        };
        Some(PreviewPin {
            account: self.account.clone(),
            generation: self.generation,
            route_generation: self.route_generation,
            settings_generation: self.settings_generation,
            source,
        })
    }
}
/// Ephemeral render-only Preview scope, independent of Library Save.
/// Reacquire complete scope/idle and the typed plan on every click; do
/// not store a credential, target, or authorization in this common pin.
pub(super) struct LibraryPreviewPaintScope {
    base: LibraryPreviewBase,
    enabled: bool,
}
impl LibraryPreviewPaintScope {
    fn pin(
        &self,
        roster: &LibraryRoster,
        node: &LibraryNode,
        kind: LibraryPreviewKind,
    ) -> Option<PreviewPin> {
        self.base.pin(roster, node, kind)
    }
}
pub(super) struct RemotePreviewReview {
    handle: DialogId,
    id: Id,
    pin: PreviewPin,
    url_plan: Option<Box<LibraryUrlOnlyPreviewPlan>>,
    url_focus: Option<FocusHandle>,
}
pub(super) struct RemotePreviewWorker {
    id: Id,
    pin: PreviewPin,
    cancel: Arc<AtomicBool>,
}
enum FetchPlan {
    Known(Box<(DownloadTarget, SavedMediaScope)>),
    UrlOnly(Box<LibraryUrlOnlyPreviewPlan>),
}
enum PreviewResult {
    Known(conclave::Result<Option<SavedPreview>>),
    UrlOnly {
        plan: Box<LibraryUrlOnlyPreviewPlan>,
        result: conclave::Result<LibraryUrlOnlyPreview>,
    },
}
#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
pub(super) struct RemotePreviewTestCompletion {
    worker: WorkerRoutePin,
    id: Id,
    pin: PreviewPin,
    result: PreviewResult,
}

impl View {
    fn remote_preview_route(&self, id: Id, pane: DotPane) -> bool {
        self.selection == Selection::Account(id)
            && self.dot_pane == pane
            && self.workbench_page == WorkbenchPage::Chat
            && self.details_visible()
            && self.workbench_section_closed
                != Some((self.selection, self.dot_pane, self.workbench_page))
            && !self.group_management
            && !self.app_settings_open
            && !self.adding
            && !self.room_creating
            && !self.vault_busy
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.direct_reader.is_none()
            && self.account_file_picker.is_none()
            && self.account_file_review.is_none()
            && self.library_url_review_dialog.is_none()
            && self.selected_export_dialog.is_none()
            && self.data.require_direct_owner(id).is_ok()
    }
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    pub(super) fn library_preview_fixture_node(&self) -> Option<(&str, bool)> {
        match &self.remote_preview_review.as_ref()?.pin.source {
            Source::Library { node, .. } => Some((&node.id, false)),
            Source::LibraryUrlOnly { node, .. } => Some((&node.id, true)),
            _ => None,
        }
    }
    fn remote_preview_account(&self, id: Id, pane: DotPane) -> Option<(&Account, Id)> {
        if !self.remote_preview_route(id, pane) {
            return None;
        }
        let a = self
            .data
            .active_account(id, RouteUse::Direct)
            .ok()?
            .account();
        if a.provider != Provider::Dot
            || a.remote_profile.is_none()
            || a.remote_room.is_none()
            || self
                .data
                .accounts
                .iter()
                .any(|other| conclave::room_dispatch_fence::dot_alias(a, other))
        {
            return None;
        }
        Some((a, self.credentials.generation(id)?))
    }
    fn remote_room_preview_source(
        &self,
        id: Id,
        local: Id,
        remote: &str,
        file: &str,
        attachment: &RemoteAttachment,
    ) -> Option<Source> {
        self.remote_room_file_source(id, local, remote, file, attachment, true, None)
    }
    /// Ordinary room-file Save predates the Accepted-only Preview operation.
    /// Retain its exact observed-row eligibility, without relaxing Preview.
    /// Its endpoint addresses the file ID, not the distinct part ID.
    #[allow(clippy::too_many_arguments)]
    fn remote_room_file_source(
        &self,
        id: Id,
        local: Id,
        remote: &str,
        file: &str,
        attachment: &RemoteAttachment,
        accepted_only: bool,
        paint: Option<&MediaPaintRows<'_>>,
    ) -> Option<Source> {
        self.data.dot_download_target(id, remote, file).ok()?;
        let row = observed_row(&self.data, id, Some(local), remote, paint)?;
        if (accepted_only && row.delivery != Delivery::Accepted)
            || !matches!(row.role, Role::User | Role::Assistant)
            || attachment.file_id.as_deref() != Some(file)
            || !row.dot_attachments.contains(attachment)
            || row
                .dot_attachments
                .iter()
                .filter(|att| att.file_id.as_deref() == Some(file))
                .count()
                != 1
            || (accepted_only
                && attachment.attachment_id.as_ref().is_some_and(|part| {
                    row.dot_attachments
                        .iter()
                        .filter(|att| att.attachment_id.as_ref() == Some(part))
                        .count()
                        != 1
                }))
        {
            return None;
        }
        Some(Source::Room {
            local,
            remote: remote.into(),
            file: file.into(),
            attachment: attachment.clone(),
            revision: super::direct_copy::revision(row)?,
        })
    }
    fn remote_room_preview_pin(
        &self,
        id: Id,
        local: Id,
        remote: &str,
        file: &str,
        attachment: &RemoteAttachment,
    ) -> Option<PreviewPin> {
        self.room_preview_paint_pin(id, local, remote, file, attachment, None)
    }
    fn room_preview_paint_pin(
        &self,
        id: Id,
        local: Id,
        remote: &str,
        file: &str,
        attachment: &RemoteAttachment,
        paint: Option<&MediaPaintRows<'_>>,
    ) -> Option<PreviewPin> {
        let (account, generation) = self.remote_preview_account(id, DotPane::Media)?;
        Some(PreviewPin {
            account: account.clone(),
            generation,
            route_generation: self.profile_switch_route_generation,
            settings_generation: self.app_settings_scope_generation,
            source: if paint.is_some() {
                self.remote_room_file_source(id, local, remote, file, attachment, true, paint)?
            } else {
                self.remote_room_preview_source(id, local, remote, file, attachment)?
            },
        })
    }
    /// A local transition from direct chat to the already existing Media
    /// review. Never stop an explicit observer or discard attachment/reply
    /// preparation in order to reach that pane. Plain composer text stays.
    pub(super) fn direct_attachment_preview_local_ready(&self, cx: &App) -> bool {
        matches!(self.dot_pane, DotPane::Chat | DotPane::Media)
            && self.remote_preview_review.is_none()
            && self.dot_watch.is_none()
            && self.dot_watch_leases.is_empty()
            && self.dot_live.is_none()
            && self.dot_picker_request.is_none()
            && !self.attachment_draft_pending(cx)
            && !self.reply_intent_pending()
            && !self.native.has_draft(cx)
            && self.secret.read(cx).value().is_empty()
            && self.prompt_fill.is_none()
    }
    pub(super) fn open_direct_attachment_preview(
        &mut self,
        painted: &super::direct_copy::DirectAttachmentPin,
        attachment: &RemoteAttachment,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = painted.account_id();
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || !self.direct_attachment_button_enabled(id)
            || !self.direct_attachment_preview_local_ready(cx)
            || !self.remote_preview_idle(id)
        {
            return;
        }
        let Some(row) = self.resolve_current_attachment_row(painted, cx) else {
            return;
        };
        let Some(remote) = row.remote_id.clone() else {
            return;
        };
        let local = row.id;
        let Some(file) = attachment
            .file_id
            .as_deref()
            .filter(|file| conclave::dot::valid_id(file))
        else {
            return;
        };
        let Some(source) = self.remote_room_preview_source(id, local, &remote, file, attachment)
        else {
            return;
        };
        let Ok(account) = self.data.account(id).cloned() else {
            return;
        };
        let Some(generation) = self.credentials.generation(id) else {
            return;
        };
        // No network, credentials or file bytes are touched by this change
        // of inspector presentation. The existing review remains sole gate.
        if !self.open_inspector_pane(id, DotPane::Media, w, cx) {
            return;
        }
        self.inspector = true;
        let Some(review) = self.remote_room_preview_pin(id, local, &remote, file, attachment)
        else {
            cx.notify();
            return;
        };
        // The pane transition deliberately changes the old navigation epoch.
        // Reacquire an exact visible row under the new epoch, but do not
        // silently adopt any changed account, credential, row or attachment.
        let visible = self
            .data
            .messages(id)
            .iter()
            .find(|m| m.id == local)
            .and_then(|row| self.direct_copy_action(id, cx)?.attachment_pin(row))
            .is_some_and(|pin| self.resolve_current_attachment_row(&pin, cx).is_some());
        if !visible
            || review.account != account
            || review.generation != generation
            || review.source != source
        {
            cx.notify();
            return;
        }
        self.open_remote_preview_review(&review, w, cx);
    }
    fn remote_library_preview_base(&self, id: Id) -> Option<(LibraryPreviewBase, &LibraryRoster)> {
        let (a, generation) = self.remote_preview_account(id, DotPane::Library)?;
        let roster = self.dot_library_observed.as_ref()?;
        let secret = self.credentials.get(id)?;
        if !roster.matches_credential(a, &secret) {
            return None;
        }
        Some((
            LibraryPreviewBase {
                account: a.clone(),
                generation,
                route_generation: self.profile_switch_route_generation,
                settings_generation: self.app_settings_scope_generation,
                observation: roster.observation_id(),
            },
            roster,
        ))
    }
    fn remote_library_preview_pin(&self, id: Id, node: &LibraryNode) -> Option<PreviewPin> {
        let (base, roster) = self.remote_library_preview_base(id)?;
        base.pin(roster, node, LibraryPreviewKind::Known)
    }
    fn remote_library_url_preview_pin(&self, id: Id, node: &LibraryNode) -> Option<PreviewPin> {
        let (base, roster) = self.remote_library_preview_base(id)?;
        base.pin(roster, node, LibraryPreviewKind::UrlOnly)
    }
    pub(super) fn library_preview_paint_scope(&self, id: Id) -> Option<LibraryPreviewPaintScope> {
        let roster = self.dot_library_observed.as_ref()?;
        if !roster
            .items
            .iter()
            .any(|n| n.file_id.is_some() || n.url_only_downloadable)
        {
            return None;
        }
        let (base, _) = self.remote_library_preview_base(id)?;
        Some(LibraryPreviewPaintScope {
            base,
            enabled: self.remote_preview_review.is_none() && self.remote_preview_idle(id),
        })
    }
    fn library_url_preview_plan_current(
        &self,
        pin: &PreviewPin,
        plan: &LibraryUrlOnlyPreviewPlan,
    ) -> bool {
        let Source::LibraryUrlOnly { observation, node } = &pin.source else {
            return false;
        };
        self.dot_library_observed.as_ref().is_some_and(|roster| {
            plan.account() == &pin.account
                && plan.node() == node
                && plan.observation_id() == *observation
                && plan.current(&self.data, &self.credentials, roster)
        })
    }
    pub(super) fn remote_preview_current(&self, pin: &PreviewPin) -> bool {
        let fresh = match &pin.source {
            Source::Room {
                local,
                remote,
                file,
                attachment,
                ..
            } => self.remote_room_preview_pin(pin.account.id, *local, remote, file, attachment),
            Source::Library { node, .. } => self.remote_library_preview_pin(pin.account.id, node),
            Source::LibraryUrlOnly { node, .. } => {
                self.remote_library_url_preview_pin(pin.account.id, node)
            }
        };
        fresh.as_ref() == Some(pin)
    }
    fn remote_preview_target(&self, pin: &PreviewPin) -> conclave::Result<DownloadTarget> {
        if !self.remote_preview_current(pin) {
            return Err(Error::Conflict);
        }
        match &pin.source {
            Source::Room { remote, file, .. } => {
                self.data.dot_download_target(pin.account.id, remote, file)
            }
            Source::Library { node, .. } => self
                .dot_library_observed
                .as_ref()
                .ok_or(Error::Conflict)?
                .download_target(
                    &pin.account,
                    &node.id,
                    node.file_id.as_deref().ok_or(Error::Conflict)?,
                ),
            Source::LibraryUrlOnly { .. } => Err(Error::Conflict),
        }
    }
    fn remote_preview_idle(&self, id: Id) -> bool {
        self.remote_preview_worker.is_none()
            && !self.room_file_save_active()
            && !self.history_media_save_active()
            && self.saved_document.is_none()
            && !self.outbound_session_busy(id, false)
            && !self.account_file_save_active()
            && self.library_url_worker.is_none()
            && conclave::room_dispatch_fence::require_direct_write_idle(&self.data, id).is_ok()
    }
    pub(super) fn room_file_preview_button(
        &self,
        id: Id,
        row: conclave::dot_media_rows::KnownRow<'_>,
        paint: Option<&MediaPaintRows<'_>>,
        cx: &mut Context<Self>,
    ) -> Button {
        let (remote, file, attachment, local) = row;
        self.remote_preview_button(
            self.room_preview_paint_pin(id, local, remote, file, attachment, paint),
            format!("room-file-preview-{local}-{file}"),
            id,
            attachment.name.as_deref().unwrap_or(file),
            cx,
        )
    }
    pub(super) fn library_file_preview_button(
        &self,
        node: &LibraryNode,
        paint: Option<&LibraryPreviewPaintScope>,
        cx: &mut Context<Self>,
    ) -> Button {
        let pin = paint.and_then(|p| {
            p.pin(
                self.dot_library_observed.as_ref()?,
                node,
                LibraryPreviewKind::Known,
            )
        });
        let enabled = pin.is_some() && paint.is_some_and(|p| p.enabled);
        self.preview_button_with_enabled(
            pin,
            enabled,
            format!("library-file-preview-{}", node.id),
            &node.title,
            true,
            cx,
        )
        .accessibility_label(format!("Review preview {} ({})", node.title, node.id))
        .tooltip(format!(
            "Review preview {} ({}). Fetch exact file in memory; no file written.",
            node.title, node.id
        ))
    }
    pub(super) fn library_url_preview_button(
        &self,
        node: &LibraryNode,
        paint: Option<&LibraryPreviewPaintScope>,
        cx: &mut Context<Self>,
    ) -> Button {
        let pin = paint.and_then(|p| {
            p.pin(
                self.dot_library_observed.as_ref()?,
                node,
                LibraryPreviewKind::UrlOnly,
            )
        });
        let enabled = pin.is_some() && paint.is_some_and(|p| p.enabled);
        self.preview_button_with_enabled(
            pin,
            enabled,
            format!("library-url-preview-{}", node.id),
            &node.title,
            true,
            cx,
        )
        .accessibility_label(format!("Review preview {} ({})", node.title, node.id))
        .tooltip(format!(
            "Review preview {} ({}). Fetch exact file in memory; no file written.",
            node.title, node.id
        ))
    }
    fn remote_preview_button(
        &self,
        pin: Option<PreviewPin>,
        button: String,
        id: Id,
        title: &str,
        cx: &mut Context<Self>,
    ) -> Button {
        let enabled =
            pin.is_some() && self.remote_preview_review.is_none() && self.remote_preview_idle(id);
        self.preview_button_with_enabled(pin, enabled, button, title, false, cx)
    }
    fn preview_button_with_enabled(
        &self,
        pin: Option<PreviewPin>,
        enabled: bool,
        button: String,
        title: &str,
        compact_library: bool,
        cx: &mut Context<Self>,
    ) -> Button {
        Button::new(SharedString::from(button))
            .small()
            .when(compact_library, |button| {
                button
                    .ghost()
                    .icon(gpui_kit::assets::IconName::Eye)
                    .w(rems(2.))
                    .h(rems(2.))
            })
            .when(!compact_library, |button| {
                button.outline().label("Review preview")
            })
            .accessibility_label(format!("Review preview {title}"))
            .tooltip("Fetch exact selected file for in-memory preview only; no file written")
            .disabled(!enabled)
            .on_click(cx.listener(move |v, _, w, cx| {
                if let Some(pin) = pin.as_ref() {
                    v.open_remote_preview_review(pin, w, cx)
                }
            }))
    }
    fn remote_preview_review_current(&self, d: &RemotePreviewReview) -> bool {
        self.remote_preview_current(&d.pin)
            && self.remote_preview_idle(d.pin.account.id)
            && match (&d.pin.source, &d.url_plan) {
                (Source::LibraryUrlOnly { .. }, Some(plan)) => {
                    self.library_url_preview_plan_current(&d.pin, plan)
                }
                (Source::LibraryUrlOnly { .. }, None) => false,
                (_, None) => true,
                (_, Some(_)) => false,
            }
    }
    fn open_remote_preview_review(
        &mut self,
        pin: &PreviewPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.remote_preview_review.is_some()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || !self.remote_preview_current(pin)
            || !self.remote_preview_idle(pin.account.id)
        {
            return;
        }
        let url_plan = if let Source::LibraryUrlOnly { node, .. } = &pin.source {
            let Some(roster) = self.dot_library_observed.as_ref() else {
                return;
            };
            let Ok(plan) = LibraryUrlOnlyPreviewPlan::prepare(
                &self.data,
                &self.credentials,
                roster,
                pin.account.id,
                &node.id,
            ) else {
                return;
            };
            if !self.library_url_preview_plan_current(pin, &plan) {
                return;
            }
            Some(Box::new(plan))
        } else {
            None
        };
        let id = Id::new_v4();
        let weak = cx.weak_entity();
        let previous_focus = w.focused(cx);
        let opening = std::rc::Rc::new(std::cell::Cell::new(None));
        let opened = opening.clone();
        let handle=w.open_dialog(cx,move|dialog,window,app|{
            let Some(handle)=opened.get() else{return dialog;};let Some(entity)=weak.upgrade() else{return dialog;};let v=entity.read(app);
            let Some(d)=v.remote_preview_review.as_ref().filter(|d|d.handle==handle&&d.id==id) else{return dialog;};
            let ready=v.remote_preview_review_current(d);let url_only=d.pin.literal_text_only();let title=d.pin.title().to_owned();let detail=d.pin.detail();let name=d.pin.account.name.clone();let workspace=d.pin.account.dot_account_id.as_deref().unwrap_or("Credential default").to_owned();let cancel=weak.clone();let confirm=weak.clone();let closed=weak.clone();
            dialog.title("Review in-memory file preview").width(window.rem_size()*34.).overlay_closable(false)
                .child(v_flex().id("remote-preview-review").gap_2().test_support()
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(div().text_xs().child(format!("Account: {name} · Workspace: {workspace}")))
                    .child(div().text_xs().child(detail))
                    .child(div().text_sm().child(if url_only{"Fetch the exact URL-only Library node once after a fresh verified roster proof. Only supported bounded literal text or sanitized images can be displayed. No file ID, output file, alternate lookup, automatic retry, HTML execution or external resources."}else{"Fetch the exact selected file once using its existing verified route. No output file, alternate lookup, automatic retry, HTML execution or external resources. Only supported bounded text, image and PDF can be displayed."}))
                    .when(!ready,|p|p.child(div().text_sm().child("Source changed; cancel and review the current row."))))
                .footer(h_flex().gap_2().flex_wrap()
                    .child(Button::new("remote-preview-cancel").label("Cancel").on_click(move|_,w,app|{let _=cancel.update(app,|v,cx|v.close_remote_preview_review(handle,id,w,cx));}))
                    .child(Button::new("remote-preview-confirm").primary().label("Fetch preview only").disabled(!ready).on_click(move|_,w,app|{let _=confirm.update(app,|v,cx|v.confirm_remote_preview(handle,id,w,cx));})))
                .on_close(move|_,_,app|{let _=closed.update(app,|v,cx|{if v.remote_preview_review.as_ref().is_some_and(|d|d.handle==handle&&d.id==id){v.remote_preview_review=None;cx.notify();}});})
        });
        opening.set(Some(handle));
        let url_focus = if url_plan.is_some() {
            let Some(focus) = w.focused(cx).filter(|f| previous_focus.as_ref() != Some(f)) else {
                w.close_dialog_by_id(handle, cx);
                return;
            };
            Some(focus)
        } else {
            None
        };
        self.remote_preview_review = Some(RemotePreviewReview {
            handle,
            id,
            pin: pin.clone(),
            url_plan,
            url_focus,
        });
        cx.notify();
    }
    fn close_remote_preview_review(
        &mut self,
        handle: DialogId,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .remote_preview_review
            .as_ref()
            .is_some_and(|d| d.handle == handle && d.id == id)
        {
            self.remote_preview_review = None;
            w.close_dialog_by_id(handle, cx);
            cx.notify();
        }
    }
    pub(super) fn drop_transient_preview(&mut self, snapshot_id: Id) {
        if self
            .dot_saved_preview
            .as_ref()
            .is_some_and(|saved| saved.snapshot_id == snapshot_id && saved.transient.is_some())
        {
            self.dot_saved_preview = None;
        }
    }
    pub(super) fn cancel_remote_preview_scope(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.cancel_room_file_save_scope(w, cx);
        if let Some((h, id)) = self
            .remote_preview_review
            .as_ref()
            .map(|d| (d.handle, d.id))
        {
            self.close_remote_preview_review(h, id, w, cx);
        }
        if let Some(worker) = self.remote_preview_worker.as_ref() {
            worker.cancel.store(true, Ordering::Release);
        }
        if self
            .dot_saved_preview
            .as_ref()
            .is_some_and(|saved| saved.transient.is_some())
        {
            self.dot_saved_preview = None;
        }
    }
    pub(super) fn invalidate_remote_preview_scope(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.invalidate_room_file_save_scope(w, cx);
        if let Some((h, id)) = self
            .remote_preview_review
            .as_ref()
            .filter(|d| {
                !self.remote_preview_current(&d.pin)
                    || d.url_plan
                        .as_ref()
                        .is_some_and(|plan| !self.library_url_preview_plan_current(&d.pin, plan))
            })
            .map(|d| (d.handle, d.id))
        {
            self.close_remote_preview_review(h, id, w, cx);
        }
        if let Some(worker) = self.remote_preview_worker.as_ref()
            && !self.remote_preview_current(&worker.pin)
        {
            worker.cancel.store(true, Ordering::Release);
        }
        if self
            .dot_saved_preview
            .as_ref()
            .and_then(|saved| saved.transient.as_ref())
            .is_some_and(|pin| !self.remote_preview_current(pin))
        {
            self.dot_saved_preview = None;
        }
    }
    fn confirm_remote_preview(
        &mut self,
        handle: DialogId,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = self
            .remote_preview_review
            .as_ref()
            .filter(|d| d.handle == handle && d.id == id)
        else {
            return;
        };
        if !self.remote_preview_review_current(d)
            || d.url_focus
                .as_ref()
                .is_some_and(|focus| !focus.contains_focused(w, cx) || w.has_active_sheet(cx))
        {
            return;
        }
        let pin = d.pin.clone();
        let aid = pin.account.id;
        let known = if d.url_plan.is_none() {
            let Ok(target) = self.remote_preview_target(&pin) else {
                return;
            };
            let Ok(scope) = target.capture_media_scope(&self.data, &self.credentials) else {
                return;
            };
            Some(FetchPlan::Known(Box::new((target, scope))))
        } else {
            None
        };
        let Ok(worker) =
            WorkerRoutePin::capture(&self.data, &self.credentials, aid, RouteUse::Direct)
        else {
            return;
        };
        let Ok(Some(secret)) = worker.credential(&self.data, &self.credentials) else {
            return;
        };
        let Some(review) = self.remote_preview_review.take() else {
            return;
        };
        let fetch = match (known, review.url_plan) {
            (Some(fetch), None) => fetch,
            (None, Some(plan)) => FetchPlan::UrlOnly(plan),
            _ => return,
        };
        w.close_dialog_by_id(handle, cx);
        let cancel = worker.cancellation();
        self.busy.insert(aid, cancel.clone());
        self.remote_preview_worker = Some(RemotePreviewWorker {
            id,
            pin: pin.clone(),
            cancel,
        });
        self.dot_saved_preview = None;
        self.status = "Fetching exact file for in-memory preview only…".into();
        cx.notify();
        #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
        if let Some((mime, bytes)) = self.remote_preview_test_transport.as_ref() {
            let result = match fetch {
                FetchPlan::Known(known) => {
                    let (target, scope) = *known;
                    PreviewResult::Known(conclave::dot::transient_preview_for_desktop_fixture(
                        &target,
                        &secret,
                        scope,
                        mime,
                        bytes.clone(),
                    ))
                }
                FetchPlan::UrlOnly(plan) => {
                    let result = conclave::dot::library_url_only_preview_for_desktop_fixture(
                        &plan,
                        mime,
                        bytes.clone(),
                    );
                    PreviewResult::UrlOnly { plan, result }
                }
            };
            self.remote_preview_test_pending = Some(RemotePreviewTestCompletion {
                worker,
                id,
                pin,
                result,
            });
            return;
        }
        let task = cx.background_executor().spawn(async move {
            let result = match fetch {
                FetchPlan::Known(known) => {
                    let (target, scope) = *known;
                    PreviewResult::Known(worker.adapter().and_then(|adapter| {
                        adapter.dot_preview(
                            worker.account(),
                            Some(secret.as_str()),
                            &target,
                            scope,
                            &worker.cancellation(),
                        )
                    }))
                }
                FetchPlan::UrlOnly(plan) => {
                    let result = worker.adapter().and_then(|adapter| {
                        adapter.dot_preview_library_url_only(
                            worker.account(),
                            Some(secret.as_str()),
                            &plan,
                            &worker.cancellation(),
                        )
                    });
                    PreviewResult::UrlOnly { plan, result }
                }
            };
            (worker, id, pin, result)
        });
        cx.spawn(async move |weak, cx| {
            let (worker, id, pin, result) = task.await;
            let _ = weak.update(cx, |v, cx| {
                v.finish_remote_preview(worker, id, pin, result, cx)
            });
        })
        .detach();
    }
    fn finish_remote_preview(
        &mut self,
        worker: WorkerRoutePin,
        id: Id,
        pin: PreviewPin,
        result: PreviewResult,
        cx: &mut Context<Self>,
    ) {
        let aid = pin.account.id;
        let same = self.remote_preview_worker.as_ref().is_some_and(|pending| {
            pending.id == id && pending.pin == pin && worker.owns_lease(Some(&pending.cancel))
        });
        let owns = worker.owns_lease(self.busy.get(&aid));
        if !same || !owns {
            if owns {
                self.busy.remove(&aid);
            }
            if same {
                self.remote_preview_worker = None;
            }
            cx.notify();
            return;
        }
        let current = worker
            .require_current_callback(&self.data, &self.credentials, self.busy.get(&aid))
            .is_ok()
            && self.remote_preview_current(&pin);
        let challenge = if current {
            let error = match (&pin.source, &result) {
                (Source::LibraryUrlOnly { .. }, PreviewResult::UrlOnly { plan, result })
                    if self.library_url_preview_plan_current(&pin, plan) =>
                {
                    result.as_ref().err()
                }
                (Source::LibraryUrlOnly { .. }, _) | (_, PreviewResult::UrlOnly { .. }) => None,
                (_, PreviewResult::Known(result)) => result.as_ref().err(),
            };
            error.and_then(|error| self.file_read_challenge_status(&worker, error))
        } else {
            None
        };
        self.busy.remove(&aid);
        self.remote_preview_worker = None;
        if let Some(status) = challenge {
            self.status = status;
            cx.notify();
            return;
        }
        if !current {
            self.status = "Preview cancelled or source changed. No file saved or displayed.".into();
            cx.notify();
            return;
        }
        let result = match (&pin.source, result) {
            (Source::LibraryUrlOnly { .. }, PreviewResult::UrlOnly { plan, result })
                if self.library_url_preview_plan_current(&pin, &plan) =>
            {
                self.dot_library_observed
                    .as_ref()
                    .ok_or(Error::Conflict)
                    .and_then(|roster| {
                        result?.into_current(&plan, &self.data, &self.credentials, roster)
                    })
                    .and_then(|preview| match preview {
                        Some(p)
                            if p.path().is_none()
                                && matches!(&p, SavedPreview::Text(_) | SavedPreview::Image(_)) =>
                        {
                            Ok(Some(p))
                        }
                        None => Ok(None),
                        _ => Err(Error::Conflict),
                    })
            }
            (Source::LibraryUrlOnly { .. }, _) | (_, PreviewResult::UrlOnly { .. }) => {
                Err(Error::Conflict)
            }
            (_, PreviewResult::Known(result)) => result,
        };
        self.status = match result {
            Ok(Some(snapshot)) if snapshot.path().is_none() => {
                let mut saved = DotSavedPreview::new(pin.account.clone(), snapshot);
                saved.transient = Some(pin);
                self.dot_saved_preview = Some(saved);
                "Exact in-memory preview ready. No output file written.".into()
            }
            Ok(_) => "No supported safe preview for this file. Nothing saved.".into(),
            Err(e) => format!("Preview unavailable: {e}. No fallback or file saved."),
        };
        cx.notify();
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc};
    const TOKEN: &str = "synthetic-preview-native-only";
    #[::core::prelude::v1::test]
    fn native_remote_preview_exact_room_library_no_file() {
        std::thread::Builder::new()
            .name("remote-preview-fixture".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise)
            .unwrap()
            .join()
            .unwrap();
    }
    #[::core::prelude::v1::test]
    fn native_direct_known_attachment_preview_short_and_virtual_exact_media_review() {
        std::thread::Builder::new()
            .name("direct-row-file-preview".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise_direct_row_preview)
            .unwrap()
            .join()
            .unwrap();
    }
    #[::core::prelude::v1::test]
    fn native_library_url_only_preview_exact_literal_image_and_cancel() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            std::thread::Builder::new()
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise_library_url_preview(width, height))
                .unwrap()
                .join()
                .unwrap();
        }
    }
    fn exercise_library_url_preview(width: f32, height: f32) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut data = Snapshot::default();
        let mut account = Account::new(
            "URL-only Library fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.set_dot_account_id("fixture-workspace").unwrap();
        account.remote_profile = Some("fixture-profile".into());
        account.remote_room = Some("fixture-room".into());
        let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        proxy.set_nonblocking(true).unwrap();
        account.proxy = Some(format!("http://{}", proxy.local_addr().unwrap()));
        let aid = account.id;
        data.add_account(account.clone()).unwrap();
        store.save(&data).unwrap();
        let path = store.path().to_owned();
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
        let button = "library-url-preview-libfile_native_fixture";
        const LITERAL: &str = "# Literal [link](https://example.invalid)\n**Not rendered**";
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                // Hard fixture before any session credential.
                v.remote_preview_test_transport =
                    Some(("text/markdown".into(), LITERAL.as_bytes().to_vec()));
                v.navigate(Selection::Account(aid), w, cx);
                v.credentials.set(aid, TOKEN.into()).unwrap();
                assert!(v.open_inspector_pane(aid, DotPane::Library, w, cx));
                v.inspector = true;
                v.dot_library_observed = Some(
                    conclave::dot::library_url_only_roster_for_desktop_fixture(&account, TOKEN)
                        .unwrap(),
                );
                cx.notify();
            })
        })
        .unwrap();
        app.run_until_parked();
        if width == 1440. {
            app.update_window(window, |_, w, cx| {
                view.update(cx, |v, cx| {
                    audit_library_preview_scope(v, aid, &account, w, cx)
                });
            })
            .unwrap();
            app.run_until_parked();
        }
        let open = |app: &mut gpui_kit::HeadlessAppContext| {
            app.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                crate::reveal_inspector_section(w, button, cx);
                assert!(w.find(button).visible());
                assert_ne!(w.find(button).disabled(), Some(true));
                w.click(button, cx);
                let v = view.read(cx);
                let d = v.remote_preview_review.as_ref().unwrap();
                assert!(matches!(d.pin.source, Source::LibraryUrlOnly { .. }));
                assert!(
                    d.url_plan.is_some()
                        && v.remote_preview_test_pending.is_none()
                        && v.busy.is_empty()
                );
            })
            .unwrap();
            app.run_until_parked();
        };
        let advance = |app: &mut gpui_kit::HeadlessAppContext| {
            app.advance_clock(std::time::Duration::from_secs(1));
            app.run_until_parked();
        };
        let confirm = |app: &mut gpui_kit::HeadlessAppContext| {
            app.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                assert!(w.find("remote-preview-review").visible());
                w.click("remote-preview-confirm", cx);
                let v = view.read(cx);
                assert!(
                    v.remote_preview_test_pending.is_some()
                        && v.busy.len() == 1
                        && v.busy.contains_key(&aid)
                );
            })
            .unwrap();
            advance(app);
        };
        let complete = |app: &mut gpui_kit::HeadlessAppContext| {
            app.update(|cx| {
                view.update(cx, |v, cx| {
                    let p = v.remote_preview_test_pending.take().unwrap();
                    assert!(matches!(&p.result, PreviewResult::UrlOnly { .. }));
                    v.finish_remote_preview(p.worker, p.id, p.pin, p.result, cx);
                    assert!(v.busy.is_empty() && v.remote_preview_worker.is_none());
                })
            });
            app.run_until_parked();
        };
        // Cancel review without fetching.
        open(&mut app);
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click("remote-preview-cancel", cx);
            assert!(
                view.read(cx).remote_preview_test_pending.is_none()
                    && view.read(cx).busy.is_empty()
            );
        })
        .unwrap();
        advance(&mut app);
        // Replaced roster with identical display node, old observation invalid.
        open(&mut app);
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                let d = v.remote_preview_review.as_ref().unwrap();
                let (h, id) = (d.handle, d.id);
                v.dot_library_observed = Some(
                    conclave::dot::library_url_only_roster_for_desktop_fixture(&account, TOKEN)
                        .unwrap(),
                );
                v.confirm_remote_preview(h, id, w, cx);
                assert!(v.remote_preview_test_pending.is_none());
                v.invalidate_remote_preview_scope(w, cx);
                assert!(v.remote_preview_review.is_none());
            })
        })
        .unwrap();
        advance(&mut app);
        // Exact Markdown MIME remains literal, never rendered.
        open(&mut app);
        confirm(&mut app);
        complete(&mut app);
        app.update_window(window,|_,w,cx|{
            w.render_frame(cx);
            let v=view.read(cx);
            assert!(matches!(v.dot_saved_preview.as_ref().map(|s|&s.snapshot),Some(SavedPreview::Text(t)) if t.text()==LITERAL&&t.mime_type()=="text/markdown"&&t.path().is_none()));
            crate::reveal_inspector_section(w,"dot-saved-text-open",cx);
            w.click("dot-saved-text-open",cx);
            w.render_frame(cx);
            assert!(w.find("dot-saved-literal-body").visible());
            assert!(w.try_find("dot-saved-document-rendered-body").is_none());
            w.click("dot-saved-document-close",cx);
        }).unwrap();
        advance(&mut app);
        use image::ImageEncoder as _;
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&[20, 60, 100, 255], 1, 1, image::ExtendedColorType::Rgba8)
            .unwrap();
        app.update(|cx| {
            view.update(cx, |v, cx| {
                v.remote_preview_test_transport = Some(("image/png".into(), png));
                cx.notify();
            })
        });
        open(&mut app);
        confirm(&mut app);
        complete(&mut app);
        app.update_window(window,|_,w,cx|{
            w.render_frame(cx);
            assert!(matches!(view.read(cx).dot_saved_preview.as_ref().map(|s|&s.snapshot),Some(SavedPreview::Image(i)) if i.path().is_none()&&i.dimensions()==(1,1)));
            crate::reveal_inspector_section(w,"dot-saved-image-open",cx);
            w.click("dot-saved-image-open",cx);
            w.render_frame(cx);
            assert!(view.read(cx).saved_document.is_some());
            w.click("dot-saved-document-close",cx);
        }).unwrap();
        advance(&mut app);
        // Late cancellation/rekey cannot display; its lease is retired only on callback.
        open(&mut app);
        confirm(&mut app);
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.credentials
                    .set(aid, "synthetic-rekey-url-preview".into())
                    .unwrap();
                v.invalidate_remote_preview_scope(w, cx);
                assert!(
                    v.remote_preview_worker
                        .as_ref()
                        .is_some_and(|w| w.cancel.load(Ordering::Acquire))
                );
            })
        })
        .unwrap();
        complete(&mut app);
        app.update_window(window, |_, _w, cx| {
            view.update(cx, |v, cx| {
                assert!(v.dot_saved_preview.is_none());
                v.credentials.set(aid, TOKEN.into()).unwrap();
                v.dot_library_observed = Some(
                    conclave::dot::library_url_only_roster_for_desktop_fixture(&account, TOKEN)
                        .unwrap(),
                );
                cx.notify();
            })
        })
        .unwrap();
        app.run_until_parked();
        for mode in 0..3 {
            open(&mut app);
            confirm(&mut app);
            app.update(|cx| {
                view.update(cx, |v, cx| {
                    let pending = v.remote_preview_test_pending.take().unwrap();
                    let PreviewResult::UrlOnly { plan, .. } = pending.result else {
                        panic!("URL-only fixture");
                    };
                    if mode == 1 {
                        pending.worker.cancellation().store(true, Ordering::Release);
                    }
                    v.finish_remote_preview(
                        pending.worker,
                        pending.id,
                        pending.pin,
                        PreviewResult::UrlOnly {
                            plan,
                            result: Err(if mode == 0 {
                                Error::Http(403)
                            } else {
                                Error::DotChallenge
                            }),
                        },
                        cx,
                    );
                    assert!(
                        v.busy.is_empty()
                            && v.remote_preview_worker.is_none()
                            && v.dot_saved_preview.is_none()
                    );
                    assert_eq!(v.dot_challenge_holds.blocks_automatic(aid), mode == 2);
                    assert!(!v.dot_challenge_holds.schedule_pause_pending(aid));
                    assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
                    if mode == 2 {
                        assert!(v.status.contains("nothing saved or displayed"));
                    }
                })
            });
            advance(&mut app);
        }
        // A newly grouped owner may not confirm old Direct review.
        open(&mut app);
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                let d = v.remote_preview_review.as_ref().unwrap();
                let (h, id) = (d.handle, d.id);
                v.data
                    .create_owned_room("Synthetic owner change", vec![aid], RoomMode::Manual)
                    .unwrap();
                v.confirm_remote_preview(h, id, w, cx);
                assert!(v.remote_preview_test_pending.is_none() && v.busy.is_empty());
                v.invalidate_remote_preview_scope(w, cx);
                assert!(v.remote_preview_review.is_none() && v.dot_saved_preview.is_none());
                assert!(
                    !v.account_file_save_active()
                        && !v.room_file_save_active()
                        && !v.history_media_save_active()
                        && v.library_url_picker.is_none()
                        && v.library_url_review_dialog.is_none()
                        && v.library_url_worker.is_none()
                );
                assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
            })
        })
        .unwrap();
        assert!(!dir.path().join("Native fixture file").exists());
        app.update(|cx| {
            view.update(cx, |v, cx| {
                v.credentials.remove(aid);
                v.stop_dot_watch();
                v.set_group_watch(None);
                cx.notify();
            })
        });
        assert_eq!(
            proxy.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }

    fn audit_library_preview_scope(
        v: &mut View,
        aid: Id,
        account: &Account,
        w: &mut Window,
        cx: &mut Context<View>,
    ) {
        use std::{hint::black_box, time::Instant};
        let original = v.data.clone();
        let old_roster = v.dot_library_observed.take().unwrap();
        let full =
            conclave::dot::library_url_only_roster_batch_for_desktop_fixture(account, TOKEN, 25)
                .unwrap();
        v.dot_library_observed = Some(full);
        let mut members = Vec::new();
        for i in 1..512 {
            let mut other = Account::new(
                &format!("fixture {i}"),
                Provider::Dot,
                Provider::Dot.default_url(),
                "",
            )
            .unwrap();
            other.remote_profile = Some(format!("synthetic-profile-{i}"));
            other.remote_room = Some(format!("synthetic-room-{i}"));
            members.push(other.id);
            v.data.add_account(other).unwrap();
        }
        for (i, chunk) in members.chunks(32).enumerate() {
            v.data.rooms.push(
                conclave::Room::new(
                    &format!("fixture group {i}"),
                    chunk.to_vec(),
                    RoomMode::Manual,
                )
                .unwrap(),
            );
        }
        v.data.validate().unwrap();
        let roster = v.dot_library_observed.as_ref().unwrap();
        let baseline = || {
            roster
                .items
                .iter()
                .map(|node| {
                    let pin = v.remote_library_url_preview_pin(aid, node);
                    let enabled = pin.is_some()
                        && v.remote_preview_review.is_none()
                        && v.remote_preview_idle(aid);
                    (pin, enabled)
                })
                .collect::<Vec<_>>()
        };
        let shared = || {
            let paint = v.library_preview_paint_scope(aid).unwrap();
            roster
                .items
                .iter()
                .map(|node| {
                    let pin = paint.pin(roster, node, LibraryPreviewKind::UrlOnly);
                    let enabled = pin.is_some() && paint.enabled;
                    (pin, enabled)
                })
                .collect::<Vec<_>>()
        };
        assert!(baseline() == shared());
        assert!(
            baseline()
                .iter()
                .all(|(pin, enabled)| pin.is_some() && *enabled)
        );
        black_box(baseline());
        black_box(shared());
        fn sample<T>(f: &impl Fn() -> T) -> f64 {
            let t = Instant::now();
            for _ in 0..10 {
                black_box(f());
            }
            t.elapsed().as_secs_f64() * 1000. / 10.
        }
        let mut before = Vec::new();
        let mut after = Vec::new();
        for i in 0..7 {
            if i % 2 == 0 {
                before.push(sample(&baseline));
                after.push(sample(&shared));
            } else {
                after.push(sample(&shared));
                before.push(sample(&baseline));
            }
        }
        before.sort_by(f64::total_cmp);
        after.sort_by(f64::total_cmp);
        eprintln!(
            "Library Preview actual View scope batch, 512/16/25: min/median/max {:.3}/{:.3}/{:.3} -> {:.3}/{:.3}/{:.3} ms",
            before[0], before[3], before[6], after[0], after[3], after[6]
        );
        let stale = shared()[0].0.clone().unwrap();
        let full = v.dot_library_observed.as_ref().unwrap().clone();
        v.dot_library_observed = Some(
            conclave::dot::library_url_only_roster_batch_for_desktop_fixture(account, TOKEN, 25)
                .unwrap(),
        );
        assert!(!v.remote_preview_current(&stale));
        v.open_remote_preview_review(&stale, w, cx);
        assert!(v.remote_preview_review.is_none());
        v.dot_library_observed = Some(full);
        // Tampered and duplicate display rows cannot create a pin.
        let roster = v.dot_library_observed.as_ref().unwrap();
        let paint = v.library_preview_paint_scope(aid).unwrap();
        let mut changed = roster.items[0].clone();
        changed.title.push_str(" changed");
        assert!(
            paint
                .pin(roster, &changed, LibraryPreviewKind::UrlOnly)
                .is_none()
        );
        assert!(v.remote_library_url_preview_pin(aid, &changed).is_none());
        let duplicate = roster.items[0].clone();
        v.dot_library_observed
            .as_mut()
            .unwrap()
            .items
            .push(duplicate.clone());
        let roster = v.dot_library_observed.as_ref().unwrap();
        let paint = v.library_preview_paint_scope(aid).unwrap();
        assert!(
            paint
                .pin(roster, &duplicate, LibraryPreviewKind::UrlOnly)
                .is_none()
        );
        assert!(v.remote_library_url_preview_pin(aid, &duplicate).is_none());
        // Exact known-ID and URL-only Preview scopes share only common
        // route/credential checks, never the per-kind target capability.
        v.dot_library_observed=Some(conclave::dot::delete_library_roster_for_desktop_fixture(account,TOKEN,&serde_json::json!({"items":[
            {"node_id":"known-node","title":"Known","node_type":"file","file_id":"file_known"},
            {"node_id":"libfile_mixed_fixture","title":"URL only","node_type":"file","download_url":"https://files.oaiusercontent.com/synthetic-only","account_id":"fixture-workspace"}
        ]})).unwrap());
        let check_mixed = |v: &View| {
            let roster = v.dot_library_observed.as_ref().unwrap();
            let paint = v.library_preview_paint_scope(aid).unwrap();
            assert_eq!(
                paint.enabled,
                v.remote_preview_review.is_none() && v.remote_preview_idle(aid)
            );
            for node in &roster.items {
                let known = paint.pin(roster, node, LibraryPreviewKind::Known);
                let url = paint.pin(roster, node, LibraryPreviewKind::UrlOnly);
                assert!(known == v.remote_library_preview_pin(aid, node));
                assert!(url == v.remote_library_url_preview_pin(aid, node));
                assert_ne!(known.is_some(), url.is_some());
            }
        };
        check_mixed(v);
        v.busy.insert(aid, Arc::new(AtomicBool::new(false)));
        check_mixed(v);
        assert!(!v.library_preview_paint_scope(aid).unwrap().enabled);
        v.busy.remove(&aid);
        v.group_management = true;
        assert!(v.library_preview_paint_scope(aid).is_none());
        v.group_management = false;
        v.data = original;
        v.dot_library_observed = Some(old_roster);
        cx.notify();
    }

    fn exercise_direct_row_preview() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let path = store.path().to_owned();
        let mut data = Snapshot::default();
        let mut fixtures = Vec::new();
        for (suffix, count) in [
            ("short", 2),
            (
                "retained",
                super::super::virtual_direct::VIRTUAL_THRESHOLD + 1,
            ),
        ] {
            let mut a =
                Account::new(suffix, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("profile-{suffix}"));
            a.remote_room = Some(format!("room-{suffix}"));
            let aid = a.id;
            data.add_account(a).unwrap();
            let mut row = Message::new(
                Role::Assistant,
                "Exact visible preview attachment".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap();
            row.remote_id = Some(format!("fixture-{suffix}"));
            row.dot_attachments.push(RemoteAttachment {
                attachment_id: Some("fixture-part".into()),
                file_id: Some("CalpicoFile_fixture".into()),
                name: Some("report.txt".into()),
                mime_type: Some("text/plain".into()),
            });
            let local = data.append(aid, row).unwrap();
            let mut part = Message::new(
                Role::Assistant,
                "Part only fixture".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap();
            part.remote_id = Some(format!("part-{suffix}"));
            part.dot_attachments.push(RemoteAttachment {
                attachment_id: Some("part-only".into()),
                file_id: None,
                name: Some("other.txt".into()),
                mime_type: Some("text/plain".into()),
            });
            let part_id = data.append(aid, part).unwrap();
            for n in 2..count {
                data.append(
                    aid,
                    Message::new(
                        Role::Assistant,
                        format!("Cached history row {n}"),
                        None,
                        Delivery::Accepted,
                    )
                    .unwrap(),
                )
                .unwrap();
            }
            fixtures.push((aid, local, part_id, count > 2));
        }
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
                        size: size(px(1440.), px(900.)),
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
        for (aid, local, part_id, retained) in fixtures {
            let button = SharedString::from(format!(
                "direct-attachment-preview-{local}-CalpicoFile_fixture"
            ));
            let save = SharedString::from(format!(
                "direct-attachment-save-{local}-CalpicoFile_fixture"
            ));
            let capture = |v: &View, cx: &Context<View>| {
                let row = v.data.messages(aid).iter().find(|m| m.id == local).unwrap();
                (
                    v.direct_copy_action(aid, cx)
                        .unwrap()
                        .attachment_pin(row)
                        .unwrap(),
                    row.dot_attachments[0].clone(),
                )
            };
            app.update_window(window, |_, w, app| {
                view.update(app, |v, cx| {
                    // Hard synthetic transport before setting credentials.
                    v.remote_preview_test_transport = Some((
                        "text/plain".into(),
                        b"Exact bounded preview fixture".to_vec(),
                    ));
                    v.navigate(Selection::Account(aid), w, cx);
                    v.credentials.set(aid, TOKEN.into()).unwrap();
                    v.dot_pane = DotPane::Chat;
                    v.inspector = false;
                    let (pin, attachment) = capture(v, cx);
                    let mut wrong = attachment.clone();
                    wrong.file_id = Some("different-file".into());
                    v.open_direct_attachment_preview(&pin, &wrong, w, cx);
                    assert!(v.remote_preview_review.is_none() && v.dot_pane == DotPane::Chat);
                    let original = v.data.clone();
                    v.data.conversations.get_mut(&aid).unwrap().messages[0]
                        .text
                        .push_str(" changed");
                    v.open_direct_attachment_preview(&pin, &attachment, w, cx);
                    assert!(v.remote_preview_review.is_none() && v.dot_pane == DotPane::Chat);
                    v.data = original;
                    v.credentials
                        .set(aid, "synthetic-preview-replaced".into())
                        .unwrap();
                    v.open_direct_attachment_preview(&pin, &attachment, w, cx);
                    assert!(v.remote_preview_review.is_none() && v.dot_pane == DotPane::Chat);
                    // Restore the sole synthetic transport's recognized token,
                    // with a new credential generation, after testing stale rekey.
                    v.credentials.set(aid, TOKEN.into()).unwrap();
                    let (pin, attachment) = capture(v, cx);
                    v.dot_files_input.update(cx, |input, cx| {
                        input.set_value("Unsent attachment row", w, cx)
                    });
                    v.open_direct_attachment_preview(&pin, &attachment, w, cx);
                    assert!(v.remote_preview_review.is_none() && v.dot_pane == DotPane::Chat);
                    assert_eq!(
                        v.dot_files_input.read(cx).value().as_ref(),
                        "Unsent attachment row"
                    );
                    v.dot_files_input
                        .update(cx, |input, cx| input.set_value("", w, cx));
                    v.navigate(Selection::Workspace, w, cx);
                    v.navigate(Selection::Account(aid), w, cx);
                    v.dot_pane = DotPane::Chat;
                    v.inspector = false;
                    v.open_direct_attachment_preview(&pin, &attachment, w, cx);
                    assert!(v.remote_preview_review.is_none() && v.dot_pane == DotPane::Chat);
                    v.composer.update(cx, |input, cx| {
                        input.set_value("Unsent composer caption", w, cx)
                    });
                    cx.notify();
                })
            })
            .unwrap();
            app.run_until_parked();
            if retained {
                app.update_window(window, |_, w, cx| {
                    view.update(cx, |v, cx| {
                        v.toggle_direct_search(aid, w, cx);
                        v.direct_search_query.update(cx, |input, cx| {
                            input.set_value("Exact visible preview attachment", w, cx)
                        });
                        v.direct_search_changed(cx);
                    });
                    w.render_frame(cx);
                    view.update(cx, |v, cx| v.toggle_direct_search(aid, w, cx));
                    w.render_frame(cx);
                })
                .unwrap();
                app.run_until_parked();
            }
            let open = |app: &mut gpui_kit::HeadlessAppContext| {
                app.update_window(window, |_, w, cx| {
                    w.set_view_retention(false);
                    w.render_frame(cx);
                    assert_eq!(view.read(cx).virtual_direct.is_some(), retained);
                    assert!(w.find(button.clone()).visible() && w.find(save.clone()).visible());
                    assert!(
                        w.try_find(SharedString::from(format!(
                            "direct-attachment-preview-{part_id}-part-only"
                        )))
                        .is_some()
                    );
                    assert_ne!(w.find(button.clone()).disabled(), Some(true));
                    w.click(button.clone(), cx);
                    let v = view.read(cx);
                    assert!(
                        v.remote_preview_review.is_some()
                            && v.dot_pane == DotPane::Media
                            && v.inspector
                            && v.selection == Selection::Account(aid)
                    );
                    assert!(v.remote_preview_test_pending.is_none() && v.busy.is_empty());
                    assert_eq!(
                        v.composer.read(cx).value().as_ref(),
                        "Unsent composer caption"
                    );
                })
                .unwrap();
                app.run_until_parked();
            };
            open(&mut app);
            app.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                assert!(w.find("remote-preview-review").visible());
                w.click("remote-preview-cancel", cx);
                assert!(view.read(cx).remote_preview_test_pending.is_none());
            })
            .unwrap();
            app.advance_clock(std::time::Duration::from_secs(1));
            app.run_until_parked();
            // Return by the ordinary local pane command, not a new account.
            app.update_window(window, |_, w, cx| {
                view.update(cx, |v, cx| {
                    assert!(v.open_inspector_pane(aid, DotPane::Chat, w, cx));
                    v.inspector = false;
                    cx.notify();
                })
            })
            .unwrap();
            app.run_until_parked();
            open(&mut app);
            app.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                w.click("remote-preview-confirm", cx);
                view.update(cx, |v, cx| {
                    let p = v.remote_preview_test_pending.take().unwrap();
                    assert!(v.remote_preview_current(&p.pin), "preview scope changed");
                    assert!(p.worker.owns_lease(v.busy.get(&aid)), "preview lease lost");
                    assert!(
                        matches!(&p.result, PreviewResult::Known(Ok(Some(snapshot))) if snapshot.path().is_none()),
                        "synthetic transport did not yield a transient preview"
                    );
                    v.finish_remote_preview(p.worker, p.id, p.pin, p.result, cx);
                    assert!(
                        v.dot_saved_preview
                            .as_ref()
                            .is_some_and(|s| s.transient.is_some() && s.snapshot.path().is_none())
                    );
                    assert_eq!(
                        v.composer.read(cx).value().as_ref(),
                        "Unsent composer caption"
                    );
                });
            })
            .unwrap();
            app.advance_clock(std::time::Duration::from_secs(1));
            app.run_until_parked();
            app.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                crate::reveal_inspector_section(w, "dot-saved-text-open", cx);
                w.click("dot-saved-text-open", cx);
                w.render_frame(cx);
                assert!(w.find("dot-saved-literal-body").visible());
                w.click("dot-saved-document-close", cx);
                view.update(cx, |v, cx| {
                    assert!(
                        v.dot_saved_preview.is_none()
                            && v.saved_document.is_none()
                            && v.busy.is_empty()
                    );
                    assert_eq!(
                        v.composer.read(cx).value().as_ref(),
                        "Unsent composer caption"
                    );
                    v.composer
                        .update(cx, |input, cx| input.set_value("", w, cx));
                    cx.notify();
                });
            })
            .unwrap();
            app.advance_clock(std::time::Duration::from_secs(1));
            app.run_until_parked();
        }
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        assert!(!dir.path().join("report.txt").exists());
    }
    fn exercise() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut data = Snapshot::default();
        let mut account = Account::new(
            "Synthetic preview",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some("fixture-profile".into());
        account.remote_room = Some("fixture-room".into());
        let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        proxy.set_nonblocking(true).unwrap();
        account.proxy = Some(format!("http://{}", proxy.local_addr().unwrap()));
        let id = account.id;
        data.add_account(account.clone()).unwrap();
        let b = Account::new(
            "Other local",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let bid = b.id;
        data.add_account(b).unwrap();
        let mut row = Message::new(
            Role::Assistant,
            "Synthetic attachment".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        row.remote_id = Some("fixture-message".into());
        let attachment = RemoteAttachment {
            attachment_id: Some("fixture-part".into()),
            file_id: Some("CalpicoFile_fixture".into()),
            name: Some("report.md".into()),
            mime_type: Some("text/markdown".into()),
        };
        row.dot_attachments.push(attachment.clone());
        let local = row.id;
        data.append(id, row).unwrap();
        store.save(&data).unwrap();
        let baseline = std::fs::read(store.path()).unwrap();
        let slots = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slots.clone();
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
                        size: size(px(1440.), px(900.)),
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
        let view = slots.borrow_mut().take().unwrap();
        let room_button =
            SharedString::from(format!("room-file-preview-{local}-CalpicoFile_fixture"));
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                // Hard fake transport before installing any synthetic credential.
                v.remote_preview_test_transport = Some((
                    "text/markdown".into(),
                    b"# Exact in-memory report\nNever execute [link](https://invalid.invalid)"
                        .to_vec(),
                ));
                v.navigate(Selection::Account(id), w, cx);
                assert!(v.open_inspector_pane(id, DotPane::Media, w, cx));
                v.inspector = true;
                v.credentials.set(id, TOKEN.into()).unwrap();
                cx.notify();
            });
        })
        .unwrap();
        app.run_until_parked();
        let open_room = |app: &mut gpui_kit::HeadlessAppContext| {
            app.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                crate::reveal_inspector_section(w, room_button.clone(), cx);
                assert_ne!(w.find(room_button.clone()).disabled(), Some(true));
                w.click(room_button.clone(), cx);
                assert!(view.read(cx).remote_preview_review.is_some());
                assert!(view.read(cx).remote_preview_test_pending.is_none());
                let v = view.read(cx);
                assert!(
                    !v.account_file_save_active()
                        && !v.room_file_save_active()
                        && !v.history_media_save_active()
                        && v.library_url_picker.is_none()
                        && v.library_url_review_dialog.is_none()
                        && v.library_url_worker.is_none()
                );
            })
            .unwrap();
            app.run_until_parked();
        };
        open_room(&mut app);
        let old = app
            .update_window(window, |_, w, cx| {
                w.render_frame(cx);
                let d = view.read(cx).remote_preview_review.as_ref().unwrap();
                let old = (d.handle, d.id);
                w.click("remote-preview-cancel", cx);
                view.update(cx, |v, cx| v.confirm_remote_preview(old.0, old.1, w, cx));
                assert!(view.read(cx).remote_preview_test_pending.is_none());
                old
            })
            .unwrap();
        app.advance_clock(std::time::Duration::from_secs(1));
        app.run_until_parked();
        open_room(&mut app);
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.confirm_remote_preview(old.0, old.1, w, cx);
                assert!(v.remote_preview_test_pending.is_none());
                assert!(v.remote_preview_review.is_some());
            });
            w.render_frame(cx);
            w.click("remote-preview-confirm", cx);
            assert!(view.read(cx).remote_preview_test_pending.is_some());
        })
        .unwrap();
        app.advance_clock(std::time::Duration::from_secs(1));
        app.run_until_parked();
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                // Route ABA must cancel the original worker without changing Store.
                let pending = v.remote_preview_test_pending.take().unwrap();
                v.navigate(Selection::Account(bid), w, cx);
                v.navigate(Selection::Account(id), w, cx);
                assert!(v.open_inspector_pane(id, DotPane::Media, w, cx));
                v.inspector = true;
                assert!(pending.worker.cancellation().load(Ordering::Acquire));
                v.finish_remote_preview(
                    pending.worker,
                    pending.id,
                    pending.pin,
                    pending.result,
                    cx,
                );
                assert!(v.dot_saved_preview.is_none());
                assert!(v.busy.is_empty());
            });
        })
        .unwrap();
        app.run_until_parked();
        open_room(&mut app);
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click("remote-preview-confirm", cx);
            view.update(cx, |v, cx| {
                let p = v.remote_preview_test_pending.take().unwrap();
                v.finish_remote_preview(p.worker, p.id, p.pin, p.result, cx);
                assert!(
                    v.dot_saved_preview
                        .as_ref()
                        .is_some_and(|s| s.transient.is_some() && s.snapshot.path().is_none())
                );
            });
        })
        .unwrap();
        app.advance_clock(std::time::Duration::from_secs(1));
        app.run_until_parked();
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            crate::reveal_inspector_section(w, "dot-saved-document-open", cx);
            w.click("dot-saved-document-open", cx);
            w.render_frame(cx);
            assert!(w.find("dot-saved-document-rendered-body").visible());
            assert!(view.read(cx).saved_document.is_some());
            w.click("dot-saved-document-close", cx);
            assert!(view.read(cx).dot_saved_preview.is_none());
        })
        .unwrap();
        app.advance_clock(std::time::Duration::from_secs(1));
        app.run_until_parked();
        // Canonical Library node/file-ID path, same fake bytes, no URL-only branch.
        let roster_wire = serde_json::json!({"items":[{"node_id":"lib-canonical","file_id":"file-canonical","title":"Library report","node_type":"file"}]});
        let library_button = SharedString::from("library-file-preview-lib-canonical");
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                assert!(v.open_inspector_pane(id, DotPane::Library, w, cx));
                v.inspector = true;
                v.dot_library_observed = Some(
                    conclave::dot::delete_library_roster_for_desktop_fixture(
                        &account,
                        TOKEN,
                        &roster_wire,
                    )
                    .unwrap(),
                );
                v.remote_preview_test_transport = Some((
                    "text/plain".into(),
                    b"Exact canonical Library text".to_vec(),
                ));
                cx.notify();
            });
        })
        .unwrap();
        app.run_until_parked();
        let open_library = |app: &mut gpui_kit::HeadlessAppContext| {
            app.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                crate::reveal_inspector_section(w, library_button.clone(), cx);
                assert_ne!(w.find(library_button.clone()).disabled(), Some(true));
                w.click(library_button.clone(), cx);
                assert!(view.read(cx).remote_preview_review.is_some());
            })
            .unwrap();
            app.run_until_parked();
        };
        open_library(&mut app);
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                let d = v.remote_preview_review.as_ref().unwrap();
                let (old, id) = (d.handle, d.id);
                v.dot_library_observed = Some(
                    conclave::dot::delete_library_roster_for_desktop_fixture(
                        &account,
                        TOKEN,
                        &roster_wire,
                    )
                    .unwrap(),
                );
                v.confirm_remote_preview(old, id, w, cx);
                assert!(v.remote_preview_test_pending.is_none());
                cx.notify();
            });
            w.render_frame(cx);
        })
        .unwrap();
        app.advance_clock(std::time::Duration::from_secs(1));
        app.run_until_parked();
        for mode in 0..3 {
            open_library(&mut app);
            app.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                w.click("remote-preview-confirm", cx);
                view.update(cx, |v, cx| {
                    let p = v.remote_preview_test_pending.take().unwrap();
                    assert!(matches!(&p.result, PreviewResult::Known(_)));
                    if mode == 1 {
                        p.worker.cancellation().store(true, Ordering::Release);
                    }
                    v.finish_remote_preview(
                        p.worker,
                        p.id,
                        p.pin,
                        PreviewResult::Known(Err(if mode == 0 {
                            Error::Http(403)
                        } else {
                            Error::DotChallenge
                        })),
                        cx,
                    );
                    assert!(
                        v.busy.is_empty()
                            && v.remote_preview_worker.is_none()
                            && v.dot_saved_preview.is_none()
                    );
                    assert_eq!(v.dot_challenge_holds.blocks_automatic(id), mode == 2);
                    assert!(!v.dot_challenge_holds.blocks_automatic(bid));
                    assert!(!v.dot_challenge_holds.schedule_pause_pending(id));
                    assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
                    if mode == 2 {
                        assert!(v.status.contains("nothing saved or displayed"));
                    }
                });
            })
            .unwrap();
            app.advance_clock(std::time::Duration::from_secs(1));
            app.run_until_parked();
        }
        open_library(&mut app);
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click("remote-preview-confirm", cx);
            view.update(cx, |v, cx| {
                let p = v.remote_preview_test_pending.take().unwrap();
                v.finish_remote_preview(p.worker, p.id, p.pin, p.result, cx);
                assert!(
                    v.dot_saved_preview
                        .as_ref()
                        .is_some_and(|s| s.snapshot.path().is_none())
                );
            });
        })
        .unwrap();
        app.advance_clock(std::time::Duration::from_secs(1));
        app.run_until_parked();
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            crate::reveal_inspector_section(w, "dot-saved-text-open", cx);
            w.click("dot-saved-text-open", cx);
            w.render_frame(cx);
            assert!(w.find("dot-saved-literal-body").visible());
            view.update(cx, |v, cx| {
                v.credentials
                    .set(id, "changed-preview-fixture".into())
                    .unwrap();
                cx.notify();
            });
            w.render_frame(cx);
            let v = view.read(cx);
            assert!(v.dot_saved_preview.is_none() && v.saved_document.is_none());
            assert!(v.busy.is_empty());
            assert!(
                !v.account_file_save_active()
                    && !v.room_file_save_active()
                    && !v.history_media_save_active()
                    && v.library_url_picker.is_none()
                    && v.library_url_review_dialog.is_none()
                    && v.library_url_worker.is_none()
            );
            assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
            assert!(!dir.path().join("report.md").exists());
        })
        .unwrap();
        app.update(|cx| {
            view.update(cx, |v, cx| {
                v.credentials.remove(id);
                v.stop_dot_watch();
                v.set_group_watch(None);
                cx.notify();
            })
        });
        assert_eq!(
            proxy.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
impl View {
    pub(crate) fn media_test_preview_equivalence(
        &self,
        id: Id,
        rows: &conclave::dot_media_rows::MediaRows<'_>,
        paint: Option<&MediaPaintRows<'_>>,
    ) -> (usize, usize) {
        let mut result = (0, 0);
        for &(remote, file, attachment, local) in &rows.known {
            let fresh = self.remote_room_preview_pin(id, local, remote, file, attachment);
            let rendered = self.room_preview_paint_pin(id, local, remote, file, attachment, paint);
            assert!(
                fresh == rendered,
                "preview scope differs for {remote}/{file}"
            );
            result.0 += usize::from(rendered.is_some());
            result.1 += usize::from(
                rendered.is_some()
                    && self.remote_preview_review.is_none()
                    && self.remote_preview_idle(id),
            );
        }
        result
    }
}

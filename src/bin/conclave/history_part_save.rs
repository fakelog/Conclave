//! Local reviewed Save for typed part-only and known-file attachments. An exact fresh history
//! proof is required, with no URL persistence or file-ID fallback.
use super::media_paint_rows::{MediaPaintRows, observed_row};
use super::*;
use conclave::{
    active_route::{RouteUse, WorkerRoutePin},
    dot::{
        HistoryFileDownloadPlan, HistoryFileDownloaded, HistoryPartDownloadError,
        HistoryPartDownloadPlan, HistoryPartDownloadResult, HistoryPartDownloaded,
        RemoteAttachment,
    },
    export::PinnedOutput,
};
use gpui_kit::component::{WindowExt as _, dialog::DialogId};
#[path = "group_attachment_preview.rs"]
mod group_preview;
pub(super) use group_preview::GroupPreviewDialog;
#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
pub(super) use group_preview::GroupPreviewTestCompletion;
#[derive(Clone, Copy, PartialEq, Eq)]
enum SourceKind {
    Part,
    File,
}
impl SourceKind {
    fn identity(self, a: &RemoteAttachment) -> Option<&str> {
        match self {
            Self::Part if a.file_id.is_none() => a.attachment_id.as_deref(),
            Self::File => a.file_id.as_deref(),
            _ => None,
        }
    }
    fn review_title(self) -> &'static str {
        match self {
            Self::Part => "Review history attachment save",
            Self::File => "Review fresh-history file save",
        }
    }
    fn review_element(self) -> &'static str {
        match self {
            Self::Part => "history-part-review",
            Self::File => "history-file-review",
        }
    }
    fn confirm_element(self) -> &'static str {
        match self {
            Self::Part => "history-part-confirm",
            Self::File => "history-file-confirm",
        }
    }
    fn cancel_element(self) -> &'static str {
        match self {
            Self::Part => "history-part-cancel",
            Self::File => "history-file-cancel",
        }
    }
}
enum Plan {
    Part(HistoryPartDownloadPlan),
    File(HistoryFileDownloadPlan),
}
impl Plan {
    fn prepare(
        scope: &PartScope,
        state: &Snapshot,
        credentials: &Credentials,
    ) -> conclave::Result<Self> {
        let identity = scope
            .kind
            .identity(&scope.attachment)
            .ok_or(Error::Conflict)?;
        if let Some(group) = scope.group() {
            return match scope.kind {
                SourceKind::Part => Ok(Self::Part(HistoryPartDownloadPlan::prepare_group(
                    state,
                    credentials,
                    group.pin.group(),
                    group.pin.message(),
                    identity,
                )?)),
                SourceKind::File => Ok(Self::File(HistoryFileDownloadPlan::prepare_group(
                    state,
                    credentials,
                    group.pin.group(),
                    group.pin.message(),
                    identity,
                )?)),
            };
        }
        match scope.kind {
            SourceKind::Part => Ok(Self::Part(HistoryPartDownloadPlan::prepare(
                state,
                credentials,
                scope.account.id,
                scope.local_message,
                identity,
            )?)),
            SourceKind::File => Ok(Self::File(HistoryFileDownloadPlan::prepare(
                state,
                credentials,
                scope.account.id,
                scope.local_message,
                identity,
            )?)),
        }
    }
    fn account(&self) -> &Account {
        match self {
            Self::Part(p) => p.account(),
            Self::File(p) => p.account(),
        }
    }
    fn attachment(&self) -> &RemoteAttachment {
        match self {
            Self::Part(p) => p.attachment(),
            Self::File(p) => p.attachment(),
        }
    }
    fn message_id(&self) -> &str {
        match self {
            Self::Part(p) => p.message_id(),
            Self::File(p) => p.message_id(),
        }
    }
    fn kind(&self) -> SourceKind {
        match self {
            Self::Part(_) => SourceKind::Part,
            Self::File(_) => SourceKind::File,
        }
    }
    fn identity(&self) -> &str {
        match self {
            Self::Part(p) => p.attachment_id(),
            Self::File(p) => p.file_id(),
        }
    }
    fn current(&self, state: &Snapshot, credentials: &Credentials) -> bool {
        match self {
            Self::Part(p) => p.current(state, credentials),
            Self::File(p) => p.current(state, credentials),
        }
    }
    fn fetch(
        &self,
        adapter: &Adapter,
        account: &Account,
        secret: &str,
        cancel: &AtomicBool,
    ) -> HistoryPartDownloadResult<Downloaded> {
        match self {
            Self::Part(p) => adapter
                .dot_download_history_part(account, Some(secret), p, cancel)
                .map(Downloaded::Part),
            Self::File(p) => adapter
                .dot_download_history_file(account, Some(secret), p, cancel)
                .map(Downloaded::File),
        }
    }
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    fn fixture(&self, bytes: Vec<u8>) -> HistoryPartDownloadResult<Downloaded> {
        match self {
            Self::Part(p) => conclave::dot::history_part_downloaded_for_desktop_fixture(p, bytes)
                .map(Downloaded::Part),
            Self::File(p) => conclave::dot::history_file_downloaded_for_desktop_fixture(p, bytes)
                .map(Downloaded::File),
        }
        .map_err(HistoryPartDownloadError::from)
    }
}
enum Downloaded {
    Part(HistoryPartDownloaded),
    File(HistoryFileDownloaded),
}
impl Downloaded {
    fn save_pinned(
        &self,
        plan: &Plan,
        state: &Snapshot,
        credentials: &Credentials,
        out: &PinnedOutput,
    ) -> conclave::Result<()> {
        match (self, plan) {
            (Self::Part(d), Plan::Part(p)) => d.save_pinned(p, state, credentials, out),
            (Self::File(d), Plan::File(p)) => d.save_pinned(p, state, credentials, out),
            _ => Err(Error::Conflict),
        }
    }
    fn bytes(&self) -> usize {
        match self {
            Self::Part(d) => d.receipt().bytes,
            Self::File(d) => d.receipt().bytes,
        }
    }
    fn sha256(&self) -> &str {
        match self {
            Self::Part(d) => &d.receipt().sha256,
            Self::File(d) => &d.receipt().sha256,
        }
    }
}
/// The painted Save action may pause only this exact passive timer, never a
/// replacement watcher or a read whose cancellation/worker lease is live.
#[derive(Clone, Copy, PartialEq, Eq)]
enum GroupSaveWatch {
    Stopped,
    Armed(Id),
}
#[derive(Clone, PartialEq, Eq)]
struct GroupPartScope {
    pin: conclave::artifact_gallery::GroupReplyPin,
    stamp: conclave::room_projected_provenance::ProjectionProvenance,
    source_revision: [u8; 32],
}
#[derive(Clone, PartialEq, Eq)]
enum PartOrigin {
    // Keep the ordinary Media alternate independent of the other routes'
    // editable output path. The plan separately pins exact attachment proof.
    Media { lifecycle: Option<Id>, role: Role },
    DirectRow(super::direct_copy::DirectAttachmentPin),
    GroupRow(Box<GroupPartScope>),
}
#[derive(Clone, PartialEq, Eq)]
struct PartScope {
    origin: PartOrigin,
    kind: SourceKind,
    account: Account,
    generation: Id,
    route_generation: Id,
    settings_generation: Id,
    local_message: Id,
    remote: String,
    attachment: RemoteAttachment,
}
impl PartScope {
    fn group(&self) -> Option<&GroupPartScope> {
        if let PartOrigin::GroupRow(pin) = &self.origin {
            Some(pin.as_ref())
        } else {
            None
        }
    }
    fn media(&self) -> bool {
        matches!(self.origin, PartOrigin::Media { .. })
    }
}
pub(super) struct PartReview {
    id: Id,
    handle: DialogId,
    scope: PartScope,
    plan: Plan,
    destination: PinnedOutput,
    media_focus: Option<FocusHandle>,
}
pub(super) struct HistorySavePicker {
    token: Id,
    // Only Media needs eager cancellation for its inspector lifecycle.
    media: Option<PartScope>,
}
struct HistoryChoice {
    token: Id,
    scope: PartScope,
    plan: Plan,
    paused_group: bool,
}
pub(super) struct PartWorker {
    id: Id,
    scope: PartScope,
    cancel: Arc<AtomicBool>,
}
struct Transfer {
    id: Id,
    scope: PartScope,
    plan: Plan,
    destination: PinnedOutput,
}
#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
pub(super) struct PartTestCompletion {
    pin: WorkerRoutePin,
    transfer: Transfer,
    result: HistoryPartDownloadResult<Downloaded>,
}
impl View {
    fn history_part_route(&self, id: Id) -> bool {
        self.account_file_route(id)
            && self.account_file_picker.is_none()
            && self.account_file_review.is_none()
            && self.remote_preview_review.is_none()
            && self.signed_files_dialog.is_none()
            && !self.reply_files_local_active()
            && self.install_account_dialog.is_none()
            && self.rename_dialog.is_none()
            && self.account_notes_dialog.is_none()
    }
    fn history_part_idle(&self, id: Id) -> bool {
        self.history_save_picker.is_none()
            && !self.room_file_save_active()
            && self.history_part_worker.is_none()
            && !self.account_file_save_active()
            && self.library_url_worker.is_none()
            && self.remote_preview_worker.is_none()
            && !self.outbound_session_busy(id, false)
            && !self.room_caps_busy_ids().contains(&id)
            && self
                .dot_watch
                .as_ref()
                .is_none_or(|watch| watch.account() != id)
    }
    fn history_part_scope(
        &self,
        id: Id,
        local_message: Id,
        remote: &str,
        source: (SourceKind, &RemoteAttachment),
    ) -> Option<PartScope> {
        self.history_part_paint_scope(id, local_message, remote, source, None)
    }
    fn history_part_paint_scope(
        &self,
        id: Id,
        local_message: Id,
        remote: &str,
        source: (SourceKind, &RemoteAttachment),
        paint: Option<&MediaPaintRows<'_>>,
    ) -> Option<PartScope> {
        let (kind, attachment) = source;
        if !self.history_part_route(id)
            || !kind
                .identity(attachment)
                .is_some_and(conclave::dot::valid_id)
            || !conclave::dot::valid_id(remote)
            || self.data.dot_message_deleted_at(id, remote).is_some()
        {
            return None;
        }
        let account = self
            .data
            .active_account(id, RouteUse::Direct)
            .ok()?
            .account();
        if account.provider != Provider::Dot
            || account.remote_profile.is_none()
            || account.remote_room.is_none()
            || self
                .data
                .accounts
                .iter()
                .any(|a| conclave::room_dispatch_fence::dot_alias(account, a))
        {
            return None;
        }
        let row = observed_row(&self.data, id, None, remote, paint)?;
        if row.id != local_message
            || row.delivery != Delivery::Accepted
            || row.member.is_some()
            || !matches!(row.role, Role::User | Role::Assistant)
            || row
                .dot_attachments
                .iter()
                .filter(|a| *a == attachment)
                .count()
                != 1
        {
            return None;
        }
        Some(PartScope {
            origin: PartOrigin::Media {
                lifecycle: self.data.account_lifecycle_revision(id).ok()?,
                role: row.role,
            },
            kind,
            account: account.clone(),
            generation: self.credentials.generation(id)?,
            route_generation: self.profile_switch_route_generation,
            settings_generation: self.app_settings_scope_generation,
            local_message,
            remote: remote.into(),
            attachment: attachment.clone(),
        })
    }
    fn history_part_scope_current(&self, scope: &PartScope, cx: &App) -> bool {
        if let PartOrigin::DirectRow(pin) = &scope.origin {
            return self
                .direct_history_row_scope(pin, &scope.attachment, cx)
                .as_ref()
                == Some(scope);
        }
        if let Some(group) = scope.group() {
            return self.group_save_watch_pin(group.pin.group()) == Some(GroupSaveWatch::Stopped)
                && self
                    .group_history_part_scope(
                        group.pin.group(),
                        group.pin.message(),
                        scope.kind,
                        &scope.attachment,
                    )
                    .as_ref()
                    == Some(scope);
        }
        self.history_part_scope(
            scope.account.id,
            scope.local_message,
            &scope.remote,
            (scope.kind, &scope.attachment),
        )
        .as_ref()
            == Some(scope)
    }
    fn direct_history_row_route(&self, id: Id) -> bool {
        self.selection == Selection::Account(id)
            && !self.group_management
            && !self.app_settings_open
            && !self.adding
            && !self.room_creating
            && !self.vault_busy
            && self.dot_pane != DotPane::Native
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.saved_document.is_none()
            && self.direct_reader.is_none()
            && self.account_file_picker.is_none()
            && self.account_file_review.is_none()
            && self.remote_preview_review.is_none()
            && self.library_url_review_dialog.is_none()
            && self.signed_files_dialog.is_none()
            && !self.reply_files_local_active()
            && self.install_account_dialog.is_none()
            && self.rename_dialog.is_none()
            && self.account_notes_dialog.is_none()
            && self.data.require_direct_owner(id).is_ok()
    }
    pub(super) fn direct_attachment_button_enabled(&self, id: Id) -> bool {
        self.direct_history_row_route(id)
            && self.credentials.contains(id)
            && self.history_part_review.is_none()
            && self.history_part_idle(id)
            && conclave::room_dispatch_fence::require_direct_write_idle(&self.data, id).is_ok()
            && self.data.account(id).is_ok_and(|account| {
                account.provider == Provider::Dot
                    && account.remote_profile.is_some()
                    && account.remote_room.is_some()
                    && !self
                        .data
                        .accounts
                        .iter()
                        .any(|other| conclave::room_dispatch_fence::dot_alias(account, other))
            })
    }
    fn direct_history_row_scope(
        &self,
        pin: &super::direct_copy::DirectAttachmentPin,
        attachment: &RemoteAttachment,
        cx: &App,
    ) -> Option<PartScope> {
        let id = pin.account_id();
        if !self.direct_history_row_route(id) {
            return None;
        }
        let row = self.resolve_current_attachment_row(pin, cx)?;
        let account = self
            .data
            .active_account(id, RouteUse::Direct)
            .ok()?
            .account();
        if account.provider != Provider::Dot
            || account.remote_profile.is_none()
            || account.remote_room.is_none()
            || self
                .data
                .accounts
                .iter()
                .any(|other| conclave::room_dispatch_fence::dot_alias(account, other))
            || row
                .dot_attachments
                .iter()
                .filter(|part| *part == attachment)
                .count()
                != 1
        {
            return None;
        }
        let kind = if attachment.file_id.is_some() {
            SourceKind::File
        } else {
            SourceKind::Part
        };
        if !kind
            .identity(attachment)
            .is_some_and(conclave::dot::valid_id)
        {
            return None;
        }
        Some(PartScope {
            origin: PartOrigin::DirectRow(pin.clone()),
            kind,
            account: account.clone(),
            generation: self.credentials.generation(id)?,
            route_generation: self.profile_switch_route_generation,
            settings_generation: self.app_settings_scope_generation,
            local_message: row.id,
            remote: row.remote_id.clone()?,
            attachment: attachment.clone(),
        })
    }
    pub(super) fn choose_direct_attachment_destination(
        &mut self,
        pin: &super::direct_copy::DirectAttachmentPin,
        attachment: &RemoteAttachment,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(scope) = self.direct_history_row_scope(pin, attachment, cx) {
            self.choose_history_attachment_destination(&scope, None, w, cx);
        }
    }
    fn group_history_part_scope(
        &self,
        group: Id,
        public_row: Id,
        kind: SourceKind,
        attachment: &RemoteAttachment,
    ) -> Option<PartScope> {
        self.group_history_part_scope_indexed(group, public_row, kind, attachment, None)
    }
    fn group_history_part_route_unavailable(&self, group: Id) -> bool {
        self.selection != Selection::Room(group)
            || self.group_management
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.vault_busy
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || self.group_forward.is_some()
            || self.group_final_dialog.is_some()
            || self.group_text_reference_active()
            || self.room_note_prompt_dialog.is_some()
            || self.account_file_picker.is_some()
            || self.account_file_review.is_some()
            || self.remote_preview_review.is_some()
    }
    pub(super) fn group_attachment_paint_index(
        &self,
        group: Id,
    ) -> Option<conclave::artifact_gallery::GroupAttachmentPaintIndex<'_>> {
        if self.group_history_part_route_unavailable(group) {
            return None;
        }
        conclave::artifact_gallery::GroupAttachmentPaintIndex::capture(&self.data, group)
    }
    pub(super) fn group_attachment_frame_index(
        &self,
        group: Id,
        frame: Id,
    ) -> Option<conclave::artifact_gallery::GroupAttachmentFrameIndex> {
        if self.group_history_part_route_unavailable(group) {
            return None;
        }
        conclave::artifact_gallery::GroupAttachmentFrameIndex::capture(&self.data, group, frame)
    }
    fn group_history_part_scope_indexed(
        &self,
        group: Id,
        public_row: Id,
        kind: SourceKind,
        attachment: &RemoteAttachment,
        paint_index: Option<super::group_transcript_rows::GroupAttachmentIndex<'_>>,
    ) -> Option<PartScope> {
        if self.group_history_part_route_unavailable(group) {
            return None;
        }
        let room = self.data.rooms.iter().find(|r| r.id == group)?;
        let (pin, row, indexed_revision) = if let Some(index) = paint_index {
            let (pin, row, source_revision) = index.resolve(&self.data, group, public_row)?;
            (pin, row, Some(source_revision))
        } else {
            let row = room.messages.iter().find(|m| m.id == public_row)?;
            let pin = conclave::artifact_gallery::GroupReplyScope::capture(&self.data, group)?
                .pin(row)?;
            let row = pin.resolve(&self.data)?;
            (pin, row, None)
        };
        let stamp = room.projection_provenance.get(&public_row)?;
        let account = self
            .data
            .active_account(stamp.member, RouteUse::Group(group))
            .ok()?
            .account();
        if !stamp.matches(account, room.member_epoch(stamp.member).ok()?)
            || !kind
                .identity(attachment)
                .is_some_and(conclave::dot::valid_id)
            || row
                .dot_attachments
                .iter()
                .filter(|att| *att == attachment)
                .count()
                != 1
        {
            return None;
        }
        let source_revision = if let Some(revision) = indexed_revision {
            revision
        } else {
            let source = self
                .data
                .messages(stamp.member)
                .iter()
                .find(|m| m.id == stamp.source_id)?;
            if !stamp.matches_source(source)
                || source.text != row.text
                || source.created_at_ms != row.created_at_ms
                || source.dot_attachments != row.dot_attachments
            {
                return None;
            }
            super::direct_copy::revision(source)?
        };
        Some(PartScope {
            origin: PartOrigin::GroupRow(Box::new(GroupPartScope {
                pin,
                stamp: stamp.clone(),
                source_revision,
            })),
            kind,
            account: account.clone(),
            generation: self.credentials.generation(account.id)?,
            route_generation: self.profile_switch_route_generation,
            settings_generation: self.app_settings_scope_generation,
            local_message: public_row,
            remote: stamp.remote_id.clone(),
            attachment: attachment.clone(),
        })
    }
    fn history_part_scope_idle(&self, scope: &PartScope) -> bool {
        if !self.history_part_idle(scope.account.id) {
            return false;
        }
        if scope.media()
            && (self.dot_picker_request.is_some()
                || self.library_url_picker.is_some()
                || self.remote_preview_review.is_some()
                || self.account_file_picker.is_some()
                || self.account_file_review.is_some()
                || self.library_url_review_dialog.is_some())
        {
            return false;
        }
        scope.group().is_none_or(|group| {
            let busy = self.room_caps_busy_ids();
            !busy.contains(&group.pin.group())
                && self
                    .data
                    .rooms
                    .iter()
                    .find(|r| r.id == group.pin.group())
                    .is_some_and(|r| {
                        r.active.is_none()
                            && r.queue.is_empty()
                            && r.members.iter().all(|member| {
                                !busy.contains(member)
                                    && !self.outbound_session_busy(*member, false)
                            })
                    })
        })
    }
    fn group_save_watch_pin(&self, group: Id) -> Option<GroupSaveWatch> {
        // The existing stop boundary signals every superseded group lease.
        // Here we never signal one, nor retire a busy worker prematurely.
        // Wait even for a cancelling observation from an older selection.
        if self.selection != Selection::Room(group)
            || !self.group_observation_leases.is_empty()
            || !self.dot_watch_leases.is_empty()
            || self.dot_live.is_some()
        {
            return None;
        }
        match self.group_watch {
            None => Some(GroupSaveWatch::Stopped),
            Some((room, _, _, generation)) if room == group => {
                Some(GroupSaveWatch::Armed(generation))
            }
            _ => None,
        }
    }
    pub(super) fn group_attachment_save_button(
        &self,
        group: Id,
        message: &Message,
        attachment: &RemoteAttachment,
        paint_index: Option<super::group_transcript_rows::GroupAttachmentIndex<'_>>,
        actions: &super::group_transcript_rows::GroupRowActions,
    ) -> Option<Button> {
        let room = self.data.rooms.iter().find(|r| r.id == group)?;
        let stamp = room.projection_provenance.get(&message.id)?;
        let account = self
            .data
            .active_account(stamp.member, RouteUse::Group(group))
            .ok()?
            .account();
        if !stamp.matches(account, room.member_epoch(stamp.member).ok()?)
            || message.role != Role::Assistant
            || message.delivery != Delivery::Accepted
        {
            return None;
        }
        let kind = if attachment.file_id.is_some() {
            SourceKind::File
        } else {
            SourceKind::Part
        };
        let identity = kind
            .identity(attachment)
            .filter(|value| conclave::dot::valid_id(value))?;
        let painted = paint_index.and_then(|index| {
            self.group_history_part_scope_indexed(group, message.id, kind, attachment, Some(index))
        });
        let watch = self.group_save_watch_pin(group);
        let armed = self
            .group_watch
            .is_some_and(|(room, _, _, _)| room == group);
        let enabled = self.history_part_review.is_none()
            && self.group_preview_dialog.is_none()
            && watch.is_some()
            && painted
                .as_ref()
                .is_some_and(|scope| self.history_part_scope_idle(scope));
        Some(Button::new(SharedString::from(format!("group-attachment-save-{}-{identity}",message.id))).small().outline()
            .label(if armed {"Save attachment… (pauses observation)"}else{"Save attachment…"})
            .accessibility_label(format!("Save public group attachment {}{}",attachment.name.as_deref().unwrap_or("attachment"),if armed{" and pause observation"}else{""}))
            .tooltip("Wait for current reads to finish. Save pauses this group's read-only observation if active; restart it explicitly. Choose a new local file and review the exact attachment before download. No private DM access or fallback.")
            .disabled(!enabled).on_click(actions.listener(move|v,_,w,cx|if let (Some(scope),Some(watch))=(painted.as_ref(),watch){v.choose_history_attachment_destination(scope,Some(watch),w,cx)})))
    }
    fn choose_history_attachment_destination(
        &mut self,
        scope: &PartScope,
        expected_watch: Option<GroupSaveWatch>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = match (scope.group(), expected_watch) {
            (Some(group), Some(watch)) => {
                self.group_save_watch_pin(group.pin.group()) == Some(watch)
                    && self
                        .group_history_part_scope(
                            group.pin.group(),
                            group.pin.message(),
                            scope.kind,
                            &scope.attachment,
                        )
                        .as_ref()
                        == Some(scope)
            }
            (None, None) => self.history_part_scope_current(scope, cx),
            _ => false,
        };
        if self.group_preview_dialog.is_some()
            || self.history_part_review.is_some()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || (scope.media() && w.has_active_prompt())
            || !self.history_part_scope_idle(scope)
            || !current
        {
            return;
        }
        let Ok(plan) = Plan::prepare(scope, &self.data, &self.credentials) else {
            self.status = "The attachment is no longer eligible. Nothing downloaded.".into();
            cx.notify();
            return;
        };
        if plan.account() != &scope.account
            || plan.message_id() != scope.remote
            || plan.attachment() != &scope.attachment
        {
            return;
        }
        let Some(dirs) = directories::BaseDirs::new() else {
            self.status = "No local home directory for the system Save chooser.".into();
            cx.notify();
            return;
        };
        // The exact source, durable claim fence, current idle watcher and
        // chooser prerequisites all passed synchronously. Only now stop the
        // selected group's passive timer; no leases exist to cancel.
        let paused_group = matches!(expected_watch, Some(GroupSaveWatch::Armed(_)));
        if paused_group {
            self.set_group_watch(None);
        }
        // Keep strict stopped-state validation for picker, review and save.
        if !self.history_part_scope_current(scope, cx) {
            cx.notify();
            return;
        }
        // Do not pass a remote filename to the system chooser. The exact
        // observed original name is displayed in the later local review.
        let token = Id::new_v4();
        self.history_save_picker = Some(HistorySavePicker {
            token,
            media: scope.media().then(|| scope.clone()),
        });
        let response = cx.prompt_for_new_path(dirs.home_dir(), Some("attachment"));
        let scope = scope.clone();
        self.status = if paused_group {
            "Group observation paused. Choose a new local output; nothing downloaded yet."
        } else {
            "Choose a new local output. Nothing downloaded yet."
        }
        .into();
        cx.notify();
        let choice = HistoryChoice {
            token,
            scope,
            plan,
            paused_group,
        };
        cx.spawn_in(w, async move |weak, cx| {
            let result = match response.await {
                Ok(Ok(path)) => Ok(path),
                _ => Err(()),
            };
            let _ = weak.update_in(cx, |v, w, cx| {
                v.finish_history_attachment_choice(choice, result, w, cx)
            });
        })
        .detach();
    }

    fn finish_history_attachment_choice(
        &mut self,
        choice: HistoryChoice,
        result: std::result::Result<Option<std::path::PathBuf>, ()>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let HistoryChoice {
            token,
            scope,
            plan,
            paused_group,
        } = choice;
        if !self
            .history_save_picker
            .as_ref()
            .is_some_and(|picker| picker.token == token)
        {
            return;
        }
        self.history_save_picker = None;
        if self.history_part_review.is_some()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || (scope.media() && w.has_active_prompt())
            || !self.history_part_scope_idle(&scope)
            || !self.history_part_scope_current(&scope, cx)
            || !plan.current(&self.data, &self.credentials)
        {
            self.status = "Save chooser target changed. Nothing downloaded.".into();
            cx.notify();
            return;
        }
        let invalid = if paused_group {
            "Choose a new, unused local file. Group observation remains stopped; nothing downloaded."
        } else {
            "Choose a new, unused local file. Nothing downloaded."
        };
        match result {
            Ok(Some(path)) if path.is_absolute() => match PinnedOutput::prepare(&path) {
                Ok(destination) => self.show_history_part_review(&scope, plan, destination, w, cx),
                Err(_) => {
                    self.status = invalid.into();
                    cx.notify();
                }
            },
            Ok(None) => {
                self.status = if paused_group {
                    "Save chooser cancelled. Group observation remains stopped; nothing downloaded."
                } else {
                    "Save chooser cancelled. Nothing downloaded."
                }
                .into();
                cx.notify();
            }
            Ok(Some(_)) => {
                self.status = invalid.into();
                cx.notify();
            }
            Err(()) => {
                self.status =
                    system_chooser_failure_status(SystemChooserFailure::Save { paused_group });
                cx.notify();
            }
        }
    }
    pub(super) fn history_part_buttons(
        &self,
        id: Id,
        rows: Vec<(Id, &str, &RemoteAttachment)>,
        paint: Option<&MediaPaintRows<'_>>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        v_flex().when(!rows.is_empty(),|p|p.gap_1()
            .child(div().text_xs().child("Observed attachment parts without a file ID. A fresh exact attachment URL is required."))
            .child(div().id("history-part-save-list").max_h(px(180.)).overflow_y_scroll().child(v_flex().gap_1().children(rows.into_iter().map(|(local,remote,attachment)|{
                let part=attachment.attachment_id.as_deref().unwrap();
                let painted=self.history_part_paint_scope(id,local,remote,(SourceKind::Part,attachment),paint);
                Button::new(SharedString::from(format!("history-part-save-{local}-{part}"))).small().outline()
                    .label(format!("Save history attachment: {}…",attachment.name.as_deref().unwrap_or(part)))
                    .tooltip("Choose a new local file, then review a fresh latest-history URL for this exact part. No fallback.")
                    .disabled(self.history_part_review.is_some()||painted.as_ref().is_none_or(|scope|!self.history_part_scope_idle(scope)))
                    .on_click(cx.listener(move|v,_,w,cx|{if let Some(scope)=painted.as_ref(){v.choose_history_attachment_destination(scope,None,w,cx)}}))
            })))))
    }
    pub(super) fn history_file_save_button(
        &self,
        id: Id,
        local: Id,
        remote: &str,
        attachment: &RemoteAttachment,
        paint: Option<&MediaPaintRows<'_>>,
        cx: &mut Context<Self>,
    ) -> Button {
        let painted =
            self.history_part_paint_scope(id, local, remote, (SourceKind::File, attachment), paint);
        let file = attachment.file_id.as_deref().unwrap_or("unavailable");
        Button::new(SharedString::from(format!("history-file-save-{local}-{file}"))).small().outline()
            .label("Save via fresh history…")
            .accessibility_label(format!("Review fresh-history file save {}",attachment.name.as_deref().unwrap_or(file)))
            .tooltip("Choose a new local file, then review the separate exact history storage URL route. Never automatic fallback.")
            .disabled(self.history_part_review.is_some()||painted.as_ref().is_none_or(|scope|!self.history_part_scope_idle(scope)))
            .on_click(cx.listener(move|v,_,w,cx|{if let Some(scope)=painted.as_ref(){v.choose_history_attachment_destination(scope,None,w,cx)}}))
    }
    fn show_history_part_review(
        &mut self,
        scope: &PartScope,
        plan: Plan,
        destination: PinnedOutput,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = Id::new_v4();
        let weak = cx.weak_entity();
        let previous_focus = w.focused(cx);
        let opening = std::rc::Rc::new(std::cell::Cell::new(None));
        let close_id = opening.clone();
        let handle=w.open_dialog(cx,move|dialog,window,app|{
            let Some(handle)=close_id.get()else{return dialog;};let Some(entity)=weak.upgrade()else{return dialog;};let v=entity.read(app);
            let Some(d)=v.history_part_review.as_ref().filter(|d|d.id==id&&d.handle==handle)else{return dialog;};
            let ready=v.history_part_ready(d,app);
            let account=d.scope.account.name.clone();let workspace=d.scope.account.dot_account_id.as_deref().unwrap_or("Credential default").to_owned();
            let profile=d.scope.account.remote_profile.clone().unwrap_or_default();let room=d.scope.account.remote_room.clone().unwrap_or_default();
            let name=d.scope.attachment.name.clone().unwrap_or_else(||"Unnamed attachment".into());let part=d.plan.identity().to_owned();let remote=d.plan.message_id().to_owned();
            let output=d.destination.path().display().to_string();let cancel=weak.clone();let confirm=weak.clone();let closed=weak.clone();
            let group=d.scope.group().and_then(|g|v.data.rooms.iter().find(|r|r.id==g.pin.group()).map(|r|r.name.clone()));
            dialog.title(if group.is_some(){"Review public group attachment save"}else{d.scope.kind.review_title()}).width(window.rem_size()*34.).overlay_closable(false)
                .child(v_flex().id(d.scope.kind.review_element()).gap_2().test_support()
                    .when_some(group,|p,name|p.child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(format!("Group: {name} • public contribution only"))))
                    .child(div().text_sm().child(format!("Account: {account} • Workspace: {workspace}")))
                    .child(div().text_xs().child(format!("Profile: {profile} • Room: {room}")))
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(name))
                    .child(div().text_xs().child(format!("Message: {remote} • {}: {part}",if d.scope.kind==SourceKind::Part{"Attachment part"}else{"Existing file ID"})))
                    .child(div().text_xs().whitespace_normal().child(format!("New local output: {output}")))
                    .child(div().text_xs().child(if d.scope.kind==SourceKind::Part{"Checks the exact latest verified room history (up to 32 messages), then downloads only the current permitted storage URL for this observed part. No file ID inferred, no filename fallback, no bearer to storage, no overwrite or automatic retry."}else{"Separate alternative: checks the exact latest verified room history (up to 32 messages), then downloads only the current permitted storage URL for this exact known file ID. This does not use room-file or account-file metadata. No bearer to storage, overwrite, automatic retry or fallback."}))
                    .when(!ready,|p|p.child(div().text_xs().child("Route, attachment or output changed; cancel and review again."))))
                .footer(h_flex().gap_2().flex_wrap()
                    .child(Button::new(d.scope.kind.cancel_element()).label("Cancel").on_click(move|_,w,app|{let _=cancel.update(app,|v,cx|v.close_history_part(handle,id,w,cx));}))
                    .child(Button::new(d.scope.kind.confirm_element()).primary().label("Save reviewed attachment").disabled(!ready).on_click(move|_,w,app|{let _=confirm.update(app,|v,cx|v.confirm_history_part(handle,id,w,cx));})))
                .on_close(move|_,_,app|{let _=closed.update(app,|v,cx|{if v.history_part_review.as_ref().is_some_and(|d|d.id==id&&d.handle==handle){v.history_part_review=None;cx.notify();}});})
        });
        opening.set(Some(handle));
        let media_focus = if scope.media() {
            let Some(focus) = w.focused(cx).filter(|f| previous_focus.as_ref() != Some(f)) else {
                w.close_dialog_by_id(handle, cx);
                return;
            };
            Some(focus)
        } else {
            None
        };
        self.history_part_review = Some(PartReview {
            id,
            handle,
            scope: scope.clone(),
            plan,
            destination,
            media_focus,
        });
        cx.notify();
    }
    fn history_part_ready(&self, d: &PartReview, cx: &App) -> bool {
        self.history_part_scope_idle(&d.scope)
            && self.history_part_scope_current(&d.scope, cx)
            && d.plan.current(&self.data, &self.credentials)
    }
    fn close_history_part(
        &mut self,
        handle: DialogId,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .history_part_review
            .as_ref()
            .is_some_and(|d| d.handle == handle && d.id == id)
        {
            self.history_part_review = None;
            w.close_dialog_by_id(handle, cx);
            cx.notify();
        }
    }
    pub(super) fn cancel_history_part_scope(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.cancel_group_preview(w, cx);
        self.history_save_picker = None;
        if let Some((handle, id)) = self.history_part_review.as_ref().map(|d| (d.handle, d.id)) {
            self.close_history_part(handle, id, w, cx);
        }
        if let Some(worker) = self.history_part_worker.as_ref()
            && !worker.cancel.swap(true, Ordering::AcqRel)
        {
            cx.notify();
        }
    }
    pub(super) fn history_media_save_active(&self) -> bool {
        self.history_save_picker
            .as_ref()
            .is_some_and(|p| p.media.is_some())
            || self
                .history_part_review
                .as_ref()
                .is_some_and(|d| d.scope.media())
            || self
                .history_part_worker
                .as_ref()
                .is_some_and(|worker| worker.scope.media())
    }

    pub(super) fn cancel_history_media_save(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .history_save_picker
            .as_ref()
            .is_some_and(|p| p.media.is_some())
        {
            self.history_save_picker = None;
            cx.notify();
        }
        if let Some((handle, id)) = self
            .history_part_review
            .as_ref()
            .filter(|d| d.scope.media())
            .map(|d| (d.handle, d.id))
        {
            self.close_history_part(handle, id, w, cx);
        }
        if let Some(worker) = self
            .history_part_worker
            .as_ref()
            .filter(|worker| worker.scope.media())
            && !worker.cancel.swap(true, Ordering::AcqRel)
        {
            cx.notify();
        }
    }
    pub(super) fn invalidate_history_part_scope(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.invalidate_group_preview(w, cx);
        if self
            .history_save_picker
            .as_ref()
            .and_then(|p| p.media.as_ref())
            .is_some_and(|scope| !self.history_part_scope_current(scope, cx))
        {
            self.history_save_picker = None;
            cx.notify();
        }
        if let Some((handle, id)) = self
            .history_part_review
            .as_ref()
            .filter(|d| {
                !self.history_part_scope_current(&d.scope, cx)
                    || !d.plan.current(&self.data, &self.credentials)
            })
            .map(|d| (d.handle, d.id))
        {
            self.close_history_part(handle, id, w, cx);
        }
        if let Some(worker) = self.history_part_worker.as_ref()
            && !self.history_part_scope_current(&worker.scope, cx)
            && !worker.cancel.swap(true, Ordering::AcqRel)
        {
            cx.notify();
        }
    }
    fn confirm_history_part(
        &mut self,
        handle: DialogId,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = self
            .history_part_review
            .as_ref()
            .filter(|d| d.id == id && d.handle == handle && self.history_part_ready(d, cx))
        else {
            return;
        };
        if !w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || (d.scope.media()
                && (w.has_active_prompt()
                    || d.media_focus
                        .as_ref()
                        .is_none_or(|focus| !focus.contains_focused(w, cx))))
        {
            return;
        }
        let aid = d.scope.account.id;
        if d.scope
            .group()
            .is_some_and(|group| group.pin.group() == aid)
        {
            // Group and member must have independent registered lease keys.
            return;
        }
        let purpose = d
            .scope
            .group()
            .map_or(RouteUse::Direct, |g| RouteUse::Group(g.pin.group()));
        let Ok(pin) = WorkerRoutePin::capture(&self.data, &self.credentials, aid, purpose) else {
            return;
        };
        let Ok(Some(secret)) = pin.credential(&self.data, &self.credentials) else {
            return;
        };
        let d = self.history_part_review.take().unwrap();
        w.close_dialog_by_id(handle, cx);
        let transfer = Transfer {
            id,
            scope: d.scope,
            plan: d.plan,
            destination: d.destination,
        };
        let cancel = pin.cancellation();
        self.busy.insert(aid, cancel.clone());
        if let Some(group) = transfer.scope.group() {
            self.busy.insert(group.pin.group(), cancel.clone());
        }
        self.history_part_worker = Some(PartWorker {
            id,
            scope: transfer.scope.clone(),
            cancel,
        });
        self.status =
            "Checking exact latest room history attachment; no output written yet…".into();
        cx.notify();
        #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
        if let Some(bytes) = self.history_part_fixture_transport.as_ref() {
            let result = transfer.plan.fixture(bytes.clone());
            self.history_part_fixture_pending = Some(PartTestCompletion {
                pin,
                transfer,
                result,
            });
            return;
        }
        let task = cx.background_executor().spawn(async move {
            let result = pin
                .adapter()
                .map_err(HistoryPartDownloadError::from)
                .and_then(|adapter| {
                    transfer.plan.fetch(
                        &adapter,
                        pin.account(),
                        secret.as_str(),
                        &pin.cancellation(),
                    )
                });
            (pin, transfer, result)
        });
        cx.spawn(async move |weak, cx| {
            let (pin, transfer, result) = task.await;
            let _ = weak.update(cx, |v, cx| v.finish_history_part(pin, transfer, result, cx));
        })
        .detach();
    }
    fn finish_history_part(
        &mut self,
        pin: WorkerRoutePin,
        transfer: Transfer,
        result: HistoryPartDownloadResult<Downloaded>,
        cx: &mut Context<Self>,
    ) {
        let aid = transfer.scope.account.id;
        let same = self.history_part_worker.as_ref().is_some_and(|worker| {
            worker.id == transfer.id
                && worker.scope == transfer.scope
                && pin.owns_lease(Some(&worker.cancel))
        });
        let owns = pin.owns_lease(self.busy.get(&aid));
        let group = transfer.scope.group().map(|g| g.pin.group());
        let owns_group = group.is_none_or(|id| pin.owns_lease(self.busy.get(&id)));
        if !same || !owns || !owns_group {
            if let Some(group) = group.filter(|id| pin.owns_lease(self.busy.get(id))) {
                self.busy.remove(&group);
            }
            if owns {
                self.busy.remove(&aid);
            }
            if same {
                self.history_part_worker = None;
            }
            if same || owns {
                cx.notify();
            }
            return;
        }
        let current = pin
            .require_current_callback(&self.data, &self.credentials, self.busy.get(&aid))
            .is_ok()
            && self.history_part_scope_current(&transfer.scope, cx)
            && transfer.plan.current(&self.data, &self.credentials);
        if let Err(HistoryPartDownloadError::Other(error @ Error::DotChallenge)) = &result {
            // Only first-party typed errors from this exact fresh-history
            // plan count. Signed storage HTTP failures remain ordinary.
            if current
                && group.is_none_or(|gid| gid != aid)
                && let Some(status) = self.file_read_challenge_status(&pin, error)
            {
                self.status = status;
            }
            self.busy.remove(&aid);
            if let Some(group) = group {
                self.busy.remove(&group);
            }
            self.history_part_worker = None;
            cx.notify();
            return;
        }
        self.status = if current {
            match result{
            Ok(download)=>match download.save_pinned(&transfer.plan,&self.data,&self.credentials,&transfer.destination){
                Ok(())=>format!("Saved exact history attachment: {} bytes • SHA-256 {}",download.bytes(),download.sha256()),
                Err(e)=>format!("History attachment not saved: {e}. No overwrite."),
            },
            Err(HistoryPartDownloadError::LatestPageMiss)=>"Message not verified in the latest page (up to 32 messages). No file downloaded or written. Loading older local history does not expand this proof.".into(),
            Err(HistoryPartDownloadError::MissingUrl)=>"The exact attachment has no current permitted download URL. No file downloaded or written; no fallback.".into(),
            Err(HistoryPartDownloadError::Other(e))=>format!("History attachment save not confirmed: {e}. Nothing written; no fallback."),
        }
        } else {
            "History attachment download cancelled or scope changed. Nothing written.".into()
        };
        self.busy.remove(&aid);
        if let Some(group) = group {
            self.busy.remove(&group);
        }
        self.history_part_worker = None;
        cx.notify();
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::{
        component::{Theme, ThemeMode},
        test::TestWindowExt,
    };
    use std::{cell::RefCell, rc::Rc, time::Duration};
    #[::core::prelude::v1::test]
    fn native_exact_part_only_history_attachment_save_and_stale_path() {
        std::thread::Builder::new()
            .name("history-part-save".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(|| exercise(SourceKind::Part))
            .unwrap()
            .join()
            .unwrap();
    }
    #[::core::prelude::v1::test]
    fn native_known_file_fresh_history_alternative_exact_save_and_stale_route() {
        std::thread::Builder::new()
            .name("history-known-file-save".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(|| exercise(SourceKind::File))
            .unwrap()
            .join()
            .unwrap();
    }
    #[::core::prelude::v1::test]
    fn native_group_public_attachment_system_save_review_no_private_route() {
        std::thread::Builder::new()
            .name("group-public-file-save".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                let dispatcher = gpui_kit::TestDispatcher::new(0);
                let mut cx =
                    gpui_kit::TestAppContext::build(dispatcher, Some("group-public-file-save"));
                exercise_group_save(&mut cx, false);
                cx.run_until_parked();
                cx.quit();
                cx.run_until_parked();
            })
            .unwrap()
            .join()
            .unwrap();
    }
    #[::core::prelude::v1::test]
    fn native_virtual_group_public_attachment_system_save_review_no_private_route() {
        std::thread::Builder::new()
            .name("virtual-group-public-file-save".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                let dispatcher = gpui_kit::TestDispatcher::new(0);
                let mut cx = gpui_kit::TestAppContext::build(
                    dispatcher,
                    Some("virtual-group-public-file-save"),
                );
                exercise_group_save(&mut cx, true);
                cx.run_until_parked();
                cx.quit();
                cx.run_until_parked();
            })
            .unwrap()
            .join()
            .unwrap();
    }
    fn exercise_group_save(cx: &mut gpui_kit::TestAppContext, long: bool) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let path = store.path().to_owned();
        let mut data = Snapshot::default();
        let mut account = Account::new(
            "Public attachment author",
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
        let make = |remote: &str| {
            conclave::dot::verified_message_for_desktop_fixture(&account,&serde_json::json!({
            "id":remote,"room_id":"fixture-room","account_user_id":"fixture-dot-member","created_at":"2026-01-02T00:00:10Z",
            "content":{"text":"Exact assistant attachment fixture","attachments":[{"type":"file","attachment_id":"fixture-part","file_id":"CalpicoFile_fixture","file":{"id":"CalpicoFile_fixture","name":"report.txt","mime_type":"text/plain"}}]}
        })).unwrap()
        };
        let private = data.append(id, make("private-before-group")).unwrap();
        let room = data
            .create_owned_room(
                "Public attachment group",
                vec![id],
                conclave::RoomMode::Manual,
            )
            .unwrap();
        data.rooms[0]
            .member_epochs
            .get_mut(&id)
            .unwrap()
            .joined_at_ms = 1;
        let projection =
            conclave::room_async_projection::RoomProjection::capture(&data, id, room, 1).unwrap();
        projection
            .merge_celsius(
                &mut data,
                conclave::dot_celsius::CelsiusObservation {
                    account: id,
                    profile: "fixture-profile".into(),
                    room: "fixture-room".into(),
                    event: conclave::dot_celsius::CelsiusEvent::Message {
                        message: Box::new(make("public-attachment")),
                        update: false,
                    },
                },
            )
            .unwrap();
        let public = data.rooms[0].messages[0].id;
        let source = data.rooms[0].projection_provenance[&public].source_id;
        if long {
            for i in 1..600 {
                data.rooms[0].messages.push(
                    Message::new(
                        Role::System,
                        format!("Synthetic public filler {i}"),
                        None,
                        Delivery::Accepted,
                    )
                    .unwrap(),
                );
            }
        }
        store.save(&data).unwrap();
        let baseline = std::fs::read(&path).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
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
                move |w, app| {
                    let v = app.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        cx.run_until_parked();
        let window = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                v.navigate(Selection::Room(room), w, cx);
                v.set_group_watch(None);
                v.credentials
                    .set(id, "synthetic-group-attachment-local-only".into())
                    .unwrap();
                v.history_part_fixture_transport = Some(b"exact group fixture bytes".to_vec());
                v.room_history_limits.insert(id, 20);
                // The paint-only borrowed index must construct exactly the
                // same scope as the full fresh callback revalidation.
                let attachment = &v.data.rooms[0].messages[0].dot_attachments[0];
                let index = v.group_attachment_paint_index(room).unwrap();
                let indexed = v.group_history_part_scope_indexed(
                    room,
                    public,
                    SourceKind::File,
                    attachment,
                    Some(super::group_transcript_rows::GroupAttachmentIndex::Borrowed(&index)),
                );
                let fresh = v.group_history_part_scope(room, public, SourceKind::File, attachment);
                assert!(indexed.is_some() && indexed == fresh);
                assert!(index.resolve(room, private).is_none());
                assert!(index.resolve(room, source).is_none());
                // This fixture targets the first exact public attachment,
                // not the now-followed end of the virtual group transcript.
                v.request_group_reveal(room, public, virtual_group::GroupReveal::Goal);
                cx.notify();
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|app| assert_eq!(view.read(app).virtual_group.is_some(), long));

        let button = SharedString::from(format!(
            "group-attachment-save-{public}-CalpicoFile_fixture"
        ));
        // Arm a synthetic timer far in the future, never a real observation.
        // An old painted generation and live/cancelling leases must not be
        // stopped or replaced by the Save action.
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                let generation = Id::new_v4();
                v.set_group_watch(Some((room, u64::MAX, 0, generation)));
                let attachment = v.data.rooms[0].messages[0].dot_attachments[0].clone();
                let scope = v
                    .group_history_part_scope(room, public, SourceKind::File, &attachment)
                    .unwrap();
                let old = v.group_save_watch_pin(room).unwrap();
                let new_generation = Id::new_v4();
                v.set_group_watch(Some((room, u64::MAX, 0, new_generation)));
                v.choose_history_attachment_destination(&scope, Some(old), w, cx);
                assert!(v.history_save_picker.is_none());
                assert_eq!(v.group_watch.map(|(_, _, _, g)| g), Some(new_generation));
                let current = v.group_save_watch_pin(room).unwrap();
                let flag = Arc::new(AtomicBool::new(false));
                v.busy.insert(id, flag.clone());
                v.group_observation_leases.insert(
                    id,
                    GroupObservationLease {
                        room,
                        generation: new_generation,
                        flag: flag.clone(),
                    },
                );
                v.choose_history_attachment_destination(&scope, Some(current), w, cx);
                assert!(v.history_save_picker.is_none() && !flag.load(Ordering::Acquire));
                assert!(Arc::ptr_eq(v.busy.get(&id).unwrap(), &flag));
                flag.store(true, Ordering::Release);
                v.choose_history_attachment_destination(&scope, Some(current), w, cx);
                assert!(v.history_save_picker.is_none() && flag.load(Ordering::Acquire));
                assert_eq!(v.group_watch.map(|(_, _, _, g)| g), Some(new_generation));
                // Fixture-only retirement of the known synthetic read lease.
                v.group_observation_leases.remove(&id);
                v.busy.remove(&id);
                cx.notify();
            })
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            for _ in 0..8 {
                if w.try_find(button.clone()).is_some_and(|r| r.visible()) {
                    break;
                }
                w.scroll(
                    "messages",
                    gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-180.))),
                    app,
                );
            }
            assert!(w.find(button.clone()).visible());
            assert_ne!(w.find(button.clone()).disabled(), Some(true));
            w.click(button.clone(), app);
            let v = view.read(app);
            assert!(
                v.group_watch.is_none()
                    && v.busy.is_empty()
                    && v.history_part_review.is_none()
                    && v.history_part_fixture_pending.is_none()
            );
        })
        .unwrap();
        assert!(cx.did_prompt_for_new_path());
        cx.simulate_new_path_selection(|_| None);
        cx.run_until_parked();
        cx.update(|app| {
            let v = view.read(app);
            assert!(v.group_watch.is_none() && v.history_save_picker.is_none());
            assert!(v.status.contains("remains stopped"));
        });
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        let choose = |cx: &mut gpui_kit::TestAppContext, path: &std::path::Path| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                assert!(
                    w.try_find(SharedString::from(format!(
                        "group-attachment-save-{private}-CalpicoFile_fixture"
                    )))
                    .is_none()
                );
                assert!(
                    w.try_find(SharedString::from(format!(
                        "group-attachment-save-{source}-CalpicoFile_fixture"
                    )))
                    .is_none()
                );
                for _ in 0..8 {
                    if w.try_find(button.clone()).is_some_and(|r| r.visible()) {
                        break;
                    }
                    w.scroll(
                        "messages",
                        gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-180.))),
                        app,
                    );
                }
                assert!(w.find(button.clone()).visible());
                assert_ne!(w.find(button.clone()).disabled(), Some(true));
                w.click(button.clone(), app);
                let v = view.read(app);
                assert!(
                    v.history_part_review.is_none()
                        && v.history_part_fixture_pending.is_none()
                        && v.busy.is_empty()
                );
            })
            .unwrap();
            assert!(cx.did_prompt_for_new_path());
            cx.simulate_new_path_selection(|_| Some(path.to_owned()));
            cx.run_until_parked();
            assert!(!path.exists());
        };
        let output = dir.path().join("public.txt");
        let stale = dir.path().join("stale.txt");
        choose(cx, &output);
        let confirm = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window, |_, w, app| {
                let v = view.read(app);
                let review = v.history_part_review.as_ref().unwrap();
                assert!(
                    review.scope.group().is_some()
                        && review.scope.local_message == public
                        && v.selection == Selection::Room(room)
                );
                assert!(v.data.require_direct_owner(id).is_err());
                assert!(v.history_part_fixture_pending.is_none());
                w.render_frame(app);
                assert!(w.find("history-file-review").visible());
                assert_ne!(w.find("history-file-confirm").disabled(), Some(true));
                w.click("history-file-confirm", app);
                let v = view.read(app);
                assert!(
                    v.history_part_fixture_pending.is_some()
                        && v.busy.contains_key(&id)
                        && v.busy.contains_key(&room)
                );
            })
            .unwrap();
            cx.run_until_parked();
        };
        let complete = |cx: &mut gpui_kit::TestAppContext| {
            cx.update(|app| {
                view.update(app, |v, cx| {
                    let c = v.history_part_fixture_pending.take().unwrap();
                    v.finish_history_part(c.pin, c.transfer, c.result, cx);
                })
            });
            cx.run_until_parked();
        };
        confirm(cx);
        complete(cx);
        assert_eq!(
            std::fs::read(&output).unwrap(),
            b"exact group fixture bytes"
        );
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        choose(cx, &stale);
        confirm(cx);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                v.credentials.set(id, "rotated-local-fake".into()).unwrap();
                v.invalidate_history_part_scope(w, cx);
                cx.notify();
            });
        })
        .unwrap();
        complete(cx);
        assert!(!stale.exists());
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        cx.update(|app| {
            let v = view.read(app);
            assert!(
                v.busy.is_empty() && v.history_part_worker.is_none() && v.group_watch.is_none()
            );
        });
        // Actual reviewed public group save; both independent busy keys
        // must still identify the old worker before a marker may hold.
        for mode in 0..4 {
            let destination = dir.path().join(format!("challenge-{mode}.txt"));
            choose(cx, &destination);
            confirm(cx);
            cx.update(|app| {
                view.update(app, |v, cx| {
                    let pending = v.history_part_fixture_pending.take().unwrap();
                    let replacement = Arc::new(AtomicBool::new(false));
                    if mode == 1 {
                        pending.pin.cancellation().store(true, Ordering::Release);
                    }
                    if mode == 2 {
                        v.busy.insert(room, replacement.clone());
                    }
                    let prior = std::fs::read(&path).unwrap();
                    v.finish_history_part(
                        pending.pin,
                        pending.transfer,
                        Err(HistoryPartDownloadError::Other(if mode == 0 {
                            Error::Http(403)
                        } else {
                            Error::DotChallenge
                        })),
                        cx,
                    );
                    assert!(!destination.exists() && v.history_part_worker.is_none());
                    assert_eq!(v.dot_challenge_holds.blocks_automatic(id), mode == 3);
                    assert!(!v.dot_challenge_holds.schedule_pause_pending(id));
                    assert_eq!(std::fs::read(&path).unwrap(), prior);
                    assert!(v.group_watch.is_none());
                    if mode == 2 {
                        assert!(Arc::ptr_eq(v.busy.get(&room).unwrap(), &replacement));
                        v.busy.remove(&room);
                    } else {
                        assert!(v.busy.is_empty());
                    }
                    if mode == 3 {
                        assert!(v.status.contains("nothing saved or displayed"));
                    }
                    cx.notify();
                })
            });
            cx.run_until_parked();
        }
        cx.update(|app| {
            view.update(app, |v, cx| {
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
    #[::core::prelude::v1::test]
    fn native_direct_attachment_system_save_short_and_virtual_exact_scope() {
        std::thread::Builder::new()
            .name("direct-attachment-save-chooser".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                let dispatcher = gpui_kit::TestDispatcher::new(0);
                let mut cx = gpui_kit::TestAppContext::build(
                    dispatcher,
                    Some("direct-attachment-save-chooser"),
                );
                exercise_direct_row_save(&mut cx);
                cx.run_until_parked();
                cx.quit();
                cx.run_until_parked();
            })
            .unwrap()
            .join()
            .unwrap();
    }
    fn exercise_direct_row_save(cx: &mut gpui_kit::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let workspace = store.path().to_owned();
        let mut data = Snapshot::default();
        let mut fixtures = Vec::new();
        for (suffix, kind, count) in [
            ("short", SourceKind::Part, 1),
            (
                "retained",
                SourceKind::File,
                super::super::virtual_direct::VIRTUAL_THRESHOLD + 1,
            ),
        ] {
            let mut a =
                Account::new(suffix, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("profile-{suffix}"));
            a.remote_room = Some(format!("room-{suffix}"));
            let id = a.id;
            data.add_account(a.clone()).unwrap();
            let mut part = serde_json::json!({"type":"file","attachment_id":"fixture-part","file":{"name":"report.txt","mime_type":"text/plain"}});
            let identity = if kind == SourceKind::File {
                part["file_id"] = serde_json::json!("CalpicoFile_fixture");
                part["file"]["id"] = serde_json::json!("CalpicoFile_fixture");
                "CalpicoFile_fixture"
            } else {
                "fixture-part"
            };
            let row=conclave::dot::verified_message_for_desktop_fixture(&a,&serde_json::json!({"id":format!("observed-{suffix}"),"room_id":a.remote_room,"account_user_id":"fixture-dot-member","created_at":"2026-01-02T00:00:10Z","content":{"text":"Exact observed attachment","attachments":[part]}})).unwrap();
            let mid = row.id;
            data.append(id, row).unwrap();
            for n in 1..count {
                data.append(
                    id,
                    Message::new(
                        Role::Assistant,
                        format!("Cached fixture row {n}"),
                        None,
                        Delivery::Accepted,
                    )
                    .unwrap(),
                )
                .unwrap();
            }
            fixtures.push((id, mid, identity, kind, count > 1, suffix));
        }
        store.save(&data).unwrap();
        let baseline = std::fs::read(&workspace).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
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
                move |w, app| {
                    let v = app.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        cx.run_until_parked();
        let window = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        for (id, mid, identity, kind, retained, suffix) in fixtures {
            cx.update_window(window, |_, w, app| {
                view.update(app, |v, cx| {
                    v.navigate(Selection::Account(id), w, cx);
                    v.credentials
                        .set(id, "synthetic-direct-save".into())
                        .unwrap();
                    v.dot_pane = DotPane::Chat;
                    v.inspector = false;
                    v.history_part_fixture_transport = Some(b"direct local fixture bytes".to_vec());
                    cx.notify();
                });
            })
            .unwrap();
            cx.run_until_parked();
            let button = SharedString::from(format!("direct-attachment-save-{mid}-{identity}"));
            let pick = |cx: &mut gpui_kit::TestAppContext| {
                cx.update_window(window, |_, w, app| {
                    w.render_frame(app);
                    assert_eq!(view.read(app).virtual_direct.is_some(), retained);
                    assert!(w.find(button.clone()).visible());
                    assert_ne!(w.find(button.clone()).disabled(), Some(true));
                    w.click(button.clone(), app);
                    let v = view.read(app);
                    assert!(
                        v.history_part_review.is_none()
                            && v.history_part_fixture_pending.is_none()
                            && v.busy.is_empty()
                    );
                })
                .unwrap();
                assert!(cx.did_prompt_for_new_path());
            };
            // Cancelling the actual GPUI system chooser is inert.
            pick(cx);
            cx.simulate_new_path_selection(|_| None);
            cx.run_until_parked();
            cx.update(|app| assert!(view.read(app).history_part_review.is_none()));
            let stale = dir.path().join(format!("{suffix}-stale.txt"));
            pick(cx);
            cx.update(|app| {
                view.update(app, |v, cx| {
                    v.credentials
                        .set(id, "synthetic-rotated-save".into())
                        .unwrap();
                    cx.notify();
                })
            });
            cx.simulate_new_path_selection(|_| Some(stale.clone()));
            cx.run_until_parked();
            assert!(!stale.exists());
            cx.update(|app| assert!(view.read(app).history_part_review.is_none()));
            // A navigation ABA may not reuse the old painted row even with
            // exactly the same Account, attachment and credential.
            cx.update_window(window, |_, w, app| {
                view.update(app, |v, cx| {
                    let action = v.direct_copy_action(id, cx).unwrap();
                    let row = v.data.messages(id).iter().find(|r| r.id == mid).unwrap();
                    let pin = action.attachment_pin(row).unwrap();
                    let attachment = row.dot_attachments[0].clone();
                    v.navigate(Selection::Workspace, w, cx);
                    v.navigate(Selection::Account(id), w, cx);
                    v.dot_pane = DotPane::Chat;
                    v.inspector = false;
                    v.choose_direct_attachment_destination(&pin, &attachment, w, cx);
                    assert!(v.history_save_picker.is_none());
                    cx.notify();
                })
            })
            .unwrap();
            cx.run_until_parked();
            assert!(!cx.did_prompt_for_new_path());
            if retained {
                // Fresh Direct navigation now starts at the latest rows.
                // Deliberately reveal the exact earlier attachment before
                // exercising its actual chooser, preserving all stale checks.
                cx.update_window(window, |_, w, app| {
                    view.update(app, |v, cx| {
                        v.toggle_direct_search(id, w, cx);
                        v.direct_search_query.update(cx, |input, cx| {
                            input.set_value("Exact observed attachment", w, cx)
                        });
                        v.direct_search_changed(cx);
                    });
                    w.render_frame(app);
                    view.update(app, |v, cx| v.toggle_direct_search(id, w, cx));
                    w.render_frame(app);
                })
                .unwrap();
                cx.run_until_parked();
            }
            let output = dir.path().join(format!("{suffix}-saved.txt"));
            let choose = |cx: &mut gpui_kit::TestAppContext, path: &std::path::Path| {
                pick(cx);
                cx.simulate_new_path_selection(|_| Some(path.to_owned()));
                cx.run_until_parked();
                assert!(!path.exists());
            };
            let confirm = |cx: &mut gpui_kit::TestAppContext| {
                cx.update_window(window, |_, w, app| {
                    let v = view.read(app);
                    let review = v.history_part_review.as_ref().unwrap();
                    assert!(
                        matches!(&review.scope.origin, PartOrigin::DirectRow(_))
                            && review.scope.local_message == mid
                            && review.scope.kind == kind
                    );
                    assert!(v.history_part_fixture_pending.is_none());
                    w.render_frame(app);
                    assert!(w.find(kind.review_element()).visible());
                    assert_ne!(w.find(kind.confirm_element()).disabled(), Some(true));
                    w.click(kind.confirm_element(), app);
                    assert!(
                        view.read(app).history_part_fixture_pending.is_some()
                            && view.read(app).busy.contains_key(&id)
                    );
                })
                .unwrap();
                cx.run_until_parked();
            };
            let complete = |cx: &mut gpui_kit::TestAppContext| {
                cx.update(|app| {
                    view.update(app, |v, cx| {
                        let c = v.history_part_fixture_pending.take().unwrap();
                        v.finish_history_part(c.pin, c.transfer, c.result, cx);
                    })
                });
                cx.run_until_parked();
            };
            choose(cx, &output);
            confirm(cx);
            complete(cx);
            assert_eq!(
                std::fs::read(&output).unwrap(),
                b"direct local fixture bytes"
            );
            cx.executor().advance_clock(Duration::from_secs(1));
            cx.run_until_parked();
            choose(cx, &stale);
            confirm(cx);
            cx.update_window(window, |_, w, app| {
                view.update(app, |v, cx| {
                    v.data
                        .conversations
                        .get_mut(&id)
                        .unwrap()
                        .messages
                        .iter_mut()
                        .find(|r| r.id == mid)
                        .unwrap()
                        .text
                        .push_str(" changed");
                    v.invalidate_history_part_scope(w, cx);
                    cx.notify();
                })
            })
            .unwrap();
            complete(cx);
            assert!(!stale.exists());
            cx.update(|app| {
                let v = view.read(app);
                assert!(
                    v.busy.is_empty() && v.history_part_worker.is_none() && v.dot_watch.is_none()
                );
            });
        }
        assert_eq!(std::fs::read(&workspace).unwrap(), baseline);
    }
    fn exercise(kind: SourceKind) {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            exercise_media_at_size(kind, width, height);
        }
    }

    fn exercise_media_at_size(kind: SourceKind, width: f32, height: f32) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut state = Snapshot::default();
        let mut account = Account::new(
            "Synthetic history attachment",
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
        let id = account.id;
        state.add_account(account).unwrap();
        let mut row = Message::new(
            Role::Assistant,
            "Part-only attachment fixture".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        row.remote_id = Some("fixture-message".into());
        row.dot_attachments = vec![RemoteAttachment {
            attachment_id: Some("fixture-part".into()),
            file_id: (kind == SourceKind::File).then(|| "CalpicoFile_fixture".into()),
            name: Some("part.txt".into()),
            mime_type: Some("text/plain".into()),
        }];
        let local = row.id;
        state.append(id, row).unwrap();
        store.save(&state).unwrap();
        let baseline = std::fs::read(store.path()).unwrap();
        let workspace = store.path().to_owned();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
        let dispatcher = gpui_kit::TestDispatcher::new(0);
        let mut cx = gpui_kit::TestAppContext::build(dispatcher, Some("media-history-save"));
        cx.update(gpui_kit::init);
        cx.update(|app| Theme::change(ThemeMode::Light, None, app));
        let opening = cx.update(move |app| {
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
                app,
                move |w, cx| {
                    let v = cx.new(move |cx| View::new(store, state, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        cx.run_until_parked();
        let window = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        let data = b"exact local fixture bytes";
        let output = dir.path().join("saved-東京.txt");
        let stale = dir.path().join("stale.txt");
        let existing = dir.path().join("existing.txt");
        let other = dir.path().join("cancelled-output.txt");
        let button = SharedString::from(match kind {
            SourceKind::Part => format!("history-part-save-{local}-fixture-part"),
            SourceKind::File => format!("history-file-save-{local}-CalpicoFile_fixture"),
        });
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                v.history_part_fixture_transport = Some(data.to_vec());
                v.navigate(Selection::Account(id), w, cx);
                assert!(v.open_inspector_pane(id, DotPane::Media, w, cx));
                v.inspector = true;
                v.credentials
                    .set(id, "synthetic-no-provider".into())
                    .unwrap();
                cx.notify();
            })
        })
        .unwrap();
        cx.run_until_parked();
        let choose = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                crate::reveal_inspector_section(w, button.clone(), app);
                // A registered visible row can be partially clipped by the
                // inspector scroll host. Pointer clicks target its center.
                for _ in 0..12 {
                    w.render_frame(app);
                    let row = w.find(button.clone());
                    let center = row.bounds().center();
                    let host = w.find("workbench-scroll").bounds();
                    let top = host.origin.y.max(px(0.));
                    let bottom = (host.origin.y + host.size.height).min(w.viewport_size().height);
                    let nested = w.try_find("dot-download-list").map(|r|r.bounds());
                    let nested_contains = nested.is_none_or(|b| center.y > b.origin.y+px(2.) && center.y < b.origin.y+b.size.height-px(2.));
                    if row.visible() && nested_contains && center.y > top + px(2.) && center.y < bottom - px(2.) {
                        break;
                    }
                    eprintln!(
                        "history save row clipped: {center:?} host={host:?} viewport={:?}",
                        w.viewport_size()
                    );
                    let (scroll_id, target_center) = if center.y>top+px(2.) && center.y<bottom-px(2.) && !nested_contains {
                        let b=nested.unwrap(); ("dot-download-list",b.center().y)
                    } else { ("workbench-scroll",(top+bottom)/2.) };
                    let delta=(target_center-center.y).clamp(px(-90.),px(90.));
                    w.scroll(scroll_id,ScrollDelta::Pixels(point(px(0.),delta)),app);
                }
                let row = w.find(button.clone());
                let center = row.bounds().center();
                let host = w.find("workbench-scroll").bounds();
                assert!(
                    row.visible()
                        && center.y > host.origin.y.max(px(0.))
                        && center.y
                            < (host.origin.y + host.size.height).min(w.viewport_size().height),
                    "exact history button center outside viewport: {:?}",
                    row.bounds()
                );
                assert_ne!(w.find(button.clone()).disabled(), Some(true));
                assert_eq!(
                    w.try_find("dot-download-0").is_some(),
                    kind == SourceKind::File
                );
                if kind == SourceKind::File {
                    assert!(
                        w.try_find(SharedString::from(format!(
                            "history-part-save-{local}-fixture-part"
                        )))
                        .is_none()
                    );
                    assert!(
                        w.try_find(SharedString::from(format!(
                            "dot-account-file-{local}-CalpicoFile_fixture"
                        )))
                        .is_none()
                    );
                }
                {
                    let v=view.read(app);
                    let row=v.data.messages(id).iter().find(|m|m.id==local).unwrap();
                    let att=&row.dot_attachments[0];
                    let scope=v.history_part_scope(id,local,row.remote_id.as_deref().unwrap(),(kind,att)).unwrap();
                    assert!(v.history_part_scope_current(&scope,app));
                    assert!(v.history_part_scope_idle(&scope));
                    assert!(Plan::prepare(&scope,&v.data,&v.credentials).is_ok());
                    assert!(!w.has_active_dialog(app)&&!w.has_active_sheet(app)&&!w.has_active_prompt());
                }
                w.click(button.clone(), app);
                let v = view.read(app);
                let picker = v.history_save_picker.as_ref().unwrap_or_else(||panic!("history click did not choose: target={:?}, host={:?}, nested={:?}, status={}",w.find(button.clone()).bounds(),w.find("workbench-scroll").bounds(),w.try_find("dot-download-list").map(|r|r.bounds()),v.status));
                assert!(
                    picker
                        .media
                        .as_ref()
                        .is_some_and(|s| s.local_message == local && s.kind == kind)
                );
                assert!(
                    v.history_part_review.is_none()
                        && v.history_part_fixture_pending.is_none()
                        && v.busy.is_empty()
                );
                assert!(v.attachment_choose_reason(id, app).is_some());
            })
            .unwrap();
            cx.run_until_parked();
            assert!(cx.did_prompt_for_new_path());
        };
        let answer = |cx: &mut gpui_kit::TestAppContext, path: Option<std::path::PathBuf>| {
            cx.simulate_new_path_selection(|_| path);
            cx.run_until_parked();
        };
        let motion = |cx: &mut gpui_kit::TestAppContext| {
            cx.dispatcher.advance_clock(Duration::from_secs(1));
            cx.run_until_parked();
        };
        let idle = |cx: &mut gpui_kit::TestAppContext| {
            cx.update(|app| {
                let v = view.read(app);
                assert!(
                    !v.history_media_save_active()
                        && v.history_part_fixture_pending.is_none()
                        && v.busy.is_empty()
                );
                assert!(v.dot_watch.is_none() && v.dot_live.is_none());
            });
        };
        let pending_choice = |cx: &mut gpui_kit::TestAppContext| {
            cx.update(|app| {
                let v = view.read(app);
                let p = v.history_save_picker.as_ref().unwrap();
                let scope = p.media.clone().unwrap();
                let plan = Plan::prepare(&scope, &v.data, &v.credentials).unwrap();
                HistoryChoice {
                    token: p.token,
                    scope,
                    plan,
                    paused_group: false,
                }
            })
        };
        let open = |cx: &mut gpui_kit::TestAppContext, path: &std::path::Path| {
            choose(cx);
            answer(cx, Some(path.to_owned()));
            assert!(!path.exists());
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                assert!(w.find(kind.review_element()).visible());
                let v = view.read(app);
                let d = v.history_part_review.as_ref().unwrap();
                assert!(d.scope.media());
                assert_eq!(d.destination.path(), path);
                assert_eq!(
                    d.plan.identity(),
                    if kind == SourceKind::Part {
                        "fixture-part"
                    } else {
                        "CalpicoFile_fixture"
                    }
                );
                assert!(d.plan.kind() == kind);
                assert_eq!(
                    d.plan.attachment().file_id.is_some(),
                    kind == SourceKind::File
                );
                assert!(v.history_part_fixture_pending.is_none() && v.busy.is_empty());
                (d.handle, d.id)
            })
            .unwrap()
        };
        let confirm = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                assert_ne!(w.find(kind.confirm_element()).disabled(), Some(true));
                w.click(kind.confirm_element(), app);
                let v = view.read(app);
                assert!(
                    v.history_part_review.is_none()
                        && v.history_part_fixture_pending.is_some()
                        && v.busy.contains_key(&id)
                );
            })
            .unwrap();
            motion(cx);
        };
        let complete = |cx: &mut gpui_kit::TestAppContext| {
            cx.update(|app| {
                view.update(app, |v, cx| {
                    let c = v.history_part_fixture_pending.take().unwrap();
                    v.finish_history_part(c.pin, c.transfer, c.result, cx);
                })
            });
            cx.run_until_parked();
        };

        // A held chooser has no worker or output.
        choose(&mut cx);
        answer(&mut cx, None);
        idle(&mut cx);
        assert!(!output.exists() && !other.exists());
        std::fs::write(&existing, b"keep").unwrap();
        choose(&mut cx);
        answer(&mut cx, Some(existing.clone()));
        idle(&mut cx);
        assert_eq!(std::fs::read(&existing).unwrap(), b"keep");
        choose(&mut cx);
        answer(&mut cx, Some("relative.txt".into()));
        idle(&mut cx);
        choose(&mut cx);
        let failed = pending_choice(&mut cx);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                v.finish_history_attachment_choice(failed, Err(()), w, cx);
                assert!(v.status.contains("FileChooser support"));
            })
        })
        .unwrap();
        answer(&mut cx, Some(stale.clone()));
        idle(&mut cx);

        // Scope cancellation and one-shot token replacement. Returning to
        // the same pane and source cannot reauthorize the old native result.
        choose(&mut cx);
        let old_choice = pending_choice(&mut cx);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                assert!(v.open_inspector_pane(id, DotPane::Library, w, cx));
                assert!(v.history_save_picker.is_none());
                assert!(v.open_inspector_pane(id, DotPane::Media, w, cx));
                cx.notify();
            })
        })
        .unwrap();
        answer(&mut cx, Some(stale.clone()));
        idle(&mut cx);
        choose(&mut cx);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                let token = v.history_save_picker.as_ref().unwrap().token;
                v.finish_history_attachment_choice(old_choice, Ok(Some(stale.clone())), w, cx);
                assert!(
                    v.history_save_picker
                        .as_ref()
                        .is_some_and(|p| p.token == token)
                );
            })
        })
        .unwrap();
        answer(&mut cx, None);
        idle(&mut cx);

        // Exact current credential/lifecycle pin and row metadata.
        choose(&mut cx);
        cx.update(|app| {
            view.update(app, |v, cx| {
                v.credentials
                    .set(id, "intermediate-synthetic".into())
                    .unwrap();
                v.credentials
                    .set(id, "synthetic-no-provider".into())
                    .unwrap();
                cx.notify();
            })
        });
        cx.run_until_parked();
        answer(&mut cx, Some(stale.clone()));
        idle(&mut cx);
        choose(&mut cx);
        cx.update(|app| {
            view.update(app, |v, cx| {
                let mut json = serde_json::to_value(&v.data).unwrap();
                json["account_lifecycle"] =
                    serde_json::json!([{"account":id,"revision":Id::new_v4(),"state":"active"}]);
                v.data = serde_json::from_value(json).unwrap();
                v.data.validate().unwrap();
                cx.notify();
            })
        });
        cx.run_until_parked();
        answer(&mut cx, Some(stale.clone()));
        idle(&mut cx);
        choose(&mut cx);
        cx.update(|app| {
            view.update(app, |v, cx| {
                v.data.conversations.get_mut(&id).unwrap().messages[0].dot_attachments[0].name =
                    Some("changed.txt".into());
                cx.notify();
            })
        });
        cx.run_until_parked();
        answer(&mut cx, Some(stale.clone()));
        idle(&mut cx);
        cx.update(|app| {
            view.update(app, |v, cx| {
                v.data.conversations.get_mut(&id).unwrap().messages[0].dot_attachments[0].name =
                    Some("part.txt".into());
                cx.notify();
            })
        });
        cx.run_until_parked();
        assert!(!stale.exists());

        // Cancel a distinct destination, then review a fresh chooser result.
        // Old dialog callbacks cannot authorize either output.
        let old = open(&mut cx, &other);
        cx.update_window(window, |_, w, app| {
            w.click(kind.cancel_element(), app);
            assert!(view.read(app).history_part_review.is_none());
        })
        .unwrap();
        motion(&mut cx);
        idle(&mut cx);
        assert!(!other.exists());
        choose(&mut cx);
        answer(&mut cx, Some(output.clone()));
        let current = cx.update(|app| {
            let v = view.read(app);
            let d = v.history_part_review.as_ref().unwrap();
            assert_eq!(d.destination.path(), output.as_path());
            assert!(!other.exists() && !output.exists());
            (d.handle, d.id)
        });
        assert_ne!(old, current);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| v.confirm_history_part(old.0, old.1, w, cx));
            let top = w.open_dialog(app, |dialog, _, _| {
                dialog.title("Synthetic covering dialog")
            });
            view.update(app, |v, cx| {
                v.confirm_history_part(current.0, current.1, w, cx)
            });
            assert!(view.read(app).history_part_fixture_pending.is_none());
            w.close_dialog_by_id(top, app);
        })
        .unwrap();
        motion(&mut cx);
        confirm(&mut cx);
        assert!(!output.exists() && !other.exists());
        complete(&mut cx);
        idle(&mut cx);
        assert_eq!(std::fs::read(&output).unwrap(), data);
        cx.update(|app| {
            let v = view.read(app);
            let sha = ring::digest::digest(&ring::digest::SHA256, data)
                .as_ref()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>();
            assert!(
                v.status.contains("Saved exact history attachment:") && v.status.contains(&sha)
            );
        });
        assert!(!other.exists());

        // Exact pinned parent identity/no overwrite, including changes after
        // explicit approval while a synthetic transport receipt is held.
        let parent = dir.path().join("parent");
        let moved = dir.path().join("moved-parent");
        std::fs::create_dir(&parent).unwrap();
        let replaced = parent.join("file.txt");
        open(&mut cx, &replaced);
        confirm(&mut cx);
        std::fs::rename(&parent, &moved).unwrap();
        std::fs::create_dir(&parent).unwrap();
        complete(&mut cx);
        idle(&mut cx);
        assert!(!replaced.exists() && !moved.join("file.txt").exists());

        open(&mut cx, &stale);
        confirm(&mut cx);
        std::fs::write(&stale, b"keep instead").unwrap();
        complete(&mut cx);
        idle(&mut cx);
        assert_eq!(std::fs::read(&stale).unwrap(), b"keep instead");

        let late = dir.path().join("late.txt");
        open(&mut cx, &late);
        confirm(&mut cx);
        cx.update(|app| {
            view.update(app, |v, cx| {
                v.credentials
                    .set(id, "replacement-synthetic-no-provider".into())
                    .unwrap();
                cx.notify();
            })
        });
        cx.run_until_parked();
        complete(&mut cx);
        idle(&mut cx);
        assert!(!late.exists());
        assert_eq!(std::fs::read(&workspace).unwrap(), baseline);
        let sid = cx.update(|app| {
            view.update(app, |v, _| {
                let account = v.data.account(id).unwrap().clone();
                let sid = v
                    .data
                    .add_schedule(
                        conclave::schedule::Schedule::new(
                            account,
                            "fixture future",
                            "literal",
                            conclave::now_ms(),
                            120,
                            Some(120),
                        )
                        .unwrap(),
                    )
                    .unwrap();
                v.store.save(&v.data).unwrap();
                sid
            })
        });
        for mode in 0..3 {
            let destination = dir.path().join(format!("typed-challenge-{mode}.txt"));
            open(&mut cx, &destination);
            confirm(&mut cx);
            cx.update(|app| {
                view.update(app, |v, cx| {
                    let pending = v.history_part_fixture_pending.take().unwrap();
                    if mode == 1 {
                        pending.pin.cancellation().store(true, Ordering::Release);
                    }
                    let raw = std::fs::read(&workspace).unwrap();
                    v.finish_history_part(
                        pending.pin,
                        pending.transfer,
                        Err(HistoryPartDownloadError::Other(if mode == 0 {
                            Error::Http(403)
                        } else {
                            Error::DotChallenge
                        })),
                        cx,
                    );
                    assert!(
                        !destination.exists()
                            && v.history_part_worker.is_none()
                            && v.busy.is_empty()
                    );
                    assert_eq!(v.dot_challenge_holds.blocks_automatic(id), mode == 2);
                    assert!(!v.dot_challenge_holds.schedule_pause_pending(id));
                    if mode == 2 {
                        assert!(
                            v.data
                                .schedules
                                .iter()
                                .find(|s| s.id == sid)
                                .unwrap()
                                .next_at_ms
                                .is_none()
                        );
                        let disk: Snapshot =
                            serde_json::from_slice(&std::fs::read(&workspace).unwrap()).unwrap();
                        assert_eq!(disk.schedules, v.data.schedules);
                        assert!(v.status.contains("nothing saved or displayed"));
                    } else {
                        assert!(
                            v.data
                                .schedules
                                .iter()
                                .find(|s| s.id == sid)
                                .unwrap()
                                .next_at_ms
                                .is_some()
                        );
                        assert_eq!(std::fs::read(&workspace).unwrap(), raw);
                    }
                })
            });
            cx.run_until_parked();
        }
        cx.update(|app| {
            view.update(app, |v, cx| {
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
        cx.quit();
        cx.run_until_parked();
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
impl View {
    pub(crate) fn media_test_history_equivalence(
        &self,
        id: Id,
        rows: &conclave::dot_media_rows::MediaRows<'_>,
        paint: Option<&MediaPaintRows<'_>>,
    ) -> (usize, usize) {
        let mut result = (0, 0);
        for (local, remote, source) in rows
            .known
            .iter()
            .map(|&(remote, _, attachment, local)| (local, remote, (SourceKind::File, attachment)))
            .chain(rows.parts.iter().map(|&(local, remote, attachment)| {
                (local, remote, (SourceKind::Part, attachment))
            }))
        {
            let fresh = self.history_part_scope(id, local, remote, source);
            let rendered = self.history_part_paint_scope(id, local, remote, source, paint);
            assert!(fresh == rendered, "history scope differs for {remote}");
            result.0 += usize::from(rendered.is_some());
            result.1 += usize::from(
                self.history_part_review.is_none()
                    && rendered
                        .as_ref()
                        .is_some_and(|scope| self.history_part_scope_idle(scope)),
            );
        }
        result
    }
}

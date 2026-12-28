//! Local reviewed Save for typed part-only and known-file attachments. An exact fresh history
//! proof is required, with no URL persistence or file-ID fallback.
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
#[derive(Clone, PartialEq, Eq)]
struct PartScope {
    kind: SourceKind,
    account: Account,
    generation: Id,
    route_generation: Id,
    settings_generation: Id,
    raw_path: SharedString,
    local_message: Id,
    remote: String,
    attachment: RemoteAttachment,
}
pub(super) struct PartReview {
    id: Id,
    handle: DialogId,
    scope: PartScope,
    plan: Plan,
    destination: PinnedOutput,
    invalidated: bool,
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
            && self.account_file_review.is_none()
            && self.remote_preview_review.is_none()
            && self.signed_files_dialog.is_none()
            && !self.reply_files_local_active()
            && self.install_account_dialog.is_none()
            && self.rename_dialog.is_none()
            && self.account_notes_dialog.is_none()
    }
    fn history_part_idle(&self, id: Id) -> bool {
        self.history_part_worker.is_none()
            && self.account_file_worker.is_none()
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
        cx: &App,
    ) -> Option<PartScope> {
        let (kind, attachment) = source;
        if !self.history_part_route(id)
            || !kind
                .identity(attachment)
                .is_some_and(conclave::dot::valid_id)
            || !conclave::dot::valid_id(remote)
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
        let raw_path = self.dot_download_path.read(cx).value();
        if raw_path.trim().is_empty() {
            return None;
        }
        Some(PartScope {
            kind,
            account: account.clone(),
            generation: self.credentials.generation(id)?,
            route_generation: self.profile_switch_route_generation,
            settings_generation: self.app_settings_scope_generation,
            raw_path,
            local_message,
            remote: remote.into(),
            attachment: attachment.clone(),
        })
    }
    fn history_part_scope_current(&self, scope: &PartScope, cx: &App) -> bool {
        self.history_part_scope(
            scope.account.id,
            scope.local_message,
            &scope.remote,
            (scope.kind, &scope.attachment),
            cx,
        )
        .as_ref()
            == Some(scope)
            && self
                .data
                .dot_message_deleted_at(scope.account.id, &scope.remote)
                .is_none()
            && self.data.messages(scope.account.id).iter().any(|m| {
                m.id == scope.local_message
                    && m.remote_id.as_deref() == Some(scope.remote.as_str())
                    && m.delivery == Delivery::Accepted
                    && m.dot_attachments.contains(&scope.attachment)
            })
    }
    pub(super) fn history_part_buttons(&self, id: Id, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self
            .data
            .messages(id)
            .iter()
            .rev()
            .filter(|m| m.delivery == Delivery::Accepted && m.member.is_none())
            .filter_map(|m| {
                m.remote_id
                    .as_ref()
                    .filter(|r| self.data.dot_message_deleted_at(id, r).is_none())
                    .map(|remote| (m, remote))
            })
            .flat_map(|(m, remote)| {
                m.dot_attachments
                    .iter()
                    .filter(|a| {
                        a.file_id.is_none()
                            && a.attachment_id
                                .as_deref()
                                .is_some_and(conclave::dot::valid_id)
                    })
                    .map(move |a| (m.id, remote, a))
            })
            .take(32)
            .collect::<Vec<_>>();
        v_flex().when(!rows.is_empty(),|p|p.gap_1()
            .child(div().text_xs().child("Observed attachment parts without a file ID. A fresh exact attachment URL is required."))
            .child(div().id("history-part-save-list").max_h(px(180.)).overflow_y_scroll().child(v_flex().gap_1().children(rows.into_iter().map(|(local,remote,attachment)|{
                let part=attachment.attachment_id.as_deref().unwrap();
                let painted=self.history_part_scope(id,local,remote,(SourceKind::Part,attachment),cx);
                Button::new(SharedString::from(format!("history-part-save-{local}-{part}"))).small().outline()
                    .label(format!("Review history attachment save: {}",attachment.name.as_deref().unwrap_or(part)))
                    .tooltip("Only a fresh latest-history URL for this exact part. No filename fallback.")
                    .disabled(painted.is_none()||self.history_part_review.is_some()||!self.history_part_idle(id))
                    .on_click(cx.listener(move|v,_,w,cx|{if let Some(scope)=painted.as_ref(){v.open_history_part(scope,w,cx)}}))
            })))))
    }
    pub(super) fn history_file_save_button(
        &self,
        id: Id,
        local: Id,
        remote: &str,
        attachment: &RemoteAttachment,
        cx: &mut Context<Self>,
    ) -> Button {
        let painted =
            self.history_part_scope(id, local, remote, (SourceKind::File, attachment), cx);
        let file = attachment.file_id.as_deref().unwrap_or("unavailable");
        Button::new(SharedString::from(format!("history-file-save-{local}-{file}"))).small().outline()
            .label("Review fresh-history file save")
            .accessibility_label(format!("Review fresh-history file save {}",attachment.name.as_deref().unwrap_or(file)))
            .tooltip("Separate alternative using only a current exact history storage URL. Never automatic fallback.")
            .disabled(painted.is_none()||self.history_part_review.is_some()||!self.history_part_idle(id))
            .on_click(cx.listener(move|v,_,w,cx|{if let Some(scope)=painted.as_ref(){v.open_history_part(scope,w,cx)}}))
    }
    fn open_history_part(&mut self, scope: &PartScope, w: &mut Window, cx: &mut Context<Self>) {
        if self.history_part_review.is_some()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || !self.history_part_idle(scope.account.id)
            || !self.history_part_scope_current(scope, cx)
        {
            return;
        }
        let result = (|| -> conclave::Result<_> {
            let plan = Plan::prepare(scope, &self.data, &self.credentials)?;
            if plan.account() != &scope.account
                || plan.attachment() != &scope.attachment
                || plan.message_id() != scope.remote
                || plan.kind() != scope.kind
            {
                return Err(Error::Conflict);
            }
            let destination = PinnedOutput::prepare(std::path::Path::new(scope.raw_path.trim()))?;
            Ok((plan, destination))
        })();
        let (plan, destination) = match result {
            Ok(value) => value,
            Err(e) => {
                self.status = format!("History attachment review unavailable: {e}.");
                cx.notify();
                return;
            }
        };
        let id = Id::new_v4();
        let weak = cx.weak_entity();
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
            dialog.title(d.scope.kind.review_title()).width(window.rem_size()*34.).overlay_closable(false)
                .child(v_flex().id(d.scope.kind.review_element()).gap_2().test_support()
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
        self.history_part_review = Some(PartReview {
            id,
            handle,
            scope: scope.clone(),
            plan,
            destination,
            invalidated: false,
        });
        cx.notify();
    }
    fn history_part_ready(&self, d: &PartReview, cx: &App) -> bool {
        !d.invalidated
            && self.history_part_idle(d.scope.account.id)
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
        if let Some((handle, id)) = self.history_part_review.as_ref().map(|d| (d.handle, d.id)) {
            self.close_history_part(handle, id, w, cx);
        }
        if let Some(worker) = self.history_part_worker.as_ref()
            && !worker.cancel.swap(true, Ordering::AcqRel)
        {
            cx.notify();
        }
    }
    pub(super) fn invalidate_history_part_path(&mut self, cx: &App) {
        let raw = self.dot_download_path.read(cx).value();
        if let Some(d) = self.history_part_review.as_mut()
            && d.scope.raw_path != raw
        {
            d.invalidated = true;
        }
        if let Some(worker) = self.history_part_worker.as_ref()
            && worker.scope.raw_path != raw
        {
            worker.cancel.store(true, Ordering::Release);
        }
    }
    pub(super) fn invalidate_history_part_scope(&mut self, w: &mut Window, cx: &mut Context<Self>) {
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
        if !w.has_active_dialog(cx) || w.has_active_sheet(cx) {
            return;
        }
        let aid = d.scope.account.id;
        let Ok(pin) = WorkerRoutePin::capture(&self.data, &self.credentials, aid, RouteUse::Direct)
        else {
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
        if !same || !owns {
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
    fn exercise(kind: SourceKind) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut state = Snapshot::default();
        let mut account = Account::new(
            "Synthetic part-only",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.set_dot_account_id("fixture-workspace").unwrap();
        account.remote_profile = Some("fixture-profile".into());
        account.remote_room = Some("fixture-room".into());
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
        let mut cx = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        cx.update(|app| Theme::change(ThemeMode::Light, None, app));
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
        let output = dir.path().join("saved.txt");
        let stale = dir.path().join("stale.txt");
        let button = SharedString::from(match kind {
            SourceKind::Part => format!("history-part-save-{local}-fixture-part"),
            SourceKind::File => format!("history-file-save-{local}-CalpicoFile_fixture"),
        });
        let stale_review = RefCell::new(None);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                v.history_part_fixture_transport = Some(b"exact local fixture bytes".to_vec());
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
        let set_path = |cx: &mut gpui_kit::HeadlessAppContext, p: &std::path::Path| {
            cx.update_window(window, |_, w, app| {
                view.update(app, |v, cx| {
                    v.dot_download_path
                        .update(cx, |i, cx| i.set_value(p.display().to_string(), w, cx));
                    cx.notify();
                })
            })
            .unwrap();
            cx.run_until_parked();
        };
        let confirm = |cx: &mut gpui_kit::HeadlessAppContext| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                crate::reveal_inspector_section(w, button.clone(), app);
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
                w.click(button.clone(), app);
                let d = view.read(app).history_part_review.as_ref().unwrap();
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
                if let Some((handle, id)) = stale_review.borrow_mut().take() {
                    view.update(app, |v, cx| v.confirm_history_part(handle, id, w, cx));
                    assert!(view.read(app).history_part_fixture_pending.is_none());
                    assert!(view.read(app).history_part_review.is_some());
                }
                w.render_frame(app);
                assert!(w.try_find(kind.review_element()).is_some());
                assert_ne!(w.find(kind.confirm_element()).disabled(), Some(true));
                w.click(kind.confirm_element(), app);
                assert!(view.read(app).history_part_fixture_pending.is_some());
            })
            .unwrap();
            cx.advance_clock(Duration::from_secs(1));
            cx.run_until_parked();
        };
        let complete = |cx: &mut gpui_kit::HeadlessAppContext| {
            cx.update(|app| {
                view.update(app, |v, cx| {
                    let completion = v.history_part_fixture_pending.take().unwrap();
                    v.finish_history_part(
                        completion.pin,
                        completion.transfer,
                        completion.result,
                        cx,
                    );
                })
            });
            cx.run_until_parked();
        };
        set_path(&mut cx, &stale);
        if kind == SourceKind::File {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                crate::reveal_inspector_section(w, button.clone(), app);
                w.click(button.clone(), app);
                let d = view.read(app).history_part_review.as_ref().unwrap();
                *stale_review.borrow_mut() = Some((d.handle, d.id));
                w.render_frame(app);
                w.click(kind.cancel_element(), app);
                assert!(view.read(app).history_part_review.is_none());
            })
            .unwrap();
            cx.advance_clock(Duration::from_secs(1));
            cx.run_until_parked();
        }
        confirm(&mut cx);
        assert!(!stale.exists());
        set_path(&mut cx, &output);
        set_path(&mut cx, &stale);
        complete(&mut cx);
        assert!(!stale.exists() && !output.exists());
        assert_eq!(std::fs::read(&workspace).unwrap(), baseline);
        set_path(&mut cx, &output);
        if kind == SourceKind::File {
            // Same path and same local message, but different credential
            // generation while the exact synthetic worker is held.
            confirm(&mut cx);
            cx.update_window(window, |_, w, app| {
                view.update(app, |v, cx| {
                    v.credentials
                        .set(id, "replacement-synthetic-no-provider".into())
                        .unwrap();
                    v.invalidate_history_part_scope(w, cx);
                    cx.notify();
                })
            })
            .unwrap();
            complete(&mut cx);
            assert!(!output.exists());
        }
        confirm(&mut cx);
        complete(&mut cx);
        assert_eq!(
            std::fs::read(&output).unwrap(),
            b"exact local fixture bytes"
        );
        assert_eq!(std::fs::read(&workspace).unwrap(), baseline);
        cx.update(|app| {
            let v = view.read(app);
            assert!(v.history_part_worker.is_none() && !v.busy.contains_key(&id));
        });
    }
}

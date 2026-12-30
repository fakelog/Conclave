//! Explicit ephemeral history attachment viewer. Shared presentation with
//! separate exact public-group and direct part-only typed source witnesses.
//! Reuses exact Save source/idle/lease gates without a path or picker.
use super::*;
use crate::saved_document::{PictureClipboardPin, PictureCopyOwner};
use conclave::{
    dot::{DirectHistoryPartPreview, GroupHistoryPreview},
    download_preview::SavedPreview,
};
use gpui_kit::component::ActiveTheme as _;

enum HistoryPreview {
    Group(GroupHistoryPreview),
    Direct(DirectHistoryPartPreview),
}

enum Phase {
    Review(Plan),
    Loading,
    Ready {
        plan: Plan,
        snapshot: SavedPreview,
        image: Option<Arc<Image>>,
        actual: bool,
        copy_requested: bool,
    },
    Unavailable {
        plan: Plan,
        detail: String,
    },
}
pub(crate) struct GroupPreviewDialog {
    id: Id,
    handle: DialogId,
    scope: PartScope,
    direct_focus: Option<FocusHandle>,
    picture_owner: Option<PictureCopyOwner>,
    phase: Phase,
}
struct HistoryPictureAction {
    handle: DialogId,
    id: Id,
    owner: Id,
    picture: PictureClipboardPin,
}
#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
pub(crate) struct GroupPreviewTestCompletion {
    worker: WorkerRoutePin,
    id: Id,
    scope: PartScope,
    plan: Plan,
    result: HistoryPartDownloadResult<HistoryPreview>,
}

impl Phase {
    fn plan(&self) -> Option<&Plan> {
        match self {
            Self::Review(plan) | Self::Ready { plan, .. } | Self::Unavailable { plan, .. } => {
                Some(plan)
            }
            Self::Loading => None,
        }
    }
}
impl Plan {
    fn preview_current(
        &self,
        scope: &PartScope,
        state: &Snapshot,
        credentials: &Credentials,
    ) -> bool {
        if scope.group().is_some() {
            return self.current(state, credentials);
        }
        matches!(self, Self::Part(p) if p.direct_preview_current(state, credentials))
    }
    fn sanitize_history_preview(
        &self,
        scope: &PartScope,
        downloaded: Downloaded,
    ) -> conclave::Result<HistoryPreview> {
        match (scope.group().is_some(), self, downloaded) {
            (true, Self::File(p), Downloaded::File(d)) => {
                d.sanitize_group_preview(p).map(HistoryPreview::Group)
            }
            (true, Self::Part(p), Downloaded::Part(d)) => {
                d.sanitize_group_preview(p).map(HistoryPreview::Group)
            }
            (false, Self::Part(p), Downloaded::Part(d)) => {
                d.sanitize_direct_preview(p).map(HistoryPreview::Direct)
            }
            _ => Err(Error::Conflict),
        }
    }
    fn current_history_preview(
        &self,
        scope: &PartScope,
        preview: HistoryPreview,
        state: &Snapshot,
        credentials: &Credentials,
    ) -> conclave::Result<Option<SavedPreview>> {
        match (scope.group().is_some(), self, preview) {
            (true, Self::File(p), HistoryPreview::Group(d)) => {
                d.into_current_file(p, state, credentials)
            }
            (true, Self::Part(p), HistoryPreview::Group(d)) => {
                d.into_current_part(p, state, credentials)
            }
            (false, Self::Part(p), HistoryPreview::Direct(d)) => {
                d.into_current(p, state, credentials)
            }
            _ => Err(Error::Conflict),
        }
    }
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    fn fixture_history_preview(
        &self,
        scope: &PartScope,
        bytes: Vec<u8>,
    ) -> HistoryPartDownloadResult<HistoryPreview> {
        match (scope.group().is_some(), self) {
            (true, Self::File(p)) => {
                conclave::dot::group_history_file_preview_for_desktop_fixture(p, bytes)
                    .map(HistoryPreview::Group)
            }
            (true, Self::Part(p)) => {
                conclave::dot::group_history_part_preview_for_desktop_fixture(p, bytes)
                    .map(HistoryPreview::Group)
            }
            (false, Self::Part(p)) => {
                conclave::dot::direct_history_part_preview_for_desktop_fixture(p, bytes)
                    .map(HistoryPreview::Direct)
            }
            _ => Err(Error::Conflict),
        }
        .map_err(HistoryPartDownloadError::from)
    }
}

impl View {
    pub(crate) fn group_attachment_preview_button(
        &self,
        group: Id,
        message: &Message,
        attachment: &RemoteAttachment,
        index: Option<super::group_transcript_rows::GroupAttachmentIndex<'_>>,
        actions: &super::group_transcript_rows::GroupRowActions,
    ) -> Option<Button> {
        // Reuse exact indexed public projection identity; never offer a
        // preview for a retained personal/canonical source row.
        if message.role != Role::Assistant || message.delivery != Delivery::Accepted {
            return None;
        }
        let kind = if attachment.file_id.is_some() {
            SourceKind::File
        } else {
            SourceKind::Part
        };
        let identity = kind
            .identity(attachment)
            .filter(|s| conclave::dot::valid_id(s))?;
        let painted = index.and_then(|index| {
            self.group_history_part_scope_indexed(group, message.id, kind, attachment, Some(index))
        })?;
        let watch = self.group_save_watch_pin(group);
        let armed = matches!(watch, Some(GroupSaveWatch::Armed(_)));
        let enabled = self.group_preview_dialog.is_none()
            && self.history_part_review.is_none()
            && watch.is_some()
            && self.history_part_scope_idle(&painted);
        Some(Button::new(SharedString::from(format!("group-attachment-preview-{}-{identity}",message.id))).small().outline()
            .label(if armed {"Preview… (pauses observation)"} else {"Preview…"})
            .accessibility_label(format!("Preview public group attachment {}{}",attachment.name.as_deref().unwrap_or("attachment"),if armed{" and pause observation"}else{""}))
            .tooltip("Review and fetch this exact public attachment for a text or image preview in memory. No file saved. Current reads must finish first.")
            .disabled(!enabled)
            .on_click(actions.listener(move |v,_,w,cx|if let Some(watch)=watch{v.open_group_preview(&painted,watch,w,cx)})))
    }

    fn direct_part_preview_scope_current(&self, scope: &PartScope, cx: &App) -> bool {
        matches!(&scope.origin, PartOrigin::DirectRow(_))
            && scope.kind == SourceKind::Part
            && scope.attachment.file_id.is_none()
            && self.direct_attachment_preview_local_ready(cx)
            && self.history_part_scope_current(scope, cx)
    }
    fn group_preview_current(&self, dialog: &GroupPreviewDialog, cx: &App) -> bool {
        let scope = &dialog.scope;
        let current = if scope.group().is_some() {
            self.history_part_scope_current(scope, cx)
        } else {
            self.direct_part_preview_scope_current(scope, cx)
        };
        current
            && dialog
                .phase
                .plan()
                .is_none_or(|plan| plan.preview_current(scope, &self.data, &self.credentials))
    }
    pub(crate) fn open_direct_part_preview(
        &mut self,
        pin: &crate::direct_copy::DirectAttachmentPin,
        attachment: &RemoteAttachment,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if attachment.file_id.is_some() || !self.direct_attachment_button_enabled(pin.account_id())
        {
            return;
        }
        let Some(scope) = self.direct_history_row_scope(pin, attachment, cx) else {
            return;
        };
        self.open_history_preview(&scope, None, w, cx);
    }
    fn open_group_preview(
        &mut self,
        scope: &PartScope,
        watch: GroupSaveWatch,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_history_preview(scope, Some(watch), w, cx);
    }
    fn open_history_preview(
        &mut self,
        scope: &PartScope,
        watch: Option<GroupSaveWatch>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = match (scope.group(), watch) {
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
            (None, None) => {
                self.direct_part_preview_scope_current(scope, cx)
                    && self.direct_attachment_button_enabled(scope.account.id)
            }
            _ => false,
        };
        if self.group_preview_dialog.is_some()
            || self.history_part_review.is_some()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || !self.history_part_scope_idle(scope)
            || !current
        {
            return;
        }
        let Ok(plan) = Plan::prepare(scope, &self.data, &self.credentials) else {
            self.status = if scope.group().is_some() {
                "The public attachment is no longer eligible. Nothing fetched."
            } else {
                "The attachment is no longer eligible. Nothing fetched."
            }
            .into();
            cx.notify();
            return;
        };
        if plan.account() != &scope.account
            || plan.attachment() != &scope.attachment
            || plan.message_id() != scope.remote
            || plan.kind() != scope.kind
        {
            return;
        }
        if matches!(watch, Some(GroupSaveWatch::Armed(_))) {
            self.set_group_watch(None);
        }
        if !self.history_part_scope_current(scope, cx)
            || !plan.preview_current(scope, &self.data, &self.credentials)
        {
            cx.notify();
            return;
        }
        let id = Id::new_v4();
        let weak = cx.weak_entity();
        let opening = std::rc::Rc::new(std::cell::Cell::new(None));
        let dialog_id = opening.clone();
        let prior_focus = w.focused(cx);
        let handle=w.open_dialog(cx,move|dialog,window,app|{
            let Some(handle)=dialog_id.get()else{return dialog;};
            let Some(entity)=weak.upgrade()else{return dialog;};
            let v=entity.read(app);
            let Some(open)=v.group_preview_dialog.as_ref().filter(|d|d.id==id&&d.handle==handle)else{return dialog;};
            let current=v.group_preview_current(open,app);
            let group_preview=open.scope.group().is_some();
            let eid=|suffix:&str|SharedString::from(format!("{}-{suffix}",if group_preview{"group-public-preview"}else{"direct-part-preview"}));
            let mut body=v_flex().id(eid("dialog")).gap_3().min_w_0().test_support();
            let cancel=weak.clone();let closed=weak.clone();let confirm=weak.clone();
            let mut footer=h_flex().gap_2().justify_end().child(Button::new(eid("close")).label(if matches!(open.phase,Phase::Review(_)|Phase::Loading){"Cancel"}else{"Close"})
                .on_click(move|_,w,app|{let _=cancel.update(app,|v,cx|v.close_group_preview(handle,id,w,cx));}));
            if !current {
                body=body.child(div().text_sm().child(if group_preview{"Group or attachment changed. Preview not displayed."}else{"Attachment scope changed. Preview not displayed."}));
            } else {
                let group=open.scope.group().and_then(|g|v.data.rooms.iter().find(|r|r.id==g.pin.group())).map(|r|r.name.as_str()).unwrap_or("Group");
                body=body.child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(open.scope.attachment.name.clone().unwrap_or_else(||"Unnamed attachment".into())))
                    .child(div().text_xs().text_color(app.theme().muted_foreground).child(if group_preview{format!("{group} • {} • public contribution only",open.scope.account.name)}else{format!("Direct conversation • {}",open.scope.account.name)}));
                match &open.phase {
                    Phase::Review(plan)=>{
                        body=body.child(div().text_xs().child(format!("Workspace: {} • Profile: {} • Room: {}",open.scope.account.dot_account_id.as_deref().unwrap_or("Credential default"),open.scope.account.remote_profile.as_deref().unwrap_or(""),open.scope.account.remote_room.as_deref().unwrap_or(""))))
                            .child(div().text_xs().child(format!("Message: {} • {}: {}",plan.message_id(),if plan.kind()==SourceKind::Part{"Attachment part"}else{"Existing file ID"},plan.identity())))
                            .child(div().text_sm().child(if group_preview{"Fetch the exact attachment from the latest verified room history (up to 32 messages). Only safe text or images can be displayed in memory. No file saved, no fallback, no private conversation shown. Group observation stays stopped until restarted explicitly."}else{"Fetch the exact attachment part from the latest verified room history (up to 32 messages). Only safe text or images can be displayed in memory. No file saved, no alternate lookup, no fallback or automatic retry."}));
                        footer=footer.child(Button::new(eid("confirm")).primary().label("Fetch preview only").disabled(!v.history_part_scope_idle(&open.scope)||(!group_preview&&!v.direct_attachment_button_enabled(open.scope.account.id)))
                            .on_click(move|_,w,app|{let _=confirm.update(app,|v,cx|v.confirm_group_preview(handle,id,w,cx));}));
                    }
                    Phase::Loading=>{body=body.child(div().id(eid("loading")).text_sm().child("Fetching and checking this exact attachment…").test_support());}
                    Phase::Unavailable{detail,..}=>{body=body.child(div().id(eid("unavailable")).text_sm().child(detail.clone()).test_support());}
                    Phase::Ready{snapshot,image,actual,copy_requested,..}=>{
                        body=body.child(div().text_xs().text_color(app.theme().muted_foreground).child(format!("In-memory snapshot · SHA-256 {} · No file saved",snapshot.sha256())));
                        match (snapshot,image) {
                            (SavedPreview::Text(text),_)=>{
                                let text=text.text().to_owned();
                                body=body.child(div().id(eid("text-scroll")).max_h(window.viewport_size().height*0.52).min_h_0().min_w_0().overflow_y_scroll()
                                    .child(div().id(eid("text")).w_full().text_sm().font_family("monospace").child(text.clone().test_text(text)).test_support()).test_support());
                                let copy=weak.clone();let sha=snapshot.sha256().to_owned();
                                footer=footer.child(Button::new(eid("copy")).label(if *copy_requested{"Copy requested"}else{"Copy text"})
                                    .on_click(move|_,w,app|{let _=copy.update(app,|v,cx|v.copy_group_preview(handle,id,&sha,w,cx));}));
                            }
                            (SavedPreview::Image(snapshot),Some(image))=>{
                                if let Some(owner)=open.picture_owner.as_ref(){
                                    let pin=HistoryPictureAction{handle,id,owner:owner.nonce(),picture:PictureClipboardPin::new(snapshot,image)};
                                    let copy=weak.clone();
                                    footer=footer.child(Button::new(eid("copy-picture")).label(if *copy_requested{"Copy requested"}else{"Copy picture"})
                                        .tooltip("Copy the normalized image as PNG; no original file or path")
                                        .on_click(move|_,w,app|{let _=copy.update(app,|v,cx|v.copy_history_picture(&pin,w,cx));}));
                                }
                                let (width,height)=snapshot.dimensions();
                                let image=if *actual{img(image.clone()).w(px(width as f32)).h(px(height as f32)).flex_shrink_0().object_fit(ObjectFit::Contain).into_any_element()}
                                    else{img(image.clone()).w_full().h(window.viewport_size().height*0.48).object_fit(ObjectFit::Contain).into_any_element()};
                                body=body.child(div().text_xs().child(format!("{width} × {height} • {}",snapshot.mime_type())))
                                    .child(div().id(eid("image")).w_full().h(window.viewport_size().height*0.5).overflow_scroll().child(image).test_support());
                                let zoom=weak.clone(); let actual=!*actual;let sha=snapshot.sha256().to_owned();
                                footer=footer.child(Button::new(eid("zoom")).label(if actual{"Actual size"}else{"Fit"})
                                    .on_click(move|_,w,app|{let _=zoom.update(app,|v,cx|v.zoom_group_preview(handle,id,&sha,actual,w,cx));}));
                            }
                            _=>{}
                        }
                    }
                }
            }
            dialog.title(if group_preview{"Public group attachment preview"}else{"Direct attachment part preview"}).width((window.viewport_size().width-px(48.)).clamp(px(300.),px(780.))).overlay_closable(false)
                .child(body).footer(footer)
                .on_close(move|_,_,app|{let _=closed.update(app,|v,cx|v.drop_group_preview(handle,id,cx));})
        });
        opening.set(Some(handle));
        // Native dialog shell focus is captured only for the new Direct path.
        // A replaced/nested shell may not launch the old review or copy it.
        let focused = w.focused(cx).filter(|f| prior_focus.as_ref() != Some(f));
        let direct_focus = if scope.group().is_none() {
            let Some(focus) = focused.clone() else {
                w.close_dialog_by_id(handle, cx);
                return;
            };
            Some(focus)
        } else {
            None
        };
        let picture_owner = focused.map(|focus| PictureCopyOwner::capture(self, focus));
        self.group_preview_dialog = Some(GroupPreviewDialog {
            id,
            handle,
            scope: scope.clone(),
            direct_focus,
            picture_owner,
            phase: Phase::Review(plan),
        });
        cx.notify();
    }
    fn group_preview_pinned(
        &self,
        handle: DialogId,
        id: Id,
        sha: &str,
        w: &Window,
        cx: &App,
    ) -> bool {
        self.group_preview_dialog.as_ref().is_some_and(|d| {
            d.handle == handle
                && d.id == id
                && d.direct_focus
                    .as_ref()
                    .is_none_or(|f| f.contains_focused(w, cx))
                && self.group_preview_current(d, cx)
                && matches!(&d.phase,Phase::Ready{snapshot,..} if snapshot.sha256()==sha)
        })
    }
    fn copy_history_picture(
        &mut self,
        pin: &HistoryPictureAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(open) = self
            .group_preview_dialog
            .as_ref()
            .filter(|d| d.handle == pin.handle && d.id == pin.id)
        else {
            return false;
        };
        if !self.group_preview_current(open, cx)
            || !open
                .picture_owner
                .as_ref()
                .is_some_and(|owner| owner.current(self, pin.owner, w, cx))
        {
            return false;
        }
        let Phase::Ready {
            snapshot: SavedPreview::Image(snapshot),
            image: Some(image),
            ..
        } = &open.phase
        else {
            return false;
        };
        let Some(item) = pin.picture.clipboard(snapshot, image) else {
            return false;
        };
        cx.write_to_clipboard(item);
        if let Some(open) = self.group_preview_dialog.as_mut()
            && let Phase::Ready { copy_requested, .. } = &mut open.phase
        {
            *copy_requested = true;
        }
        cx.notify();
        true
    }
    fn copy_group_preview(
        &mut self,
        handle: DialogId,
        id: Id,
        sha: &str,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        if !self.group_preview_pinned(handle, id, sha, w, cx) {
            return;
        }
        let Some(GroupPreviewDialog {
            phase:
                Phase::Ready {
                    snapshot: SavedPreview::Text(text),
                    copy_requested,
                    ..
                },
            ..
        }) = self.group_preview_dialog.as_mut()
        else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text.text().to_owned()));
        *copy_requested = true;
        cx.notify();
    }
    fn zoom_group_preview(
        &mut self,
        handle: DialogId,
        id: Id,
        sha: &str,
        actual: bool,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        if !self.group_preview_pinned(handle, id, sha, w, cx) {
            return;
        }
        if let Some(GroupPreviewDialog {
            phase:
                Phase::Ready {
                    snapshot: SavedPreview::Image(_),
                    actual: old,
                    ..
                },
            ..
        }) = self.group_preview_dialog.as_mut()
        {
            *old = actual;
            cx.notify();
        }
    }
    fn drop_group_preview(&mut self, handle: DialogId, id: Id, cx: &mut Context<Self>) {
        if self
            .group_preview_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle && d.id == id)
        {
            self.group_preview_dialog = None;
            if let Some(worker) = self
                .history_part_worker
                .as_ref()
                .filter(|worker| worker.id == id)
            {
                worker.cancel.store(true, Ordering::Release);
            }
            cx.notify();
        }
    }
    fn close_group_preview(
        &mut self,
        handle: DialogId,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .group_preview_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle && d.id == id)
        {
            self.drop_group_preview(handle, id, cx);
            w.close_dialog_by_id(handle, cx);
        }
    }
    pub(super) fn cancel_group_preview(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some((handle, id)) = self.group_preview_dialog.as_ref().map(|d| (d.handle, d.id)) {
            self.close_group_preview(handle, id, w, cx);
        }
    }
    pub(super) fn invalidate_group_preview(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .group_preview_dialog
            .as_ref()
            .is_some_and(|d| !self.group_preview_current(d, cx))
        {
            self.cancel_group_preview(w, cx);
        }
    }
    fn confirm_group_preview(
        &mut self,
        handle: DialogId,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = self.group_preview_dialog.as_ref().filter(|d| {
            d.handle == handle
                && d.id == id
                && matches!(d.phase, Phase::Review(_))
                && d.direct_focus
                    .as_ref()
                    .is_none_or(|focus| focus.contains_focused(w, cx))
                && self.group_preview_current(d, cx)
                && self.history_part_scope_idle(&d.scope)
                && (d.scope.group().is_some()
                    || self.direct_attachment_button_enabled(d.scope.account.id))
        }) else {
            return;
        };
        if !w.has_active_dialog(cx) || w.has_active_sheet(cx) {
            return;
        }
        let scope = d.scope.clone();
        let gid = scope.group().map(|g| g.pin.group());
        let aid = scope.account.id;
        if gid == Some(aid) {
            return;
        }
        let Ok(worker) = WorkerRoutePin::capture(
            &self.data,
            &self.credentials,
            aid,
            gid.map_or(RouteUse::Direct, RouteUse::Group),
        ) else {
            return;
        };
        let Ok(Some(secret)) = worker.credential(&self.data, &self.credentials) else {
            return;
        };
        let Phase::Review(plan) = std::mem::replace(
            &mut self.group_preview_dialog.as_mut().unwrap().phase,
            Phase::Loading,
        ) else {
            unreachable!()
        };
        let cancel = worker.cancellation();
        self.busy.insert(aid, cancel.clone());
        if let Some(gid) = gid {
            self.busy.insert(gid, cancel.clone());
        }
        self.history_part_worker = Some(PartWorker {
            id,
            scope: scope.clone(),
            cancel,
        });
        cx.notify();
        #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
        if let Some(bytes) = self.history_part_fixture_transport.as_ref() {
            let result = plan.fixture_history_preview(&scope, bytes.clone());
            self.group_preview_fixture_pending = Some(GroupPreviewTestCompletion {
                worker,
                id,
                scope,
                plan,
                result,
            });
            return;
        }
        let task = cx.background_executor().spawn(async move {
            let result = worker
                .adapter()
                .map_err(HistoryPartDownloadError::from)
                .and_then(|adapter| {
                    plan.fetch(
                        &adapter,
                        worker.account(),
                        secret.as_str(),
                        &worker.cancellation(),
                    )
                })
                .and_then(|download| {
                    plan.sanitize_history_preview(&scope, download)
                        .map_err(HistoryPartDownloadError::from)
                });
            (worker, id, scope, plan, result)
        });
        cx.spawn(async move |weak, cx| {
            let (worker, id, scope, plan, result) = task.await;
            let _ = weak.update(cx, |v, cx| {
                v.finish_group_preview(worker, id, scope, plan, result, cx)
            });
        })
        .detach();
    }
    fn finish_group_preview(
        &mut self,
        worker: WorkerRoutePin,
        id: Id,
        scope: PartScope,
        plan: Plan,
        result: HistoryPartDownloadResult<HistoryPreview>,
        cx: &mut Context<Self>,
    ) {
        let aid = scope.account.id;
        let gid = scope.group().map(|g| g.pin.group());
        let same = self.history_part_worker.as_ref().is_some_and(|pending| {
            pending.id == id && pending.scope == scope && worker.owns_lease(Some(&pending.cancel))
        });
        let owns = worker.owns_lease(self.busy.get(&aid));
        let owns_group = gid.is_none_or(|gid| worker.owns_lease(self.busy.get(&gid)));
        let current = same
            && owns
            && owns_group
            && worker
                .require_current_callback(&self.data, &self.credentials, self.busy.get(&aid))
                .is_ok()
            && self.group_preview_dialog.as_ref().is_some_and(|d| {
                d.id == id
                    && d.scope == scope
                    && matches!(d.phase, Phase::Loading)
                    && self.group_preview_current(d, cx)
            })
            && plan.preview_current(&scope, &self.data, &self.credentials);
        let challenge = if current && gid.is_none_or(|gid| gid != aid) {
            if let Err(HistoryPartDownloadError::Other(error @ Error::DotChallenge)) = &result {
                // The exact loading modal is the current output context.
                // Do not overwrite the unrelated underlying screen status.
                let prior_status = self.status.clone();
                let status = self.file_read_challenge_status(&worker, error);
                self.status = prior_status;
                status
            } else {
                None
            }
        } else {
            None
        };
        if owns {
            self.busy.remove(&aid);
        }
        if let Some(gid) = gid.filter(|_| owns_group) {
            self.busy.remove(&gid);
        }
        if same {
            self.history_part_worker = None;
        }
        if let Some(detail) = challenge {
            self.group_preview_dialog.as_mut().unwrap().phase = Phase::Unavailable { plan, detail };
            cx.notify();
            return;
        }
        if !current {
            // Leave an exact cancelled modal empty; never alter a newer one.
            if let Some(d) = self
                .group_preview_dialog
                .as_mut()
                .filter(|d| d.id == id && matches!(d.phase, Phase::Loading))
            {
                d.phase = Phase::Unavailable {
                    plan,
                    detail: "Preview cancelled or source changed. Nothing displayed or saved."
                        .into(),
                };
            }
            cx.notify();
            return;
        }
        let result = result.and_then(|preview| {
            plan.current_history_preview(&scope, preview, &self.data, &self.credentials)
                .map_err(HistoryPartDownloadError::from)
        });
        let phase = match result {
            Ok(Some(snapshot))
                if snapshot.path().is_none()
                    && matches!(&snapshot, SavedPreview::Text(_) | SavedPreview::Image(_)) =>
            {
                let image = if let SavedPreview::Image(image) = &snapshot {
                    Some(Arc::new(Image::from_bytes(
                        ImageFormat::Png,
                        image.png().to_vec(),
                    )))
                } else {
                    None
                };
                Phase::Ready {
                    plan,
                    snapshot,
                    image,
                    actual: false,
                    copy_requested: false,
                }
            }
            other => {
                let detail=match other{
                    Err(HistoryPartDownloadError::LatestPageMiss)=>"Message not verified in the latest page (up to 32 messages). Loading older local history does not expand this proof.".into(),
                    Err(HistoryPartDownloadError::MissingUrl)=>"The exact attachment has no current permitted download URL.".into(),
                    Err(HistoryPartDownloadError::Other(e))=>format!("Preview unavailable: {e}."),
                    Ok(_)=>"No supported safe text or image preview for this attachment.".into(),
                };
                Phase::Unavailable {
                    plan,
                    detail: format!("{detail} No fallback or file saved."),
                }
            }
        };
        self.group_preview_dialog.as_mut().unwrap().phase = phase;
        cx.notify();
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc, time::Duration};
    #[::core::prelude::v1::test]
    fn native_group_public_attachment_preview_exact_no_path_and_late_cancel() {
        std::thread::Builder::new()
            .name("group-public-preview".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                let dispatcher = gpui_kit::TestDispatcher::new(0);
                let mut cx =
                    gpui_kit::TestAppContext::build(dispatcher, Some("group-public-preview"));
                exercise(&mut cx, false);
                cx.run_until_parked();
                cx.quit();
                cx.run_until_parked();
            })
            .unwrap()
            .join()
            .unwrap();
    }
    #[::core::prelude::v1::test]
    fn native_virtual_group_public_attachment_preview_exact_no_path_and_late_cancel() {
        std::thread::Builder::new()
            .name("virtual-group-public-preview".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                let dispatcher = gpui_kit::TestDispatcher::new(0);
                let mut cx = gpui_kit::TestAppContext::build(
                    dispatcher,
                    Some("virtual-group-public-preview"),
                );
                exercise(&mut cx, true);
                cx.run_until_parked();
                cx.quit();
                cx.run_until_parked();
            })
            .unwrap()
            .join()
            .unwrap();
    }
    #[::core::prelude::v1::test]
    fn native_direct_part_preview_short_virtual_and_late_cancel() {
        for long in [false, true] {
            std::thread::Builder::new()
                .stack_size(64 * 1024 * 1024)
                .spawn(move || {
                    let mut cx = gpui_kit::TestAppContext::build(
                        gpui_kit::TestDispatcher::new(0),
                        Some("direct-part-preview"),
                    );
                    exercise_direct_part(&mut cx, long);
                    cx.run_until_parked();
                    cx.quit();
                    cx.run_until_parked();
                })
                .unwrap()
                .join()
                .unwrap();
        }
    }
    fn picture_action(v: &View) -> HistoryPictureAction {
        let d = v.group_preview_dialog.as_ref().unwrap();
        let Phase::Ready {
            snapshot: SavedPreview::Image(snapshot),
            image: Some(image),
            ..
        } = &d.phase
        else {
            panic!("ready image")
        };
        HistoryPictureAction {
            handle: d.handle,
            id: d.id,
            owner: d.picture_owner.as_ref().unwrap().nonce(),
            picture: PictureClipboardPin::new(snapshot, image),
        }
    }
    fn assert_picture(app: &App, expected: &[u8]) {
        let item = app.read_from_clipboard().expect("mock PNG");
        let [ClipboardEntry::Image(i)] = item.entries.as_slice() else {
            panic!("one PNG entry")
        };
        assert_eq!(i.format(), ImageFormat::Png);
        assert_eq!(i.bytes(), expected);
        assert_eq!(
            image::load_from_memory(i.bytes())
                .unwrap()
                .to_rgba8()
                .get_pixel(0, 0)
                .0,
            [20, 60, 100, 128]
        );
        assert!(item.text().is_none());
    }
    fn exercise_picture_copy(
        cx: &mut gpui_kit::TestAppContext,
        window: AnyWindowHandle,
        view: &Entity<View>,
        id: &'static str,
    ) -> HistoryPictureAction {
        let (action, expected) = cx
            .update_window(window, |_, w, app| {
                w.render_frame(app);
                let v = view.read(app);
                let action = picture_action(v);
                let Phase::Ready {
                    snapshot: SavedPreview::Image(snapshot),
                    ..
                } = &v.group_preview_dialog.as_ref().unwrap().phase
                else {
                    panic!("ready image")
                };
                let expected = snapshot.png().to_vec();
                assert!(!w.is_window_active());
                app.write_to_clipboard(ClipboardItem::new_string("inactive sentinel".into()));
                view.update(app, |v, cx| {
                    assert!(!v.copy_history_picture(&action, w, cx))
                });
                assert_eq!(
                    app.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                    Some("inactive sentinel")
                );
                w.activate_window();
                (action, expected)
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            assert!(w.is_window_active());
            assert!(w.find(id).visible());
            w.click(id, app);
            w.render_frame(app);
            assert_picture(app, &expected);
            let cover = w.open_dialog(app, |d, _, _| d.title("Synthetic Copy picture cover"));
            w.render_frame(app);
            app.write_to_clipboard(ClipboardItem::new_string("covered sentinel".into()));
            view.update(app, |v, cx| {
                assert!(!v.copy_history_picture(&action, w, cx))
            });
            assert_eq!(
                app.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                Some("covered sentinel")
            );
            w.close_dialog_by_id(cover, app);
        })
        .unwrap();
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            let previous = view.update(app, |v, cx| {
                let Phase::Ready {
                    image: Some(image), ..
                } = &mut v.group_preview_dialog.as_mut().unwrap().phase
                else {
                    panic!("ready image")
                };
                let replacement =
                    Arc::new(Image::from_bytes(ImageFormat::Png, image.bytes().to_vec()));
                let previous = std::mem::replace(image, replacement);
                cx.notify();
                previous
            });
            assert_eq!(previous.bytes(), expected);
            view.update(app, |v, cx| {
                assert!(!v.copy_history_picture(&action, w, cx))
            });
            assert_eq!(
                app.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                Some("covered sentinel")
            );
            w.render_frame(app);
            w.click(id, app);
            assert_picture(app, &expected);
            drop(previous);
            picture_action(view.read(app))
        })
        .unwrap()
    }
    fn exercise_direct_part(cx: &mut gpui_kit::TestAppContext, long: bool) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut account = Account::new(
            "Direct attachment author",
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
        let aid = account.id;
        data.add_account(account).unwrap();
        let mut row = Message::new(
            Role::Assistant,
            "Exact direct attachment".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        row.remote_id = Some("fixture-direct-part-message".into());
        row.dot_attachments.push(RemoteAttachment {
            attachment_id: Some("fixture-text-part".into()),
            file_id: None,
            name: Some("exact.txt".into()),
            mime_type: Some("text/plain".into()),
        });
        row.dot_attachments.push(RemoteAttachment {
            attachment_id: Some("fixture-image-part".into()),
            file_id: None,
            name: Some("safe.png".into()),
            mime_type: Some("image/png".into()),
        });
        let local = data.append(aid, row).unwrap();
        if long {
            for i in 0..super::super::virtual_direct::VIRTUAL_THRESHOLD {
                data.append(
                    aid,
                    Message::new(
                        Role::Assistant,
                        format!("Synthetic filler {i}"),
                        None,
                        Delivery::Accepted,
                    )
                    .unwrap(),
                )
                .unwrap();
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
                        size: if long {
                            size(px(1024.), px(768.))
                        } else {
                            size(px(1440.), px(900.))
                        },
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
        let text_button = SharedString::from(format!(
            "direct-attachment-preview-{local}-fixture-text-part"
        ));
        let image_button = SharedString::from(format!(
            "direct-attachment-preview-{local}-fixture-image-part"
        ));
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                // Hard synthetic transport BEFORE any credentials.
                v.history_part_fixture_transport = Some(b"Direct exact part fixture".to_vec());
                v.navigate(Selection::Account(aid), w, cx);
                v.credentials
                    .set(aid, "synthetic-direct-preview".into())
                    .unwrap();
                v.dot_pane = DotPane::Chat;
                v.inspector = false;
                let row = &v.data.messages(aid)[0];
                let pin = v
                    .direct_copy_action(aid, cx)
                    .unwrap()
                    .attachment_pin(row)
                    .unwrap();
                let attachment = row.dot_attachments[0].clone();
                let mut wrong = attachment.clone();
                wrong.file_id = Some("invented-file".into());
                v.open_direct_part_preview(&pin, &wrong, w, cx);
                assert!(v.group_preview_dialog.is_none());
                v.credentials
                    .set(aid, "synthetic-direct-rekey".into())
                    .unwrap();
                v.open_direct_part_preview(&pin, &attachment, w, cx);
                assert!(v.group_preview_dialog.is_none() && v.busy.is_empty());
                v.composer
                    .update(cx, |input, cx| input.set_value("Unsent caption", w, cx));
                cx.notify();
            });
        })
        .unwrap();
        cx.run_until_parked();
        let open = |cx: &mut gpui_kit::TestAppContext, button: &SharedString| {
            cx.update_window(window, |_, w, app| {
                w.set_view_retention(false);
                w.render_frame(app);
                assert_eq!(view.read(app).virtual_direct.is_some(), long);
                assert!(w.find(button.clone()).visible());
                assert_ne!(w.find(button.clone()).disabled(), Some(true));
                w.click(button.clone(), app);
                let v = view.read(app);
                assert!(matches!(
                    v.group_preview_dialog.as_ref().map(|d| &d.phase),
                    Some(Phase::Review(Plan::Part(_)))
                ));
                assert!(
                    v.selection == Selection::Account(aid)
                        && v.dot_pane == DotPane::Chat
                        && !v.inspector
                        && v.busy.is_empty()
                );
                assert!(v.group_preview_fixture_pending.is_none());
            })
            .unwrap();
            cx.run_until_parked();
        };
        let confirm = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                assert!(w.find("direct-part-preview-dialog").visible());
                w.click("direct-part-preview-confirm", app);
                let v = view.read(app);
                assert!(matches!(
                    v.group_preview_dialog.as_ref().map(|d| &d.phase),
                    Some(Phase::Loading)
                ));
                assert!(
                    v.group_preview_fixture_pending.is_some()
                        && v.busy.len() == 1
                        && v.busy.contains_key(&aid)
                );
            })
            .unwrap();
            cx.run_until_parked();
        };
        let complete = |cx: &mut gpui_kit::TestAppContext| {
            cx.update(|app| {
                view.update(app, |v, cx| {
                    let c = v.group_preview_fixture_pending.take().unwrap();
                    v.finish_group_preview(c.worker, c.id, c.scope, c.plan, c.result, cx);
                    assert!(v.history_part_worker.is_none() && v.busy.is_empty());
                })
            });
            cx.run_until_parked();
        };
        let close = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                w.click("direct-part-preview-close", app);
                assert!(view.read(app).group_preview_dialog.is_none());
            })
            .unwrap();
            cx.executor().advance_clock(Duration::from_secs(1));
            cx.run_until_parked();
        };
        open(cx, &text_button);
        close(cx); // cancel review before worker admission
        cx.update(|app| assert!(view.read(app).group_preview_fixture_pending.is_none()));
        open(cx, &text_button);
        confirm(cx);
        complete(cx);
        cx.update_window(window,|_,w,app|{
            w.render_frame(app);
            assert!(w.find("direct-part-preview-text").visible());
            let v=view.read(app);
            assert!(matches!(&v.group_preview_dialog.as_ref().unwrap().phase,Phase::Ready{snapshot:SavedPreview::Text(t),..} if t.path().is_none()&&t.text()=="Direct exact part fixture"));
            assert!(v.dot_saved_preview.is_none() && v.saved_document.is_none());
            assert_eq!(v.composer.read(app).value().as_ref(),"Unsent caption");
        }).unwrap();
        close(cx);
        use image::ImageEncoder as _;
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&[20, 60, 100, 128], 1, 1, image::ExtendedColorType::Rgba8)
            .unwrap();
        cx.update(|app| {
            view.update(app, |v, cx| {
                v.history_part_fixture_transport = Some(png);
                cx.notify();
            })
        });
        open(cx, &image_button);
        confirm(cx);
        complete(cx);
        cx.update_window(window,|_,w,app|{
            w.render_frame(app);
            assert!(w.find("direct-part-preview-image").visible());
            assert!(matches!(&view.read(app).group_preview_dialog.as_ref().unwrap().phase,Phase::Ready{snapshot:SavedPreview::Image(i),..} if i.path().is_none()&&i.dimensions()==(1,1)));
        }).unwrap();
        let picture = exercise_picture_copy(cx, window, &view, "direct-part-preview-copy-picture");
        cx.update_window(window, |_, w, app| {
            app.write_to_clipboard(ClipboardItem::new_string("source sentinel".into()));
            view.update(app, |v, cx| {
                let row = v
                    .data
                    .conversations
                    .get_mut(&aid)
                    .unwrap()
                    .messages
                    .iter_mut()
                    .find(|r| r.id == local)
                    .unwrap();
                let old = row.dot_attachments[1]
                    .name
                    .replace("changed synthetic name".into());
                assert!(!v.copy_history_picture(&picture, w, cx));
                v.data
                    .conversations
                    .get_mut(&aid)
                    .unwrap()
                    .messages
                    .iter_mut()
                    .find(|r| r.id == local)
                    .unwrap()
                    .dot_attachments[1]
                    .name = old;
            });
            assert_eq!(
                app.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                Some("source sentinel")
            );
        })
        .unwrap();
        close(cx);
        // Cancel after a claim; the busy lease survives until exact completion.
        open(cx, &image_button);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                assert!(!v.copy_history_picture(&picture, w, cx))
            });
            assert_eq!(
                app.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                Some("source sentinel")
            );
        })
        .unwrap();
        confirm(cx);
        close(cx);
        cx.update(|app| {
            assert!(
                view.read(app)
                    .history_part_worker
                    .as_ref()
                    .is_some_and(|worker| worker.cancel.load(Ordering::Acquire))
            )
        });
        complete(cx);
        cx.update(|app| assert!(view.read(app).group_preview_dialog.is_none()));
        // Rekey after a confirmed claim; old completion can only retire its lease.
        open(cx, &image_button);
        confirm(cx);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                v.credentials
                    .set(aid, "synthetic-direct-replaced-again".into())
                    .unwrap();
                v.invalidate_history_part_scope(w, cx);
                assert!(v.group_preview_dialog.is_none());
            })
        })
        .unwrap();
        complete(cx);
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        assert!(!dir.path().join("exact.txt").exists() && !dir.path().join("safe.png").exists());
        for mode in 0..3 {
            open(cx, &text_button);
            confirm(cx);
            if mode == 1 {
                close(cx);
            }
            cx.update(|app|view.update(app,|v,cx|{
                let pending=v.group_preview_fixture_pending.take().unwrap();
                v.status="underlying fixture status".into();
                let raw=std::fs::read(&path).unwrap();
                v.finish_group_preview(pending.worker,pending.id,pending.scope,pending.plan,Err(HistoryPartDownloadError::Other(if mode==0{Error::Http(403)}else{Error::DotChallenge})),cx);
                assert!(v.history_part_worker.is_none());
                assert!(v.busy.is_empty());
                assert_eq!(v.dot_challenge_holds.blocks_automatic(aid),mode==2);
                assert!(!v.dot_challenge_holds.schedule_pause_pending(aid));
                assert_eq!(std::fs::read(&path).unwrap(),raw);
                assert!(v.dot_saved_preview.is_none()&&v.saved_document.is_none());
                assert_eq!(v.status,"underlying fixture status");
                if mode==2{assert!(matches!(&v.group_preview_dialog.as_ref().unwrap().phase,Phase::Unavailable{detail,..} if detail.contains("Dot challenge reported")&&detail.contains("nothing saved or displayed")));}
                else if mode==1{assert!(v.group_preview_dialog.is_none());}
                else{assert!(matches!(&v.group_preview_dialog.as_ref().unwrap().phase,Phase::Unavailable{..}));}
            }));
            cx.run_until_parked();
            if mode != 1 {
                close(cx);
            }
        }
        cx.update(|app| {
            view.update(app, |v, cx| {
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

    fn exercise(cx: &mut gpui_kit::TestAppContext, long: bool) {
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
            "content":{"text":"Exact assistant attachment fixture","attachments":[{"type":"file","attachment_id":"fixture-part","file_id":"CalpicoFile_fixture","file":{"id":"CalpicoFile_fixture","name":"report.txt","mime_type":"text/plain"}},{"type":"file","attachment_id":"fixture-image-part","file":{"name":"safe.png","mime_type":"image/png"}}]}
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
                        size: if long {
                            size(px(1024.), px(768.))
                        } else {
                            size(px(1440.), px(900.))
                        },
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
                // Attachment fixture targets the first public row, not the
                // newly followed tail in the long timeline.
                v.request_group_reveal(room, public, virtual_group::GroupReveal::Goal);
                cx.notify();
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|app| assert_eq!(view.read(app).virtual_group.is_some(), long));

        let text_button = SharedString::from(format!(
            "group-attachment-preview-{public}-CalpicoFile_fixture"
        ));
        let image_button = SharedString::from(format!(
            "group-attachment-preview-{public}-fixture-image-part"
        ));
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                let generation = Id::new_v4();
                v.set_group_watch(Some((room, u64::MAX, 0, generation)));
                let attachment = v.data.rooms[0].messages[0].dot_attachments[0].clone();
                let scope = v
                    .group_history_part_scope(room, public, SourceKind::File, &attachment)
                    .unwrap();
                let old = v.group_save_watch_pin(room).unwrap();
                let new = Id::new_v4();
                v.set_group_watch(Some((room, u64::MAX, 0, new)));
                v.open_group_preview(&scope, old, w, cx);
                assert!(v.group_preview_dialog.is_none());
                assert_eq!(v.group_watch.map(|(_, _, _, g)| g), Some(new));
                let flag = Arc::new(AtomicBool::new(false));
                v.busy.insert(id, flag.clone());
                v.group_observation_leases.insert(
                    id,
                    GroupObservationLease {
                        room,
                        generation: new,
                        flag: flag.clone(),
                    },
                );
                v.open_group_preview(&scope, GroupSaveWatch::Armed(new), w, cx);
                assert!(v.group_preview_dialog.is_none() && !flag.load(Ordering::Acquire));
                v.group_observation_leases.remove(&id);
                v.busy.remove(&id);
                cx.notify();
            });
        })
        .unwrap();
        cx.run_until_parked();
        let open = |cx: &mut gpui_kit::TestAppContext, button: &SharedString| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                for hidden in [private, source] {
                    assert!(
                        w.try_find(SharedString::from(format!(
                            "group-attachment-preview-{hidden}-CalpicoFile_fixture"
                        )))
                        .is_none()
                    );
                }
                for _ in 0..8 {
                    if let Some(found) = w.try_find(button.clone()).filter(|r| r.visible()) {
                        let area = w.find("messages").bounds();
                        let center = found.bounds().center();
                        if center.y > area.origin.y && center.y < area.origin.y + area.size.height {
                            break;
                        }
                        w.scroll(
                            "messages",
                            gpui_kit::ScrollDelta::Pixels(point(
                                px(0.),
                                area.center().y - center.y,
                            )),
                            app,
                        );
                    } else {
                        w.scroll(
                            "messages",
                            gpui_kit::ScrollDelta::Pixels(point(px(0.), px(-180.))),
                            app,
                        );
                    }
                    w.render_frame(app);
                }
                assert!(w.find(button.clone()).visible());
                assert_ne!(w.find(button.clone()).disabled(), Some(true));
                w.click(button.clone(), app);
                let v = view.read(app);
                assert!(matches!(
                    v.group_preview_dialog.as_ref().map(|d| &d.phase),
                    Some(Phase::Review(_))
                ));
                assert!(
                    v.group_watch.is_none()
                        && v.history_save_picker.is_none()
                        && v.busy.is_empty()
                        && v.group_preview_fixture_pending.is_none()
                );
                assert!(
                    v.data.require_direct_owner(id).is_err()
                        && v.selection == Selection::Room(room)
                );
            })
            .unwrap();
            assert!(!cx.did_prompt_for_new_path());
            cx.run_until_parked();
        };
        let confirm = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                assert!(w.find("group-public-preview-dialog").visible());
                assert_ne!(
                    w.find("group-public-preview-confirm").disabled(),
                    Some(true)
                );
                w.click("group-public-preview-confirm", app);
                let v = view.read(app);
                assert!(matches!(
                    v.group_preview_dialog.as_ref().map(|d| &d.phase),
                    Some(Phase::Loading)
                ));
                assert!(
                    v.group_preview_fixture_pending.is_some()
                        && v.busy.contains_key(&room)
                        && v.busy.contains_key(&id)
                );
            })
            .unwrap();
            cx.run_until_parked();
        };
        let complete = |cx: &mut gpui_kit::TestAppContext| {
            cx.update(|app| {
                view.update(app, |v, cx| {
                    let c = v.group_preview_fixture_pending.take().unwrap();
                    v.finish_group_preview(c.worker, c.id, c.scope, c.plan, c.result, cx);
                })
            });
            cx.run_until_parked();
            cx.update(|app| {
                let v = view.read(app);
                assert!(v.busy.is_empty() && v.history_part_worker.is_none());
            });
        };
        let close = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                assert!(w.find("group-public-preview-close").visible());
                w.click("group-public-preview-close", app);
                assert!(view.read(app).group_preview_dialog.is_none());
                w.render_frame(app);
            })
            .unwrap();
            cx.executor().advance_clock(Duration::from_secs(1));
            cx.run_until_parked();
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                assert!(!w.has_active_dialog(app));
            })
            .unwrap();
        };
        // Exact file text, explicit review before any worker; no persistent path.
        open(cx, &text_button);
        confirm(cx);
        complete(cx);
        cx.update_window(window,|_,w,app|{
            w.render_frame(app);
            let v=view.read(app);
            let d=v.group_preview_dialog.as_ref().unwrap();
            assert!(matches!(&d.phase,Phase::Ready{snapshot:SavedPreview::Text(t),..} if t.path().is_none()&&t.text()=="exact group fixture bytes"));
            assert!(w.find("group-public-preview-text").visible());
            assert!(v.dot_saved_preview.is_none()&&v.saved_document.is_none());
        }).unwrap();
        close(cx);
        // Part-only image uses exact normalized PNG and guarded zoom.
        use image::ImageEncoder as _;
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(&[20, 60, 100, 128], 1, 1, image::ExtendedColorType::Rgba8)
            .unwrap();
        cx.update(|app| {
            view.update(app, |v, cx| {
                v.history_part_fixture_transport = Some(png);
                cx.notify();
            })
        });
        open(cx, &image_button);
        confirm(cx);
        complete(cx);
        cx.update_window(window,|_,w,app|{
            w.render_frame(app);
            assert!(matches!(&view.read(app).group_preview_dialog.as_ref().unwrap().phase,Phase::Ready{snapshot:SavedPreview::Image(i),actual:false,..} if i.path().is_none()&&i.dimensions()==(1,1)));
            assert!(w.find("group-public-preview-image").visible());
            w.click("group-public-preview-zoom",app);
            assert!(matches!(&view.read(app).group_preview_dialog.as_ref().unwrap().phase,Phase::Ready{actual:true,..}));
        }).unwrap();
        let picture = exercise_picture_copy(cx, window, &view, "group-public-preview-copy-picture");
        cx.update_window(window, |_, w, app| {
            app.write_to_clipboard(ClipboardItem::new_string("source sentinel".into()));
            view.update(app, |v, cx| {
                let row = v.data.rooms[0]
                    .messages
                    .iter_mut()
                    .find(|r| r.id == public)
                    .unwrap();
                let old = row.dot_attachments[1]
                    .name
                    .replace("changed synthetic name".into());
                assert!(!v.copy_history_picture(&picture, w, cx));
                v.data.rooms[0]
                    .messages
                    .iter_mut()
                    .find(|r| r.id == public)
                    .unwrap()
                    .dot_attachments[1]
                    .name = old;
            });
            assert_eq!(
                app.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                Some("source sentinel")
            );
        })
        .unwrap();
        close(cx);
        // Pending worker cancelled explicitly: leases stay until exact result.
        cx.update(|app| {
            view.update(app, |v, cx| {
                v.history_part_fixture_transport = Some(b"later exact group bytes".to_vec());
                cx.notify();
            })
        });
        open(cx, &text_button);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                assert!(!v.copy_history_picture(&picture, w, cx))
            });
            assert_eq!(
                app.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                Some("source sentinel")
            );
        })
        .unwrap();
        confirm(cx);
        close(cx);
        cx.update(|app| {
            let v = view.read(app);
            assert!(
                v.busy.contains_key(&id)
                    && v.busy.contains_key(&room)
                    && v.history_part_worker
                        .as_ref()
                        .unwrap()
                        .cancel
                        .load(Ordering::Acquire)
            );
        });
        complete(cx);
        cx.update(|app| assert!(view.read(app).group_preview_dialog.is_none()));
        // Credential replacement during pending read drops old scope and
        // rejects completion even if exact bytes arrive later.
        open(cx, &text_button);
        confirm(cx);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                v.credentials
                    .set(id, "synthetic-replacement".into())
                    .unwrap();
                v.invalidate_history_part_scope(w, cx);
                assert!(v.group_preview_dialog.is_none());
                cx.notify();
            })
        })
        .unwrap();
        complete(cx);
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        assert_eq!(
            std::fs::read_dir(dir.path())
                .unwrap()
                .filter_map(|entry| entry.ok())
                .filter(
                    |e| e.path().extension().and_then(|x| x.to_str()) == Some("png")
                        || e.path().extension().and_then(|x| x.to_str()) == Some("txt")
                )
                .count(),
            0
        );
        cx.update(|app| {
            let v = view.read(app);
            assert!(
                v.group_preview_dialog.is_none()
                    && v.dot_saved_preview.is_none()
                    && v.group_watch.is_none()
            );
        });
        for mode in 0..4 {
            open(cx, &text_button);
            confirm(cx);
            if mode == 1 {
                close(cx);
            }
            cx.update(|app|view.update(app,|v,cx|{
                let pending=v.group_preview_fixture_pending.take().unwrap();
                let replacement=Arc::new(AtomicBool::new(false));
                if mode==2{v.busy.insert(room,replacement.clone());}
                v.status="underlying fixture status".into();
                let raw=std::fs::read(&path).unwrap();
                v.finish_group_preview(pending.worker,pending.id,pending.scope,pending.plan,Err(HistoryPartDownloadError::Other(if mode==0{Error::Http(403)}else{Error::DotChallenge})),cx);
                assert!(v.history_part_worker.is_none());
                if mode==2{assert!(Arc::ptr_eq(v.busy.get(&room).unwrap(),&replacement));v.busy.remove(&room);}else{assert!(v.busy.is_empty());}
                assert_eq!(v.dot_challenge_holds.blocks_automatic(id),mode==3);
                assert!(!v.dot_challenge_holds.schedule_pause_pending(id));
                assert_eq!(std::fs::read(&path).unwrap(),raw);
                assert!(v.dot_saved_preview.is_none()&&v.saved_document.is_none());
                assert_eq!(v.status,"underlying fixture status");
                if mode==3{assert!(matches!(&v.group_preview_dialog.as_ref().unwrap().phase,Phase::Unavailable{detail,..} if detail.contains("Dot challenge reported")&&detail.contains("nothing saved or displayed")));}
                else if mode==1{assert!(v.group_preview_dialog.is_none());}
                else{assert!(matches!(&v.group_preview_dialog.as_ref().unwrap().phase,Phase::Unavailable{..}));}
            }));
            cx.run_until_parked();
            if mode != 1 {
                close(cx);
            }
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
}

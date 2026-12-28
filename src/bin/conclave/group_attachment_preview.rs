//! Explicit, ephemeral public group attachment viewer. Reuses the exact
//! group Save source/idle/lease gates without a path, picker, or private DM.
use super::*;
use conclave::{dot::GroupHistoryPreview, download_preview::SavedPreview};
use gpui_kit::component::ActiveTheme as _;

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
    phase: Phase,
}
#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
pub(crate) struct GroupPreviewTestCompletion {
    worker: WorkerRoutePin,
    id: Id,
    scope: PartScope,
    plan: Plan,
    result: HistoryPartDownloadResult<GroupHistoryPreview>,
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
    fn sanitize_group_preview(
        &self,
        downloaded: Downloaded,
    ) -> conclave::Result<GroupHistoryPreview> {
        match (self, downloaded) {
            (Self::File(plan), Downloaded::File(d)) => d.sanitize_group_preview(plan),
            (Self::Part(plan), Downloaded::Part(d)) => d.sanitize_group_preview(plan),
            _ => Err(Error::Conflict),
        }
    }
    fn current_group_preview(
        &self,
        preview: GroupHistoryPreview,
        state: &Snapshot,
        credentials: &Credentials,
    ) -> conclave::Result<Option<SavedPreview>> {
        match self {
            Self::File(plan) => preview.into_current_file(plan, state, credentials),
            Self::Part(plan) => preview.into_current_part(plan, state, credentials),
        }
    }
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    fn fixture_group_preview(
        &self,
        bytes: Vec<u8>,
    ) -> HistoryPartDownloadResult<GroupHistoryPreview> {
        match self {
            Self::File(plan) => {
                conclave::dot::group_history_file_preview_for_desktop_fixture(plan, bytes)
            }
            Self::Part(plan) => {
                conclave::dot::group_history_part_preview_for_desktop_fixture(plan, bytes)
            }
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

    fn group_preview_current(&self, dialog: &GroupPreviewDialog, cx: &App) -> bool {
        dialog.scope.group().is_some()
            && self.history_part_scope_current(&dialog.scope, cx)
            && dialog
                .phase
                .plan()
                .is_none_or(|plan| plan.current(&self.data, &self.credentials))
    }

    fn open_group_preview(
        &mut self,
        scope: &PartScope,
        watch: GroupSaveWatch,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(group) = scope.group() else {
            return;
        };
        let gid = group.pin.group();
        if self.group_preview_dialog.is_some()
            || self.history_part_review.is_some()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || !self.history_part_scope_idle(scope)
            || self.group_save_watch_pin(gid) != Some(watch)
            || self
                .group_history_part_scope(gid, group.pin.message(), scope.kind, &scope.attachment)
                .as_ref()
                != Some(scope)
        {
            return;
        }
        let Ok(plan) = Plan::prepare(scope, &self.data, &self.credentials) else {
            self.status = "The public attachment is no longer eligible. Nothing fetched.".into();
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
        if matches!(watch, GroupSaveWatch::Armed(_)) {
            self.set_group_watch(None);
        }
        if !self.history_part_scope_current(scope, cx) {
            cx.notify();
            return;
        }
        let id = Id::new_v4();
        let weak = cx.weak_entity();
        let opening = std::rc::Rc::new(std::cell::Cell::new(None));
        let dialog_id = opening.clone();
        let handle=w.open_dialog(cx,move|dialog,window,app|{
            let Some(handle)=dialog_id.get()else{return dialog;};
            let Some(entity)=weak.upgrade()else{return dialog;};
            let v=entity.read(app);
            let Some(open)=v.group_preview_dialog.as_ref().filter(|d|d.id==id&&d.handle==handle)else{return dialog;};
            let current=v.group_preview_current(open,app);
            let mut body=v_flex().id("group-public-preview-dialog").gap_3().min_w_0().test_support();
            let cancel=weak.clone();let closed=weak.clone();let confirm=weak.clone();
            let mut footer=h_flex().gap_2().justify_end().child(Button::new("group-public-preview-close").label(if matches!(open.phase,Phase::Review(_)|Phase::Loading){"Cancel"}else{"Close"})
                .on_click(move|_,w,app|{let _=cancel.update(app,|v,cx|v.close_group_preview(handle,id,w,cx));}));
            if !current {
                body=body.child(div().text_sm().child("Group or attachment changed. Preview not displayed."));
            } else {
                let group=open.scope.group().and_then(|g|v.data.rooms.iter().find(|r|r.id==g.pin.group())).map(|r|r.name.as_str()).unwrap_or("Group");
                body=body.child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(open.scope.attachment.name.clone().unwrap_or_else(||"Unnamed attachment".into())))
                    .child(div().text_xs().text_color(app.theme().muted_foreground).child(format!("{group} • {} • public contribution only",open.scope.account.name)));
                match &open.phase {
                    Phase::Review(plan)=>{
                        body=body.child(div().text_xs().child(format!("Workspace: {} • Profile: {} • Room: {}",open.scope.account.dot_account_id.as_deref().unwrap_or("Credential default"),open.scope.account.remote_profile.as_deref().unwrap_or(""),open.scope.account.remote_room.as_deref().unwrap_or(""))))
                            .child(div().text_xs().child(format!("Message: {} • {}: {}",plan.message_id(),if plan.kind()==SourceKind::Part{"Attachment part"}else{"Existing file ID"},plan.identity())))
                            .child(div().text_sm().child("Fetch the exact attachment from the latest verified room history (up to 32 messages). Only safe text or images can be displayed in memory. No file saved, no fallback, no private conversation shown. Group observation stays stopped until restarted explicitly."));
                        footer=footer.child(Button::new("group-public-preview-confirm").primary().label("Fetch preview only").disabled(!v.history_part_scope_idle(&open.scope))
                            .on_click(move|_,w,app|{let _=confirm.update(app,|v,cx|v.confirm_group_preview(handle,id,w,cx));}));
                    }
                    Phase::Loading=>{body=body.child(div().id("group-public-preview-loading").text_sm().child("Fetching and checking this exact attachment…").test_support());}
                    Phase::Unavailable{detail,..}=>{body=body.child(div().id("group-public-preview-unavailable").text_sm().child(detail.clone()).test_support());}
                    Phase::Ready{snapshot,image,actual,copy_requested,..}=>{
                        body=body.child(div().text_xs().text_color(app.theme().muted_foreground).child(format!("In-memory snapshot · SHA-256 {} · No file saved",snapshot.sha256())));
                        match (snapshot,image) {
                            (SavedPreview::Text(text),_)=>{
                                let text=text.text().to_owned();
                                body=body.child(div().id("group-public-preview-text-scroll").max_h(window.viewport_size().height*0.52).min_h_0().min_w_0().overflow_y_scroll()
                                    .child(div().id("group-public-preview-text").w_full().text_sm().font_family("monospace").child(text.clone().test_text(text)).test_support()).test_support());
                                let copy=weak.clone();let sha=snapshot.sha256().to_owned();
                                footer=footer.child(Button::new("group-public-preview-copy").label(if *copy_requested{"Copy requested"}else{"Copy text"})
                                    .on_click(move|_,_,app|{let _=copy.update(app,|v,cx|v.copy_group_preview(handle,id,&sha,cx));}));
                            }
                            (SavedPreview::Image(snapshot),Some(image))=>{
                                let (width,height)=snapshot.dimensions();
                                let image=if *actual{img(image.clone()).w(px(width as f32)).h(px(height as f32)).flex_shrink_0().object_fit(ObjectFit::Contain).into_any_element()}
                                    else{img(image.clone()).w_full().h(window.viewport_size().height*0.48).object_fit(ObjectFit::Contain).into_any_element()};
                                body=body.child(div().text_xs().child(format!("{width} × {height} • {}",snapshot.mime_type())))
                                    .child(div().id("group-public-preview-image").w_full().h(window.viewport_size().height*0.5).overflow_scroll().child(image).test_support());
                                let zoom=weak.clone(); let actual=!*actual;let sha=snapshot.sha256().to_owned();
                                footer=footer.child(Button::new("group-public-preview-zoom").label(if actual{"Actual size"}else{"Fit"})
                                    .on_click(move|_,_,app|{let _=zoom.update(app,|v,cx|v.zoom_group_preview(handle,id,&sha,actual,cx));}));
                            }
                            _=>{}
                        }
                    }
                }
            }
            dialog.title("Public group attachment preview").width((window.viewport_size().width-px(48.)).clamp(px(300.),px(780.))).overlay_closable(false)
                .child(body).footer(footer)
                .on_close(move|_,_,app|{let _=closed.update(app,|v,cx|v.drop_group_preview(handle,id,cx));})
        });
        opening.set(Some(handle));
        self.group_preview_dialog = Some(GroupPreviewDialog {
            id,
            handle,
            scope: scope.clone(),
            phase: Phase::Review(plan),
        });
        cx.notify();
    }
    fn group_preview_pinned(&self, handle: DialogId, id: Id, sha: &str, cx: &App) -> bool {
        self.group_preview_dialog.as_ref().is_some_and(|d| {
            d.handle == handle
                && d.id == id
                && self.group_preview_current(d, cx)
                && matches!(&d.phase,Phase::Ready{snapshot,..} if snapshot.sha256()==sha)
        })
    }
    fn copy_group_preview(&mut self, handle: DialogId, id: Id, sha: &str, cx: &mut Context<Self>) {
        if !self.group_preview_pinned(handle, id, sha, cx) {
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
        cx: &mut Context<Self>,
    ) {
        if !self.group_preview_pinned(handle, id, sha, cx) {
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
                && self.group_preview_current(d, cx)
                && self.history_part_scope_idle(&d.scope)
        }) else {
            return;
        };
        if !w.has_active_dialog(cx) || w.has_active_sheet(cx) {
            return;
        }
        let scope = d.scope.clone();
        let Some(group) = scope.group() else {
            return;
        };
        let gid = group.pin.group();
        let aid = scope.account.id;
        let Ok(worker) =
            WorkerRoutePin::capture(&self.data, &self.credentials, aid, RouteUse::Group(gid))
        else {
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
        self.busy.insert(gid, cancel.clone());
        self.history_part_worker = Some(PartWorker {
            id,
            scope: scope.clone(),
            cancel,
        });
        cx.notify();
        #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
        if let Some(bytes) = self.history_part_fixture_transport.as_ref() {
            let result = plan.fixture_group_preview(bytes.clone());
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
                    plan.sanitize_group_preview(download)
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
        result: HistoryPartDownloadResult<GroupHistoryPreview>,
        cx: &mut Context<Self>,
    ) {
        let aid = scope.account.id;
        let Some(gid) = scope.group().map(|g| g.pin.group()) else {
            return;
        };
        let same = self.history_part_worker.as_ref().is_some_and(|pending| {
            pending.id == id && pending.scope == scope && worker.owns_lease(Some(&pending.cancel))
        });
        let owns = worker.owns_lease(self.busy.get(&aid));
        let owns_group = worker.owns_lease(self.busy.get(&gid));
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
            && plan.current(&self.data, &self.credentials);
        if owns {
            self.busy.remove(&aid);
        }
        if owns_group {
            self.busy.remove(&gid);
        }
        if same {
            self.history_part_worker = None;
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
            plan.current_group_preview(preview, &self.data, &self.credentials)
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
            .write_image(&[20, 60, 100, 255], 1, 1, image::ExtendedColorType::Rgba8)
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
        close(cx);
        // Pending worker cancelled explicitly: leases stay until exact result.
        cx.update(|app| {
            view.update(app, |v, cx| {
                v.history_part_fixture_transport = Some(b"later exact group bytes".to_vec());
                cx.notify();
            })
        });
        open(cx, &text_button);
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
    }
}

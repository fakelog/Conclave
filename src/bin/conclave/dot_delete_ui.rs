//! Exact painted profile/page deletion review. A replacement review is never
//! the target of a prior confirmation or cancellation. No new wire routes.
use super::*;
use conclave::{
    MemberEpoch,
    active_route::{RouteUse, WorkerRoutePin},
    dot::{DeleteDraft, DeleteKind, DeleteReceipt, LibraryNode, Profile},
    room_ownership::RoomOwner,
};
use gpui_kit::component::WindowExt as _;

#[derive(Clone, PartialEq, Eq)]
pub(super) enum DeleteUiRow {
    Profile(Profile),
    Page(LibraryNode),
}
impl DeleteUiRow {
    fn kind(&self) -> DeleteKind {
        match self {
            Self::Profile(_) => DeleteKind::Profile,
            Self::Page(_) => DeleteKind::Page,
        }
    }
    fn id(&self) -> &str {
        match self {
            Self::Profile(row) => &row.id,
            Self::Page(row) => &row.id,
        }
    }
    fn title(&self) -> &str {
        match self {
            Self::Profile(row) => &row.name,
            Self::Page(row) => &row.title,
        }
    }
    fn matches_draft(&self, draft: &DeleteDraft) -> bool {
        self.kind() == draft.kind()
            && self.id() == draft.id()
            && match self {
                Self::Profile(row) => draft.matches_observed_profile(row),
                Self::Page(row) => draft.matches_observed_page(row),
            }
    }
}
#[derive(Clone, PartialEq, Eq)]
struct DeleteScope {
    account: Account,
    owner: RoomOwner,
    epoch: Option<MemberEpoch>,
    management: bool,
    pane: DotPane,
    route_generation: Id,
    settings_generation: Id,
    credential_generation: Id,
}
#[derive(Clone, PartialEq, Eq)]
struct DeleteRowPin {
    scope: DeleteScope,
    row: DeleteUiRow,
}
#[derive(Clone, PartialEq, Eq)]
struct DeleteReviewPin {
    opening: Id,
    row: DeleteRowPin,
    target_digest: [u8; 32],
}
pub(super) struct DeleteUiReview {
    pin: DeleteReviewPin,
    draft: DeleteDraft,
}
impl DeleteUiReview {
    pub(super) fn account_id(&self) -> Id {
        self.pin.row.scope.account.id
    }
}
#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[derive(Default)]
pub(super) struct DeleteUiFixture {
    pending: Option<(WorkerRoutePin, DeleteRowPin, Id)>,
    claims: Vec<DeleteReviewPin>,
}
impl View {
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    pub(super) fn library_delete_fixture_target(&self) -> Option<&str> {
        let (_, row, _) = self.dot_delete_fixture.as_ref()?.pending.as_ref()?;
        match &row.row {
            DeleteUiRow::Page(node) => Some(&node.id),
            _ => None,
        }
    }
    fn dot_delete_scope(&self, id: Id, kind: DeleteKind) -> Option<DeleteScope> {
        if self.selection != Selection::Account(id)
            || !matches!(
                (self.dot_pane, kind),
                (DotPane::Profiles, DeleteKind::Profile) | (DotPane::Library, DeleteKind::Page)
            )
            || !self.details_visible()
            || self.workbench_page != WorkbenchPage::Chat
            || self.workbench_section_closed
                == Some((self.selection, self.dot_pane, self.workbench_page))
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.vault_busy
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || self.direct_reader.is_some()
            || self.rename_dialog.is_some()
            || self.clear_account_dialog.is_some()
            || self.install_account_dialog.is_some()
        {
            return None;
        }
        let route = self.data.active_account(id, RouteUse::Management).ok()?;
        let account = route.account();
        let owner = route.owner();
        if account.provider != Provider::Dot
            || matches!(owner, RoomOwner::Group(_)) != self.group_management
        {
            return None;
        }
        let epoch = match owner {
            RoomOwner::Direct => None,
            RoomOwner::Group(group) => {
                let mut rooms = self.data.rooms.iter().filter(|r| r.id == group);
                let room = rooms.next()?;
                if rooms.next().is_some() {
                    return None;
                }
                Some(room.member_epoch(id).ok()?)
            }
        };
        Some(DeleteScope {
            account: account.clone(),
            owner,
            epoch,
            management: self.group_management,
            pane: self.dot_pane,
            route_generation: self.profile_switch_route_generation,
            settings_generation: self.app_settings_scope_generation,
            credential_generation: self.credentials.generation(id)?,
        })
    }
    fn dot_delete_row_pin(&self, id: Id, row: &DeleteUiRow) -> Option<DeleteRowPin> {
        let scope = self.dot_delete_scope(id, row.kind())?;
        let observed = match row {
            DeleteUiRow::Profile(profile) => {
                let rows = self.dots.get(&id)?;
                let mut same = rows.iter().filter(|p| p.id == profile.id);
                rows.len() > 1
                    && !profile.primary
                    && scope.account.remote_profile.as_deref() != Some(profile.id.as_str())
                    && same.next() == Some(profile)
                    && same.next().is_none()
            }
            DeleteUiRow::Page(page) => {
                let roster = self
                    .dot_library_observed
                    .as_ref()
                    .filter(|r| r.matches(&scope.account))?;
                let mut same = roster.items.iter().filter(|r| r.id == page.id);
                page.file_id.is_none()
                    && page
                        .kind
                        .as_deref()
                        .is_none_or(|k| matches!(k, "page" | "document" | "spatial"))
                    && same.next() == Some(page)
                    && same.next().is_none()
            }
        };
        observed.then(|| DeleteRowPin {
            scope,
            row: row.clone(),
        })
    }
    fn dot_delete_row_current(&self, pin: &DeleteRowPin) -> bool {
        self.dot_delete_row_pin(pin.scope.account.id, &pin.row)
            .as_ref()
            == Some(pin)
    }
    pub(super) fn dot_delete_row_button(
        &self,
        id: Id,
        row: DeleteUiRow,
        cx: &mut Context<Self>,
    ) -> Button {
        let prefix = match row.kind() {
            DeleteKind::Profile => "review-delete-profile",
            DeleteKind::Page => "review-delete-page",
        };
        let pin = self.dot_delete_row_pin(id, &row);
        Button::new(SharedString::from(format!("{prefix}-{}", row.id())))
            .when(row.kind() == DeleteKind::Profile, |button| {
                button.label(format!("Review delete {}", row.title()))
            })
            .when(row.kind() == DeleteKind::Page, |button| {
                button
                    .small()
                    .outline()
                    .label("Review delete")
                    .accessibility_label(format!("Review delete {} ({})", row.title(), row.id()))
                    .tooltip(format!(
                        "Review delete {} ({}). Nothing deleted before confirmation.",
                        row.title(),
                        row.id()
                    ))
            })
            .disabled(pin.is_none() || self.proxy_locked(id))
            .on_click(cx.listener(move |this, _, w, cx| {
                if let Some(pin) = pin.as_ref() {
                    this.preview_dot_delete(pin, w, cx);
                }
            }))
    }
    fn preview_dot_delete(&mut self, row: &DeleteRowPin, w: &mut Window, cx: &mut Context<Self>) {
        let id = row.scope.account.id;
        if self.proxy_locked(id)
            || !self.dot_delete_row_current(row)
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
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
        let opening = Id::new_v4();
        self.dot_delete_draft = None;
        self.busy.insert(id, worker.cancellation());
        self.status = "Reading exact remote deletion target…".into();
        cx.notify();
        let row = row.clone();
        #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
        if let Some(fixture) = self.dot_delete_fixture.as_mut() {
            fixture.pending = Some((worker, row, opening));
            return;
        }
        let job = cx.background_executor().spawn(async move {
            let result = worker.adapter().and_then(|adapter| {
                adapter.dot_preview_delete(
                    worker.account(),
                    Some(secret.as_str()),
                    row.row.kind(),
                    row.row.id(),
                    &worker.cancellation(),
                )
            });
            (worker, row, result)
        });
        cx.spawn_in(w, async move |weak, cx| {
            let (worker, row, result) = job.await;
            let _ = weak.update_in(cx, |this, w, cx| {
                if !this.handle_page_delete_preview_challenge(&worker, &row, &result, w, cx) {
                    this.finish_dot_delete_preview(worker, row, opening, result, cx);
                }
            });
        })
        .detach();
    }
    /// The Page preview is a read of the current authenticated account's
    /// Library roster, not a candidate profile's separate runtime. The
    /// original one-shot worker Arc is its exact pending admission marker.
    /// No deletion or review can result from a typed challenge here.
    fn handle_page_delete_preview_challenge(
        &mut self,
        worker: &WorkerRoutePin,
        row: &DeleteRowPin,
        result: &conclave::Result<DeleteDraft>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Err(error @ Error::DotChallenge) = result else {
            return false;
        };
        if row.row.kind() != DeleteKind::Page {
            return false;
        }
        let id = row.scope.account.id;
        let lease = self.busy.get(&id).cloned();
        if !worker.owns_lease(lease.as_ref()) {
            return true;
        }
        if worker.account() == &row.scope.account
            && self.dot_delete_row_current(row)
            && self.dot_delete_draft.is_none()
            && !w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
            && !w.has_active_prompt()
            && self.record_dot_challenge(worker, lease.as_ref(), error)
        {
            self.status = if self.dot_challenge_holds.schedule_pause_pending(id) {
                "Dot challenge reported. Page deletion preview unconfirmed; nothing deleted. Schedule pause not saved. Automatic scheduled work stays blocked this session. Explicitly pause all enabled schedules for this account before closing or restarting Conclave. Complete verification on the official ChatGPT site if requested. No retry.".into()
            } else {
                "Dot challenge reported. Page deletion preview unconfirmed; nothing deleted. Automatic observation and schedules paused. Complete verification on the official ChatGPT site if requested. No retry.".into()
            };
        }
        let _ = worker.retire_callback(&self.data, &self.credentials, &mut self.busy);
        cx.notify();
        true
    }
    fn finish_dot_delete_preview(
        &mut self,
        worker: WorkerRoutePin,
        row: DeleteRowPin,
        opening: Id,
        result: conclave::Result<DeleteDraft>,
        cx: &mut Context<Self>,
    ) {
        let Some(current) = worker.retire_callback(&self.data, &self.credentials, &mut self.busy)
        else {
            return;
        };
        if current.is_err()
            || worker.account() != &row.scope.account
            || !self.dot_delete_row_current(&row)
        {
            cx.notify();
            return;
        }
        self.status = match result.and_then(|draft| {
            if !draft.matches(&row.scope.account)
                || !row.row.matches_draft(&draft)
                || !self
                    .credentials
                    .get(row.scope.account.id)
                    .is_some_and(|s| draft.matches_credential(s.as_str()))
            {
                return Err(Error::Conflict);
            }
            self.data.check_dot_delete_unpinned(&draft)?;
            let pin = DeleteReviewPin {
                opening,
                row,
                target_digest: draft.target_digest()?,
            };
            Ok(DeleteUiReview { pin, draft })
        }) {
            Ok(review) => {
                self.dot_delete_draft = Some(review);
                "Review permanent remote deletion. No mutation sent.".into()
            }
            Err(error) => format!("Deletion preview blocked: {error}"),
        };
        cx.notify();
    }
    fn dot_delete_review_current(&self, review: &DeleteUiReview) -> bool {
        self.dot_delete_row_current(&review.pin.row)
            && review.draft.matches(&review.pin.row.scope.account)
            && review.pin.row.row.matches_draft(&review.draft)
            && review.draft.target_digest().ok() == Some(review.pin.target_digest)
            && self
                .credentials
                .get(review.account_id())
                .is_some_and(|s| review.draft.matches_credential(s.as_str()))
            && self.data.check_dot_delete_unpinned(&review.draft).is_ok()
    }
    pub(super) fn invalidate_dot_delete_review(&mut self) {
        if self
            .dot_delete_draft
            .as_ref()
            .is_some_and(|review| !self.dot_delete_review_current(review))
        {
            self.dot_delete_draft = None;
        }
    }
    fn dot_delete_action_current(
        &self,
        pin: &DeleteReviewPin,
        w: &mut Window,
        cx: &mut App,
    ) -> bool {
        !w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
            && self
                .dot_delete_draft
                .as_ref()
                .is_some_and(|review| review.pin == *pin && self.dot_delete_review_current(review))
    }
    fn cancel_dot_delete(
        &mut self,
        pin: &DeleteReviewPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.dot_delete_action_current(pin, w, cx) {
            return false;
        }
        self.dot_delete_draft = None;
        cx.notify();
        true
    }
    fn apply_dot_delete(
        &mut self,
        pin: &DeleteReviewPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let id = pin.row.scope.account.id;
        if self.proxy_locked(id) || !self.dot_delete_action_current(pin, w, cx) {
            return false;
        }
        let Ok(worker) =
            WorkerRoutePin::capture(&self.data, &self.credentials, id, RouteUse::Management)
        else {
            return false;
        };
        let Ok(Some(secret)) = worker.credential(&self.data, &self.credentials) else {
            return false;
        };
        // Consume only after all exact UI and core checks; never consume a
        // replacement review on a stale handler.
        let Some(review) = self.dot_delete_draft.take() else {
            return false;
        };
        let draft = review.draft;
        self.busy.insert(id, worker.cancellation());
        self.dots.remove(&id);
        self.roomless_dots.remove(&id);
        self.dot_library_observed = None;
        self.status = "Rechecking target before one reviewed DELETE…".into();
        cx.notify();
        #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
        if let Some(fixture) = self.dot_delete_fixture.as_mut() {
            fixture.claims.push(pin.clone());
            let _ = worker.retire_callback(&self.data, &self.credentials, &mut self.busy);
            self.status = "Synthetic exact delete claim; transport disabled.".into();
            cx.notify();
            return true;
        }
        let scope = pin.row.scope.clone();
        let job = cx.background_executor().spawn(async move {
            let result = worker.adapter().and_then(|adapter| {
                adapter.dot_delete_reviewed(
                    worker.account(),
                    Some(secret.as_str()),
                    draft,
                    &worker.cancellation(),
                )
            });
            (worker, result)
        });
        if pin.row.row.kind() == DeleteKind::Page {
            let approved = pin.clone();
            cx.spawn_in(w, async move |weak, cx| {
                let (worker, result) = job.await;
                let _ = weak.update_in(cx, |this, w, cx| {
                    this.finish_page_delete_apply(&worker, &approved, result, w, cx);
                });
            })
            .detach();
            return true;
        }
        cx.spawn(async move|weak,cx|{
            let (worker,result)=job.await;
            let _=weak.update(cx,|this,cx|{
                let Some(current)=worker.retire_callback(&this.data,&this.credentials,&mut this.busy) else{return;};
                let result=current.and(result);
                let kind=match scope.pane{DotPane::Profiles=>DeleteKind::Profile,_=>DeleteKind::Page};
                if this.dot_delete_scope(id,kind).as_ref()==Some(&scope){
                    this.status=match result{Ok(r)=>format!("Deletion request accepted (HTTP {}), completion not proven. Refresh roster; no automatic selection.",r.http_status),Err(e)=>format!("Deletion not confirmed: {e}. Refresh roster before any manual retry.")};
                }
                cx.notify();
            });
        }).detach();
        true
    }
    /// Only the consumed exact Library Page approval. The roster was
    /// intentionally cleared at dispatch; never substitute a newer row or
    /// a candidate profile for the original selected account operation.
    fn finish_page_delete_apply(
        &mut self,
        worker: &WorkerRoutePin,
        approved: &DeleteReviewPin,
        result: conclave::Result<DeleteReceipt>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let scope = &approved.row.scope;
        let id = scope.account.id;
        let lease = self.busy.get(&id).cloned();
        if matches!(&result, Err(Error::DotChallenge)) {
            if !worker.owns_lease(lease.as_ref()) {
                return;
            }
            let prior_status = self.status.clone();
            let visible =
                !w.has_active_dialog(cx) && !w.has_active_sheet(cx) && !w.has_active_prompt();
            let challenged = approved.row.row.kind() == DeleteKind::Page
                && worker.account() == &scope.account
                && self.dot_delete_scope(id, DeleteKind::Page).as_ref() == Some(scope)
                && self.record_dot_challenge(worker, lease.as_ref(), &Error::DotChallenge);
            let _ = worker.retire_callback(&self.data, &self.credentials, &mut self.busy);
            if challenged {
                if visible {
                    self.status = if self.dot_challenge_holds.schedule_pause_pending(id) {
                        "Dot challenge reported. Page deletion unconfirmed; schedule pause not saved. Automatic scheduled work stays blocked this session. Explicitly pause all enabled schedules for this account before closing or restarting Conclave. Complete verification on the official ChatGPT site if requested. No automatic refresh or retry.".into()
                    } else {
                        "Dot challenge reported. Page deletion unconfirmed; automatic observation and schedules paused. Complete verification on the official ChatGPT site if requested. Read the account library explicitly before considering another deletion. No automatic refresh or retry.".into()
                    };
                } else {
                    self.status = prior_status;
                }
            }
            cx.notify();
            return;
        }
        let Some(current) = worker.retire_callback(&self.data, &self.credentials, &mut self.busy)
        else {
            return;
        };
        let result = current.and(result);
        if self.dot_delete_scope(id, DeleteKind::Page).as_ref() == Some(scope) {
            self.status = match result {
                Ok(r) => format!(
                    "Deletion request accepted (HTTP {}), completion not proven. Refresh roster; no automatic selection.",
                    r.http_status
                ),
                Err(e) => {
                    format!("Deletion not confirmed: {e}. Refresh roster before any manual retry.")
                }
            };
        }
        cx.notify();
    }
    pub(super) fn dot_delete_review_panel(
        &self,
        id: Id,
        kind: DeleteKind,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let review = self.dot_delete_draft.as_ref().filter(|review| {
            review.account_id() == id
                && review.draft.kind() == kind
                && self.dot_delete_review_current(review)
        })?;
        let confirm = review.pin.clone();
        let cancel = confirm.clone();
        let account = &review.pin.row.scope.account;
        let (confirm_id, cancel_id, label, object, extra) = match kind {
            DeleteKind::Profile => (
                "delete-profile-confirm",
                "delete-profile-cancel",
                "Delete reviewed Dot once",
                "Dot",
                " No local history deletion.",
            ),
            DeleteKind::Page => (
                "delete-page-confirm",
                "delete-page-cancel",
                "Delete reviewed page once",
                "page",
                "",
            ),
        };
        Some(v_flex().gap_1()
            .child(div().text_xs().child(format!("Permanently delete {object} {:?} ({:?}) in account {:?}, workspace {:?}.{extra}",review.draft.title(),review.draft.id(),account.name,account.dot_account_id.as_deref().unwrap_or("credential default"))))
            .child(Button::new(confirm_id).primary().label(label).disabled(self.proxy_locked(id)).on_click(cx.listener(move|this,_,w,cx|{this.apply_dot_delete(&confirm,w,cx);})))
            .child(Button::new(cancel_id).label("Discard deletion review").on_click(cx.listener(move|this,_,w,cx|{this.cancel_dot_delete(&cancel,w,cx);})))
            .into_any_element())
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod native_tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use serde_json::json;
    use std::{cell::RefCell, rc::Rc};
    const FIRST_SECRET: &str = "synthetic-deletion-fixture-token";
    const SECOND_SECRET: &str = "synthetic-replacement-fixture-token";
    fn pages() -> serde_json::Value {
        json!({"items":[{"page_id":"page-a","title":"Page A","layout":"document"},{"page_id":"page-b","title":"Page B","layout":"spatial"}],"has_more":false})
    }
    fn profiles() -> serde_json::Value {
        json!({"items":[
            {"id":"primary-a","display_name":"Primary A","messaging_room_id":"primary-room-a","is_primary":true},
            {"id":"profile-a","display_name":"Profile A","messaging_room_id":"profile-room-a","is_primary":false},
            {"id":"profile-b","display_name":"Profile B","messaging_room_id":"profile-room-b","is_primary":false}],"has_more":false})
    }
    fn install_fixture_library(view: &mut View, id: Id, secret: &str) {
        view.dot_library_observed = Some(
            conclave::dot::delete_library_roster_for_desktop_fixture(
                view.data.account(id).unwrap(),
                secret,
                &pages(),
            )
            .unwrap(),
        );
    }
    fn finish_preview(view: &mut View, secret: &str, cx: &mut Context<View>) {
        let (worker, row, opening) = view
            .dot_delete_fixture
            .as_mut()
            .unwrap()
            .pending
            .take()
            .unwrap();
        let value = match row.row.kind() {
            DeleteKind::Page => pages(),
            DeleteKind::Profile => profiles(),
        };
        let result = conclave::dot::delete_draft_for_desktop_fixture(
            &row.scope.account,
            secret,
            row.row.kind(),
            row.row.id(),
            &value,
        );
        view.finish_dot_delete_preview(worker, row, opening, result, cx);
    }
    fn review_pin(v: &View) -> DeleteReviewPin {
        v.dot_delete_draft.as_ref().unwrap().pin.clone()
    }
    #[::core::prelude::v1::test]
    fn native_delete_review_exact_replacement_and_scope() {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise)
            .unwrap()
            .join()
            .unwrap();
    }
    fn exercise() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut ids = vec![];
        for suffix in ["a", "b"] {
            let mut a = Account::new(
                &format!("Fixture {suffix}"),
                Provider::Dot,
                Provider::Dot.default_url(),
                "",
            )
            .unwrap();
            a.remote_profile = Some(format!("primary-{suffix}"));
            a.remote_room = Some(format!("primary-room-{suffix}"));
            ids.push(a.id);
            data.add_account(a).unwrap();
        }
        let (a, b) = (ids[0], ids[1]);
        store.save(&data).unwrap();
        let baseline = std::fs::read(&path).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
        let mut cx = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        let opening = cx.update(move |cx| {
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
                    let view = cx.new(move |cx| {
                        let mut v = View::new(store, data, w, cx);
                        // Install the transport-blocking fixture before any click.
                        v.dot_delete_fixture = Some(DeleteUiFixture::default());
                        v
                    });
                    *capture.borrow_mut() = Some(view.clone());
                    view
                },
            )
        });
        cx.run_until_parked();
        let window = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        let click_preview = |w: &mut Window, key: &str, cx: &mut App| {
            w.render_frame(cx);
            let key = SharedString::from(key.to_owned());
            crate::reveal_inspector_section(w, key.clone(), cx);
            assert!(w.find(key.clone()).visible());
            w.click(key, cx);
            assert!(
                view.read(cx)
                    .dot_delete_fixture
                    .as_ref()
                    .unwrap()
                    .pending
                    .is_some()
            );
        };
        let click_review = |w: &mut Window, key: &'static str, cx: &mut App| {
            w.render_frame(cx);
            crate::reveal_inspector_section(w, key, cx);
            w.click(key, cx);
        };
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click(SharedString::from(format!("account-{a}")), cx);
            view.update(cx, |v, cx| {
                v.credentials.set(a, FIRST_SECRET.into()).unwrap();
                assert!(v.open_inspector_pane(a, DotPane::Library, w, cx));
                v.inspector = true;
                install_fixture_library(v, a, FIRST_SECRET);
                cx.notify();
            });
            click_preview(w, "review-delete-page-page-a", cx);
            let first = view.update(cx, |v, cx| {
                finish_preview(v, FIRST_SECRET, cx);
                review_pin(v)
            });
            click_preview(w, "review-delete-page-page-b", cx);
            let second = view.update(cx, |v, cx| {
                finish_preview(v, FIRST_SECRET, cx);
                let second = review_pin(v);
                assert_eq!(second.row.row.id(), "page-b");
                assert!(!v.apply_dot_delete(&first, w, cx));
                assert!(!v.cancel_dot_delete(&first, w, cx));
                assert!(review_pin(v) == second);
                assert!(v.dot_delete_fixture.as_ref().unwrap().claims.is_empty());
                second
            });
            // An identical second review is a distinct explicit opening;
            // old confirm/cancel cannot consume it despite equal target SHA.
            click_preview(w, "review-delete-page-page-b", cx);
            let third = view.update(cx, |v, cx| {
                finish_preview(v, FIRST_SECRET, cx);
                let third = review_pin(v);
                assert_eq!(third.target_digest, second.target_digest);
                assert_ne!(third.opening, second.opening);
                assert!(!v.apply_dot_delete(&second, w, cx));
                assert!(!v.cancel_dot_delete(&second, w, cx));
                assert!(review_pin(v) == third);
                third
            });
            click_review(w, "delete-page-cancel", cx);
            assert!(view.read(cx).dot_delete_draft.is_none());
            // The pending async preflight crosses a pane ABA. Its own lease
            // retires but must not publish a review into the new opening.
            click_preview(w, "review-delete-page-page-a", cx);
            view.update(cx, |v, cx| {
                assert!(v.open_inspector_pane(a, DotPane::Profiles, w, cx));
                assert!(v.open_inspector_pane(a, DotPane::Library, w, cx));
                install_fixture_library(v, a, FIRST_SECRET);
                finish_preview(v, FIRST_SECRET, cx);
                assert!(v.dot_delete_draft.is_none() && !v.busy.contains_key(&a));
            });
            click_preview(w, "review-delete-page-page-a", cx);
            view.update(cx, |v, cx| {
                v.navigate(Selection::Account(b), w, cx);
                v.navigate(Selection::Account(a), w, cx);
                assert!(v.open_inspector_pane(a, DotPane::Library, w, cx));
                install_fixture_library(v, a, FIRST_SECRET);
                finish_preview(v, FIRST_SECRET, cx);
                assert!(v.dot_delete_draft.is_none() && !v.busy.contains_key(&a));
            });
            click_preview(w, "review-delete-page-page-a", cx);
            view.update(cx, |v, cx| {
                // Synthetic generation replacement bypasses normal busy
                // admission only to exercise the worker callback fence.
                v.credentials.set(a, SECOND_SECRET.into()).unwrap();
                install_fixture_library(v, a, SECOND_SECRET);
                finish_preview(v, FIRST_SECRET, cx);
                assert!(v.dot_delete_draft.is_none() && !v.busy.contains_key(&a));
            });
            click_preview(w, "review-delete-page-page-a", cx);
            view.update(cx, |v, cx| {
                // A detached prior completion must not retire a replacement
                // worker in the shared busy map, even with identical scope.
                let replacement = Arc::new(AtomicBool::new(false));
                v.busy.insert(a, replacement.clone());
                finish_preview(v, SECOND_SECRET, cx);
                assert!(v.dot_delete_draft.is_none());
                assert!(
                    v.busy
                        .get(&a)
                        .is_some_and(|flag| Arc::ptr_eq(flag, &replacement))
                );
                v.busy.remove(&a);
            });
            click_preview(w, "review-delete-page-page-b", cx);
            let fresh = view.update(cx, |v, cx| {
                finish_preview(v, SECOND_SECRET, cx);
                let fresh = review_pin(v);
                assert!(!v.apply_dot_delete(&third, w, cx));
                assert!(!v.cancel_dot_delete(&third, w, cx));
                assert!(review_pin(v) == fresh);
                fresh
            });
            click_review(w, "delete-page-confirm", cx);
            view.update(cx, |v, cx| {
                assert!(v.dot_delete_draft.is_none());
                assert_eq!(v.dot_delete_fixture.as_ref().unwrap().claims.len(), 1);
                assert!(v.dot_delete_fixture.as_ref().unwrap().claims[0] == fresh);
                assert!(!v.apply_dot_delete(&fresh, w, cx));
                assert!(v.open_inspector_pane(a, DotPane::Profiles, w, cx));
                v.dots
                    .insert(a, conclave::dot::parse_roster(&profiles()).unwrap());
                cx.notify();
            });
            click_preview(w, "review-delete-profile-profile-b", cx);
            let profile = view.update(cx, |v, cx| {
                finish_preview(v, SECOND_SECRET, cx);
                let profile = review_pin(v);
                assert!(!v.apply_dot_delete(&fresh, w, cx));
                assert!(!v.cancel_dot_delete(&fresh, w, cx));
                assert!(review_pin(v) == profile);
                profile
            });
            click_review(w, "delete-profile-confirm", cx);
            view.update(cx, |v, cx| {
                assert!(v.dot_delete_draft.is_none());
                assert_eq!(v.dot_delete_fixture.as_ref().unwrap().claims.len(), 2);
                assert!(v.dot_delete_fixture.as_ref().unwrap().claims[1] == profile);
                assert!(v.busy.is_empty());
                // Same group owner and account but a replacement member
                // epoch cannot reuse old management review evidence. This
                // synthetic mutation lives entirely within this update and
                // never starts a group observer or changes the Store.
                let original = v.data.clone();
                let group = v
                    .data
                    .create_owned_room("fixture group", vec![a], RoomMode::Manual)
                    .unwrap();
                v.group_management = true;
                v.dot_pane = DotPane::Library;
                v.workbench_section_closed = None;
                install_fixture_library(v, a, SECOND_SECRET);
                let row =
                    DeleteUiRow::Page(v.dot_library_observed.as_ref().unwrap().items[0].clone());
                let member_pin = v.dot_delete_row_pin(a, &row).unwrap();
                v.preview_dot_delete(&member_pin, w, cx);
                finish_preview(v, SECOND_SECRET, cx);
                let member_review = review_pin(v);
                assert_eq!(member_review.row.scope.owner, RoomOwner::Group(group));
                let room = v
                    .data
                    .rooms
                    .iter_mut()
                    .find(|room| room.id == group)
                    .unwrap();
                let joined = room.member_epoch(a).unwrap().joined_at_ms;
                room.member_epochs.insert(
                    a,
                    MemberEpoch {
                        id: Id::new_v4(),
                        joined_at_ms: joined,
                    },
                );
                assert!(!v.apply_dot_delete(&member_review, w, cx));
                assert!(!v.cancel_dot_delete(&member_review, w, cx));
                v.invalidate_dot_delete_review();
                assert!(v.dot_delete_draft.is_none());
                assert_eq!(v.dot_delete_fixture.as_ref().unwrap().claims.len(), 2);
                v.data = original;
                v.group_management = false;
                cx.notify();
            });
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(std::fs::read(path).unwrap(), baseline);
    }
}

//! Explicit reversible local retirement. No provider call, file deletion,
//! credential installation, schedule change or active conversation navigation.
use super::*;
use conclave::account_lifecycle::{LifecycleReview, LifecycleState};
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, dialog::DialogId};
use std::rc::Rc;

#[derive(Clone, PartialEq, Eq)]
struct ArchiveRowPin {
    account: Account,
    revision: Option<Id>,
    archived: bool,
    generation: Option<Id>,
    origin: account_create::AddOrigin,
}
pub(super) struct AccountLifecycleDialog {
    handle: DialogId,
    pin: ArchiveRowPin,
    review: LifecycleReview,
}
pub(super) struct ArchivedHistoryDialog {
    handle: DialogId,
    opening: Id,
    pin: ArchiveRowPin,
    count: usize,
    pages: Vec<usize>,
    page: Id,
    scroll: ScrollHandle,
}
const HISTORY_ROWS: usize = 20;
const HISTORY_TEXT_BYTES: usize = conclave::model::MAX_TEXT;

// No saved-session body without exact original route deletion provenance.
// The current transcript has its exact historical direct-scope tombstones.
fn history_start(state: &Snapshot, id: Id, end: usize) -> Option<usize> {
    let rows = state.messages(id);
    if end > rows.len() {
        return None;
    }
    let deletion = state.dot_direct_deletion_index(id);
    let mut start = end;
    let mut bytes = 0usize;
    while start > 0 && end - start < HISTORY_ROWS {
        let row = conclave::export::current_direct_transcript_row(&deletion, &rows[start - 1]);
        let next = bytes.saturating_add(row.text.len());
        if next > HISTORY_TEXT_BYTES && start < end {
            break;
        }
        bytes = next;
        start -= 1;
    }
    Some(start)
}
impl View {
    pub(super) fn archive_used_direct_account(&self, id: Id) -> bool {
        self.data
            .active_account(id, conclave::active_route::RouteUse::Direct)
            .is_ok_and(|a| a.account().provider == Provider::Dot)
            && conclave::account_remove_unused::unused_dot_account(&self.data, id, &BTreeSet::new())
                .is_err()
    }
    fn archive_row_pin(&self, id: Id, cx: &App) -> Option<ArchiveRowPin> {
        if !self.app_settings_account_visible(id, cx)
            || !self.app_settings_open
            || self.adding
            || self.room_creating
            || self.vault_busy
            || self.command_palette.is_some()
            || self.workbench_tool.is_some()
            || self.saved_document.is_some()
        {
            return None;
        }
        let account = self.data.account(id).ok()?;
        if account.provider != Provider::Dot || self.data.require_direct_owner(id).is_err() {
            return None;
        }
        let archived = self.data.is_account_archived(id);
        if !archived && !self.archive_used_direct_account(id) {
            return None;
        }
        Some(ArchiveRowPin {
            account: account.clone(),
            revision: self.data.account_lifecycle_revision(id).ok()?,
            archived,
            generation: self.credentials.generation(id),
            origin: self.current_add_origin(cx),
        })
    }
    fn archive_row_current(&self, pin: &ArchiveRowPin, cx: &App) -> bool {
        self.archive_row_pin(pin.account.id, cx).as_ref() == Some(pin)
    }
    pub(super) fn lifecycle_settings_actions(
        &self,
        id: Id,
        name: &str,
        disabled: bool,
        weak: &WeakEntity<View>,
        cx: &App,
    ) -> Option<AnyElement> {
        let pin = Rc::new(self.archive_row_pin(id, cx)?);
        let current = self.account_lifecycle_runtime_idle(id, cx);
        let owner = weak.clone();
        let review_pin = pin.clone();
        let archived = pin.archived;
        let command = if archived {
            "Review restore"
        } else {
            "Review archive"
        };
        Some(h_flex().gap_1().items_center().flex_wrap()
            .when(archived,|row|{
                let history_owner=owner.clone();let history_pin=pin.clone();
                row.child(Button::new(SharedString::from(format!("app-account-history-{id}"))).small().label("Read local history")
                    .accessibility_label(format!("Read local archived history for {name}"))
                    .disabled(disabled).on_click(app_settings::settings_click(&history_owner,move|v,w,cx|v.open_archived_history(&history_pin,w,cx))))
            })
            .child(Button::new(SharedString::from(format!("app-account-{}-{id}",if archived{"restore"}else{"archive"}))).small().ghost().label(command)
                .accessibility_label(format!("{command}: {name}"))
                .tooltip(if archived {"Restore the local account only. No connection or schedule is started."}else{"Retain all local records; finish active work, pause schedules and resolve unsent drafts first."})
                .disabled(disabled||!current).on_click(app_settings::settings_click(&owner,move|v,w,cx|v.open_account_lifecycle(&review_pin,w,cx))))
            .into_any_element())
    }
    fn open_account_lifecycle(
        &mut self,
        pin: &ArchiveRowPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.account_lifecycle_dialog.is_some()
            || self.archived_history_dialog.is_some()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || !self.archive_row_current(pin, cx)
        {
            return;
        }
        let id = pin.account.id;
        let Some(protected) = self
            .archive_runtime_scope(id, cx)
            .filter(|set| !set.contains(&id))
        else {
            return;
        };
        let target = if pin.archived {
            LifecycleState::Active
        } else {
            LifecycleState::Archived
        };
        let review = match LifecycleReview::prepare(
            &self.data,
            &self.credentials,
            id,
            target,
            &protected,
        ) {
            Ok(r) => r,
            Err(e) => {
                self.status = format!(
                    "Local lifecycle review unavailable: {e}. Finish local work, pause schedules, and resolve unsent items first."
                );
                cx.notify();
                return;
            }
        };
        let review_id = review.id();
        let summary = review.summary();
        let name = review.account().name.clone();
        let restoring = target == LifecycleState::Active;
        let weak = cx.weak_entity();
        let opening = Rc::new(std::cell::Cell::new(None));
        let opened = opening.clone();
        let handle=w.open_dialog(cx,move|dialog,window,app|{
            let Some(handle)=opened.get() else{return dialog;};
            let Some(entity)=weak.upgrade() else{return dialog;};
            let ready=entity.read(app).account_lifecycle_review_current(handle,review_id,app);
            let cancel=weak.clone();let confirm=weak.clone();let closed=weak.clone();
            dialog.title(if restoring {"Review local account restore"}else{"Review local account archive"}).width(window.rem_size()*34.).overlay_closable(false)
                .child(v_flex().id("account-lifecycle-review").gap_2().min_h_0().max_h(window.viewport_size().height*0.55).overflow_y_scroll().test_support()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(name.clone()))
                    .child(div().text_xs().child(format!("Local account: {id}")))
                    .child(div().text_sm().child(if restoring {"Make this local account available again. It will stay in Settings until you explicitly select it. No observer, schedule, retry, connection or credential installation is started."}else{"Remove this local account from active chat routes and selectors, without deleting it. Its profile/room reservation and local pin/section preferences stay intact. No remote delete, sign-out or revocation."}))
                    .child(div().text_sm().child(format!("Retain {} current and {} saved messages ({} Unknown).",summary.messages,summary.saved_messages,summary.unknown_messages)))
                    .child(div().text_sm().child(format!("Retain {} Native runs ({} unknown/incomplete), {} schedules ({} Unknown runs).",summary.retained_native_runs,summary.unknown_native_runs,summary.retained_schedules,summary.unknown_schedule_runs)))
                    .child(div().text_sm().child("Unknown outcomes stay unresolved. No history, attachments, notes, facts, schedules or run evidence are removed or rewritten."))
                    .child(div().text_sm().child(if summary.session_credential_present {"Existing in-memory session credential is retained unchanged; it is dormant while archived. No new credential is installed. The encrypted vault is unchanged."}else{"No session credential is present. No credential is installed or removed; the encrypted vault is unchanged."}))
                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).child("Compatibility: save a separate workspace backup before confirming. Older strict Conclave versions cannot open the new lifecycle record, even after restoring this account."))
                    .when(!ready,|body|body.child(div().text_sm().text_color(app.theme().danger).child("The review expired; cancel and review current state."))))
                .footer(h_flex().gap_2().flex_wrap()
                    .child(Button::new("account-lifecycle-cancel").label("Cancel").on_click(move|_,w,app|{let _=cancel.update(app,|v,cx|v.close_account_lifecycle(handle,w,cx));}))
                    .child(Button::new("account-lifecycle-confirm").primary().label(if restoring{"Restore locally"}else{"Archive locally"}).disabled(!ready).on_click(move|_,w,app|{let _=confirm.update(app,|v,cx|v.confirm_account_lifecycle_review(handle,review_id,w,cx));})))
                .on_close(move|_,_,app|{let _=closed.update(app,|v,cx|{if v.account_lifecycle_dialog.as_ref().is_some_and(|d|d.handle==handle){v.account_lifecycle_dialog=None;cx.notify();}});})
        });
        opening.set(Some(handle));
        self.account_lifecycle_dialog = Some(AccountLifecycleDialog {
            handle,
            pin: pin.clone(),
            review,
        });
        cx.notify();
    }
    fn account_lifecycle_review_current(&self, handle: DialogId, id: Id, cx: &App) -> bool {
        self.account_lifecycle_dialog.as_ref().is_some_and(|d| {
            d.handle == handle
                && d.review.id() == id
                && self.archive_row_current(&d.pin, cx)
                && self
                    .archive_runtime_scope(d.pin.account.id, cx)
                    .is_some_and(|protected| {
                        !protected.contains(&d.pin.account.id)
                            && d.review
                                .same_scope(&self.data, &self.credentials, &protected)
                    })
        })
    }
    fn close_account_lifecycle(
        &mut self,
        handle: DialogId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .account_lifecycle_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle)
        {
            self.account_lifecycle_dialog = None;
            w.close_dialog_by_id(handle, cx);
            cx.notify();
        }
    }
    fn confirm_account_lifecycle_review(
        &mut self,
        handle: DialogId,
        review_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self
            .account_lifecycle_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle && d.review.id() == review_id)
        {
            return;
        }
        if !self.account_lifecycle_review_current(handle, review_id, cx) {
            self.status = "Local lifecycle review expired; nothing changed.".into();
            self.close_account_lifecycle(handle, w, cx);
            return;
        }
        let Some(dialog) = self.account_lifecycle_dialog.take() else {
            return;
        };
        let id = dialog.pin.account.id;
        let target = dialog.review.target();
        let Some(protected) = self
            .archive_runtime_scope(id, cx)
            .filter(|set| !set.contains(&id))
        else {
            w.close_dialog_by_id(handle, cx);
            cx.notify();
            return;
        };
        let outcome = self.store.confirm_account_lifecycle(
            &mut self.data,
            &self.credentials,
            dialog.review,
            review_id,
            &protected,
        );
        w.close_dialog_by_id(handle, cx);
        match outcome {
            Ok(()) => {
                self.invalidate_account_lifecycle_runtime(id, w, cx);
                self.status=if target==LifecycleState::Archived{"Account archived locally; all records retained. No remote operation."}else{"Account restored locally. Select it explicitly when ready; no connection or schedule started."}.into();
            }
            Err(error) => {
                self.status = format!(
                    "Local lifecycle change not confirmed: {error}. Verify workspace before retrying."
                )
            }
        }
        cx.notify();
    }
    fn open_archived_history(
        &mut self,
        pin: &ArchiveRowPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !pin.archived
            || !self.archive_row_current(pin, cx)
            || self.account_lifecycle_dialog.is_some()
            || self.archived_history_dialog.is_some()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
        {
            return;
        }
        let count = self.data.messages(pin.account.id).len();
        let opening_id = Id::new_v4();
        let weak = cx.weak_entity();
        let opening = Rc::new(std::cell::Cell::new(None));
        let opened = opening.clone();
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let Some(handle) = opened.get() else {
                return dialog;
            };
            let Some(entity) = weak.upgrade() else {
                return dialog;
            };
            let v = entity.read(app);
            let Some(d) = v
                .archived_history_dialog
                .as_ref()
                .filter(|d| d.handle == handle && d.opening == opening_id)
            else {
                return dialog;
            };
            let current = v.archived_history_current(d, app);
            let end = d.pages.last().copied().unwrap_or(0);
            let start = if current {
                history_start(&v.data, d.pin.account.id, end)
            } else {
                None
            };
            let page = d.page;
            let can_newer = current && d.pages.len() > 1;
            let old_than = start.unwrap_or(0);
            let body = v.archived_history_body(d, start, window.viewport_size().height * 0.55, app);
            let older = weak.clone();
            let newer = weak.clone();
            let close = weak.clone();
            let closed = weak.clone();
            dialog
                .title("Archived local history · read-only")
                .width(window.rem_size() * 38.)
                .overlay_closable(false)
                .child(body)
                .footer(
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .child(
                            Button::new("archived-history-newer")
                                .label("Newer")
                                .disabled(!can_newer)
                                .on_click(move |_, _, app| {
                                    let _ = newer.update(app, |v, cx| {
                                        v.step_archived_history(
                                            handle, opening_id, page, end, old_than, false, cx,
                                        )
                                    });
                                }),
                        )
                        .child(
                            Button::new("archived-history-older")
                                .label("Older")
                                .disabled(!current || old_than == 0)
                                .on_click(move |_, _, app| {
                                    let _ = older.update(app, |v, cx| {
                                        v.step_archived_history(
                                            handle, opening_id, page, end, old_than, true, cx,
                                        )
                                    });
                                }),
                        )
                        .child(
                            Button::new("archived-history-close")
                                .label("Close")
                                .on_click(move |_, w, app| {
                                    let _ = close.update(app, |v, cx| {
                                        v.close_archived_history(handle, w, cx)
                                    });
                                }),
                        ),
                )
                .on_close(move |_, _, app| {
                    let _ = closed.update(app, |v, cx| {
                        if v.archived_history_dialog
                            .as_ref()
                            .is_some_and(|d| d.handle == handle)
                        {
                            v.archived_history_dialog = None;
                            cx.notify();
                        }
                    });
                })
        });
        opening.set(Some(handle));
        self.archived_history_dialog = Some(ArchivedHistoryDialog {
            handle,
            opening: opening_id,
            pin: pin.clone(),
            count,
            pages: vec![count],
            page: Id::new_v4(),
            scroll: ScrollHandle::new(),
        });
        cx.notify();
    }
    fn archived_history_current(&self, d: &ArchivedHistoryDialog, cx: &App) -> bool {
        d.pin.archived
            && self.archive_row_current(&d.pin, cx)
            && self.data.messages(d.pin.account.id).len() == d.count
    }
    fn archived_history_body(
        &self,
        d: &ArchivedHistoryDialog,
        start: Option<usize>,
        height: Pixels,
        cx: &App,
    ) -> AnyElement {
        let mut body = v_flex()
            .id("archived-history-body")
            .gap_2()
            .min_h_0()
            .min_w_0()
            .max_h(height)
            .overflow_y_scroll()
            .track_scroll(&d.scroll)
            .test_support();
        let Some(start) = start else {
            return body
                .child("Local history scope changed. Close and reopen it.")
                .into_any_element();
        };
        let end = d.pages.last().copied().unwrap_or(0);
        let id = d.pin.account.id;
        let saved = self
            .data
            .saved_sessions
            .values()
            .filter(|s| s.account == id);
        let saved_count = saved.clone().count();
        let saved_rows: usize = saved.map(|s| s.messages.len()).sum();
        body=body.child(div().font_weight(FontWeight::SEMIBOLD).child(d.pin.account.name.clone()))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(if end==0{"No current local transcript.".to_owned()}else{format!("Current local transcript: {}–{} of {}",start+1,end,d.count)}))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("{saved_count} saved transcripts ({saved_rows} messages) remain preserved. Their original deletion route cannot be established here, so saved text is not opened in this panel.")));
        let deletion = self.data.dot_direct_deletion_index(id);
        body.children(self.data.messages(id)[start..end].iter().map(|m| {
            let row = conclave::export::current_direct_transcript_row(&deletion, m);
            let text = if row.text.is_empty() {
                "No text in this local record.".to_owned()
            } else {
                row.text.clone()
            };
            v_flex()
                .id(SharedString::from(format!(
                    "archived-history-row-{}",
                    row.id
                )))
                .gap_1()
                .min_w_0()
                .border_b_1()
                .border_color(cx.theme().border)
                .py_2()
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!("{:?} · {:?}", row.role, row.delivery)),
                )
                .child(div().text_sm().child(text.clone().test_text(text)))
                .test_support()
        }))
        .into_any_element()
    }
    #[allow(clippy::too_many_arguments)]
    fn step_archived_history(
        &mut self,
        handle: DialogId,
        opening: Id,
        page: Id,
        end: usize,
        start: usize,
        older: bool,
        cx: &mut Context<Self>,
    ) {
        let current = self.archived_history_dialog.as_ref().is_some_and(|d| {
            d.handle == handle
                && d.opening == opening
                && d.page == page
                && d.pages.last() == Some(&end)
                && self.archived_history_current(d, cx)
                && history_start(&self.data, d.pin.account.id, end) == Some(start)
        });
        if !current {
            return;
        }
        let d = self.archived_history_dialog.as_mut().unwrap();
        if older && start > 0 {
            d.pages.push(start);
        } else if !older && d.pages.len() > 1 {
            d.pages.pop();
        } else {
            return;
        }
        d.page = Id::new_v4();
        d.scroll = ScrollHandle::new();
        cx.notify();
    }
    fn close_archived_history(&mut self, handle: DialogId, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .archived_history_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle)
        {
            self.archived_history_dialog = None;
            w.close_dialog_by_id(handle, cx);
            cx.notify();
        }
    }
    pub(super) fn close_account_lifecycle_dialogs(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(handle) = self.account_lifecycle_dialog.as_ref().map(|d| d.handle) {
            self.close_account_lifecycle(handle, w, cx);
        }
        if let Some(handle) = self.archived_history_dialog.as_ref().map(|d| d.handle) {
            self.close_archived_history(handle, w, cx);
        }
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, time::Duration};

    #[::core::prelude::v1::test]
    fn native_local_archive_restore_review_and_read_only_history_restart() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            std::thread::Builder::new()
                .name(format!("archive-ui-{width}"))
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise(width, height))
                .unwrap()
                .join()
                .unwrap();
        }
    }
    fn launch(
        store: Store,
        data: Snapshot,
        width: f32,
        height: f32,
    ) -> (
        gpui_kit::HeadlessAppContext,
        gpui_kit::AnyWindowHandle,
        Entity<View>,
    ) {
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
        (app, window, view)
    }
    fn show_settings(
        app: &mut gpui_kit::HeadlessAppContext,
        window: gpui_kit::AnyWindowHandle,
        view: &Entity<View>,
    ) {
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click("app-settings-open", cx);
            crate::app_settings::click_settings_page(w, "ChatGPT Dot accounts", cx);
            let state = view.read(cx).app_settings_state.clone();
            state.update(cx, |s, cx| s.set_query("ArchiveFixture", w, cx));
        })
        .unwrap();
        app.run_until_parked();
    }
    fn without_lifecycle(data: &Snapshot) -> serde_json::Value {
        let mut value = serde_json::to_value(data).unwrap();
        value.as_object_mut().unwrap().remove("account_lifecycle");
        value
    }
    fn exercise(width: f32, height: f32) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut account = Account::new(
            "ArchiveFixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some("fixture-profile".into());
        account.remote_room = Some("fixture-room".into());
        let aid = account.id;
        data.add_account(account.clone()).unwrap();
        let fresh = Account::new(
            "UnusedFixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let unused = fresh.id;
        data.add_account(fresh).unwrap();
        let mut rows = Vec::new();
        for i in 0..25 {
            let mut m = Message::new(
                Role::Assistant,
                format!("Historical local message {i}"),
                None,
                Delivery::Accepted,
            )
            .unwrap();
            m.remote_id = Some(format!("archive-row-{i}"));
            rows.push(data.append(aid, m).unwrap());
        }
        let mut deleted = Message::new(
            Role::Assistant,
            "DELETED CURRENT PRIVATE SENTINEL".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        deleted.remote_id = Some("archive-deleted".into());
        let deleted = data.append(aid, deleted).unwrap();
        data.merge_dot_page(
            aid,
            conclave::dot::tombstone_page_for_desktop_fixture(&account, "archive-deleted").unwrap(),
        )
        .unwrap();
        data.append(
            aid,
            Message::new(
                Role::User,
                "Retained Unknown message".into(),
                None,
                Delivery::Unknown,
            )
            .unwrap(),
        )
        .unwrap();
        data.saved_sessions.insert(
            format!("{aid}:remote:old-room"),
            conclave::Conversation {
                account: aid,
                messages: vec![
                    Message::new(
                        Role::Assistant,
                        "SAVED ROUTE NOT OPENED".into(),
                        None,
                        Delivery::Accepted,
                    )
                    .unwrap(),
                ],
            },
        );
        data.set_account_pinned(aid, true).unwrap();
        store.save(&data).unwrap();
        let before = without_lifecycle(&data);
        let baseline = std::fs::read(&path).unwrap();
        let (mut app, window, view) = launch(store, data, width, height);
        app.update_window(window, |_, _, cx| {
            view.update(cx, |v, cx| {
                v.credentials
                    .set(aid, "synthetic-dormant-lifecycle-only".into())
                    .unwrap();
                cx.notify();
                assert!(v.archive_used_direct_account(aid));
                assert!(!v.archive_used_direct_account(unused));
            })
        })
        .unwrap();
        show_settings(&mut app, window, &view);
        let node = |prefix: &str| SharedString::from(format!("app-account-{prefix}-{aid}"));
        let old = app
            .update_window(window, |_, w, cx| {
                w.render_frame(cx);
                let button = node("archive");
                assert!(w.find(button.clone()).visible());
                assert_ne!(w.find(button.clone()).disabled(), Some(true));
                w.click(button, cx);
                w.render_frame(cx);
                assert!(w.find("account-lifecycle-review").visible());
                let d = view.read(cx).account_lifecycle_dialog.as_ref().unwrap();
                let summary = d.review.summary();
                assert_eq!(summary.messages, 27);
                assert_eq!(summary.saved_messages, 1);
                assert_eq!(summary.unknown_messages, 1);
                assert!(summary.session_credential_present);
                let old = (d.handle, d.review.id());
                w.click("account-lifecycle-cancel", cx);
                assert!(view.read(cx).account_lifecycle_dialog.is_none());
                assert!(!view.read(cx).data.is_account_archived(aid));
                assert_eq!(std::fs::read(&path).unwrap(), baseline);
                old
            })
            .unwrap();
        app.advance_clock(Duration::from_secs(1));
        app.run_until_parked();
        let generation = app
            .update_window(window, |_, w, cx| {
                w.render_frame(cx);
                w.click(node("archive"), cx);
                w.render_frame(cx);
                let d = view.read(cx).account_lifecycle_dialog.as_ref().unwrap();
                let (handle, review_id) = (d.handle, d.review.id());
                assert_ne!(review_id, old.1);
                view.update(cx, |v, cx| {
                    v.confirm_account_lifecycle_review(old.0, old.1, w, cx)
                });
                assert!(
                    view.read(cx)
                        .account_lifecycle_dialog
                        .as_ref()
                        .is_some_and(|d| d.handle == handle && d.review.id() == review_id)
                );
                assert_eq!(std::fs::read(&path).unwrap(), baseline);
                let generation = view.read(cx).credentials.generation(aid);
                w.render_frame(cx);
                assert_ne!(w.find("account-lifecycle-confirm").disabled(), Some(true));
                w.click("account-lifecycle-confirm", cx);
                let v = view.read(cx);
                assert!(v.data.is_account_archived(aid));
                assert!(v.app_settings_open);
                assert!(v.selection == Selection::Workspace);
                assert_eq!(v.credentials.generation(aid), generation);
                assert!(v.credentials.contains(aid));
                assert!(v.busy.is_empty());
                assert_eq!(without_lifecycle(&v.data), before);
                generation
            })
            .unwrap();
        app.advance_clock(Duration::from_secs(1));
        app.run_until_parked();
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert!(
                w.try_find(node("open")).is_none()
                    && w.try_find(node("settings")).is_none()
                    && w.try_find(node("archive")).is_none()
            );
            assert!(w.find(node("history")).visible());
            w.click(node("history"), cx);
            w.render_frame(cx);
            assert!(w.find("archived-history-body").visible());
            assert!(view.read(cx).archived_history_dialog.is_some());
            let target = SharedString::from(format!("archived-history-row-{deleted}"));
            for _ in 0..12 {
                if w.try_find(target.clone()).is_some_and(|r| r.visible()) {
                    break;
                }
                w.scroll(
                    "archived-history-body",
                    ScrollDelta::Pixels(point(px(0.), px(-250.))),
                    cx,
                );
                w.render_frame(cx);
            }
            assert!(w.find(target).visible());
            let texts = gpui_kit::base::test_support::texts(w);
            assert!(
                texts
                    .iter()
                    .any(|t| t.visible() && t.text() == conclave::export::REMOTE_DELETED_NOTICE)
            );
            assert!(
                texts
                    .iter()
                    .all(|t| !t.text().contains("DELETED CURRENT PRIVATE SENTINEL")
                        && !t.text().contains("SAVED ROUTE NOT OPENED"))
            );
            let d = view.read(cx).archived_history_dialog.as_ref().unwrap();
            let old_page = (
                d.handle,
                d.opening,
                d.page,
                *d.pages.last().unwrap(),
                history_start(&view.read(cx).data, aid, *d.pages.last().unwrap()).unwrap(),
            );
            w.click("archived-history-older", cx);
            w.render_frame(cx);
            assert_eq!(
                view.read(cx)
                    .archived_history_dialog
                    .as_ref()
                    .unwrap()
                    .pages
                    .len(),
                2
            );
            view.update(cx, |v, cx| {
                v.step_archived_history(
                    old_page.0, old_page.1, old_page.2, old_page.3, old_page.4, true, cx,
                )
            });
            assert_eq!(
                view.read(cx)
                    .archived_history_dialog
                    .as_ref()
                    .unwrap()
                    .pages
                    .len(),
                2
            );
            assert!(
                w.try_find(SharedString::from(format!(
                    "archived-history-row-{}",
                    rows[0]
                )))
                .is_some()
            );
            w.click("archived-history-newer", cx);
            w.render_frame(cx);
            assert_eq!(
                view.read(cx)
                    .archived_history_dialog
                    .as_ref()
                    .unwrap()
                    .pages
                    .len(),
                1
            );
            w.click("archived-history-close", cx);
            let v = view.read(cx);
            assert!(v.archived_history_dialog.is_none());
            assert!(v.selection == Selection::Workspace);
            assert_eq!(v.credentials.generation(aid), generation);
            assert!(v.busy.is_empty());
        })
        .unwrap();
        app.advance_clock(Duration::from_secs(1));
        app.run_until_parked();
        // Close the original app and its locked workspace. A fresh native
        // View reopens the actual persisted archive, with no session token.
        drop(view);
        drop(app);
        let store = Store::new(path.clone()).lock().unwrap();
        let persisted = store.load().unwrap();
        assert!(persisted.is_account_archived(aid));
        assert_eq!(without_lifecycle(&persisted), before);
        let (mut app, window, view) = launch(store, persisted, width, height);
        show_settings(&mut app, window, &view);
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert!(view.read(cx).credentials.is_empty());
            assert!(w.find(node("restore")).visible());
            w.click(node("restore"), cx);
            w.render_frame(cx);
            let d = view.read(cx).account_lifecycle_dialog.as_ref().unwrap();
            assert_eq!(d.review.target(), LifecycleState::Active);
            assert!(!d.review.summary().session_credential_present);
            assert_ne!(w.find("account-lifecycle-confirm").disabled(), Some(true));
            w.click("account-lifecycle-confirm", cx);
            let v = view.read(cx);
            assert!(!v.data.is_account_archived(aid));
            assert!(v.data.account_lifecycle_revision(aid).unwrap().is_some());
            assert!(v.app_settings_open && v.selection == Selection::Workspace);
            assert!(
                v.credentials.is_empty()
                    && v.busy.is_empty()
                    && v.dot_live.is_none()
                    && v.dot_watch.is_none()
            );
            assert_eq!(without_lifecycle(&v.data), before);
            assert!(v.data.is_account_pinned(aid));
            assert_eq!(without_lifecycle(&v.store.load().unwrap()), before);
        })
        .unwrap();
    }
}

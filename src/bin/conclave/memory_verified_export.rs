//! Separate explicitly requested, read-only verified direct-room snapshot.
//! No history merge, remote send, automatic fetch or implicit file write.
use super::*;
use conclave::{
    active_route::RouteUse,
    dot_memory_snapshot::{
        VerifiedFastMemoryDocument, VerifiedFastMemoryPlan, VerifiedMemoryObserved,
    },
};
use gpui_kit::component::WindowExt as _;

#[derive(Clone, PartialEq, Eq)]
struct VerifiedMemoryIntent {
    account: Account,
    generation: Id,
    lifecycle: Option<Id>,
    route_generation: Id,
    settings_generation: Id,
    raw_path: String,
    path_revision: Id,
}
impl VerifiedMemoryIntent {
    fn scope_current(&self, v: &View) -> bool {
        let id = self.account.id;
        v.verified_memory_route(id)
            && v.data
                .active_account_for(&self.account, RouteUse::Direct)
                .is_ok()
            && v.credentials.generation(id) == Some(self.generation)
            && v.data
                .account_lifecycle_revision(id)
                .is_ok_and(|r| r == self.lifecycle)
            && v.profile_switch_route_generation == self.route_generation
            && v.app_settings_scope_generation == self.settings_generation
    }
    fn current(&self, v: &View, cx: &App) -> bool {
        self.scope_current(v)
            && v.dot_memory_path.read(cx).value().as_ref() == self.raw_path
            && v.memory_snapshot_path_revision() == self.path_revision
    }
}
pub(super) struct VerifiedMemoryPending {
    id: Id,
    intent: VerifiedMemoryIntent,
    cancel: Arc<AtomicBool>,
}
pub(super) struct VerifiedMemoryReview {
    id: Id,
    intent: VerifiedMemoryIntent,
    document: VerifiedFastMemoryDocument,
}

impl View {
    fn verified_memory_route(&self, id: Id) -> bool {
        self.selection == Selection::Account(id)
            && self.dot_pane == DotPane::Goals
            && self.details_visible()
            && self.workbench_page == WorkbenchPage::Chat
            && self.workbench_section_closed.is_none()
            && self.saved_document.is_none()
            && self.direct_reader.is_none()
            && self.memory_migration_dialog.is_none()
            && !self.group_management
            && !self.app_settings_open
            && !self.adding
            && !self.room_creating
            && !self.vault_busy
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.credentials.contains(id)
            && self.data.account(id).is_ok_and(|a| {
                a.provider == Provider::Dot && a.remote_profile.is_some() && a.remote_room.is_some()
            })
            && conclave::room_dispatch_fence::require_direct_write_idle(&self.data, id).is_ok()
    }
    fn verified_memory_read_allowed(&self, id: Id) -> bool {
        self.verified_memory_route(id)
            && !self.outbound_session_busy(id, false)
            && self.verified_memory_pending.is_none()
            && self.verified_memory_review.is_none()
            && !self.memory_snapshot_choice_pending()
    }
    fn verified_memory_intent(&self, id: Id, cx: &App) -> Option<VerifiedMemoryIntent> {
        if !self.verified_memory_route(id) {
            return None;
        }
        Some(VerifiedMemoryIntent {
            account: self
                .data
                .active_account(id, RouteUse::Direct)
                .ok()?
                .account()
                .clone(),
            generation: self.credentials.generation(id)?,
            lifecycle: self.data.account_lifecycle_revision(id).ok()?,
            route_generation: self.profile_switch_route_generation,
            settings_generation: self.app_settings_scope_generation,
            raw_path: self.dot_memory_path.read(cx).value().to_string(),
            path_revision: self.memory_snapshot_path_revision(),
        })
    }
    pub(super) fn cancel_verified_memory_export(&mut self) {
        if let Some(pending) = self.verified_memory_pending.take() {
            pending.cancel.store(true, Ordering::Release);
        }
        self.verified_memory_review = None;
    }
    // Called synchronously on route/credential mutations, not just frames.
    // A-B-A changes cannot revive a previously invalidated observation.
    pub(super) fn reconcile_verified_memory_export(&mut self) {
        let pending_stale = self
            .verified_memory_pending
            .as_ref()
            .is_some_and(|pending| !pending.intent.scope_current(self));
        let review_stale = self.verified_memory_review.as_ref().is_some_and(|review| {
            let id = review.document.account_id();
            !review.intent.scope_current(self)
                || self.outbound_session_busy(id, false)
                || !review.document.matches(&self.data, &self.credentials, id)
        });
        if pending_stale || review_stale {
            self.cancel_verified_memory_export();
        }
    }
    pub(super) fn reconcile_verified_memory_path(&mut self, cx: &App) {
        self.reconcile_verified_memory_export();
        self.reconcile_memory_snapshot_choice(cx);
        if self
            .verified_memory_pending
            .as_ref()
            .is_some_and(|p| !p.intent.current(self, cx))
            || self
                .verified_memory_review
                .as_ref()
                .is_some_and(|r| !r.intent.current(self, cx))
        {
            self.cancel_verified_memory_export();
        }
    }
    fn read_verified_memory_export(
        &mut self,
        intent: &VerifiedMemoryIntent,
        action_revision: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = intent.account.id;
        if action_revision != self.memory_snapshot_action_revision()
            || !intent.current(self, cx)
            || !self.verified_memory_read_allowed(id)
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
        {
            return;
        }
        let path = std::path::PathBuf::from(&intent.raw_path);
        let plan = match VerifiedFastMemoryPlan::prepare(&self.data, &self.credentials, id, &path) {
            Ok(plan) => plan,
            Err(e) => {
                self.status = format!("Verified snapshot not read: {e}");
                cx.notify();
                return;
            }
        };
        let pin = plan.worker_pin();
        let Ok(Some(secret)) = pin.credential(&self.data, &self.credentials) else {
            return;
        };
        let operation = Id::new_v4();
        let cancel = pin.cancellation();
        self.busy.insert(id, cancel.clone());
        self.verified_memory_pending = Some(VerifiedMemoryPending {
            id: operation,
            intent: intent.clone(),
            cancel,
        });
        self.status="Reading one verified recent direct-room page and fast memory. No message will be sent; no file written yet.".into();
        cx.notify();
        #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
        if self.verified_memory_fixture_hold {
            // Only the explicit native test enables this branch. Hold
            // the actual pinned plan before any adapter/transport exists.
            assert!(self.verified_memory_fixture_plan.is_none());
            self.verified_memory_fixture_plan = Some((id, operation, plan));
            return;
        }
        let task = cx.background_executor().spawn(async move {
            let result = plan.collect(secret.as_str());
            (plan, result)
        });
        cx.spawn_in(w, async move |weak, cx| {
            let (plan, result) = task.await;
            let _ = weak.update_in(cx, |this, w, cx| {
                this.finish_verified_memory_read(id, operation, plan, result, w, cx);
            });
        })
        .detach();
    }
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    pub(super) fn complete_verified_memory_fixture(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (id, operation, plan) = self
            .verified_memory_fixture_plan
            .take()
            .expect("held synthetic plan");
        let result = plan.collect_desktop_fixture();
        self.finish_verified_memory_read(id, operation, plan, result, w, cx);
    }
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    pub(super) fn fail_verified_memory_challenge_fixture(
        &mut self,
        error: Error,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (id, operation, plan) = self
            .verified_memory_fixture_plan
            .take()
            .expect("held original synthetic plan");
        // Actual original plan, no Adapter or network. Only test-typed error.
        self.finish_verified_memory_read(id, operation, plan, Err(error), w, cx);
    }
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    pub(super) fn verified_memory_fixture_review(&self) -> Option<(Id, &str)> {
        self.verified_memory_review
            .as_ref()
            .map(|r| (r.id, r.document.preview()))
    }
    fn finish_verified_memory_read(
        &mut self,
        id: Id,
        operation: Id,
        plan: VerifiedFastMemoryPlan,
        result: conclave::Result<VerifiedMemoryObserved>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pin = plan.worker_pin();
        let lease = self.busy.get(&id).cloned();
        let prior_status = self.status.clone();
        let exact_pending = self
            .verified_memory_pending
            .as_ref()
            .is_some_and(|pending| {
                pending.id == operation
                    && pending.intent.account.id == id
                    && pin.owns_lease(Some(&pending.cancel))
            });
        let challenged = exact_pending
            && self
                .verified_memory_pending
                .as_ref()
                .is_some_and(|pending| pending.intent.current(self, cx))
            && plan.matches(&self.data, &self.credentials, id)
            && result
                .as_ref()
                .err()
                .is_some_and(|error| self.record_dot_challenge(pin, lease.as_ref(), error));
        let Some(current) = pin.retire_callback(&self.data, &self.credentials, &mut self.busy)
        else {
            return;
        };
        if !exact_pending {
            cx.notify();
            return;
        }
        let pending = self
            .verified_memory_pending
            .take()
            .expect("exact pending operation");
        if challenged {
            let visible = current.is_ok()
                && !w.has_active_dialog(cx)
                && !w.has_active_sheet(cx)
                && !w.has_active_prompt()
                && pending.intent.current(self, cx)
                && !self.outbound_session_busy(id, false)
                && plan.matches(&self.data, &self.credentials, id);
            if visible {
                self.status = if self.dot_challenge_holds.schedule_pause_pending(id) {
                    "Dot challenge reported. Verified snapshot not saved; schedule pause not saved. Automatic scheduled work stays blocked this session. Explicitly pause all enabled schedules for this account before closing or restarting Conclave. Complete verification on the official ChatGPT site if requested. No cached-only fallback or retry.".into()
                } else {
                    "Dot challenge reported. Verified snapshot not saved; automatic observation and schedules paused. Complete verification on the official ChatGPT site if requested. No cached-only fallback or retry.".into()
                };
            } else {
                self.status = prior_status;
            }
            cx.notify();
            return;
        }
        // A stale/cancelled typed marker cannot report a current challenge
        // or overwrite a new view's status. No observation or file follows.
        if matches!(&result, Err(Error::DotChallenge)) {
            cx.notify();
            return;
        }
        let rendered = (|| -> conclave::Result<VerifiedFastMemoryDocument> {
            current?;
            if w.has_active_dialog(cx)
                || w.has_active_sheet(cx)
                || pending.intent.account.id != id
                || !pending.intent.current(self, cx)
                || self.outbound_session_busy(id, false)
                || !plan.matches(&self.data, &self.credentials, id)
            {
                return Err(Error::Conflict);
            }
            plan.finish(result?, &self.data, &self.credentials)
        })();
        self.status = match rendered {
            Ok(document) => {
                self.verified_memory_review = Some(VerifiedMemoryReview {
                    id: operation,
                    intent: pending.intent,
                    document,
                });
                "Review the exact private verified snapshot and destination. Nothing saved.".into()
            }
            Err(e) => format!("Verified snapshot not saved: {e}. No cached-only fallback."),
        };
        cx.notify();
    }
    fn verified_memory_review_current(&self, operation: Id, cx: &App) -> bool {
        self.verified_memory_review.as_ref().is_some_and(|review| {
            let id = review.document.account_id();
            review.id == operation
                && review.intent.account.id == id
                && review.intent.current(self, cx)
                && !self.outbound_session_busy(id, false)
                && review.document.output_path().to_str() == Some(review.intent.raw_path.as_str())
                && review.document.matches(&self.data, &self.credentials, id)
        })
    }
    fn save_verified_memory_export(
        &mut self,
        operation: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.memory_snapshot_choice_pending() {
            return;
        }
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || !self.verified_memory_review_current(operation, cx)
        {
            self.status = "Verified snapshot review expired. Nothing saved.".into();
            cx.notify();
            return;
        }
        let Some(review) = self.verified_memory_review.take() else {
            return;
        };
        self.status=match review.document.save(&self.data,&self.credentials,true){
            Ok(())=>"Private verified Markdown saved to the reviewed new file. No transcript merge or remote send.".into(),
            Err(e)=>format!("Verified snapshot not saved: {e}"),
        };
        cx.notify();
    }
    pub(super) fn verified_memory_export_panel(
        &self,
        id: Id,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let intent = self.verified_memory_intent(id, cx);
        let action_revision = self.memory_snapshot_action_revision();
        v_flex().gap_1()
            .child(div().text_xs().text_color(muted).child(format!("Optional fresh verified direct DM text (one page, up to {} rows and 128 KiB, no pagination). Separate review before saving; no merge or send.",conclave::dot_memory_snapshot::VERIFIED_RECENT_ROOM_LIMIT)))
            .child(Button::new("dot-memory-snapshot-verified").label("Include verified recent room text").disabled(!self.verified_memory_read_allowed(id)||intent.is_none())
                .on_click(cx.listener(move|this,_,w,cx|if let Some(intent)=intent.as_ref(){this.read_verified_memory_export(intent,action_revision,w,cx)})))
            .when_some(self.verified_memory_pending.as_ref(),|p,pending|{
                let operation=pending.id;
                p.child(Button::new("dot-memory-verified-cancel-read").small().label("Cancel verified read")
                    .on_click(cx.listener(move|this,_,_,cx|{
                        if this.verified_memory_pending.as_ref().is_some_and(|p|p.id==operation){
                            this.cancel_verified_memory_export();
                            this.status="Verified read cancelled. No file written.".into();
                            cx.notify();
                        }
                    })))
            })
            .when_some(self.verified_memory_review.as_ref(),|p,review|{
                let operation=review.id;
                let doc=&review.document;
                let report=doc.summary();
                let text=doc.preview();
                let end=text.floor_char_boundary(text.len().min(8192));
                // Always show an excerpt of the actual verified-room
                // section even if global memory occupies the prefix.
                let room_excerpt=text.split_once("\n## Verified recent selected room text — explicit fresh DM read\n")
                    .and_then(|(_,room)| (end<text.len()).then_some(room));
                let room_preview=room_excerpt.map(|room| {
                    let room_end=room.floor_char_boundary(room.len().min(8192));
                    room[..room_end].to_owned()
                });
                p.child(v_flex().id("dot-memory-verified-review").test_support().gap_2().p_2().border_1().border_color(cx.theme().border)
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Review private verified snapshot"))
                    .child(div().text_xs().child(doc.output_path().display().to_string()))
                    .child(div().text_xs().child(format!("{} bytes · {} global rows · {} cached rows · root goal observed: {}",text.len(),doc.memory_count(),doc.local_history_count(),doc.goal_observed())))
                    .child(div().text_xs().child(format!("Verified text: {}; parser skipped {}; deleted {}; nontext/ambiguous {}; budget omitted {}; more observed: {}. Completeness unknown.",report.included,report.skipped_by_parser,report.deleted,report.nontext_or_ambiguous,report.omitted_by_budget,report.has_more)))
                    .child(div().text_xs().text_color(muted).child(if end<text.len(){"Preview first 8 KiB; the complete bounded document is saved."}else{"Complete document preview"}))
                    .child(div().id("dot-memory-verified-preview").max_h(px(180.)).overflow_y_scroll().child(div().text_xs().child(text[..end].to_owned())).test_support())
                    .when_some(room_preview,|p,room|p.child(div().text_xs().text_color(muted).child("Verified room section excerpt (up to 8 KiB)"))
                        .child(div().id("dot-memory-verified-room-excerpt").max_h(px(140.)).overflow_y_scroll().child(div().text_xs().child(room))))
                    .child(Button::new("dot-memory-verified-confirm").primary().label("Save reviewed private .md").disabled(self.memory_snapshot_choice_pending()||!self.verified_memory_review_current(operation,cx))
                        .on_click(cx.listener(move|this,_,w,cx|this.save_verified_memory_export(operation,w,cx))))
                    .child(Button::new("dot-memory-verified-discard").label("Discard preview").on_click(cx.listener(move|this,_,_,cx|{
                        if this.verified_memory_review.as_ref().is_some_and(|r|r.id==operation){
                            this.cancel_verified_memory_export();cx.notify();
                        }
                    }))))
            })
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt as _;
    use std::{cell::RefCell, path::PathBuf, rc::Rc};
    #[::core::prelude::v1::test]
    fn native_verified_memory_exact_painted_and_raw_path_scope() {
        std::thread::Builder::new()
            .name("verified-memory-path-scope".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                let mut cx = gpui_kit::TestAppContext::build(
                    gpui_kit::TestDispatcher::new(0),
                    Some("verified-memory-path-scope"),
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
        let path = dir.path().join("initial.md");
        let alias = format!("{}//initial.md", dir.path().to_str().unwrap());
        assert_eq!(PathBuf::from(&alias), path);
        assert_ne!(alias, path.to_str().unwrap());
        let replacement = dir.path().join("replacement.md");
        let valid = dir.path().join("current.md");
        let workspace = dir.path().join("workspace.json");
        let store = Store::new(workspace.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut a = Account::new(
            "Synthetic verified snapshot",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        a.set_dot_account_id("verified-memory-fixture-workspace")
            .unwrap();
        a.remote_profile = Some("verified-memory-fixture-profile".into());
        a.remote_room = Some("verified-memory-fixture-room".into());
        let id = a.id;
        data.add_account(a).unwrap();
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
                v.verified_memory_fixture_hold = true;
                v.credentials.set(id, "fixture-token".into()).unwrap();
                cx.notify();
            });
        })
        .unwrap();
        cx.run_until_parked();
        let set_path = |cx: &mut gpui_kit::TestAppContext, p: &str| {
            cx.update_window(window, |_, w, app| {
                view.update(app, |v, cx| {
                    v.dot_memory_path.update(cx, |i, cx| i.set_value(p, w, cx))
                })
            })
            .unwrap();
            cx.run_until_parked();
        };
        let click_read = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                crate::reveal_inspector_section(w, "dot-memory-snapshot-verified", app);
                assert_ne!(
                    w.find("dot-memory-snapshot-verified").disabled(),
                    Some(true)
                );
                w.click("dot-memory-snapshot-verified", app);
                let v = view.read(app);
                assert!(v.verified_memory_fixture_plan.is_some());
                assert!(v.busy.contains_key(&id));
            })
            .unwrap();
        };
        let complete = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window, |_, w, app| {
                view.update(app, |v, cx| v.complete_verified_memory_fixture(w, cx))
            })
            .unwrap();
            cx.run_until_parked();
        };
        set_path(cx, path.to_str().unwrap());
        click_read(cx);
        // Distinct real event turns. PathBuf normalizes repeated separators,
        // but user edited the exact visible approved path.
        set_path(cx, &alias);
        set_path(cx, path.to_str().unwrap());
        complete(cx);
        let revived = cx.update(|app| view.read(app).verified_memory_review.is_some());
        cx.update(|app| {
            view.update(app, |v, cx| {
                v.cancel_verified_memory_export();
                cx.notify();
            })
        });
        cx.run_until_parked();
        // Retain the exact previously painted action and then edit its field.
        set_path(cx, path.to_str().unwrap());
        let painted = cx.update(|app| {
            let v = view.read(app);
            (
                v.verified_memory_intent(id, app).unwrap(),
                v.memory_snapshot_action_revision(),
            )
        });
        set_path(cx, replacement.to_str().unwrap());
        let adopted = cx
            .update_window(window, |_, w, app| {
                view.update(app, |v, cx| {
                    v.read_verified_memory_export(&painted.0, painted.1, w, cx);
                    v.verified_memory_fixture_plan.is_some()
                })
            })
            .unwrap();
        if adopted {
            cx.update(|app| view.update(app, |v, _| v.cancel_verified_memory_export()));
            complete(cx);
        }
        assert!(
            !revived && !adopted,
            "raw path ABA revived a held review: {revived}; old painted action adopted replacement path: {adopted}"
        );
        assert!(!path.exists() && !replacement.exists());
        cx.update(|app| {
            let v = view.read(app);
            assert!(
                v.busy.is_empty()
                    && v.verified_memory_pending.is_none()
                    && v.verified_memory_review.is_none()
            );
        });
        // An already reviewed document also expires on equivalent raw edits.
        set_path(cx, path.to_str().unwrap());
        click_read(cx);
        complete(cx);
        let old_review =
            cx.update(|app| view.read(app).verified_memory_review.as_ref().unwrap().id);
        set_path(cx, &alias);
        set_path(cx, path.to_str().unwrap());
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                assert!(v.verified_memory_review.is_none());
                v.save_verified_memory_export(old_review, w, cx);
                assert!(!path.exists());
            })
        })
        .unwrap();
        // Coalesced change/undo events can leave the exact text unchanged.
        // The shared path revision still retires the held observation.
        click_read(cx);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                for raw in [alias.as_str(), path.to_str().unwrap()] {
                    v.dot_memory_path.update(cx, |i, cx| {
                        i.set_value(raw, w, cx);
                        cx.emit(gpui_kit::component::input::InputEvent::Change);
                    });
                }
            })
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|app| assert!(view.read(app).verified_memory_pending.is_none()));
        // The callback's original lease cannot remove a replacement.
        let competitor = Arc::new(AtomicBool::new(false));
        cx.update(|app| {
            view.update(app, |v, _| {
                v.busy.insert(id, competitor.clone());
            })
        });
        complete(cx);
        cx.update(|app| {
            view.update(app, |v, _| {
                assert!(
                    v.busy
                        .get(&id)
                        .is_some_and(|lease| Arc::ptr_eq(lease, &competitor))
                );
                assert!(v.verified_memory_review.is_none() && !path.exists());
                v.busy.remove(&id);
            })
        });
        set_path(cx, valid.to_str().unwrap());
        let painted = cx.update(|app| {
            let v = view.read(app);
            (
                v.verified_memory_intent(id, app).unwrap(),
                v.memory_snapshot_action_revision(),
            )
        });
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            crate::reveal_inspector_section(w, "dot-memory-snapshot-choose", app);
            w.click("dot-memory-snapshot-choose", app);
        })
        .unwrap();
        assert!(cx.did_prompt_for_new_path());
        cx.simulate_new_path_selection(|_| None);
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                v.read_verified_memory_export(&painted.0, painted.1, w, cx);
                assert!(v.verified_memory_fixture_plan.is_none() && v.busy.is_empty());
            })
        })
        .unwrap();
        click_read(cx);
        complete(cx);
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            crate::reveal_inspector_section(w, "dot-memory-verified-confirm", app);
            assert!(!valid.exists());
            w.click("dot-memory-verified-confirm", app);
            assert!(valid.exists());
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(
                std::fs::metadata(&valid).unwrap().permissions().mode() & 0o777,
                0o600
            );
            assert!(
                std::fs::read_to_string(&valid)
                    .unwrap()
                    .contains("Synthetic verified room text")
            );
            assert_eq!(std::fs::read(&workspace).unwrap(), baseline);
        })
        .unwrap();
    }
}

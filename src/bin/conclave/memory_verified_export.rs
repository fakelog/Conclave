//! Separate explicitly requested, read-only verified direct-room snapshot.
//! No history merge, remote send, automatic fetch or implicit file write.
use super::*;
use conclave::dot_memory_snapshot::{
    VerifiedFastMemoryDocument, VerifiedFastMemoryPlan, VerifiedMemoryObserved,
};
use gpui_kit::component::WindowExt as _;

pub(super) struct VerifiedMemoryPending {
    id: Id,
    account: Account,
    generation: Id,
    route_generation: Id,
    settings_generation: Id,
    path: std::path::PathBuf,
    cancel: Arc<AtomicBool>,
}
pub(super) struct VerifiedMemoryReview {
    id: Id,
    route_generation: Id,
    settings_generation: Id,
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
    }
    fn verified_memory_path(&self, cx: &App) -> std::path::PathBuf {
        std::path::PathBuf::from(self.dot_memory_path.read(cx).value().to_string())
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
            .is_some_and(|pending| {
                !self.verified_memory_route(pending.account.id)
                    || self.data.account(pending.account.id).ok() != Some(&pending.account)
                    || self.credentials.generation(pending.account.id) != Some(pending.generation)
                    || pending.route_generation != self.profile_switch_route_generation
                    || pending.settings_generation != self.app_settings_scope_generation
            });
        let review_stale = self.verified_memory_review.as_ref().is_some_and(|review| {
            let id = review.document.account_id();
            !self.verified_memory_route(id)
                || review.route_generation != self.profile_switch_route_generation
                || review.settings_generation != self.app_settings_scope_generation
                || self.outbound_session_busy(id, false)
                || !review.document.matches(&self.data, &self.credentials, id)
        });
        if pending_stale || review_stale {
            self.cancel_verified_memory_export();
        }
    }
    pub(super) fn reconcile_verified_memory_path(&mut self, cx: &App) {
        self.reconcile_verified_memory_export();
        let path = self.verified_memory_path(cx);
        if self
            .verified_memory_pending
            .as_ref()
            .is_some_and(|pending| pending.path != path)
            || self
                .verified_memory_review
                .as_ref()
                .is_some_and(|review| review.document.output_path() != path.as_path())
        {
            self.cancel_verified_memory_export();
        }
    }
    fn read_verified_memory_export(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if !self.verified_memory_read_allowed(id)
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
        {
            return;
        }
        let path = self.verified_memory_path(cx);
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
        let Some(generation) = self.credentials.generation(id) else {
            return;
        };
        let operation = Id::new_v4();
        let cancel = pin.cancellation();
        self.busy.insert(id, cancel.clone());
        self.verified_memory_pending = Some(VerifiedMemoryPending {
            id: operation,
            account: pin.account().clone(),
            generation,
            route_generation: self.profile_switch_route_generation,
            settings_generation: self.app_settings_scope_generation,
            path,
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
        let Some(current) =
            plan.worker_pin()
                .retire_callback(&self.data, &self.credentials, &mut self.busy)
        else {
            return;
        };
        if !self
            .verified_memory_pending
            .as_ref()
            .is_some_and(|pending| pending.id == operation)
        {
            cx.notify();
            return;
        }
        let pending = self
            .verified_memory_pending
            .take()
            .expect("exact pending operation");
        let rendered = (|| -> conclave::Result<VerifiedFastMemoryDocument> {
            current?;
            if w.has_active_dialog(cx)
                || w.has_active_sheet(cx)
                || !self.verified_memory_route(id)
                || self.outbound_session_busy(id, false)
                || self.verified_memory_path(cx) != pending.path
                || self.profile_switch_route_generation != pending.route_generation
                || self.app_settings_scope_generation != pending.settings_generation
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
                    route_generation: pending.route_generation,
                    settings_generation: pending.settings_generation,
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
                && review.route_generation == self.profile_switch_route_generation
                && review.settings_generation == self.app_settings_scope_generation
                && self.verified_memory_route(id)
                && !self.outbound_session_busy(id, false)
                && review.document.output_path() == self.verified_memory_path(cx).as_path()
                && review.document.matches(&self.data, &self.credentials, id)
        })
    }
    fn save_verified_memory_export(
        &mut self,
        operation: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
        v_flex().gap_1()
            .child(div().text_xs().text_color(muted).child(format!("Optional fresh verified direct DM text (one page, up to {} rows and 128 KiB, no pagination). Separate review before saving; no merge or send.",conclave::dot_memory_snapshot::VERIFIED_RECENT_ROOM_LIMIT)))
            .child(Button::new("dot-memory-snapshot-verified").label("Include verified recent room text").disabled(!self.verified_memory_read_allowed(id))
                .on_click(cx.listener(move|this,_,w,cx|this.read_verified_memory_export(id,w,cx))))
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
                    .child(Button::new("dot-memory-verified-confirm").primary().label("Save reviewed private .md").disabled(!self.verified_memory_review_current(operation,cx))
                        .on_click(cx.listener(move|this,_,w,cx|this.save_verified_memory_export(operation,w,cx))))
                    .child(Button::new("dot-memory-verified-discard").label("Discard preview").on_click(cx.listener(move|this,_,_,cx|{
                        if this.verified_memory_review.as_ref().is_some_and(|r|r.id==operation){
                            this.cancel_verified_memory_export();cx.notify();
                        }
                    }))))
            })
    }
}

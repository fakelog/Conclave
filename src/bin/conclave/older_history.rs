//! One explicitly requested older Dot DM page; all transport and chronology
//! ownership remain in the typed core scope. No cursor text or extra panel.
use super::*;
use conclave::dot_history_older::{
    OlderHistoryProgress, OlderHistoryScope, oldest_direct_history_anchor_revision,
};
#[derive(Clone, PartialEq, Eq)]
pub(super) struct OlderHistoryIntent {
    generation: Id,
    step: Option<Id>,
    anchor_revision: [u8; 32],
}
impl View {
    pub(super) fn reset_older_history(&mut self) {
        self.older_history_progress = None;
        self.older_history_generation = Id::new_v4();
    }

    fn current_older_progress(&self, id: Id) -> Option<&OlderHistoryProgress> {
        self.older_history_progress
            .as_ref()
            .filter(|progress| progress.matches(&self.data, &self.credentials, id))
    }
    pub(super) fn older_history_label(&self, id: Id) -> &'static str {
        match self.current_older_progress(id) {
            Some(p) if p.can_continue() => "Read previous history page",
            Some(_) => "Older history stopped",
            None => "Read older history (one page)",
        }
    }
    pub(super) fn older_history_intent(&self, id: Id) -> Option<OlderHistoryIntent> {
        if !self.verified_dot_read_allowed(id)
            || self.vault_busy
            || self.reply_intent_pending()
            || self.workbench_page != WorkbenchPage::Chat
            || self.workbench_section_closed.is_some()
        {
            return None;
        }
        let progress = self.current_older_progress(id);
        if progress.is_some_and(|p| !p.can_continue()) {
            return None;
        }
        Some(OlderHistoryIntent {
            generation: self.older_history_generation,
            step: progress.map(OlderHistoryProgress::revision),
            anchor_revision: oldest_direct_history_anchor_revision(&self.data, id).ok()?,
        })
    }
    pub(super) fn older_history_button(&self, id: Id, cx: &mut Context<Self>) -> Button {
        let button = Button::new("dot-older-history").small().label(self.older_history_label(id))
            .tooltip("Read one page from the oldest live message with a verified native creation date, then only an observed previous cursor. Refresh history to verify dates and start a new session.");
        match self.older_history_intent(id) {
            Some(intent) => self.manual_history_button(
                id,
                manual_history::ManualHistoryAction::Older(intent),
                button,
                cx,
            ),
            None => button.disabled(true),
        }
    }
    pub(super) fn read_older_dot_history(
        &mut self,
        id: Id,
        intent: &OlderHistoryIntent,
        cx: &mut Context<Self>,
    ) {
        if self.older_history_intent(id).as_ref() != Some(intent) {
            return;
        }
        let Ok(pin) = conclave::active_route::WorkerRoutePin::capture(
            &self.data,
            &self.credentials,
            id,
            conclave::active_route::RouteUse::Direct,
        ) else {
            return;
        };
        self.older_history_generation = Id::new_v4();
        // Only an explicit click can consume a previous cursor minted by a
        // prior verified merge. Stale scopes cannot reuse their old token.
        let capture = match self.older_history_progress.take() {
            Some(progress) if progress.matches(&self.data, &self.credentials, id) => {
                progress.claim(&self.data, &self.credentials)
            }
            _ => OlderHistoryScope::capture(&self.data, &self.credentials, id),
        };
        let Ok((scope, credential)) = capture else {
            return;
        };
        if scope.account() != pin.account() {
            return;
        }
        let request_id = Id::new_v4();
        self.older_history_progress = Some(scope.pending_progress(request_id));
        let challenge_scope = manual_history::HistoryChallengePin::capture(self);
        self.stop_dot_watch();
        self.busy.insert(id, pin.cancellation());
        self.status = "Verifying selected Dot room and reading one older history page…".into();
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let result = pin.adapter().and_then(|adapter| {
                adapter.dot_older_history_page(scope, &credential, &pin.cancellation())
            });
            (pin, result)
        });
        cx.spawn(async move|weak,cx|{
            let(pin,result)=task.await;
            let _=weak.update(cx,|this,cx|{
                if this.finish_explicit_history_challenge(&pin,&challenge_scope,Some(request_id),&result,cx){return;}
                let Some(current)=pin.retire_callback(&this.data,&this.credentials,&mut this.busy) else{return;};
                // Navigation or an explicit refresh discards the old session,
                // even when the user returns to the same local account later.
                if !this.older_history_progress.as_ref().is_some_and(|p|p.pending_id()==Some(request_id)) {
                    cx.notify();return;
                }
                let merged=(||->conclave::Result<_>{
                    current?;
                    if this.selection!=Selection::Account(id)||this.dot_pane!=DotPane::Chat||!this.inspector||this.app_settings_open||this.group_management||this.adding||this.room_creating {
                        return Err(Error::Conflict);
                    }
                    let mut next=this.data.clone();
                    let (report,progress)=result?.merge_direct_with_progress(&mut next,&this.credentials)?;
                    if report.merged.added>0||report.merged.updated>0{
                        this.store.save(&next)?;
                        this.data=next;
                        #[cfg(all(target_os="linux",feature="portal-open"))]
                        this.cancel_reader_link_if_source_changed();
                    }
                    this.older_history_progress=Some(progress);
                    Ok(report)
                })();
                this.status=match merged{
                    Ok(r)=>format!("Older history: page {}, {} returned, {} new, {} updated. {} Not proof of complete history.",
                        r.pages_read,r.returned_rows,r.merged.added,r.merged.updated,
                        r.stop.map_or("Previous page available on explicit click.",|stop|stop.label())),
                    // The session remains terminal on error; no silent retry.
                    Err(error)=>format!("Older Dot history unchanged: {error}. Stopped; no retry or fallback."),
                };
                cx.notify();
            });
        }).detach();
    }
}

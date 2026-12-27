//! One explicitly requested older Dot DM page; all transport and chronology
//! ownership remain in the typed core scope. No cursor text or extra panel.
use super::*;
use conclave::dot_history_older::{
    OlderHistoryProgress, OlderHistoryScope, oldest_direct_history_anchor,
};
impl View {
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
    pub(super) fn older_history_allowed(&self, id: Id) -> bool {
        self.verified_dot_read_allowed(id)
            && !self.vault_busy
            && !self.reply_intent_pending()
            && self.current_older_progress(id).map_or_else(
                || oldest_direct_history_anchor(&self.data, id).is_ok(),
                OlderHistoryProgress::can_continue,
            )
    }
    pub(super) fn read_older_dot_history(&mut self, id: Id, cx: &mut Context<Self>) {
        if !self.older_history_allowed(id) {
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

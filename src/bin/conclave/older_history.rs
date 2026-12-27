//! One explicitly requested older Dot DM page; all transport and chronology
//! ownership remain in the typed core scope. No cursor text or extra panel.
use super::*;
use conclave::dot_history_older::{OlderHistoryScope, oldest_direct_history_anchor};
impl View {
    pub(super) fn older_history_allowed(&self, id: Id) -> bool {
        self.verified_dot_read_allowed(id)
            && !self.vault_busy
            && !self.reply_intent_pending()
            && oldest_direct_history_anchor(&self.data, id).is_ok()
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
        let Ok((scope, credential)) = OlderHistoryScope::capture(&self.data, &self.credentials, id)
        else {
            return;
        };
        if scope.account() != pin.account() {
            return;
        }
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
                let merged=(||->conclave::Result<_>{
                    current?;
                    if this.selection!=Selection::Account(id)||this.dot_pane!=DotPane::Chat||!this.inspector||this.app_settings_open||this.group_management||this.adding||this.room_creating {
                        return Err(Error::Conflict);
                    }
                    let mut next=this.data.clone();
                    let report=result?.merge_direct(&mut next,&this.credentials)?;
                    if report.merged.added>0||report.merged.updated>0{
                        this.store.save(&next)?;
                        this.data=next;
                    }
                    Ok(report)
                })();
                this.status=match merged{
                    Ok(r)=>format!("Older history: one verified page, {} returned, {} new, {} updated. Previous cursor observed: {}. {} No automatic continuation; not proof of complete history.",r.returned_rows,r.merged.added,r.merged.updated,r.previous_cursor_present,
                        if r.oldest_anchor_advanced{"Older local anchor available."}else{"No earlier dated local anchor observed."}),
                    Err(error)=>format!("Older Dot history unchanged: {error}. No retry or fallback."),
                };
                cx.notify();
            });
        }).detach();
    }
}

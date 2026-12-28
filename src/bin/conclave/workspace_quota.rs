//! Session-only, explicitly observed Dot quota. No polling, credential access,
//! entitlement, account switching, or quota-driven send/routing decisions.
use super::*;
use conclave::dot_goal::{DotRateLimits, DotRateWindow};
use gpui_kit::component::WindowExt as _;

const MAX_OBSERVATIONS: usize = 6;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct QuotaAccountPin {
    account: Account,
    credential_generation: Id,
}
impl QuotaAccountPin {
    pub(super) fn capture(data: &Snapshot, credentials: &Credentials, id: Id) -> Option<Self> {
        let a = data
            .active_account(id, conclave::active_route::RouteUse::Direct)
            .ok()?
            .account();
        if a.provider != Provider::Dot
            || a.base_url != Provider::Dot.default_url()
            || a.proxy.is_some()
            || a.dot_account_id.is_some()
            || !a
                .remote_profile
                .as_deref()
                .is_some_and(conclave::dot::valid_id)
            || !a
                .remote_room
                .as_deref()
                .is_some_and(conclave::dot::valid_id)
        {
            return None;
        }
        Some(Self {
            account: a.clone(),
            credential_generation: credentials.generation(id)?,
        })
    }
    fn current(&self, data: &Snapshot, credentials: &Credentials) -> bool {
        Self::capture(data, credentials, self.account.id).as_ref() == Some(self)
    }
}
struct QuotaObservation {
    pin: QuotaAccountPin,
    revision: Id,
    observed_at: u64,
    limits: DotRateLimits,
}
#[derive(Default)]
pub(super) struct WorkspaceQuota {
    // Most recent first. Never persisted. Bounded even with many accounts.
    observations: Vec<QuotaObservation>,
}
impl WorkspaceQuota {
    pub(super) fn forget(&mut self, id: Id) {
        self.observations.retain(|row| row.pin.account.id != id);
    }
    pub(super) fn reconcile(&mut self, data: &Snapshot, credentials: &Credentials) {
        self.observations
            .retain(|row| row.pin.current(data, credentials));
    }
    pub(super) fn record(
        &mut self,
        data: &Snapshot,
        credentials: &Credentials,
        pin: QuotaAccountPin,
        limits: DotRateLimits,
        observed_at: u64,
    ) {
        if !pin.current(data, credentials) {
            return;
        }
        self.forget(pin.account.id);
        self.reconcile(data, credentials);
        self.observations.insert(
            0,
            QuotaObservation {
                pin,
                revision: Id::new_v4(),
                observed_at,
                limits,
            },
        );
        self.observations.truncate(MAX_OBSERVATIONS);
    }
    fn current<'a>(
        &'a self,
        data: &'a Snapshot,
        credentials: &'a Credentials,
    ) -> impl Iterator<Item = &'a QuotaObservation> {
        self.observations
            .iter()
            .filter(move |row| row.pin.current(data, credentials))
    }
    pub(super) fn has_current(&self, data: &Snapshot, credentials: &Credentials) -> bool {
        self.current(data, credentials).next().is_some()
    }
    pub(super) fn limits(
        &self,
        data: &Snapshot,
        credentials: &Credentials,
        id: Id,
    ) -> Option<&DotRateLimits> {
        self.observations
            .iter()
            .find(|r| r.pin.account.id == id && r.pin.current(data, credentials))
            .map(|r| &r.limits)
    }
}

fn remaining(window: Option<&DotRateWindow>) -> Option<f64> {
    window?
        .used_percent
        .filter(|x| x.is_finite() && (0.0..=100.0).contains(x))
        .map(|x| 100.0 - x)
}
fn window_label(label: &str, window: Option<&DotRateWindow>) -> String {
    let used = window
        .and_then(|w| w.used_percent)
        .filter(|x| x.is_finite() && (0.0..=100.0).contains(x))
        .map_or("unknown".into(), |x| format!("{x}% used"));
    let reset = window
        .and_then(|w| w.resets_at)
        .map_or("unknown".into(), |x| x.to_string());
    format!("{label}: {used} · reset (raw): {reset}")
}
fn remaining_label(limits: &DotRateLimits) -> String {
    let p = remaining(limits.primary.as_ref());
    let s = remaining(limits.secondary.as_ref());
    match (p, s) {
        (Some(p), Some(s)) => format!("{:.1}% observed remaining", p.min(s)),
        (Some(p), None) | (None, Some(p)) => format!("{p:.1}% remaining · one observed window"),
        (None, None) => "Remaining unknown".into(),
    }
}

#[derive(Clone, PartialEq, Eq)]
struct QuotaAction {
    id: Id,
    revision: Id,
    navigation: Id,
    lens: Id,
    settings: Id,
}
impl View {
    fn workspace_quota_action(&self, id: Id, cx: &App) -> Option<QuotaAction> {
        // Same conservative source-route guard as Workspace account setup.
        if !self.artifact_route_ok()
            || self.workspace_artifacts
            || self.vault_busy
            || self.app_settings_has_draft(cx)
            || self.reply_intent_pending()
            || !self.composer.read(cx).value().is_empty()
            || self.native.has_draft(cx)
            || self.attachment_draft_pending(cx)
            || self.dot_picker_request.is_some()
            || !self.secret.read(cx).value().is_empty()
            || !self.vault_pass.read(cx).value().is_empty()
            || self.dot_watch.is_some()
            || self.dot_live.is_some()
            || !self.dot_watch_leases.is_empty()
            || self.group_watch.is_some()
            || !self.group_observation_leases.is_empty()
        {
            return None;
        }
        let row = self
            .workspace_quota
            .current(&self.data, &self.credentials)
            .find(|row| row.pin.account.id == id)?;
        Some(QuotaAction {
            id,
            revision: row.revision,
            navigation: self.direct_scroll_generation,
            lens: self.artifact_final_opening,
            settings: self.app_settings_scope_generation,
        })
    }
    fn open_workspace_quota_usage(
        &mut self,
        action: &QuotaAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.workspace_quota_action(action.id, cx).as_ref() != Some(action)
        {
            return;
        }
        self.navigate(Selection::Account(action.id), w, cx);
        if self.selection == Selection::Account(action.id)
            && !self.group_management
            && self
                .workspace_quota
                .limits(&self.data, &self.credentials, action.id)
                .is_some()
            && self.open_inspector_pane(action.id, DotPane::Usage, w, cx)
        {
            self.inspector = true;
            cx.notify();
        }
    }
    pub(super) fn workspace_quota_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let rows: Vec<_> = self
            .workspace_quota
            .current(&self.data, &self.credentials)
            .collect();
        let muted = cx.theme().muted_foreground;
        v_flex()
            .id("workspace-observed-quota")
            .gap_1()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Observed quota"),
            )
            .child(
                div().text_xs().text_color(muted).child(
                    "Last explicit reads, up to six direct accounts. Not current availability.",
                ),
            )
            .children(rows.into_iter().map(|row| {
                let id = row.pin.account.id;
                let pin = self.workspace_quota_action(id, cx);
                let label = remaining_label(&row.limits);
                let primary = window_label("Primary", row.limits.primary.as_ref());
                let secondary = window_label("Secondary", row.limits.secondary.as_ref());
                let observed = format!("Observed at (Unix ms): {}", row.observed_at);
                v_flex()
                    .id(SharedString::from(format!("workspace-quota-row-{id}")))
                    .p_2()
                    .gap_1()
                    .border_1()
                    .border_color(cx.theme().border)
                    .rounded_md()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .truncate()
                                    .child(
                                        row.pin
                                            .account
                                            .name
                                            .clone()
                                            .test_text(row.pin.account.name.clone()),
                                    ),
                            )
                            .child(
                                Button::new(SharedString::from(format!(
                                    "workspace-quota-open-{id}"
                                )))
                                .small()
                                .label("Open Usage")
                                .accessibility_label(format!(
                                    "Open observed quota for {}",
                                    row.pin.account.name
                                ))
                                .disabled(pin.is_none())
                                .on_click(cx.listener(
                                    move |this, _, w, cx| {
                                        if let Some(pin) = &pin {
                                            this.open_workspace_quota_usage(pin, w, cx)
                                        }
                                    },
                                )),
                            ),
                    )
                    .child(div().text_sm().child(label.clone().test_text(label)))
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(primary.clone().test_text(primary)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(secondary.clone().test_text(secondary)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(observed.clone().test_text(observed)),
                    )
            }))
    }
}

#[cfg(all(test, feature = "desktop-smoke"))]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc};

    fn limits(primary: Option<f64>, secondary: Option<f64>) -> DotRateLimits {
        DotRateLimits {
            plan_type: None,
            primary: Some(DotRateWindow {
                used_percent: primary,
                resets_at: Some(42),
            }),
            secondary: Some(DotRateWindow {
                used_percent: secondary,
                resets_at: None,
            }),
        }
    }

    #[::core::prelude::v1::test]
    fn native_workspace_observed_quota_two_exact_accounts() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            std::thread::Builder::new()
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise(width, height))
                .unwrap()
                .join()
                .unwrap();
        }
    }
    fn exercise(width: f32, height: f32) {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::new(tmp.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut data = Snapshot::default();
        let make = |suffix: &str| {
            let mut a = Account::new(
                &format!("Quota fixture {suffix}"),
                Provider::Dot,
                Provider::Dot.default_url(),
                "",
            )
            .unwrap();
            a.remote_profile = Some(format!("profile-{suffix}"));
            a.remote_room = Some(format!("room-{suffix}"));
            a
        };
        let a = make("A");
        let b = make("B");
        for account in [&a, &b] {
            data.add_account(account.clone()).unwrap();
        }
        store.save(&data).unwrap();
        let baseline = std::fs::read(store.path()).unwrap();
        let capture = Rc::new(RefCell::new(None::<Entity<View>>));
        let cell = capture.clone();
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
                        size: size(px(width), px(height)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |w, cx| {
                    let v = cx.new(move |cx| View::new(store, data, w, cx));
                    *cell.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        cx.run_until_parked();
        let handle = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = capture.borrow_mut().take().unwrap();
        let aid = a.id;
        let bid = b.id;
        let open = |id| SharedString::from(format!("workspace-quota-open-{id}"));
        cx.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate(Selection::Workspace, w, cx);
                for (id, ls) in [
                    (aid, limits(Some(23.5), Some(80.))),
                    (bid, limits(Some(999.), None)),
                ] {
                    v.credentials
                        .set(id, "synthetic-local-quota".into())
                        .unwrap();
                    let pin = QuotaAccountPin::capture(&v.data, &v.credentials, id).unwrap();
                    v.workspace_quota
                        .record(&v.data, &v.credentials, pin, ls, 1234);
                }
                assert_eq!(
                    remaining_label(&limits(Some(12.), None)),
                    "88.0% remaining · one observed window"
                );
                assert!(v.busy.is_empty());
                cx.notify();
            });
            w.render_frame(cx);
            crate::desktop_workspace_dashboard_layout_smoke::reveal_workspace_button(
                w,
                open(aid),
                cx,
            );
            let labels: Vec<_> = gpui_kit::base::test_support::texts(w)
                .into_iter()
                .filter(|t| t.path().contains(&"workspace-observed-quota".into()))
                .map(|t| t.text().to_string())
                .collect();
            for text in [
                "20.0% observed remaining",
                "Primary: 23.5% used · reset (raw): 42",
                "Secondary: 80% used · reset (raw): unknown",
                "Remaining unknown",
                "Observed at (Unix ms): 1234",
            ] {
                assert!(
                    labels.iter().any(|t| t == text),
                    "missing {text}: {labels:?}"
                );
            }
            let old = view.read(cx).workspace_quota_action(aid, cx).unwrap();
            w.click(open(aid), cx);
            view.update(cx, |v, cx| {
                assert!(v.selection == Selection::Account(aid));
                assert!(v.inspector && v.dot_pane == DotPane::Usage);
                assert!(
                    v.workspace_quota
                        .limits(&v.data, &v.credentials, aid)
                        .is_some()
                );
                assert!(v.busy.is_empty());
                v.navigate(Selection::Workspace, w, cx);
                v.open_workspace_quota_usage(&old, w, cx);
                assert!(v.selection == Selection::Workspace);
                let old = v.workspace_quota_action(bid, cx).unwrap();
                v.credentials
                    .set(bid, "synthetic-local-rekey".into())
                    .unwrap();
                v.reconcile_local_drafts();
                v.open_workspace_quota_usage(&old, w, cx);
                assert!(
                    v.workspace_quota
                        .limits(&v.data, &v.credentials, bid)
                        .is_none()
                );
                assert!(v.selection == Selection::Workspace);
                let old = v.workspace_quota_action(aid, cx).unwrap();
                let profile = v.data.account(aid).unwrap().remote_profile.clone();
                v.data
                    .accounts
                    .iter_mut()
                    .find(|a| a.id == aid)
                    .unwrap()
                    .remote_profile = Some("other-profile".into());
                v.reconcile_local_drafts();
                v.data
                    .accounts
                    .iter_mut()
                    .find(|a| a.id == aid)
                    .unwrap()
                    .remote_profile = profile;
                v.reconcile_local_drafts();
                v.open_workspace_quota_usage(&old, w, cx);
                assert!(v.selection == Selection::Workspace);
                assert!(
                    v.workspace_quota
                        .limits(&v.data, &v.credentials, aid)
                        .is_none()
                );
                let pin = QuotaAccountPin::capture(&v.data, &v.credentials, aid).unwrap();
                v.workspace_quota.record(
                    &v.data,
                    &v.credentials,
                    pin,
                    limits(Some(12.), None),
                    1235,
                );
                let old = v.workspace_quota_action(aid, cx).unwrap();
                let g = v
                    .data
                    .create_owned_room("Quota group", vec![aid, bid], RoomMode::Manual)
                    .unwrap();
                v.reconcile_local_drafts();
                v.data.remove_owned_member(g, aid).unwrap();
                v.reconcile_local_drafts();
                v.open_workspace_quota_usage(&old, w, cx);
                assert!(v.selection == Selection::Workspace);
                assert!(!v.workspace_quota.has_current(&v.data, &v.credentials));
                assert!(v.busy.is_empty());
                assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
                cx.notify();
            });
        })
        .unwrap();
    }
}

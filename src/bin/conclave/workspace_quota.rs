//! Session-only, explicitly observed Dot quota. No polling, credential access,
//! entitlement, account switching, or quota-driven send/routing decisions.
use super::*;
use conclave::dot_goal::{DotRateLimits, DotRateWindow};
use gpui_kit::component::WindowExt as _;

// The Snapshot account limit is 512. Keep one observation per eligible
// account without turning the compact dashboard into a 512-row widget tree.
const MAX_OBSERVATIONS: usize = 512;
const PAGE_ROWS: usize = 6;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct QuotaAccountPin {
    account: Account,
    credential_generation: Id,
}
impl QuotaAccountPin {
    fn eligible<'a>(
        data: &'a Snapshot,
        credentials: &Credentials,
        id: Id,
    ) -> Option<(&'a Account, Id)> {
        let a = data
            .active_account(id, conclave::active_route::RouteUse::Direct)
            .ok()?
            .account();
        Self::eligible_account(a, credentials)
    }
    // Account checks shared by the paint roster and the exact singleton gate.
    fn eligible_account<'a>(
        a: &'a Account,
        credentials: &Credentials,
    ) -> Option<(&'a Account, Id)> {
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
        Some((a, credentials.generation(a.id)?))
    }
    pub(super) fn capture(data: &Snapshot, credentials: &Credentials, id: Id) -> Option<Self> {
        let (a, generation) = Self::eligible(data, credentials, id)?;
        Some(Self {
            account: a.clone(),
            credential_generation: generation,
        })
    }
    fn current(&self, data: &Snapshot, credentials: &Credentials) -> bool {
        Self::eligible(data, credentials, self.account.id).is_some_and(|(a, generation)| {
            a == &self.account && generation == self.credential_generation
        })
    }
}
struct QuotaObservation {
    pin: QuotaAccountPin,
    revision: Id,
    observed_at: u64,
    limits: DotRateLimits,
}
struct QuotaRow<'a> {
    account: &'a Account,
    credential_generation: Id,
    observation: Option<&'a QuotaObservation>,
}
pub(super) struct WorkspaceQuota {
    // Current exact account keyed, session-only, bounded by the durable
    // account cap. Pagination never evicts historical observations.
    observations: BTreeMap<Id, QuotaObservation>,
    page: usize,
    revision: Id,
}
impl Default for WorkspaceQuota {
    fn default() -> Self {
        Self {
            observations: BTreeMap::new(),
            page: 0,
            revision: Id::new_v4(),
        }
    }
}
impl WorkspaceQuota {
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    pub(super) fn has_observation_for_fixture(&self, id: Id) -> bool {
        self.observations.contains_key(&id)
    }
    pub(super) fn forget(&mut self, id: Id) {
        self.observations.remove(&id);
        self.revision = Id::new_v4();
    }
    pub(super) fn reconcile(&mut self, data: &Snapshot, credentials: &Credentials) {
        self.observations
            .retain(|_, row| row.pin.current(data, credentials));
        // Invalidate even Not-read callbacks through owner/account ABA.
        self.revision = Id::new_v4();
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
        self.reconcile(data, credentials);
        let id = pin.account.id;
        if self.observations.len() >= MAX_OBSERVATIONS && !self.observations.contains_key(&id) {
            return;
        }
        self.observations.insert(
            id,
            QuotaObservation {
                pin,
                revision: Id::new_v4(),
                observed_at,
                limits,
            },
        );
    }
    fn rows<'a>(&'a self, data: &'a Snapshot, credentials: &Credentials) -> Vec<QuotaRow<'a>> {
        let mut rows: Vec<_> = data
            .direct_display_roster()
            .into_iter()
            .filter_map(|candidate| {
                let (account, generation) =
                    QuotaAccountPin::eligible_account(candidate.account(), credentials)?;
                let observation = self.observations.get(&account.id).filter(|row| {
                    row.pin.account == *account && row.pin.credential_generation == generation
                });
                Some(QuotaRow {
                    account,
                    credential_generation: generation,
                    observation,
                })
            })
            .collect();
        // Observed first, newest first; unobserved remain in stable local
        // account order. Stable sort preserves the order for equal timestamps.
        rows.sort_by(|a, b| {
            b.observation
                .map(|o| o.observed_at)
                .cmp(&a.observation.map(|o| o.observed_at))
        });
        rows
    }
    pub(super) fn has_eligible(&self, data: &Snapshot, credentials: &Credentials) -> bool {
        data.direct_display_roster()
            .into_iter()
            .any(|row| QuotaAccountPin::eligible_account(row.account(), credentials).is_some())
    }
    pub(super) fn limits(
        &self,
        data: &Snapshot,
        credentials: &Credentials,
        id: Id,
    ) -> Option<&DotRateLimits> {
        self.observations
            .get(&id)
            .filter(|row| row.pin.current(data, credentials))
            .map(|row| &row.limits)
    }
    fn effective_page(&self, count: usize) -> usize {
        self.page.min(count.saturating_sub(1) / PAGE_ROWS)
    }
    pub(super) fn reset_page(&mut self) {
        if self.page != 0 {
            self.page = 0;
            self.revision = Id::new_v4();
        }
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

#[derive(Clone, Copy, PartialEq, Eq)]
struct QuotaPageAction {
    revision: Id,
    navigation: Id,
    lens: Id,
    settings: Id,
    page: usize,
    count: usize,
}
#[derive(Clone, PartialEq, Eq)]
struct QuotaAction {
    pin: QuotaAccountPin,
    observation: Option<Id>,
    page: QuotaPageAction,
}
impl View {
    fn workspace_quota_route(&self, cx: &App) -> bool {
        self.artifact_route_ok()
            && !self.workspace_artifacts
            && !self.vault_busy
            && !self.app_settings_has_draft(cx)
            && !self.reply_intent_pending()
            && self.composer.read(cx).value().is_empty()
            && !self.native.has_draft(cx)
            && !self.attachment_draft_pending(cx)
            && self.dot_picker_request.is_none()
            && self.secret.read(cx).value().is_empty()
            && self.vault_pass.read(cx).value().is_empty()
            && self.dot_watch.is_none()
            && self.dot_live.is_none()
            && self.dot_watch_leases.is_empty()
            && self.group_watch.is_none()
            && self.group_observation_leases.is_empty()
    }
    fn workspace_quota_page_pin(&self, count: usize, cx: &App) -> Option<QuotaPageAction> {
        self.workspace_quota_route(cx).then_some(QuotaPageAction {
            revision: self.workspace_quota.revision,
            navigation: self.direct_scroll_generation,
            lens: self.artifact_final_opening,
            settings: self.app_settings_scope_generation,
            page: self.workspace_quota.effective_page(count),
            count,
        })
    }
    fn workspace_quota_action_for(row: &QuotaRow, page: QuotaPageAction) -> QuotaAction {
        QuotaAction {
            pin: QuotaAccountPin {
                account: row.account.clone(),
                credential_generation: row.credential_generation,
            },
            observation: row.observation.map(|o| o.revision),
            page,
        }
    }
    fn workspace_quota_action(&self, id: Id, cx: &App) -> Option<QuotaAction> {
        let rows = self.workspace_quota.rows(&self.data, &self.credentials);
        let page = self.workspace_quota_page_pin(rows.len(), cx)?;
        let row = rows
            .iter()
            .skip(page.page * PAGE_ROWS)
            .take(PAGE_ROWS)
            .find(|row| row.account.id == id)?;
        let action = Self::workspace_quota_action_for(row, page);
        action
            .pin
            .current(&self.data, &self.credentials)
            .then_some(action)
    }
    fn workspace_quota_change_page(
        &mut self,
        painted: QuotaPageAction,
        next: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if w.has_active_dialog(cx) || w.has_active_sheet(cx) {
            return;
        }
        let count = self
            .workspace_quota
            .rows(&self.data, &self.credentials)
            .len();
        if self.workspace_quota_page_pin(count, cx) != Some(painted)
            || next > count.saturating_sub(1) / PAGE_ROWS
            || painted.page.abs_diff(next) != 1
        {
            return;
        }
        self.workspace_quota.page = next;
        self.workspace_quota.revision = Id::new_v4();
        cx.notify();
    }
    fn open_workspace_quota_usage(
        &mut self,
        action: &QuotaAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = action.pin.account.id;
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.workspace_quota_action(id, cx).as_ref() != Some(action)
        {
            return;
        }
        self.navigate(Selection::Account(id), w, cx);
        if self.selection == Selection::Account(id)
            && !self.group_management
            && action.pin.current(&self.data, &self.credentials)
            && self.open_inspector_pane(id, DotPane::Usage, w, cx)
        {
            self.inspector = true;
            cx.notify();
        }
    }
    pub(super) fn workspace_quota_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.workspace_quota.rows(&self.data, &self.credentials);
        let count = rows.len();
        let page = self.workspace_quota.effective_page(count);
        let page_pin = self.workspace_quota_page_pin(count, cx);
        let first = page * PAGE_ROWS;
        let last = (first + PAGE_ROWS).min(count);
        let observed_count = rows.iter().filter(|r| r.observation.is_some()).count();
        let muted = cx.theme().muted_foreground;
        let summary =
            format!("{observed_count} of {count} direct accounts read · Manual reads only");
        let paging = format!("Accounts {}–{last} of {count}", first + 1);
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
                div()
                    .text_xs()
                    .text_color(muted)
                    .child(summary.clone().test_text(summary)),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child("Last explicit reads, not current availability."),
            )
            .when(count > PAGE_ROWS, |panel| {
                panel.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .text_xs()
                                .flex_1()
                                .child(paging.clone().test_text(paging)),
                        )
                        .child(
                            Button::new("workspace-quota-prev")
                                .small()
                                .ghost()
                                .label("Previous")
                                .disabled(page == 0 || page_pin.is_none())
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    if let Some(pin) = page_pin {
                                        v.workspace_quota_change_page(
                                            pin,
                                            page.saturating_sub(1),
                                            w,
                                            cx,
                                        );
                                    }
                                })),
                        )
                        .child(
                            Button::new("workspace-quota-next")
                                .small()
                                .ghost()
                                .label("Show more")
                                .disabled(last == count || page_pin.is_none())
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    if let Some(pin) = page_pin {
                                        v.workspace_quota_change_page(pin, page + 1, w, cx);
                                    }
                                })),
                        ),
                )
            })
            .children(rows.into_iter().skip(first).take(PAGE_ROWS).map(|row| {
                let id = row.account.id;
                let pin = page_pin.map(|page| Self::workspace_quota_action_for(&row, page));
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
                                        row.account
                                            .name
                                            .clone()
                                            .test_text(row.account.name.clone()),
                                    ),
                            )
                            .child(
                                Button::new(SharedString::from(format!(
                                    "workspace-quota-open-{id}"
                                )))
                                .small()
                                .label("Open Usage")
                                .accessibility_label(format!("Open Usage for {}", row.account.name))
                                .disabled(pin.is_none())
                                .on_click(cx.listener(
                                    move |v, _, w, cx| {
                                        if let Some(pin) = &pin {
                                            v.open_workspace_quota_usage(pin, w, cx);
                                        }
                                    },
                                )),
                            ),
                    )
                    .when_some(row.observation, |card, obs| {
                        let label = remaining_label(&obs.limits);
                        let primary = window_label("Primary", obs.limits.primary.as_ref());
                        let secondary = window_label("Secondary", obs.limits.secondary.as_ref());
                        let observed = format!("Observed at (Unix ms): {}", obs.observed_at);
                        card.child(div().text_sm().child(label.clone().test_text(label)))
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
                    })
                    .when(row.observation.is_none(), |card| {
                        card.child(
                            div()
                                .text_xs()
                                .text_color(muted)
                                .child("Not read".to_owned().test_text("Not read")),
                        )
                    })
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
        let extras: Vec<_> = (0..8)
            .map(|i| {
                let a = make(&format!("Extra-{i}"));
                let id = a.id;
                data.add_account(a).unwrap();
                id
            })
            .collect();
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
                assert!(v.workspace_quota.observations.is_empty());
                assert!(v.busy.is_empty());
                assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
                cx.notify();
            });
        })
        .unwrap();
        // Seven successful exact observations must all survive while the
        // eighth account has no read. Group-owned B must not appear.
        let unknown = extras[7];
        let oldest = extras[0];
        let newest = extras[6];
        cx.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                for (i, id) in extras.iter().copied().enumerate() {
                    v.credentials
                        .set(id, "synthetic-quota-roster".into())
                        .unwrap();
                    if i < 7 {
                        let pin = QuotaAccountPin::capture(&v.data, &v.credentials, id).unwrap();
                        v.workspace_quota.record(
                            &v.data,
                            &v.credentials,
                            pin,
                            limits(Some(i as f64), Some(10.)),
                            2000 + i as u64,
                        );
                    }
                }
                assert_eq!(v.workspace_quota.observations.len(), 7);
                assert!(
                    v.workspace_quota
                        .limits(&v.data, &v.credentials, oldest)
                        .is_some()
                );
                assert!(
                    v.workspace_quota
                        .limits(&v.data, &v.credentials, unknown)
                        .is_none()
                );
                assert!(
                    v.workspace_quota
                        .rows(&v.data, &v.credentials)
                        .iter()
                        .all(|row| row.account.id != bid)
                );
                cx.notify();
            });
            w.render_frame(cx);
            crate::desktop_workspace_dashboard_layout_smoke::reveal_workspace_button(
                w,
                "workspace-quota-next".into(),
                cx,
            );
            assert!(w.try_find(open(oldest)).is_none());
            assert!(w.try_find(open(unknown)).is_none());
            assert_ne!(w.find("workspace-quota-next").disabled(), Some(true));
            let previous_page = view.read(cx).workspace_quota_action(newest, cx).unwrap();
            w.click("workspace-quota-next", cx);
            w.render_frame(cx);
            view.update(cx, |v, cx| {
                assert_eq!(v.workspace_quota.page, 1);
                v.open_workspace_quota_usage(&previous_page, w, cx);
                assert!(v.selection == Selection::Workspace);
            });
            crate::desktop_workspace_dashboard_layout_smoke::reveal_workspace_button(
                w,
                open(unknown),
                cx,
            );
            w.render_frame(cx);
            assert!(w.try_find(open(oldest)).is_some());
            assert!(w.try_find(open(bid)).is_none());
            assert!(w.try_find(open(newest)).is_none());
            assert_eq!(w.find("workspace-quota-next").disabled(), Some(true));
            let labels: Vec<_> = gpui_kit::base::test_support::texts(w)
                .into_iter()
                .filter(|t| t.path().contains(&"workspace-observed-quota".into()))
                .map(|t| t.text().to_string())
                .collect();
            assert!(
                labels
                    .iter()
                    .any(|x| x == "7 of 9 direct accounts read · Manual reads only")
            );
            assert!(labels.iter().any(|x| x == "Accounts 7–9 of 9"));
            assert!(labels.iter().any(|x| x == "Not read"));
            // An unobserved row has exact account+credential+page generation.
            let old_unknown = view.read(cx).workspace_quota_action(unknown, cx).unwrap();
            view.update(cx, |v, cx| {
                v.credentials
                    .set(unknown, "synthetic-quota-unknown-rekey".into())
                    .unwrap();
                v.reconcile_local_drafts();
                v.open_workspace_quota_usage(&old_unknown, w, cx);
                assert!(v.selection == Selection::Workspace);
            });
            w.render_frame(cx);
            crate::desktop_workspace_dashboard_layout_smoke::reveal_workspace_button(
                w,
                open(unknown),
                cx,
            );
            w.click(open(unknown), cx);
            view.update(cx, |v, cx| {
                assert!(
                    v.selection == Selection::Account(unknown)
                        && v.dot_pane == DotPane::Usage
                        && v.inspector
                );
                assert!(v.busy.is_empty());
                assert!(
                    v.workspace_quota
                        .limits(&v.data, &v.credentials, unknown)
                        .is_none()
                );
                assert_eq!(v.workspace_quota.observations.len(), 7);
                v.navigate(Selection::Workspace, w, cx);
                assert_eq!(v.workspace_quota.page, 0);
                assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
            });
        })
        .unwrap();
    }
}

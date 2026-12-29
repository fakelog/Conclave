//! Explicit fast private memory snapshot. A paint intent is not a worker lease.
use super::*;
use conclave::{
    active_route::{RouteUse, WorkerRoutePin},
    dot_memory_snapshot::{FastMemoryDocument, FastMemoryPlan},
    export::PinnedOutput,
    room::MemberEpoch,
    room_ownership::RoomOwner,
};
use gpui_kit::component::WindowExt as _;
use std::path::PathBuf;

pub(super) struct PathState {
    observed: String,
    revision: Id,
}
impl Default for PathState {
    fn default() -> Self {
        Self {
            observed: String::new(),
            revision: Id::new_v4(),
        }
    }
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct FastMemoryIntent {
    account: Account,
    owner: RoomOwner,
    epoch: Option<MemberEpoch>,
    lifecycle: Option<Id>,
    credential: Option<Id>,
    route: Id,
    settings: Id,
    group_management: bool,
    path: String,
    path_revision: Id,
}
pub(super) struct HeldFastMemory {
    intent: FastMemoryIntent,
    pin: WorkerRoutePin,
    plan: FastMemoryPlan,
    destination: PinnedOutput,
}
impl View {
    pub(super) fn reconcile_fast_memory_path(&mut self, edited: bool, cx: &App) {
        let value = self.dot_memory_path.read(cx).value();
        if edited || value.as_ref() != self.fast_memory_path.observed {
            self.fast_memory_path.observed = value.to_string();
            self.fast_memory_path.revision = Id::new_v4();
        }
    }
    pub(super) fn memory_snapshot_path_revision(&self) -> Id {
        self.fast_memory_path.revision
    }
    fn fast_memory_route(&self, id: Id) -> bool {
        self.selection == Selection::Account(id)
            && self.dot_pane == DotPane::Goals
            && self.details_visible()
            && self.workbench_page == WorkbenchPage::Chat
            && self.workbench_section_closed.is_none()
            && !self.app_settings_open
            && !self.adding
            && !self.room_creating
            && !self.vault_busy
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.saved_document.is_none()
            && self.direct_reader.is_none()
            && self.memory_migration_dialog.is_none()
    }
    pub(super) fn fast_memory_intent(&self, id: Id, cx: &App) -> Option<FastMemoryIntent> {
        if !self.fast_memory_route(id) {
            return None;
        }
        // The existing Fast path is management-scoped, unlike verified DM.
        // Preserve exact group-management ownership where already allowed.
        let active = self.data.active_account(id, RouteUse::Management).ok()?;
        let account = active.account();
        if account.provider != Provider::Dot
            || !account
                .remote_profile
                .as_deref()
                .is_some_and(conclave::dot::valid_id)
            || !account
                .remote_room
                .as_deref()
                .is_some_and(conclave::dot::valid_id)
        {
            return None;
        }
        let owner = active.owner();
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
        Some(FastMemoryIntent {
            account: account.clone(),
            owner,
            epoch,
            lifecycle: self.data.account_lifecycle_revision(id).ok()?,
            credential: self.credentials.generation(id),
            route: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
            group_management: self.group_management,
            path: self.dot_memory_path.read(cx).value().to_string(),
            path_revision: self.fast_memory_path.revision,
        })
    }
    pub(super) fn export_dot_memory_snapshot(
        &mut self,
        intent: &FastMemoryIntent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = intent.account.id;
        if self.fast_memory_intent(id, cx).as_ref() != Some(intent)
            || self.proxy_locked(id)
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
        {
            return;
        }
        let path = PathBuf::from(&intent.path);
        let destination = match PinnedOutput::markdown(&path) {
            Ok(destination) => destination,
            Err(e) => {
                self.status = e.to_string();
                cx.notify();
                return;
            }
        };
        let plan = match FastMemoryPlan::new(&self.data, id) {
            Ok(plan) => plan,
            Err(e) => {
                self.status = e.to_string();
                cx.notify();
                return;
            }
        };
        let Ok(pin) =
            WorkerRoutePin::capture(&self.data, &self.credentials, id, RouteUse::Management)
        else {
            return;
        };
        let Ok(Some(secret)) = pin.credential(&self.data, &self.credentials) else {
            self.status = "Enter session credential first".into();
            cx.notify();
            return;
        };
        let cancel = pin.cancellation();
        self.busy.insert(id, cancel.clone());
        self.status =
            "Reading explicitly approved private memory snapshot; no message will be sent…".into();
        cx.notify();
        let held = HeldFastMemory {
            intent: intent.clone(),
            pin,
            plan,
            destination,
        };
        #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
        if self.fast_memory_fixture_hold {
            assert!(self.fast_memory_fixture.is_none());
            self.fast_memory_fixture = Some(held);
            return;
        }
        let task = cx.background_executor().spawn(async move {
            let result = held.plan.collect(Some(secret.as_str()), &cancel);
            (held, result)
        });
        cx.spawn_in(w, async move |weak, cx| {
            let (held, result) = task.await;
            let _ = weak.update_in(cx, |this, w, cx| {
                this.finish_fast_memory(held, result, w, cx)
            });
        })
        .detach();
    }
    fn finish_fast_memory(
        &mut self,
        held: HeldFastMemory,
        result: conclave::Result<FastMemoryDocument>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let HeldFastMemory {
            intent,
            pin,
            plan,
            destination,
        } = held;
        let id = intent.account.id;
        // Only the exact worker can retire its lease, including cancelled work.
        let Some(current) = pin.retire_callback(&self.data, &self.credentials, &mut self.busy)
        else {
            return;
        };
        if current.is_ok()
            && self.fast_memory_intent(id, cx).as_ref() == Some(&intent)
            && !self.proxy_locked(id)
            && !w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
            && plan.matches(&self.data, id)
            && destination.path().to_str() == Some(intent.path.as_str())
        {
            self.status = match result.and_then(|doc| {
                doc.save_pinned(&destination)?;
                Ok((
                    doc.memory_count(),
                    doc.local_history_count(),
                    doc.goal_observed(),
                ))
            }) {
                Ok((memory, history, goal)) => format!(
                    "Private Markdown saved: {memory} global rows, {history} local records; root goal observed: {goal}. Completeness unknown."
                ),
                Err(e) => e.to_string(),
            };
        }
        cx.notify();
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt as _;
    use std::{cell::RefCell, path::Path, rc::Rc};
    #[::core::prelude::v1::test]
    fn native_fast_memory_held_callback_scope() {
        std::thread::Builder::new()
            .name("fast-memory-scope".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                let mut cx = gpui_kit::TestAppContext::build(
                    gpui_kit::TestDispatcher::new(0),
                    Some("fast-memory-scope"),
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
        let replacement = dir.path().join("replacement.md");
        let valid = dir.path().join("current.md");
        let workspace = dir.path().join("workspace.json");
        let store = Store::new(workspace.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut a = Account::new(
            "Synthetic fast snapshot",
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
                v.fast_memory_fixture_hold = true;
                v.credentials.set(id, "fixture-token".into()).unwrap();
                cx.notify();
            });
        })
        .unwrap();
        cx.run_until_parked();
        let start = |cx: &mut gpui_kit::TestAppContext, p: &Path| {
            cx.update_window(window, |_, w, app| {
                view.update(app, |v, cx| {
                    v.dot_memory_path
                        .update(cx, |i, cx| i.set_value(p.to_str().unwrap(), w, cx));
                })
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                crate::reveal_inspector_section(w, "dot-memory-snapshot", app);
                assert_ne!(w.find("dot-memory-snapshot").disabled(), Some(true));
                w.click("dot-memory-snapshot", app);
                let v = view.read(app);
                assert!(v.fast_memory_fixture.is_some());
                assert!(v.busy.contains_key(&id));
            })
            .unwrap();
        };
        let competitor = Arc::new(AtomicBool::new(false));
        start(cx, &path);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                let held = v.fast_memory_fixture.take().unwrap();
                // Deliberately replace registered lease + reinstall same credential text.
                // The detached worker uses the real plan with synthetic parsed observation.
                v.busy.insert(id, competitor.clone());
                v.credentials
                    .set(id, "different-fixture-token".into())
                    .unwrap();
                v.credentials.set(id, "fixture-token".into()).unwrap();
                v.dot_memory_path.update(cx, |i, cx| {
                    i.set_value(replacement.to_str().unwrap(), w, cx)
                });
                let result = held.plan.collect_desktop_fixture();
                v.finish_fast_memory(held, result, w, cx);
                let kept = v
                    .busy
                    .get(&id)
                    .is_some_and(|lease| Arc::ptr_eq(lease, &competitor));
                assert!(
                    kept && !path.exists() && !replacement.exists(),
                    "stale worker lost competitor lease: {}; wrote old private output: {}",
                    !kept,
                    path.exists()
                );
                v.busy.remove(&id);
            })
        })
        .unwrap();
        cx.run_until_parked();
        // Separate cases prove the exact lease alone is not sufficient.
        for stale in ["credential", "path ABA", "route", "settings"] {
            start(cx, &path);
            cx.update_window(window, |_, w, app| {
                view.update(app, |v, cx| match stale {
                    "credential" => {
                        v.credentials
                            .set(id, "different-fixture-token".into())
                            .unwrap();
                        v.credentials.set(id, "fixture-token".into()).unwrap();
                    }
                    "path ABA" => {
                        for target in [&replacement, &path] {
                            v.dot_memory_path.update(cx, |i, cx| {
                                i.set_value(target.to_str().unwrap(), w, cx);
                                cx.emit(gpui_kit::component::input::InputEvent::Change);
                            });
                        }
                    }
                    "route" => v.invalidate_profile_switch_route(),
                    "settings" => v.app_settings_scope_generation = Id::new_v4(),
                    _ => unreachable!(),
                })
            })
            .unwrap();
            // Real event turn: queued Change/notify effects retire old path pins.
            cx.run_until_parked();
            cx.update_window(window, |_, w, app| {
                view.update(app, |v, cx| {
                    let held = v.fast_memory_fixture.take().unwrap();
                    assert!(held.pin.owns_lease(v.busy.get(&id)));
                    let result = held.plan.collect_desktop_fixture();
                    v.finish_fast_memory(held, result, w, cx);
                    assert!(
                        !v.busy.contains_key(&id) && !path.exists() && !replacement.exists(),
                        "stale {stale}"
                    );
                })
            })
            .unwrap();
            cx.run_until_parked();
        }
        // An action painted against the old field cannot start a newly
        // selected output's observation, even before its observer runs.
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                let intent = v.fast_memory_intent(id, cx).unwrap();
                let status = v.status.clone();
                v.dot_memory_path.update(cx, |i, cx| {
                    i.set_value(replacement.to_str().unwrap(), w, cx)
                });
                v.export_dot_memory_snapshot(&intent, w, cx);
                assert!(v.fast_memory_fixture.is_none() && v.busy.is_empty());
                assert_eq!(v.status, status);
                assert!(!replacement.exists());
            })
        })
        .unwrap();
        cx.run_until_parked();
        start(cx, &valid);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                let held = v.fast_memory_fixture.take().unwrap();
                let result = held.plan.collect_desktop_fixture();
                v.finish_fast_memory(held, result, w, cx);
                assert!(v.busy.is_empty());
                assert!(valid.exists());
                use std::os::unix::fs::PermissionsExt as _;
                assert_eq!(
                    std::fs::metadata(&valid).unwrap().permissions().mode() & 0o777,
                    0o600
                );
                assert!(
                    std::fs::read_to_string(&valid)
                        .unwrap()
                        .contains("Synthetic memory preview")
                );
                assert_eq!(std::fs::read(&workspace).unwrap(), baseline);
            })
        })
        .unwrap();
    }
}

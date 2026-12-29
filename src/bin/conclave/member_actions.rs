//! Exact painted Members inspector actions. A stale pointer or keyboard
//! callback is not authority over a replacement membership or account.
use super::*;
use gpui_kit::component::WindowExt as _;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum MemberAction {
    Settings,
    History,
    Leave,
    Add,
}
impl MemberAction {
    fn button_prefix(self) -> &'static str {
        match self {
            Self::Settings => "manage-member",
            Self::History => "history-member",
            Self::Leave => "leave-member",
            Self::Add => "join-member",
        }
    }
    fn label(self, member: &Account) -> String {
        match self {
            Self::Settings => "Settings".into(),
            Self::History => "Local history".into(),
            Self::Leave => "Leave / DM".into(),
            Self::Add => format!("Add {}", member.name),
        }
    }
}
#[derive(Clone, PartialEq, Eq)]
struct AccountPin {
    account: Account,
    generation: Option<Id>,
}
impl AccountPin {
    fn capture(view: &View, id: Id) -> Option<Self> {
        let mut accounts = view.data.accounts.iter().filter(|a| a.id == id);
        let account = accounts.next()?.clone();
        if accounts.next().is_some() {
            return None;
        }
        Some(Self {
            account,
            generation: view.credentials.generation(id),
        })
    }
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct MemberRosterPin {
    room: Id,
    name: String,
    members: Vec<(AccountPin, Option<conclave::MemberEpoch>)>,
    route_generation: Id,
    settings_generation: Id,
    page: WorkbenchPage,
}
impl MemberRosterPin {
    fn capture(view: &View, room: Id) -> Option<Self> {
        if !view.member_action_route(room) {
            return None;
        }
        let mut rooms = view.data.rooms.iter().filter(|r| r.id == room);
        let group = rooms.next()?;
        if rooms.next().is_some() {
            return None;
        }
        Some(Self {
            room,
            name: group.name.clone(),
            members: group
                .members
                .iter()
                .map(|id| {
                    Some((
                        AccountPin::capture(view, *id)?,
                        group.member_epoch(*id).ok(),
                    ))
                })
                .collect::<Option<Vec<_>>>()?,
            route_generation: view.profile_switch_route_generation,
            settings_generation: view.app_settings_scope_generation,
            page: view.workbench_page,
        })
    }
}
#[derive(Clone, PartialEq, Eq)]
struct MemberActionPin {
    roster: Arc<MemberRosterPin>,
    action: MemberAction,
    member: AccountPin,
    // Do not require an unambiguous owner to render Leave: explicit legacy
    // conflict repair is supported. Instead pin its entire implicated local
    // ownership/alias witness, including other groups' member epochs.
    related_accounts: Vec<AccountPin>,
    related_memberships: Vec<(Id, Id, Option<conclave::MemberEpoch>)>,
    history_selection: Option<Id>,
}
impl MemberActionPin {
    fn capture(view: &View, room: Id, member: Id, action: MemberAction) -> Option<Self> {
        Self::capture_with_roster(
            view,
            Arc::new(MemberRosterPin::capture(view, room)?),
            member,
            action,
        )
    }
    fn capture_with_roster(
        view: &View,
        roster: Arc<MemberRosterPin>,
        member: Id,
        action: MemberAction,
    ) -> Option<Self> {
        let room = roster.room;
        let membership_count = roster
            .members
            .iter()
            .filter(|(pin, _)| pin.account.id == member)
            .count();
        if (action == MemberAction::Add && membership_count != 0)
            || (action != MemberAction::Add && membership_count != 1)
        {
            return None;
        }
        let member = AccountPin::capture(view, member)?;
        if match action {
            MemberAction::Add => view
                .data
                .active_account_for(&member.account, conclave::active_route::RouteUse::Direct)
                .is_err(),
            MemberAction::Settings => view
                .data
                .active_account_for(
                    &member.account,
                    conclave::active_route::RouteUse::Group(room),
                )
                .is_err(),
            MemberAction::History => view
                .data
                .require_group_owner(room, member.account.id)
                .is_err(),
            MemberAction::Leave => false,
        } {
            return None;
        }
        let related_accounts = view
            .data
            .accounts
            .iter()
            .filter(|a| {
                a.id == member.account.id
                    || conclave::room_dispatch_fence::dot_alias(&member.account, a)
            })
            .map(|a| AccountPin::capture(view, a.id))
            .collect::<Option<Vec<_>>>()?;
        let related_ids = related_accounts
            .iter()
            .map(|pin| pin.account.id)
            .collect::<BTreeSet<_>>();
        let related_memberships = view
            .data
            .rooms
            .iter()
            .flat_map(|r| {
                r.members
                    .iter()
                    .filter(|id| related_ids.contains(id))
                    .map(move |id| (r.id, *id, r.member_epoch(*id).ok()))
            })
            .collect();
        Some(Self {
            roster,
            action,
            member,
            related_accounts,
            related_memberships,
            history_selection: if action == MemberAction::History {
                view.room_history_member
            } else {
                None
            },
        })
    }
    fn current(&self, view: &View) -> bool {
        Self::capture(view, self.roster.room, self.member.account.id, self.action).as_ref()
            == Some(self)
    }
}
impl View {
    fn member_action_route(&self, room: Id) -> bool {
        self.selection == Selection::Room(room)
            && self.details_visible()
            && self.workbench_page != WorkbenchPage::Context
            && self.room_members_closed != Some(room)
            && !self.group_management
            && !self.app_settings_open
            && !self.adding
            && !self.room_creating
            && !self.vault_busy
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
    }
    fn member_action_ready(&self, pin: &MemberActionPin) -> bool {
        let id = pin.member.account.id;
        let Some(group) = self.data.rooms.iter().find(|r| r.id == pin.roster.room) else {
            return false;
        };
        if pin.action == MemberAction::History {
            return true;
        }
        if self.busy.contains_key(&pin.roster.room)
            || group.active.is_some()
            || !group.queue.is_empty()
        {
            return false;
        }
        match pin.action {
            MemberAction::Settings | MemberAction::History => true,
            MemberAction::Leave => !self.room_caps_busy_ids().contains(&id),
            MemberAction::Add => {
                self.group_member_available(id) && !self.room_caps_busy_ids().contains(&id)
            }
        }
    }
    pub(super) fn member_action_roster(&self, room: Id) -> Option<Arc<MemberRosterPin>> {
        MemberRosterPin::capture(self, room).map(Arc::new)
    }
    pub(super) fn member_action_button(
        &self,
        roster: Option<&Arc<MemberRosterPin>>,
        account: &Account,
        action: MemberAction,
        cx: &mut Context<Self>,
    ) -> Button {
        let pin = roster.and_then(|roster| {
            MemberActionPin::capture_with_roster(self, roster.clone(), account.id, action)
        });
        let ready = pin
            .as_ref()
            .is_some_and(|pin| self.member_action_ready(pin));
        Button::new(SharedString::from(format!(
            "{}-{}",
            action.button_prefix(),
            account.id
        )))
        .when(action != MemberAction::Add, |b| b.small())
        .label(action.label(account))
        .accessibility_label(format!("{}: {}", action.label(account), account.name))
        .disabled(!ready)
        .on_click(cx.listener(move |view, _, w, cx| {
            if let Some(pin) = pin.as_ref() {
                view.execute_member_action(pin, w, cx);
            }
        }))
    }
    fn execute_member_action(
        &mut self,
        pin: &MemberActionPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if w.has_active_dialog(cx) || w.has_active_sheet(cx) {
            return;
        }
        if !pin.current(self) || !self.member_action_ready(pin) {
            self.status =
                "Group membership changed or busy. Use the current member row; nothing changed."
                    .into();
            cx.notify();
            return;
        }
        let member = pin.member.account.id;
        match pin.action {
            MemberAction::Settings => self.manage_group_account(pin.roster.room, member, w, cx),
            MemberAction::History => {
                self.room_history_member = if self.room_history_member == Some(member) {
                    None
                } else {
                    Some(member)
                };
                cx.notify();
            }
            MemberAction::Leave => self.change_group_member(pin.roster.room, member, false, cx),
            MemberAction::Add => self.change_group_member(pin.roster.room, member, true, cx),
        }
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn native_group_member_painted_actions_exact_epochs() {
        std::thread::Builder::new()
            .name("group-member-actions-fixture".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise)
            .unwrap()
            .join()
            .unwrap();
    }

    fn exercise() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut data = Snapshot::default();
        let mut ids = Vec::new();
        for name in ["Alpha", "Beta", "Gamma", "Delta"] {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("fixture-profile-{name}"));
            a.remote_room = Some(format!("fixture-room-{name}"));
            ids.push(a.id);
            data.add_account(a).unwrap();
        }
        let [a, b, c, d]: [Id; 4] = ids.try_into().unwrap();
        let private = Message::new(
            Role::Assistant,
            "Retained private B".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        let private_id = private.id;
        data.append(b, private.clone()).unwrap();
        let room = data
            .create_owned_room("Membership fixture", vec![a, b], RoomMode::Manual)
            .unwrap();
        let other = data
            .create_owned_room("Other group", vec![d], RoomMode::Manual)
            .unwrap();
        store.save(&data).unwrap();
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
                        size: size(px(1440.), px(900.)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |w, cx| {
                    let view = cx.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(view.clone());
                    view
                },
            )
        });
        app.run_until_parked();
        let handle = app.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        let button = |action: MemberAction, id| {
            SharedString::from(format!("{}-{id}", action.button_prefix()))
        };
        let group_button = |id| SharedString::from(format!("room-{id}"));
        let direct_button = |id| SharedString::from(format!("account-{id}"));
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click(group_button(room), cx);
            view.update(cx, |v, _| v.set_group_watch(None));
            crate::open_inspector_section(w, "workbench-chat", cx);
            assert!(w.try_find(direct_button(b)).is_none());
            let old = [
                MemberAction::Leave,
                MemberAction::History,
                MemberAction::Settings,
            ]
            .map(|action| MemberActionPin::capture(view.read(cx), room, b, action).unwrap());
            let old_add =
                MemberActionPin::capture(view.read(cx), room, c, MemberAction::Add).unwrap();
            view.update(cx, |v, cx| {
                // A queued rendered event from the earlier membership must not
                // act on the same local UUID after a new membership epoch.
                let old_epoch = v.data.rooms[0].member_epoch(b).unwrap();
                v.data.remove_owned_member(room, b).unwrap();
                v.data.add_owned_member(room, b).unwrap();
                assert_ne!(v.data.rooms[0].member_epoch(b).unwrap(), old_epoch);
                v.store.save(&v.data).unwrap();
                let baseline = std::fs::read(v.store.path()).unwrap();
                for pin in old.iter().chain(std::iter::once(&old_add)) {
                    v.execute_member_action(pin, w, cx);
                    assert!(v.status.contains("membership changed"));
                    assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
                }
                assert!(v.data.require_group_owner(room, b).is_ok());
                assert!(v.data.require_direct_owner(c).is_ok());
                assert!(v.selection == Selection::Room(room));
                assert!(v.room_history_member.is_none() && !v.group_management);
                assert!(v.busy.is_empty() && v.data.rooms[0].messages.is_empty());
            });
            w.render_frame(cx);
            let history = button(MemberAction::History, b);
            crate::reveal_inspector_section(w, history.clone(), cx);
            assert!(w.find(history.clone()).visible());
            w.click(history, cx);
            assert_eq!(view.read(cx).room_history_member, Some(b));
            assert_eq!(
                view.read(cx).data.messages(b),
                std::slice::from_ref(&private)
            );
            assert!(view.read(cx).data.rooms[0].messages.is_empty());
            assert!(
                w.try_find(SharedString::from(format!(
                    "group-private-row-{private_id}"
                )))
                .is_some()
            );
            let old_history =
                MemberActionPin::capture(view.read(cx), room, b, MemberAction::History).unwrap();
            w.click(group_button(other), cx);
            view.update(cx, |v, cx| {
                v.set_group_watch(None);
                v.execute_member_action(&old_history, w, cx);
                assert!(v.selection == Selection::Room(other));
                assert!(v.room_history_member.is_none());
            });
            w.click(group_button(room), cx);
            view.update(cx, |v, cx| {
                v.set_group_watch(None);
                v.execute_member_action(&old_history, w, cx);
                assert!(v.room_history_member.is_none());
                let old_add = MemberActionPin::capture(v, room, c, MemberAction::Add).unwrap();
                let baseline = std::fs::read(v.store.path()).unwrap();
                // Synthetic credential mutation is purely local, and removed
                // synchronously before any event loop can start observation.
                v.credentials
                    .set(c, "synthetic-only-never-used".into())
                    .unwrap();
                v.execute_member_action(&old_add, w, cx);
                assert!(v.data.require_direct_owner(c).is_ok());
                v.credentials.remove(c);
                // Even after cancellation, the observer owns its lease until
                // worker completion. No new owner may be published meanwhile.
                v.dot_watch_leases
                    .insert(c, Arc::new(AtomicBool::new(true)));
                let fresh = MemberActionPin::capture(v, room, c, MemberAction::Add).unwrap();
                v.execute_member_action(&fresh, w, cx);
                assert!(v.data.require_direct_owner(c).is_ok());
                assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
                v.dot_watch_leases.remove(&c);
                cx.notify();
            });
            w.render_frame(cx);
            crate::open_inspector_section(w, "workbench-chat", cx);
            let add = button(MemberAction::Add, c);
            crate::reveal_inspector_section(w, add.clone(), cx);
            assert!(w.find(add.clone()).visible());
            let before_add =
                MemberActionPin::capture(view.read(cx), room, c, MemberAction::Add).unwrap();
            w.click(add, cx);
            assert!(view.read(cx).data.require_group_owner(room, c).is_ok());
            assert!(w.try_find(direct_button(c)).is_none());
            let leave = button(MemberAction::Leave, c);
            crate::reveal_inspector_section(w, leave.clone(), cx);
            w.click(leave, cx);
            assert!(view.read(cx).data.require_direct_owner(c).is_ok());
            view.update(cx, |v, cx| {
                let baseline = std::fs::read(v.store.path()).unwrap();
                // The ordered roster returned to its original values, but
                // the old Add click must not repeat a completed add/leave cycle.
                v.execute_member_action(&before_add, w, cx);
                assert!(v.data.require_direct_owner(c).is_ok());
                assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
            });
            let leave = button(MemberAction::Leave, b);
            crate::reveal_inspector_section(w, leave.clone(), cx);
            w.click(leave, cx);
            assert!(view.read(cx).data.require_direct_owner(b).is_ok());
            assert!(w.try_find(direct_button(b)).is_some());
            assert_eq!(
                view.read(cx).data.messages(b),
                std::slice::from_ref(&private)
            );
            // Legacy duplicate ownership remains explicitly repairable. A
            // fresh reviewed Leave removes only the exact painted assignment.
            view.update(cx, |v, cx| {
                v.data.add_owned_member(room, b).unwrap();
                let legacy = v.data.rooms.iter_mut().find(|r| r.id == other).unwrap();
                legacy.members.push(b);
                legacy.reconcile_member_epochs(conclave::now_ms());
                v.store.save(&v.data).unwrap();
                assert!(v.data.room_owner(b).is_err());
                assert!(MemberActionPin::capture(v, room, b, MemberAction::History).is_none());
                assert!(MemberActionPin::capture(v, room, b, MemberAction::Settings).is_none());
                let stale = MemberActionPin::capture(v, room, b, MemberAction::Leave).unwrap();
                let legacy = v.data.rooms.iter_mut().find(|r| r.id == other).unwrap();
                legacy.member_epochs.remove(&b);
                legacy.reconcile_member_epochs(conclave::now_ms());
                v.store.save(&v.data).unwrap();
                let baseline = std::fs::read(v.store.path()).unwrap();
                v.execute_member_action(&stale, w, cx);
                assert!(v.data.room_owner(b).is_err());
                assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
                cx.notify();
            });
            w.render_frame(cx);
            let leave = button(MemberAction::Leave, b);
            crate::reveal_inspector_section(w, leave.clone(), cx);
            assert_ne!(w.find(leave.clone()).disabled(), Some(true));
            w.click(leave, cx);
            let v = view.read(cx);
            assert!(v.data.require_group_owner(other, b).is_ok());
            assert!(w.try_find(direct_button(b)).is_none());
            assert!(
                v.data
                    .rooms
                    .iter()
                    .all(|r| r.messages.is_empty() && r.queue.is_empty())
            );
            assert_eq!(v.data.messages(b), &[private]);
            assert!(v.busy.is_empty() && v.credentials.is_empty());
            assert_eq!(
                serde_json::to_value(v.store.load().unwrap()).unwrap(),
                serde_json::to_value(&v.data).unwrap()
            );
        })
        .unwrap();
    }
}

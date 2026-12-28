//! BotArk CommandPalette local-room member-name search. Only current public
//! roster names are indexed; no transcript, credential or remote identifier.
use super::*;

#[derive(Clone, PartialEq, Eq)]
struct GroupMemberPin {
    account_id: Id,
    account: Option<Account>,
    epoch: Option<conclave::MemberEpoch>,
    owner_current: bool,
    credential_generation: Option<Id>,
}
#[derive(Clone, PartialEq, Eq)]
enum EntryScope {
    Command,
    Direct(Box<Account>, Option<Id>),
    Group(Vec<GroupMemberPin>),
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct PaletteEntry {
    pub(super) label: String,
    pub(super) target: Selection,
    pub(super) keywords: Vec<String>,
    scope: EntryScope,
}
impl PaletteEntry {
    fn command(label: &str, target: Selection) -> Self {
        Self {
            label: label.into(),
            target,
            keywords: Vec::new(),
            scope: EntryScope::Command,
        }
    }
}

pub(super) fn entries(data: &Snapshot, credentials: &Credentials) -> Vec<PaletteEntry> {
    // Preserve original labels and ordering (including command indices).
    let mut out = vec![
        PaletteEntry::command("Workspace dashboard", Selection::Workspace),
        PaletteEntry::command("Search local transcripts", Selection::Search),
        PaletteEntry::command("MCP workspace", Selection::Mcp),
        PaletteEntry::command("Prompt schedules", Selection::Schedules),
        PaletteEntry::command("Slack Socket Mode", Selection::Slack),
    ];
    out.extend(
        data.accounts
            .iter()
            .filter(|a| data.require_direct_owner(a.id).is_ok())
            .map(|a| PaletteEntry {
                label: format!("Account: {} • {}", a.name, a.provider.label()),
                target: Selection::Account(a.id),
                keywords: Vec::new(),
                scope: EntryScope::Direct(Box::new(a.clone()), credentials.generation(a.id)),
            }),
    );
    out.extend(data.rooms.iter().map(|room| {
        let members: Vec<GroupMemberPin> = room
            .members
            .iter()
            .map(|id| GroupMemberPin {
                account_id: *id,
                account: data.account(*id).ok().cloned(),
                epoch: room.member_epoch(*id).ok(),
                owner_current: data.require_group_owner(room.id, *id).is_ok(),
                credential_generation: credentials.generation(*id),
            })
            .collect();
        // Legacy conflicting groups may retain the original title for local
        // repair. Do not index any ambiguous member as an owning route.
        let current = members.iter().all(|m| {
            m.owner_current
                && m.epoch.is_some()
                && m.account.as_ref().is_some_and(|a| a.validate().is_ok())
        }) && room.members.iter().copied().collect::<BTreeSet<_>>().len()
            == room.members.len();
        let keywords = if current {
            members
                .iter()
                .filter_map(|m| m.account.as_ref().map(|a| a.name.clone()))
                .collect()
        } else {
            Vec::new()
        };
        PaletteEntry {
            label: format!("Room: {}", room.name),
            target: Selection::Room(room.id),
            keywords,
            scope: EntryScope::Group(members),
        }
    }));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (Snapshot, Id, Id, Id) {
        let mut state = Snapshot::default();
        let mut member = Account::new(
            "Unique palette member",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        member.remote_profile = Some("never-index-remote-profile".into());
        member.remote_room = Some("never-index-remote-room".into());
        let other = Account::new(
            "Separate direct",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let (member_id, direct) = (member.id, other.id);
        state.add_account(member).unwrap();
        let member = member_id;
        state.add_account(other).unwrap();
        state
            .append(
                member,
                Message::new(
                    Role::Assistant,
                    "never index private transcript".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        let group = state
            .create_owned_room("Coordination room", vec![member], RoomMode::Manual)
            .unwrap();
        (state, member, direct, group)
    }
    #[::core::prelude::v1::test]
    fn group_keyword_exact_current_owner_and_epoch() {
        let (mut state, member, direct, group) = fixture();
        let keys = Credentials::default();
        let before = entries(&state, &keys);
        assert_eq!(before.len(), 7);
        assert!(before[5].target == Selection::Account(direct));
        assert!(before[6].target == Selection::Room(group));
        assert_eq!(before[6].label, "Room: Coordination room");
        assert_eq!(before[6].keywords, vec!["Unique palette member"]);
        assert!(
            before
                .iter()
                .all(|e| e.target != Selection::Account(member))
        );
        assert!(
            before
                .iter()
                .flat_map(|e| &e.keywords)
                .all(|s| !s.contains("never-index") && !s.contains("never index"))
        );
        let old = before[6].clone();
        state.rooms[0].member_epochs.get_mut(&member).unwrap().id = Id::new_v4();
        let after = entries(&state, &keys);
        assert!(after[6] != old);
        assert_eq!(after[6].keywords, old.keywords);
        state.remove_owned_member(group, member).unwrap();
        let after_leave = entries(&state, &keys);
        assert!(
            after_leave
                .iter()
                .any(|e| e.target == Selection::Account(member))
        );
        assert!(
            after_leave
                .iter()
                .find(|e| e.target == Selection::Room(group))
                .unwrap()
                .keywords
                .is_empty()
        );
        state.add_owned_member(group, member).unwrap();
        assert!(
            entries(&state, &keys)
                .iter()
                .find(|e| e.target == Selection::Room(group))
                .unwrap()
                != &old
        );
    }

    #[::core::prelude::v1::test]
    fn legacy_conflict_keeps_title_but_does_not_index_ambiguous_owner() {
        let (mut state, member, _, group) = fixture();
        state.rooms.push(
            conclave::Room::new("Conflicting group", vec![member], RoomMode::Manual).unwrap(),
        );
        let rows = entries(&state, &Credentials::default());
        assert!(
            rows.iter()
                .find(|e| e.target == Selection::Room(group))
                .unwrap()
                .keywords
                .is_empty()
        );
        assert!(!rows.iter().any(|e| e.target == Selection::Account(member)));
        assert!(
            rows.iter()
                .filter(|e| matches!(e.target, Selection::Room(_)))
                .all(|e| e.keywords.is_empty())
        );
    }

    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[::core::prelude::v1::test]
    fn native_palette_find_exact_group_by_public_member() {
        use gpui_kit::test::TestWindowExt;
        use std::{cell::RefCell, rc::Rc};
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                let (data, member, _, group) = fixture();
                let dir = tempfile::tempdir().unwrap();
                let path = dir.path().join("workspace.json");
                let store = Store::new(path.clone()).lock().unwrap();
                store.save(&data).unwrap();
                let baseline = std::fs::read(&path).unwrap();
                let slot = Rc::new(RefCell::new(None::<Entity<View>>));
                let capture = slot.clone();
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
                                size: size(px(1024.), px(768.)),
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
                cx.run_until_parked();
                let window = cx.update(|app| app.windows().last().copied()).unwrap();
                drop(opening);
                let view = slot.borrow_mut().take().unwrap();
                let search = |cx: &mut gpui_kit::HeadlessAppContext, query: &str| {
                    cx.update_window(window, |_, w, app| {
                        w.render_frame(app);
                        w.click("command-palette", app);
                    })
                    .unwrap();
                    cx.run_until_parked();
                    cx.update_window(window, |_, w, app| {
                        w.render_frame(app);
                        w.input(query, app);
                    })
                    .unwrap();
                    cx.run_until_parked();
                };
                search(&mut cx, "never index private transcript");
                cx.update_window(window, |_, w, app| {
                    let command = view.read(app).command_palette.as_ref().unwrap().1.clone();
                    assert_eq!(command.read(app).matched_count(), 0);
                    w.press("escape", app);
                    w.press("escape", app);
                })
                .unwrap();
                cx.run_until_parked();
                cx.update_window(window, |_, _, app| {
                    assert!(view.read(app).command_palette.is_none());
                })
                .unwrap();
                search(&mut cx, "Unique palette member");
                let original_epoch = cx
                    .update_window(window, |_, w, app| {
                        let command = view.read(app).command_palette.as_ref().unwrap().1.clone();
                        assert_eq!(command.read(app).matched_count(), 1);
                        assert_eq!(command.read(app).selected_index().unwrap().row, 6);
                        let epoch = view.update(app, |v, cx| {
                            let old = v.data.rooms[0].member_epoch(member).unwrap();
                            v.data.rooms[0].member_epochs.get_mut(&member).unwrap().id =
                                Id::new_v4();
                            cx.notify();
                            old
                        });
                        w.press("enter", app);
                        epoch
                    })
                    .unwrap();
                // GPUI CommandState::confirm defers on_confirm to the window;
                // observe the actual stale-entry rejection after it executes.
                cx.run_until_parked();
                cx.update_window(window, |_, _, app| {
                    let v = view.read(app);
                    assert!(v.selection == Selection::Workspace);
                    assert!(v.command_palette.is_none());
                    assert_eq!(v.status, "Navigation changed; reopen the command palette.");
                    assert!(v.credentials.is_empty());
                    assert_eq!(std::fs::read(&path).unwrap(), baseline);
                    view.update(app, |v, cx| {
                        v.data.rooms[0].member_epochs.insert(member, original_epoch);
                        cx.notify();
                    });
                })
                .unwrap();
                search(&mut cx, "Unique palette member");
                cx.update_window(window, |_, w, app| {
                    let cmd = view.read(app).command_palette.as_ref().unwrap().1.clone();
                    let match_index = cmd.read(app).selected_index().unwrap();
                    assert_eq!(cmd.read(app).matched_count(), 1);
                    w.click(match_index, app);
                })
                .unwrap();
                cx.run_until_parked();
                cx.update_window(window, |_, _, app| {
                    let v = view.read(app);
                    assert!(v.selection == Selection::Room(group));
                    assert!(v.command_palette.is_none());
                    assert!(v.credentials.is_empty());
                    assert_eq!(std::fs::read(&path).unwrap(), baseline);
                })
                .unwrap();
            })
            .unwrap()
            .join()
            .unwrap();
    }
}

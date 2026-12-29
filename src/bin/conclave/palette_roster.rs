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
    Direct(Box<Account>, Option<Id>, Option<Id>),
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
    out.extend(data.accounts.iter().filter_map(|a| {
        data.active_account_for(a, conclave::active_route::RouteUse::Direct)
            .ok()?;
        Some(PaletteEntry {
            label: format!("Account: {} • {}", a.name, a.provider.label()),
            target: Selection::Account(a.id),
            keywords: Vec::new(),
            scope: EntryScope::Direct(
                Box::new(a.clone()),
                credentials.generation(a.id),
                data.account_lifecycle_revision(a.id).ok()?,
            ),
        })
    }));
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

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod archive_roster_tests {
    use super::*;
    use conclave::account_lifecycle::{LifecycleReview, LifecycleState};
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn native_archived_account_hidden_from_active_routes_keeps_local_history() {
        std::thread::Builder::new()
            .name("archive-roster-native".into())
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
        let path = store.path().to_owned();
        let mut data = Snapshot::default();
        let make = |name: &str| {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("profile-{name}"));
            a.remote_room = Some(format!("room-{name}"));
            a
        };
        let archived = make("RetiredFixture");
        let aid = archived.id;
        let current = make("CurrentFixture");
        let bid = current.id;
        data.add_account(archived.clone()).unwrap();
        data.add_account(current).unwrap();
        let message = data
            .append(
                aid,
                Message::new(
                    Role::Assistant,
                    "Exact historical archive sentinel".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        data.set_account_pinned(aid, true).unwrap();
        store.save(&data).unwrap();
        let credentials = Credentials::default();
        let protected = BTreeSet::new();
        let old = entries(&data, &credentials)
            .into_iter()
            .find(|e| e.target == Selection::Account(aid))
            .unwrap();
        let review = LifecycleReview::prepare(
            &data,
            &credentials,
            aid,
            LifecycleState::Archived,
            &protected,
        )
        .unwrap();
        let id = review.id();
        store
            .confirm_account_lifecycle(&mut data, &credentials, review, id, &protected)
            .unwrap();
        assert!(data.is_account_archived(aid));
        assert!(data.require_direct_owner(aid).is_ok());
        assert!(data.is_account_pinned(aid));
        assert_eq!(data.account(aid).unwrap(), &archived);
        assert!(route_chat_selection(&data, Selection::Account(aid)).is_err());
        assert!(
            entries(&data, &credentials)
                .iter()
                .all(|e| e.target != Selection::Account(aid))
        );
        let baseline = std::fs::read(&path).unwrap();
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
                    let v = cx.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        app.run_until_parked();
        let window = app.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        let node = |prefix: &str, id: Id| SharedString::from(format!("{prefix}-{id}"));
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.find(node("account", bid)).visible());
            assert!(w.try_find(node("account", aid)).is_none());
            assert!(w.try_find(node("workspace-account-setup", aid)).is_none());
            w.click("sidebar-collapse", cx);
            w.render_frame(cx);
            assert!(w.try_find(node("account", aid)).is_none());
            view.update(cx, |v, cx| {
                v.sidebar_collapsed = false;
                assert!(!v.group_member_available(aid));
                assert!(v.group_member_available(bid));
                v.navigate(Selection::Account(aid), w, cx);
                assert!(v.selection == Selection::Workspace);
                v.navigate_inner(Selection::Account(aid), false, w, cx);
                assert!(v.selection == Selection::Workspace);
                v.navigate_inner(Selection::Account(aid), true, w, cx);
                assert!(v.selection == Selection::Workspace);
                // Simulate a stale selected route without bypassing any
                // transport guard. Rendering itself must not expose a chat.
                v.selection = Selection::Account(aid);
                v.dot_pane = DotPane::Native;
                v.inspector = true;
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.find("inactive-account-route").visible());
            assert!(w.try_find("conversation-composer").is_none());
            assert!(w.try_find("workbench-container").is_none());
            view.update(cx, |v, cx| {
                assert!(v.direct_search_account().is_none());
                v.navigate(Selection::Search, w, cx);
                v.search_results =
                    conclave::search::search(&v.data, "Exact historical archive sentinel", 10)
                        .unwrap();
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.find("search-hit-0").visible());
            w.click("search-hit-0", cx);
            let v = view.read(cx);
            assert_eq!(
                v.search_open,
                Some((conclave::search::Source::Account(aid), message))
            );
            assert_eq!(
                conclave::search::resolve(
                    &v.data,
                    &conclave::search::Source::Account(aid),
                    message
                )
                .unwrap()
                .text,
                "Exact historical archive sentinel"
            );
            assert!(v.selection == Selection::Search);
            assert!(v.credentials.is_empty() && v.busy.is_empty());
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| v.navigate(Selection::Schedules, w, cx));
            w.render_frame(cx);
            assert!(w.try_find(node("schedule-target", aid)).is_none());
            assert!(w.try_find(node("schedule-target", bid)).is_some());
            w.click("app-settings-open", cx);
            crate::app_settings::click_settings_page(w, "ChatGPT Dot accounts", cx);
            let state = view.read(cx).app_settings_state.clone();
            state.update(cx, |s, cx| s.set_query("RetiredFixture", w, cx));
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.find(node("app-account-row", aid)).visible());
            assert!(w.try_find(node("app-account-open", aid)).is_none());
            assert!(w.try_find(node("app-account-settings", aid)).is_none());
            assert!(w.try_find(node("app-account-clear", aid)).is_none());
            assert!(view.read(cx).settings_account_row_pin(aid, cx).is_none());
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
            view.update(cx, |v, cx| {
                // Private fixture-only core restore; no product UI exposed.
                let protected = BTreeSet::new();
                let r = LifecycleReview::prepare(
                    &v.data,
                    &v.credentials,
                    aid,
                    LifecycleState::Active,
                    &protected,
                )
                .unwrap();
                let id = r.id();
                v.store
                    .confirm_account_lifecycle(&mut v.data, &v.credentials, r, id, &protected)
                    .unwrap();
                assert!(!v.data.is_account_archived(aid));
                assert!(v.data.is_account_pinned(aid));
                let fresh = entries(&v.data, &v.credentials)
                    .into_iter()
                    .find(|e| e.target == Selection::Account(aid))
                    .unwrap();
                assert!(fresh != old, "pre-archive palette pin resurrected");
                assert!(v.credentials.is_empty() && v.busy.is_empty());
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find(node("account", aid)).is_some());
        })
        .unwrap();
    }
}

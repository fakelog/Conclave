//! Find in the visible local group transcript, adapted from BotArk's shared
//! TranscriptSearchBar. Retained private DM content is never a search input.
use super::*;
use gpui_kit::assets::IconName;

#[derive(PartialEq, Eq)]
pub(super) struct GroupFindScope {
    room: Id,
    members: Vec<(Account, conclave::MemberEpoch)>,
}
impl GroupFindScope {
    fn capture(data: &Snapshot, room: Id) -> conclave::Result<Self> {
        let mut groups = data.rooms.iter().filter(|r| r.id == room);
        let r = groups.next().ok_or(Error::NotFound)?;
        if groups.next().is_some() {
            return Err(Error::Conflict);
        }
        let mut members = Vec::new();
        for &id in &r.members {
            let a = data
                .active_account(id, conclave::active_route::RouteUse::Group(room))?
                .account();
            members.push((a.clone(), r.member_epoch(id)?));
        }
        Ok(Self { room, members })
    }
    fn current(&self, data: &Snapshot) -> bool {
        Self::capture(data, self.room).is_ok_and(|fresh| fresh == *self)
    }
}

pub(super) struct GroupFind {
    scope: GroupFindScope,
    session: Id,
    query: String,
    selected: Option<Id>,
    reveal: bool,
}

/// One synchronous View::render's results, never retained by View or
/// captured by an action. A later action always searches current data.
pub(super) struct GroupFindPaint {
    room: Id,
    session: Id,
    query: String,
    hits: Vec<Id>,
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
thread_local! {
    // Actual frame witness: (all group_hits calls, completed sync passes).
    static GROUP_FIND_PAINT_COUNTS: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

/// Match the visible text (including classified final body, not its hidden
/// protocol prefix), never deleted rows or retained per-account history.
fn group_hits(data: &Snapshot, room: Id, query: &str) -> Vec<Id> {
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    GROUP_FIND_PAINT_COUNTS.with(|counts| {
        let (calls, syncs) = counts.get();
        counts.set((calls + 1, syncs));
    });
    conclave::search::group_find_hits(data, room, query)
}

impl View {
    #[cfg(all(target_os = "linux", feature = "portal-open"))]
    pub(super) fn group_external_find_scope(
        &self,
        cx: &App,
    ) -> Option<(Id, SharedString, Option<Id>)> {
        self.group_find.as_ref().map(|f| {
            (
                f.session,
                self.group_find_query.read(cx).value(),
                f.selected,
            )
        })
    }
    fn group_find_route_ok(&self, room: Id) -> bool {
        self.selection == Selection::Room(room)
            && !self.group_management
            && !self.app_settings_open
            && !self.adding
            && !self.room_creating
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.saved_document.is_none()
    }
    pub(super) fn group_find_current_session(&self, room: Id, session: Id) -> bool {
        self.group_find_route_ok(room)
            && self.group_find.as_ref().is_some_and(|find| {
                find.scope.room == room && find.session == session && find.scope.current(&self.data)
            })
    }
    pub(super) fn reset_group_find(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        #[cfg(all(target_os = "linux", feature = "portal-open"))]
        self.cancel_group_link_worker();
        self.group_find = None;
        self.group_reference_reveal = None;
        self.group_find_query
            .update(cx, |i, cx| i.set_value("", w, cx));
        self.group_find_scroll = ScrollHandle::new();
        self.group_viewport_owner_generation = Id::new_v4();
        self.group_eager_follow = true;
        self.group_scroll_intent = Id::new_v4();
        self.virtual_group = None;
        self.group_eager_map = None;
        self.group_scroll_request = None;
    }
    fn toggle_group_find(
        &mut self,
        scope: GroupFindScope,
        expected: Option<Id>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.group_find_route_ok(scope.room)
            || !self.group_forward_action_visible(scope.room, w, cx)
            || !scope.current(&self.data)
            || self.group_find.as_ref().map(|f| f.session) != expected
        {
            return;
        }
        #[cfg(all(target_os = "linux", feature = "portal-open"))]
        self.cancel_group_link_worker();
        if expected.is_some() {
            self.group_find = None;
            self.group_reference_reveal = None;
            self.group_find_query
                .update(cx, |i, cx| i.set_value("", w, cx));
            self.composer.read(cx).focus_handle(cx).focus(w, cx);
        } else {
            self.group_find_query
                .update(cx, |i, cx| i.set_value("", w, cx));
            self.group_find = Some(GroupFind {
                scope,
                session: Id::new_v4(),
                query: String::new(),
                selected: None,
                reveal: false,
            });
            self.group_find_query.read(cx).focus_handle(cx).focus(w, cx);
        }
        cx.notify();
    }
    pub(super) fn keyboard_open_group_find(
        &mut self,
        room: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.group_find_route_ok(room) || !self.group_forward_action_visible(room, w, cx) {
            return;
        }
        let Ok(scope) = GroupFindScope::capture(&self.data, room) else {
            return;
        };
        if let Some(find) = self.group_find.as_ref() {
            if find.scope != scope || !self.group_find_current_session(room, find.session) {
                return;
            }
            self.group_find_query.read(cx).focus_handle(cx).focus(w, cx);
            self.group_find_query
                .update(cx, |input, cx| input.select_all(w, cx));
            cx.notify();
        } else {
            self.toggle_group_find(scope, None, w, cx);
        }
    }
    fn keyboard_group_find_action(
        &mut self,
        room: Id,
        session: Id,
        step: Option<i32>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.keyboard_find_available(w, cx)
            || !self.group_find_current_session(room, session)
            || !self.group_forward_action_visible(room, w, cx)
        {
            return false;
        }
        let query = self.group_find_query.read(cx);
        if query.is_composing() || !query.focus_handle(cx).is_focused(w) {
            return false;
        }
        match step {
            Some(direction @ (-1 | 1)) => self.step_group_find(room, session, direction, w, cx),
            None => self.close_group_find(room, session, w, cx),
            _ => return false,
        }
        true
    }
    fn step_group_find(
        &mut self,
        room: Id,
        session: Id,
        direction: i32,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.group_find_current_session(room, session)
            || !self.group_forward_action_visible(room, w, cx)
        {
            return;
        }
        #[cfg(all(target_os = "linux", feature = "portal-open"))]
        self.cancel_group_link_worker();
        let query = self.group_find_query.read(cx).value().to_string();
        let hits = group_hits(&self.data, room, &query);
        let Some(find) = self.group_find.as_mut() else {
            return;
        };
        let selected = if find.query == query {
            find.selected.filter(|id| hits.contains(id))
        } else {
            None
        };
        find.query = query;
        find.selected = direct_hit_step(&hits, selected, direction);
        find.reveal = true;
        self.group_find_query.read(cx).focus_handle(cx).focus(w, cx);
        cx.notify();
    }
    fn close_group_find(&mut self, room: Id, session: Id, w: &mut Window, cx: &mut Context<Self>) {
        if !self.group_find_current_session(room, session)
            || !self.group_forward_action_visible(room, w, cx)
        {
            return;
        }
        #[cfg(all(target_os = "linux", feature = "portal-open"))]
        self.cancel_group_link_worker();
        self.group_find = None;
        self.group_reference_reveal = None;
        self.group_find_query
            .update(cx, |i, cx| i.set_value("", w, cx));
        self.composer.read(cx).focus_handle(cx).focus(w, cx);
        cx.notify();
    }
    /// Resolve a pending stable UUID against the exact current rendered row
    /// order at render time. The scroll owner has one extra direct child
    /// per nonempty retained-private-history section. They are excluded from
    /// matching but their real geometry must be counted to reveal the public row.
    pub(super) fn sync_group_find(&mut self, cx: &mut Context<Self>) -> Option<GroupFindPaint> {
        let find = self.group_find.as_ref()?;
        let room = find.scope.room;
        if !self.group_find_route_ok(room) || !find.scope.current(&self.data) {
            self.group_find = None;
            self.group_reference_reveal = None;
            return None;
        }
        let session = find.session;
        let query = self.group_find_query.read(cx).value().to_string();
        let hits = group_hits(&self.data, room, &query);
        let selected = if query == find.query {
            find.selected.filter(|id| hits.contains(id))
        } else {
            None
        }
        .or_else(|| hits.first().copied());
        let explicit = find.reveal || query != find.query;
        let reveal = explicit || selected != find.selected;
        if reveal && let Some(id) = selected {
            self.request_group_reveal(room, id, virtual_group::GroupReveal::Find(find.session));
        }
        let find = self.group_find.as_mut()?;
        find.query = query.clone();
        find.selected = selected;
        find.reveal = false;
        if explicit {
            self.begin_reference_find_reveal(room, selected, session, &query);
        } else if reveal {
            // Passive history/deletion updates retain existing row Find
            // behavior, but never schedule a new specific reference scroll.
            self.group_reference_reveal = None;
        } else {
            self.prune_stale_reference_reveal(cx);
        }
        #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
        GROUP_FIND_PAINT_COUNTS.with(|counts| {
            let (calls, syncs) = counts.get();
            counts.set((calls, syncs + 1));
        });
        Some(GroupFindPaint {
            room,
            session,
            query,
            hits,
        })
    }
    pub(super) fn group_find_selected(&self, room: Id) -> Option<Id> {
        self.group_find
            .as_ref()
            .filter(|f| {
                f.scope.room == room
                    && self.group_find_route_ok(room)
                    && f.scope.current(&self.data)
            })
            .and_then(|f| f.selected)
    }
    pub(super) fn group_find_reference_query(&self, room: Id, row: Id) -> Option<&str> {
        self.group_find
            .as_ref()
            .filter(|find| find.scope.room == room && find.selected == Some(row))
            .map(|find| find.query.as_str())
    }
    pub(super) fn group_find_button(&self, room: Id, cx: &mut Context<Self>) -> Option<Button> {
        let scope = GroupFindScope::capture(&self.data, room).ok()?;
        let expected = self
            .group_find
            .as_ref()
            .filter(|f| f.scope == scope)
            .map(|f| f.session);
        let label = if expected.is_some() {
            "Close find"
        } else {
            "Find"
        };
        // Button callbacks may run more than once; retain the exact painted
        // scope with a shared pin and recapture only after verifying it.
        Some(
            Button::new("group-search-toggle")
                .icon(IconName::Search)
                .small()
                .ghost()
                .rounded_full()
                .w(rems(2.))
                .h(rems(2.))
                .tooltip(label)
                .accessibility_label(label)
                .on_click(cx.listener(move |v, _, w, cx| {
                    if scope.current(&v.data)
                        && let Ok(fresh) = GroupFindScope::capture(&v.data, room)
                    {
                        v.toggle_group_find(fresh, expected, w, cx);
                    }
                })),
        )
    }
    pub(super) fn group_find_panel(
        &self,
        room: Id,
        paint: Option<&GroupFindPaint>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let find = self
            .group_find
            .as_ref()
            .filter(|f| self.group_find_current_session(room, f.session))?;
        let session = find.session;
        // The scope check above is still authoritative. Only this render's
        // exact room/session/query may borrow its already-computed matches.
        let hits = paint
            .filter(|p| {
                p.room == room
                    && p.session == session
                    && p.query == find.query
                    && self.group_find_query.read(cx).value().as_ref() == p.query
            })
            .map_or_else(
                || std::borrow::Cow::Owned(group_hits(&self.data, room, &find.query)),
                |p| std::borrow::Cow::Borrowed(p.hits.as_slice()),
            );
        let current = find
            .selected
            .and_then(|id| hits.iter().position(|m| *m == id));
        let label = format!("{} / {}", current.map_or(0, |i| i + 1), hits.len());
        Some(
            h_flex()
                .id("group-transcript-search")
                .flex_shrink_0()
                .gap_1()
                .px_4()
                .py_2()
                .border_b_1()
                .border_color(cx.theme().border)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .capture_action(cx.listener(
                            move |v, action: &gpui_kit::component::input::Enter, w, cx| {
                                if !action.secondary
                                    && v.keyboard_group_find_action(
                                        room,
                                        session,
                                        Some(if action.shift { -1 } else { 1 }),
                                        w,
                                        cx,
                                    )
                                {
                                    cx.stop_propagation();
                                }
                            },
                        ))
                        .capture_action(cx.listener(
                            move |v, _: &gpui_kit::component::input::Escape, w, cx| {
                                if v.keyboard_group_find_action(room, session, None, w, cx) {
                                    cx.stop_propagation();
                                }
                            },
                        ))
                        .child(
                            Input::new(&self.group_find_query)
                                .aria_label("Find in group conversation")
                                .accessibility_id("conclave.group.find.query"),
                        ),
                )
                .child(
                    div()
                        .id("group-search-count")
                        .text_xs()
                        .child(label.clone().test_text(label))
                        .test_support(),
                )
                .child(
                    Button::new("group-search-prev")
                        .small()
                        .label("Previous")
                        .tooltip("Previous match (Shift+Enter)")
                        .disabled(current.is_none())
                        .on_click(cx.listener(move |v, _, w, cx| {
                            v.step_group_find(room, session, -1, w, cx)
                        })),
                )
                .child(
                    Button::new("group-search-next")
                        .small()
                        .label("Next")
                        .tooltip("Next match (Enter)")
                        .disabled(current.is_none())
                        .on_click(cx.listener(move |v, _, w, cx| {
                            v.step_group_find(room, session, 1, w, cx)
                        })),
                )
                .child(
                    Button::new("group-search-close")
                        .small()
                        .label("Close")
                        .tooltip("Close find (Esc)")
                        .on_click(
                            cx.listener(move |v, _, w, cx| {
                                v.close_group_find(room, session, w, cx)
                            }),
                        ),
                )
                .test_support()
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use conclave::{
        dot_celsius::{CelsiusEvent, CelsiusObservation},
        room_async_projection::RoomProjection,
    };
    fn fixture() -> (Snapshot, Id, Id, Id, Id, Id) {
        let mut data = Snapshot::default();
        let mut accounts = Vec::new();
        for name in ["First", "Second"] {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_room = Some(format!("fixture-room-{name}"));
            a.remote_profile = Some(format!("fixture-profile-{name}"));
            accounts.push(a.clone());
            data.add_account(a).unwrap();
        }
        let a = &accounts[0];
        let b = &accounts[1];
        data.append(
            a.id,
            Message::new(
                Role::User,
                "needle PRIVATEONLY".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
        data.append(
            b.id,
            Message::new(
                Role::User,
                "needle PRIVATESECOND".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
        let room = data
            .create_owned_room("Group find fixture", vec![a.id, b.id], RoomMode::Manual)
            .unwrap();
        let joined = data.rooms[0].member_epoch(a.id).unwrap().joined_at_ms;
        let mut first = None;
        let mut last = None;
        for i in 0..34 {
            let text = if i == 1 {
                "Visible Needle first".into()
            } else if i == 33 {
                "Visible NEEDLE last".into()
            } else {
                format!("Public filler {i}; group transcript row.")
            };
            let mut m = Message::new(Role::User, text, None, Delivery::Accepted).unwrap();
            m.created_at_ms = joined + 1 + i;
            if i == 1 {
                first = Some(m.id)
            } else if i == 33 {
                last = Some(m.id)
            };
            data.rooms[0].messages.push(m);
        }
        let mut removed = Message::new(
            Role::Assistant,
            "needle DELETEDONLY".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        removed.remote_id = Some("fixture-removed".into());
        removed.created_at_ms = joined + 40;
        let pin = RoomProjection::capture(&data, a.id, room, joined).unwrap();
        let event = CelsiusObservation {
            account: a.id,
            profile: a.remote_profile.clone().unwrap(),
            room: a.remote_room.clone().unwrap(),
            event: CelsiusEvent::Message {
                message: Box::new(removed),
                update: false,
            },
        };
        assert_eq!(pin.merge_celsius(&mut data, event).unwrap().group.added, 1);
        let deleted = data.rooms[0].messages.last().unwrap().id;
        let mut json = serde_json::to_value(&data).unwrap();
        json["dot_tombstones"] = serde_json::json!({"rows":[{"scope":{"account":a.id,"profile":a.remote_profile,"room":a.remote_room,"workspace":null},"remote_id":"fixture-removed","deleted_at_ms":joined+50}]});
        let data: Snapshot = serde_json::from_value(json).unwrap();
        assert!(data.dot_group_message_deleted_at(room, deleted).is_some());
        (data, room, a.id, b.id, first.unwrap(), last.unwrap())
    }
    /// Add exact canonical/public pairs without exposing retained private
    /// rows or changing any group ownership. Equal remote IDs deliberately
    /// occur in separate member scopes.
    fn add_projected_fillers(data: &mut Snapshot, room: Id, before: Id, count: usize) {
        let members = data.rooms[0].members.clone();
        let insert = data.rooms[0]
            .messages
            .iter()
            .position(|m| m.id == before)
            .unwrap();
        let mut projected = Vec::new();
        for i in 0..count {
            let a = data.account(members[i % members.len()]).unwrap().clone();
            let epoch = data.rooms[0].member_epoch(a.id).unwrap();
            let mut source = Message::new(
                Role::Assistant,
                format!("Public projected filler {i}"),
                None,
                Delivery::Accepted,
            )
            .unwrap();
            source.remote_id = Some(format!("find-same-{}", i / members.len()));
            source.created_at_ms = epoch.joined_at_ms + 2 + (i / members.len()) as u64;
            let mut row = source.clone();
            row.id = Id::new_v4();
            row.member = Some(a.id);
            let stamp =
                conclave::room_projected_provenance::ProjectionProvenance::new(&a, epoch, &source)
                    .unwrap();
            data.conversations
                .get_mut(&a.id)
                .unwrap()
                .messages
                .push(source);
            data.rooms[0].projection_provenance.insert(row.id, stamp);
            projected.push(row);
        }
        data.rooms[0].messages.splice(insert..insert, projected);
        assert_eq!(data.rooms[0].id, room);
        data.validate().unwrap();
    }

    #[::core::prelude::v1::test]
    fn group_find_only_public_undeleted_rows_and_scope_epochs() {
        let (mut data, room, _, b, first, last) = fixture();
        assert_eq!(group_hits(&data, room, " NeEdLe "), vec![first, last]);
        for term in [
            "PRIVATEONLY",
            "PRIVATESECOND",
            "DELETEDONLY",
            conclave::export::REMOTE_DELETED_NOTICE,
            "[FINAL]",
        ] {
            assert!(group_hits(&data, room, term).is_empty());
        }
        assert!(group_hits(&data, room, &"x".repeat(4097)).is_empty());
        let scope = GroupFindScope::capture(&data, room).unwrap();
        assert!(scope.current(&data));
        data.remove_owned_member(room, b).unwrap();
        data.add_owned_member(room, b).unwrap();
        assert!(!scope.current(&data));
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[::core::prelude::v1::test]
    fn native_group_find_exact_public_match_and_scroll() {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                for (width, height) in [(1440., 900.), (1024., 768.)] {
                    exercise(width, height, false);
                }
            })
            .unwrap()
            .join()
            .unwrap();
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[::core::prelude::v1::test]
    fn native_virtual_group_find_retained_anchor_and_public_scope() {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                for (width, height) in [(1440., 900.), (1024., 768.)] {
                    exercise(width, height, true);
                }
            })
            .unwrap()
            .join()
            .unwrap();
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    fn exercise(width: f32, height: f32, long: bool) {
        use gpui_kit::{base::test_support::texts, test::TestWindowExt};
        use std::{cell::RefCell, rc::Rc};
        let (mut data, room, a, b, first, last) = fixture();
        let private = data.messages(a)[0].id;
        let deleted = data.rooms[0].messages.last().unwrap().id;
        if long {
            add_projected_fillers(&mut data, room, last, 100);
            let insert = data.rooms[0]
                .messages
                .iter()
                .position(|m| m.id == last)
                .unwrap();
            let filler = (data.rooms[0].messages.len()..600)
                .map(|i| {
                    Message::new(
                        Role::System,
                        format!("Long synthetic group filler {i}"),
                        None,
                        Delivery::Accepted,
                    )
                    .unwrap()
                })
                .collect::<Vec<_>>();
            data.rooms[0].messages.splice(insert..insert, filler);
            assert_eq!(data.rooms[0].messages.len(), 600);
        }
        let canonical_before = serde_json::to_vec(data.messages(a)).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("group-search.json"))
            .lock()
            .unwrap();
        store.save(&data).unwrap();
        let baseline = std::fs::read(store.path()).unwrap();
        let cell = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = cell.clone();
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
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        cx.run_until_parked();
        let handle = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        let node = |id| SharedString::from(format!("chat-message-{id}"));
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click(SharedString::from(format!("room-{room}")), cx);
            w.render_frame(cx);
            assert_eq!(view.read(cx).virtual_group.is_some(), long);
            if long {
                let timeline = view.read(cx).virtual_group.as_ref().unwrap();
                assert!(timeline.painted_keys().len() < 600);
                assert!(timeline.state().is_following_tail());
                assert!(w.find(node(last)).visible());
                // This fixture intends to exercise retained history at the
                // beginning before Find; explicitly move there.
                timeline.state().scroll_to(ListOffset {
                    item_ix: 0,
                    offset_in_item: px(0.),
                });
                w.render_frame(cx);
                assert!(w.try_find(node(last)).is_none());
                assert!(w.try_find(node(deleted)).is_none());
                assert!(w.try_find(node(private)).is_none());
                let expand = SharedString::from(format!("expand-group-history-{a}"));
                assert!(w.find(expand.clone()).visible());
                w.click(expand, cx);
                w.render_frame(cx);
                assert!(
                    w.find(SharedString::from(format!("group-retained-row-{private}")))
                        .visible()
                );
                assert!(w.try_find(node(private)).is_none());
                view.read(cx)
                    .virtual_group
                    .as_ref()
                    .unwrap()
                    .clear_painted();
            }
            w.click("group-search-toggle", cx);
            w.render_frame(cx);
            assert!(w.find("group-transcript-search").visible());
            w.input("needle", cx);
            w.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(view.read(cx).group_find_selected(room), Some(first));
            assert!(texts(w).iter().any(|x| x.visible() && x.text() == "1 / 2"));
            assert!(w.find(node(first)).visible());
            // An unchanged-query repaint has one fresh match scan per
            // synchronous Find sync, not another scan for the count label.
            view.update(cx, |_, cx| cx.notify());
            GROUP_FIND_PAINT_COUNTS.with(|counts| counts.set((0, 0)));
            w.render_frame(cx);
            let (calls, syncs) = GROUP_FIND_PAINT_COUNTS.with(std::cell::Cell::get);
            assert!(syncs > 0, "missing actual Find render");
            assert_eq!(calls, syncs, "duplicate matching scan in one frame");
            // Same UUID / same query but locally refreshed text must be
            // reflected immediately. There is no cross-frame result cache.
            let original = view.update(cx, |v, cx| {
                let row = &mut v.data.rooms[0].messages[0];
                let before = std::mem::replace(&mut row.text, "needle refreshed row".into());
                cx.notify();
                before
            });
            w.render_frame(cx);
            assert!(texts(w).iter().any(|x| x.visible() && x.text() == "2 / 3"));
            assert_eq!(view.read(cx).group_find_selected(room), Some(first));
            view.update(cx, |v, cx| {
                v.data.rooms[0].messages[0].text = original;
                cx.notify();
            });
            w.render_frame(cx);
            assert!(texts(w).iter().any(|x| x.visible() && x.text() == "1 / 2"));
            w.click("group-search-next", cx);
            w.render_frame(cx);
            assert_eq!(view.read(cx).group_find_selected(room), Some(last));
            assert!(w.find(node(last)).visible());
            if long {
                let timeline = view.read(cx).virtual_group.as_ref().unwrap();
                assert!(timeline.state().logical_scroll_top().item_ix > 10);
                assert!(timeline.painted_keys().len() < 600);
                let anchor = timeline.top_key().unwrap();
                view.update(cx, |v, cx| {
                    v.data.rooms[0].messages.insert(
                        0,
                        Message::new(
                            Role::System,
                            "Prepended synthetic public row".into(),
                            None,
                            Delivery::Accepted,
                        )
                        .unwrap(),
                    );
                    v.data.rooms[0].messages.push(
                        Message::new(
                            Role::System,
                            "Appended synthetic public row".into(),
                            None,
                            Delivery::Accepted,
                        )
                        .unwrap(),
                    );
                    cx.notify();
                });
                w.render_frame(cx);
                assert_eq!(
                    view.read(cx).virtual_group.as_ref().unwrap().top_key(),
                    Some(anchor)
                );
                assert!(w.find(node(last)).visible());
            } else {
                assert!(view.read(cx).group_find_scroll.offset().y < px(0.));
            }
            w.click("group-search-next", cx);
            w.render_frame(cx);
            assert_eq!(view.read(cx).group_find_selected(room), Some(first));
            w.click("group-search-prev", cx);
            w.render_frame(cx);
            assert_eq!(view.read(cx).group_find_selected(room), Some(last));
            // Search only public rows even while private group-retained
            // sections exist above the transcript; no deleted content hit.
            w.press("ctrl-a", cx);
            w.input("PRIVATEONLY", cx);
            w.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(texts(w).iter().any(|x| x.visible() && x.text() == "0 / 0"));
            assert_eq!(w.find("group-search-next").disabled(), Some(true));
            w.press("ctrl-a", cx);
            w.input("DELETEDONLY", cx);
            w.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(texts(w).iter().any(|x| x.visible() && x.text() == "0 / 0"));
            w.click("group-search-close", cx);
            w.render_frame(cx);
            assert!(w.try_find("group-transcript-search").is_none());
            assert!(view.read(cx).group_find_query.read(cx).value().is_empty());
            assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
            w.click("group-search-toggle", cx);
            w.render_frame(cx);
            let old = view.read(cx).group_find.as_ref().unwrap().session;
            view.update(cx, |v, cx| {
                v.data.remove_owned_member(room, b).unwrap();
                v.data.add_owned_member(room, b).unwrap();
                // A stale rendered action cannot select anything in the new epoch.
                v.step_group_find(room, old, 1, w, cx);
                assert!(v.group_find.as_ref().unwrap().selected.is_none());
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find("group-transcript-search").is_none());
            assert!(view.read(cx).group_find.is_none());
            assert!(view.read(cx).busy.is_empty() && view.read(cx).credentials.is_empty());
            assert_eq!(
                serde_json::to_vec(view.read(cx).data.messages(a)).unwrap(),
                canonical_before
            );
            assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
            if long {
                view.update(cx, |v, cx| v.navigate(Selection::Workspace, w, cx));
                w.render_frame(cx);
                assert!(view.read(cx).virtual_group.is_none());
                assert!(w.try_find(node(last)).is_none());
                assert!(
                    w.try_find(SharedString::from(format!("group-retained-row-{private}")))
                        .is_none()
                );
            }
        })
        .unwrap();
        println!(
            "Group Find {width}x{height}: actual exact row scroll/wrap, local-only and deleted exclusion, stale epoch, no network"
        );
    }
}

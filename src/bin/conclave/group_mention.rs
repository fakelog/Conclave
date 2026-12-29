//! Local explicit group @member completion (BotArk RoomView.tsx 970–981,
//! 1005–1057, 1349–1391). Existing group routing remains authoritative;
//! this is an exact draft edit, never a send, relay or recipient-chip change.
use super::*;
use gpui_kit::component::{ActiveTheme as _, Selectable as _, WindowExt as _};
use std::ops::Range;

const LEADING: &[char] = &['(', '[', '{', '<', '"', '\''];
const TRAILING: &[char] = &[',', '.', ':', ';', '!', '?', ')', ']', '}', '>', '"', '\''];
const MAX_ALIAS_BYTES: usize = 512;
const MAX_CHOICES: usize = 32;
#[derive(PartialEq, Eq)]
struct MentionQuery {
    query: String,
    range: Range<usize>,
    token_end: usize,
}
fn mention_query(text: &str, caret: usize) -> Option<MentionQuery> {
    if caret == 0 || text.len() > conclave::model::MAX_TEXT || !text.is_char_boundary(caret) {
        return None;
    }
    let start = text[..caret]
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_whitespace())
        .map_or(0, |(i, c)| i + c.len_utf8());
    let token_end = text[caret..]
        .find(char::is_whitespace)
        .map_or(text.len(), |i| caret + i);
    let token = &text[start..token_end];
    let stripped = token.trim_start_matches(LEADING);
    let at = start + token.len() - stripped.len();
    let alias = stripped.strip_prefix('@')?.trim_end_matches(TRAILING);
    let alias_start = at + 1;
    let alias_end = alias_start + alias.len();
    if caret < alias_start
        || caret > alias_end
        || alias.len() > MAX_ALIAS_BYTES
        || alias.contains('@')
        || alias.chars().any(char::is_control)
    {
        return None;
    }
    Some(MentionQuery {
        query: text[alias_start..caret].to_owned(),
        range: at..alias_end,
        token_end,
    })
}
#[derive(Clone, PartialEq, Eq)]
struct Choice {
    member: Id,
    name: String,
    alias: String,
}
fn matches_query(alias: &str, query: &str) -> bool {
    !alias.is_empty()
        && alias.len() <= MAX_ALIAS_BYTES
        && !alias.contains('@')
        && alias.to_lowercase().contains(query)
}
fn choices_linear(data: &Snapshot, room: Id, members: &[Id], query: &str) -> Vec<Choice> {
    members
        .iter()
        .filter_map(|&member| {
            let account = data.account(member).ok()?;
            let alias = conclave::group_address::group_alias(&account.name);
            if !matches_query(&alias, query)
                || conclave::group_address::group_mentioned_targets(
                    data,
                    room,
                    &format!("@{alias}"),
                )
                .ok()?
                    != vec![member]
            {
                return None;
            }
            Some(Choice {
                member,
                name: account.name.clone(),
                alias,
            })
        })
        .take(MAX_CHOICES)
        .collect()
}
fn choices(data: &Snapshot, room: Id, query: &str) -> Vec<Choice> {
    let Some(group) = data.rooms.iter().find(|r| r.id == room) else {
        return Vec::new();
    };
    let query = query.to_lowercase();
    // The ordinary small roster and any malformed oversized roster retain
    // the original per-candidate resolution. The bounded larger roster
    // avoids rebuilding every member alias for every possible suggestion.
    if !(8..=MAX_CHOICES).contains(&group.members.len()) {
        return choices_linear(data, room, &group.members, &query);
    }
    let roster: Vec<_> = group
        .members
        .iter()
        .filter_map(|&member| {
            let account = data.account(member).ok()?;
            let alias = conclave::group_address::group_alias(&account.name);
            Some((member, account, alias))
        })
        .collect();
    let matching: Vec<_> = roster
        .iter()
        .filter(|(_, _, alias)| matches_query(alias, &query))
        .collect();
    if matching.is_empty() {
        return Vec::new();
    }
    // The generated @alias contains one token (group_alias replaces
    // whitespace and strips trailing delimiters). Resolve its exact
    // case-sensitive collision over ALL member aliases, even inactive
    // or nonmatching ones, before the unchanged active owner gate.
    let mut counts = BTreeMap::new();
    for (_, _, alias) in &roster {
        *counts.entry(alias.as_str()).or_insert(0usize) += 1;
    }
    matching
        .into_iter()
        .filter_map(|(member, account, alias)| {
            if counts.get(alias.as_str()) != Some(&1)
                || data
                    .active_account(*member, conclave::active_route::RouteUse::Group(room))
                    .is_err()
            {
                return None;
            }
            Some(Choice {
                member: *member,
                name: account.name.clone(),
                alias: alias.clone(),
            })
        })
        .take(MAX_CHOICES)
        .collect()
}
fn insert_alias(
    draft: &str,
    query: &MentionQuery,
    alias: &str,
) -> conclave::Result<(String, usize)> {
    let replacement = format!("@{alias}");
    let trailing_space = query.token_end == draft.len();
    let len = draft
        .len()
        .checked_sub(query.range.len())
        .and_then(|n| n.checked_add(replacement.len()))
        .and_then(|n| n.checked_add(usize::from(trailing_space)))
        .ok_or(Error::Limit)?;
    if len > conclave::model::MAX_TEXT
        || !draft.is_char_boundary(query.range.start)
        || !draft.is_char_boundary(query.range.end)
        || !draft.is_char_boundary(query.token_end)
        || query.token_end < query.range.end
    {
        return Err(Error::Conflict);
    }
    let mut output = draft.to_owned();
    output.replace_range(query.range.clone(), &replacement);
    if trailing_space {
        output.push(' ');
    }
    let caret = query.range.start + replacement.len() + query.token_end - query.range.end
        + usize::from(trailing_space);
    Ok((output, caret))
}
#[derive(PartialEq, Eq)]
pub(super) struct MentionPin {
    roster: GroupRecipients,
    name: String,
    generations: Vec<(Id, Option<Id>)>,
    navigation: Id,
    settings: Id,
    draft: String,
    caret: usize,
    query: MentionQuery,
}
/// Transient keyboard cursor for one exact painted completion list. The
/// shared scope identity retires on a different query, roster or opening.
#[derive(PartialEq, Eq)]
pub(super) struct MentionSuggestions {
    pin: MentionPin,
    items: Vec<Choice>,
}
#[derive(Default)]
pub(super) struct MentionKeyboard {
    scope: Option<Arc<MentionSuggestions>>,
    index: usize,
    scroll: ScrollHandle,
}
impl MentionKeyboard {
    pub(super) fn paint_scope(&self) -> Option<Arc<MentionSuggestions>> {
        self.scope.clone()
    }
    pub(super) fn reset(&mut self) {
        if self.scope.is_some() {
            *self = Self::default();
        }
    }
    fn sync(&mut self, fresh: Option<MentionSuggestions>) {
        if self.scope.as_deref() != fresh.as_ref() {
            *self = Self {
                scope: fresh.map(Arc::new),
                ..Self::default()
            };
        }
    }
}
#[derive(Clone, Copy)]
pub(super) enum MentionKey {
    Previous,
    Next,
    Insert,
}
impl View {
    pub(super) fn reconcile_mention_keyboard(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let fresh = if w.has_active_dialog(cx) || w.has_active_sheet(cx) || w.has_active_prompt() {
            None
        } else {
            self.visible_mention_pin(cx).and_then(|pin| {
                let items = choices(&self.data, pin.roster.room, &pin.query.query);
                (!items.is_empty()).then_some(MentionSuggestions { pin, items })
            })
        };
        self.mention_keyboard.sync(fresh);
    }
    pub(super) fn invalidate_mention_keyboard_on_input(&mut self, cx: &App) {
        if self
            .mention_keyboard
            .scope
            .as_ref()
            .is_some_and(|scope| self.visible_mention_pin(cx).as_ref() != Some(&scope.pin))
        {
            self.mention_keyboard.reset();
        }
    }
    // GPUI dispatches bound Input actions before raw key listeners. Capture
    // only the plain Input actions in this exact composer, not global keys.
    pub(super) fn keyboard_mention(
        &mut self,
        painted: &Arc<MentionSuggestions>,
        key: MentionKey,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if w.default_prevented()
            || w.modifiers().modified()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || w.has_active_prompt()
            || !self.composer.read(cx).focus_handle(cx).is_focused(w)
            || !self
                .mention_keyboard
                .scope
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, painted))
            || self.visible_mention_pin(cx).as_ref() != Some(&painted.pin)
            || choices(
                &self.data,
                painted.pin.roster.room,
                &painted.pin.query.query,
            ) != painted.items
        {
            return false;
        }
        let len = painted.items.len();
        let index = self.mention_keyboard.index;
        if index >= len {
            return false;
        }
        match key {
            MentionKey::Previous | MentionKey::Next => {
                let index = match key {
                    MentionKey::Previous => (index + len - 1) % len,
                    MentionKey::Next => (index + 1) % len,
                    MentionKey::Insert => unreachable!(),
                };
                self.mention_keyboard.index = index;
                self.mention_keyboard.scroll.scroll_to_item(index);
                cx.notify();
            }
            MentionKey::Insert => {
                self.select_mention(&painted.pin, &painted.items[index], w, cx);
                self.mention_keyboard.reset();
            }
        }
        true
    }
    fn mention_route(&self, cx: &App) -> Option<Id> {
        let Selection::Room(room) = self.selection else {
            return None;
        };
        if self.group_management
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
            || self.rename_dialog.is_some()
            || self.install_account_dialog.is_some()
            || self.clear_account_dialog.is_some()
            || self.metadata_dialog.is_some()
            || self.saved_document.is_some()
            || self.group_final_dialog.is_some()
            || self.room_caps_dialog.is_some()
            || self.room_rename_dialog.is_some()
            || self.room_move_dialog.is_some()
            || self.room_notes_dialog.is_some()
            || self.room_remove_empty_dialog.is_some()
            || self.group_text_reference_active()
            || self.room_note_prompt_dialog.is_some()
            || self.prompt_fill.is_some()
            || self.reply_intent_pending()
            || self.attachment_draft_pending(cx)
            || self.native.has_draft(cx)
            || self.restored_draft_stale()
            || self.vault_busy
        {
            return None;
        }
        Some(room)
    }
    pub(super) fn composer_mention_pin(&self, cx: &App) -> Option<MentionPin> {
        let room = self.mention_route(cx)?;
        let input = self.composer.read(cx);
        if input.is_composing() {
            return None;
        }
        let selections = input.selections();
        let [(range, false)] = selections.as_slice() else {
            return None;
        };
        if !range.is_empty() {
            return None;
        }
        let caret = range.start;
        let draft = input.value().to_string();
        let query = mention_query(&draft, caret)?;
        let roster =
            GroupRecipients::presented(&self.data, room, self.group_recipients.as_ref()).ok()?;
        let name = self.data.rooms.iter().find(|r| r.id == room)?.name.clone();
        let generations = roster
            .order
            .iter()
            .map(|id| (*id, self.credentials.generation(*id)))
            .collect();
        Some(MentionPin {
            roster,
            name,
            generations,
            navigation: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
            draft,
            caret,
            query,
        })
    }
    fn visible_mention_pin(&self, cx: &App) -> Option<MentionPin> {
        self.composer_mention_pin(cx)
            .filter(|p| self.mention_dismissed.as_ref() != Some(p))
    }
    pub(super) fn has_mention_suggestions(&self, cx: &App) -> bool {
        self.visible_mention_pin(cx)
            .is_some_and(|p| !choices(&self.data, p.roster.room, &p.query.query).is_empty())
    }
    pub(super) fn dismiss_mention_suggestions(&mut self, cx: &mut Context<Self>) {
        self.mention_dismissed = self.composer_mention_pin(cx);
        cx.notify();
    }
    fn select_mention(
        &mut self,
        pin: &MentionPin,
        choice: &Choice,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let result = (|| -> conclave::Result<_> {
            if w.has_active_dialog(cx)
                || w.has_active_sheet(cx)
                || self.visible_mention_pin(cx).as_ref() != Some(pin)
                || !choices(&self.data, pin.roster.room, &pin.query.query).contains(choice)
            {
                return Err(Error::Conflict);
            }
            insert_alias(&pin.draft, &pin.query, &choice.alias)
        })();
        match result {
            Ok((text, caret)) => {
                self.composer.update(cx, |input, cx| {
                    input.set_value(text, w, cx);
                    input.set_selections(vec![(caret..caret, false)], cx);
                    input.focus(w, cx);
                });
                self.mention_dismissed = self.composer_mention_pin(cx);
                self.status =
                    "Member alias inserted into local draft. Review before sending.".into();
            }
            Err(e) => {
                self.status = format!("Mention unchanged: {e}. Choose from the current members.")
            }
        }
        cx.notify();
    }
    pub(super) fn composer_mention_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let scope = self.mention_keyboard.paint_scope()?;
        let selected = self.mention_keyboard.index;
        let dismiss = scope.clone();
        Some(
            v_flex()
                .id("composer-mention-suggestions")
                .gap_1()
                .p_2()
                .border_1()
                .border_color(cx.theme().border)
                .rounded_md()
                .bg(cx.theme().background)
                .child(
                    h_flex()
                        .gap_1()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child("Mention members"),
                        )
                        .child(
                            Button::new("composer-mention-dismiss")
                                .small()
                                .ghost()
                                .label("Dismiss")
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    if v.visible_mention_pin(cx).as_ref() == Some(&dismiss.pin) {
                                        v.dismiss_mention_suggestions(cx);
                                    }
                                })),
                        ),
                )
                .child(
                    v_flex()
                        .id("composer-mention-list")
                        .max_h(px(132.))
                        .overflow_y_scroll()
                        .gap_1()
                        .track_scroll(&self.mention_keyboard.scroll)
                        .children(
                            scope
                                .items
                                .iter()
                                .cloned()
                                .enumerate()
                                .map(|(index, choice)| {
                                    let scope = scope.clone();
                                    Button::new(SharedString::from(format!(
                                        "composer-mention-{}",
                                        choice.member
                                    )))
                                    .small()
                                    .ghost()
                                    .selected(index == selected)
                                    .aria_selected(index == selected)
                                    .w_full()
                                    .label(format!("{}  @{}", choice.name, choice.alias))
                                    .accessibility_label(format!(
                                        "Mention {} as @{}",
                                        choice.name, choice.alias
                                    ))
                                    .tooltip("Insert only this exact alias into the current draft")
                                    .on_click(cx.listener(move |v, _, w, cx| {
                                        v.select_mention(&scope.pin, &choice, w, cx)
                                    }))
                                }),
                        )
                        .test_support(),
                )
                .test_support()
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn mention_query_utf8_token_boundary_and_literal_suffix() {
        let text = "До (@Агстарый), после";
        let caret = "До (@Аг".len();
        let query = mention_query(text, caret).unwrap();
        assert_eq!(&text[query.range.clone()], "@Агстарый");
        assert_eq!(query.query, "Аг");
        let (out, cursor) = insert_alias(text, &query, "Агент_Один").unwrap();
        assert_eq!(out, "До (@Агент_Один), после");
        assert_eq!(cursor, "До (@Агент_Один),".len());
        let query = mention_query("@Be", 3).unwrap();
        assert_eq!(
            insert_alias("@Be", &query, "Beta").unwrap(),
            ("@Beta ".into(), 6)
        );
        for invalid in [
            "user@Be",
            "alias=@Be",
            "@foo@bar",
            "@Alpha,",
            "@Be ",
            "https://x/@Be",
        ] {
            assert!(mention_query(invalid, invalid.len()).is_none(), "{invalid}");
        }
        assert!(mention_query("@А", 2).is_none());
        assert!(mention_query("@", 1).is_some());
    }

    #[::core::prelude::v1::test]
    fn indexed_mention_choices_match_full_resolver_for_current_order_and_collisions() {
        let mut state = Snapshot::default();
        let mut members = Vec::new();
        let names = [
            "Same Bot",
            "Same_Bot",
            "Comma,",
            "éLAN",
            "Case",
            "case",
            "@not-a-candidate",
            "???",
            "[Leading",
            "İstanbul",
        ];
        // The exact Store limit fixture remains small in bytes. Put selected
        // members last in the roster, with distinct remote identities.
        for i in 0..512 {
            let name = if i >= 480 && i - 480 < names.len() {
                names[i - 480].to_owned()
            } else {
                format!("Fixture {i:03}")
            };
            let mut a =
                Account::new(&name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("fixture-profile-{i}"));
            a.remote_room = Some(format!("fixture-room-{i}"));
            if i >= 480 {
                members.push(a.id);
            }
            state.add_account(a).unwrap();
        }
        let group = state
            .create_owned_room("Maximum roster", members.clone(), RoomMode::Manual)
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(&state).unwrap();
        let mut state = store.load().unwrap();
        let baseline = std::fs::read(store.path()).unwrap();
        let compare = |state: &Snapshot| {
            let group_row = state.rooms.iter().find(|r| r.id == group).unwrap();
            for query in ["", "same", "Case", "é", "comma", "?", "[", "istan", "zzz"] {
                let expected =
                    choices_linear(state, group, &group_row.members, &query.to_lowercase());
                assert!(choices(state, group, query) == expected, "{query:?}");
            }
        };
        compare(&state);
        let rows = choices(&state, group, "");
        let selected: Vec<_> = rows.iter().map(|c| c.member).collect();
        assert_eq!(
            selected,
            members
                .iter()
                .enumerate()
                .filter_map(|(i, id)| (!matches!(i, 0 | 1 | 6 | 7)).then_some(*id))
                .collect::<Vec<_>>()
        );
        assert!(choices(&state, group, "same").is_empty());
        assert_eq!(choices(&state, group, "case").len(), 2);
        assert_eq!(choices(&state, group, "comma")[0].alias, "Comma");
        assert!(choices(&state, group, "zzz").is_empty());

        // The active owner of an exact alias is never guessed, and an
        // inactive collider must still poison its duplicate alias.
        let active = members[4];
        let mut conflict = state.clone();
        conflict.rooms.push(
            conclave::Room::new(
                "Legacy duplicate owner",
                vec![active, members[0]],
                RoomMode::Manual,
            )
            .unwrap(),
        );
        compare(&conflict);
        assert!(
            !choices(&conflict, group, "")
                .iter()
                .any(|c| c.member == active)
        );
        assert!(choices(&conflict, group, "same").is_empty());

        let mut duplicate = state.clone();
        duplicate.rooms[0].members[31] = active;
        compare(&duplicate);
        assert!(
            !choices(&duplicate, group, "")
                .iter()
                .any(|c| c.member == active)
        );
        let mut duplicate_account = state.clone();
        duplicate_account
            .accounts
            .push(state.account(active).unwrap().clone());
        compare(&duplicate_account);
        assert!(
            !choices(&duplicate_account, group, "")
                .iter()
                .any(|c| c.member == active)
        );

        let mut remote_alias = state.clone();
        remote_alias.account_mut(active).unwrap().remote_profile =
            state.accounts[0].remote_profile.clone();
        compare(&remote_alias);
        assert!(
            !choices(&remote_alias, group, "")
                .iter()
                .any(|c| c.member == active)
        );

        // Valid order changes are reflected, not sorted or cached.
        state.rooms[0].members.reverse();
        compare(&state);
        assert_eq!(choices(&state, group, "")[0].member, members[31]);
        // A smaller roster and malformed oversized roster use the old path.
        state.rooms[0].members.truncate(6);
        compare(&state);
        let mut oversized = store.load().unwrap();
        oversized.rooms[0].members.push(active);
        compare(&oversized);
        assert_eq!(std::fs::read(store.path()).unwrap(), baseline);
    }

    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[::core::prelude::v1::test]
    fn native_group_mention_completion_exact_caret_and_roster() {
        std::thread::Builder::new()
            .name("group-mention-fixture".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                for (width, height) in [(1440., 900.), (1024., 768.)] {
                    exercise(width, height);
                }
            })
            .unwrap()
            .join()
            .unwrap();
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    fn exercise(width: f32, height: f32) {
        use gpui_kit::{EntityInputHandler as _, test::TestWindowExt};
        use std::{cell::RefCell, rc::Rc};
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut data = Snapshot::default();
        let mut ids = Vec::new();
        for (i, name) in [
            "Alpha",
            "Агент Один",
            "Beta",
            "Same Bot",
            "Same_Bot",
            "Delta",
            "Echo",
            "Foxtrot",
            "Golf",
        ]
        .into_iter()
        .enumerate()
        {
            let mut account =
                Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            account.remote_profile = Some(format!("fixture-profile-{i}"));
            account.remote_room = Some(format!("fixture-room-{i}"));
            ids.push(account.id);
            data.add_account(account).unwrap();
        }
        let [a, unicode, b, same, collision, d, e, f, g]: [Id; 9] = ids.try_into().unwrap();
        let group = data
            .create_owned_room(
                "Mention fixture",
                vec![a, unicode, b, same, collision, d, e, f, g],
                RoomMode::Manual,
            )
            .unwrap();
        // Candidate values are the exact strict aliases, never ambiguous
        // names or approximate routing; search itself can be case-insensitive.
        assert!(choices(&data, group, "same").is_empty());
        assert_eq!(
            choices(&data, group, "аг").first().unwrap().alias,
            "Агент_Один"
        );
        store.save(&data).unwrap();
        let baseline = std::fs::read(store.path()).unwrap();
        let cell = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = cell.clone();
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
                        size: size(px(width), px(height)),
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
        let view = cell.borrow_mut().take().unwrap();
        let button = |id| SharedString::from(format!("composer-mention-{id}"));
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click(SharedString::from(format!("room-{group}")), cx);
            view.update(cx, |v, cx| {
                v.set_group_watch(None);
                v.inspector = false;
                cx.notify();
            });
            w.render_frame(cx);
            w.click(SharedString::from(format!("group-recipient-{b}")), cx);
            let set_draft = |v: &mut View, w: &mut Window, cx: &mut Context<View>, text: &str| {
                v.composer.update(cx, |input, cx| {
                    input.set_value(text, w, cx);
                    input.set_selections(vec![(text.len()..text.len(), false)], cx);
                    input.focus(w, cx);
                });
            };
            view.update(cx, |v, cx| set_draft(v, w, cx, "@"));
            w.render_frame(cx);
            assert_eq!(w.find(button(a)).selected(), Some(true));
            assert_eq!(w.find(button(unicode)).selected(), Some(false));
            let first_scope = view.read(cx).mention_keyboard.paint_scope().unwrap();
            assert_eq!(first_scope.items.len(), 7);
            w.press("up", cx);
            w.render_frame(cx);
            assert_eq!(w.find(button(g)).selected(), Some(true));
            let list = w.find("composer-mention-list").bounds();
            let last = w.find(button(g)).bounds();
            assert!(last.top() >= list.top() && last.bottom() <= list.bottom());
            assert!(view.read(cx).mention_keyboard.scroll.offset().y < px(0.));
            assert_eq!(view.read(cx).composer.read(cx).value().as_ref(), "@");
            w.press("down", cx);
            w.render_frame(cx);
            assert_eq!(w.find(button(a)).selected(), Some(true));
            assert_eq!(view.read(cx).mention_keyboard.scroll.offset().y, px(0.));
            w.press("down", cx);
            w.render_frame(cx);
            assert_eq!(w.find(button(unicode)).selected(), Some(true));
            let frame = w.render_to_image().unwrap();
            assert!(frame.pixels().any(|p| p.0 != frame.get_pixel(0, 0).0));
            w.press("enter", cx);
            w.render_frame(cx);
            assert_eq!(
                view.read(cx).composer.read(cx).value().as_ref(),
                "@Агент_Один "
            );
            assert!(
                view.read(cx)
                    .composer
                    .read(cx)
                    .focus_handle(cx)
                    .is_focused(w)
            );
            assert!(w.try_find("composer-mention-suggestions").is_none());

            // Edit-away-and-back gets a fresh list; a held old callback must
            // not insert into a replacement draft with identical bytes.
            view.update(cx, |v, cx| set_draft(v, w, cx, "@"));
            w.render_frame(cx);
            w.press("down", cx);
            w.render_frame(cx);
            assert_eq!(w.find(button(unicode)).selected(), Some(true));
            let old = view.read(cx).mention_keyboard.paint_scope().unwrap();
            view.update(cx, |v, cx| set_draft(v, w, cx, "@Be"));
            w.render_frame(cx);
            view.update(cx, |v, cx| set_draft(v, w, cx, "@"));
            w.render_frame(cx);
            assert_eq!(w.find(button(a)).selected(), Some(true));
            view.update(cx, |v, cx| {
                assert!(!v.keyboard_mention(&old, MentionKey::Insert, w, cx));
                assert!(!v.keyboard_mention(&first_scope, MentionKey::Insert, w, cx));
                assert_eq!(v.composer.read(cx).value().as_ref(), "@");
            });
            w.press("down", cx);
            w.render_frame(cx);
            w.press("down", cx);
            w.render_frame(cx);
            assert_eq!(w.find(button(b)).selected(), Some(true));
            w.press("tab", cx);
            w.render_frame(cx);
            assert_eq!(view.read(cx).composer.read(cx).value().as_ref(), "@Beta ");
            assert!(
                view.read(cx)
                    .composer
                    .read(cx)
                    .focus_handle(cx)
                    .is_focused(w)
            );

            // Modified Enter and ordinary no-candidate Enter retain stock
            // multiline editing, never insert a picked alias.
            view.update(cx, |v, cx| set_draft(v, w, cx, "@Be"));
            w.render_frame(cx);
            assert!(w.find(button(b)).visible());
            w.press("shift-enter", cx);
            w.render_frame(cx);
            assert_eq!(view.read(cx).composer.read(cx).value().as_ref(), "@Be\n");
            view.update(cx, |v, cx| set_draft(v, w, cx, "ordinary text"));
            w.render_frame(cx);
            assert!(w.try_find("composer-mention-suggestions").is_none());
            w.press("enter", cx);
            w.render_frame(cx);
            assert_eq!(
                view.read(cx).composer.read(cx).value().as_ref(),
                "ordinary text\n"
            );

            // Only focused, unmodified ordinary composer actions may
            // consume a current list; neither IME nor multi-cursor editing
            // nor an unrelated focus/modal can use a held completion.
            view.update(cx, |v, cx| set_draft(v, w, cx, "@Be"));
            w.render_frame(cx);
            w.press("ctrl-enter", cx);
            w.render_frame(cx);
            assert_eq!(view.read(cx).composer.read(cx).value().as_ref(), "@Be");
            let held = view.read(cx).mention_keyboard.paint_scope().unwrap();
            view.update(cx, |v, cx| {
                v.shortcut_focus.focus(w, cx);
                assert!(!v.keyboard_mention(&held, MentionKey::Insert, w, cx));
                v.composer.read(cx).focus_handle(cx).focus(w, cx);
            });
            let cover = w.open_dialog(cx, |d, _, _| {
                d.title("Synthetic cover")
                    .child(div().child("No completion"))
            });
            w.render_frame(cx);
            view.update(cx, |v, cx| {
                assert!(!v.keyboard_mention(&held, MentionKey::Insert, w, cx));
                assert_eq!(v.composer.read(cx).value().as_ref(), "@Be");
            });
            w.close_dialog_by_id(cover, cx);
            view.update(cx, |v, cx| set_draft(v, w, cx, "@"));
            w.render_frame(cx);
            let held_ime = view.read(cx).mention_keyboard.paint_scope().unwrap();
            view.update(cx, |v, cx| {
                v.composer.update(cx, |input, cx| {
                    input.replace_and_mark_text_in_range(None, "Be", Some(2..2), w, cx);
                    assert!(input.is_composing());
                });
                assert!(!v.keyboard_mention(&held_ime, MentionKey::Insert, w, cx));
            });
            w.render_frame(cx);
            assert!(w.try_find("composer-mention-suggestions").is_none());
            w.press("down", cx);
            w.render_frame(cx);
            assert_eq!(view.read(cx).composer.read(cx).value().as_ref(), "@Be");
            view.update(cx, |v, cx| {
                v.composer.update(cx, |input, cx| input.unmark_text(w, cx));
                set_draft(v, w, cx, "@Be");
            });
            w.render_frame(cx);
            let held_multi = view.read(cx).mention_keyboard.paint_scope().unwrap();
            view.update(cx, |v, cx| {
                v.composer.update(cx, |input, cx| {
                    input.set_selections(vec![(0..0, false), (3..3, false)], cx)
                });
                assert_eq!(v.composer.read(cx).selections().len(), 2);
                assert!(!v.keyboard_mention(&held_multi, MentionKey::Insert, w, cx));
            });
            w.render_frame(cx);
            assert!(w.try_find("composer-mention-suggestions").is_none());
            assert_eq!(view.read(cx).composer.read(cx).value().as_ref(), "@Be");

            let raw = "До (@Агстарый), после";
            let caret = "До (@Аг".len();
            view.update(cx, |v, cx| {
                v.composer.update(cx, |input, cx| {
                    input.set_value(raw, w, cx);
                    input.set_selections(vec![(caret..caret, false)], cx);
                    input.focus(w, cx);
                });
            });
            w.render_frame(cx);
            assert!(w.find("composer-mention-suggestions").visible());
            assert!(w.try_find("composer-slash-suggestions").is_none());
            assert!(w.find(button(unicode)).visible());
            assert!(w.try_find(button(same)).is_none() && w.try_find(button(collision)).is_none());
            let stale = view.read(cx).composer_mention_pin(cx).unwrap();
            let stale_keys = view.read(cx).mention_keyboard.paint_scope().unwrap();
            let exact = choices(&view.read(cx).data, group, &stale.query.query)
                .pop()
                .unwrap();
            view.update(cx, |v, cx| {
                // Same bytes but another caret cannot consume a stale action.
                v.composer.update(cx, |input, cx| {
                    input.set_selections(vec![(0..0, false)], cx)
                });
                assert!(!v.keyboard_mention(&stale_keys, MentionKey::Insert, w, cx));
                v.select_mention(&stale, &exact, w, cx);
                assert_eq!(v.composer.read(cx).value().as_ref(), raw);
                v.composer.update(cx, |input, cx| {
                    input.set_selections(vec![(caret..caret, false)], cx)
                });
                let original = v.data.clone();
                let old = v.data.rooms[0].member_epoch(unicode).unwrap();
                v.data.remove_owned_member(group, unicode).unwrap();
                v.data.add_owned_member(group, unicode).unwrap();
                assert_ne!(v.data.rooms[0].member_epoch(unicode).unwrap(), old);
                assert!(!v.keyboard_mention(&stale_keys, MentionKey::Insert, w, cx));
                v.select_mention(&stale, &exact, w, cx);
                assert_eq!(v.composer.read(cx).value().as_ref(), raw);
                v.data = original;
                // Local synthetic generation only; no worker or provider call.
                v.credentials
                    .set(unicode, "synthetic-never-used".into())
                    .unwrap();
                assert!(!v.keyboard_mention(&stale_keys, MentionKey::Insert, w, cx));
                v.select_mention(&stale, &exact, w, cx);
                assert_eq!(v.composer.read(cx).value().as_ref(), raw);
                v.credentials.remove(unicode);
                assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
                cx.notify();
            });
            w.render_frame(cx);
            w.click(button(unicode), cx);
            let v = view.read(cx);
            assert_eq!(
                v.composer.read(cx).value().as_ref(),
                "До (@Агент_Один), после"
            );
            let completed = "До (@Агент_Один),".len();
            assert_eq!(
                v.composer.read(cx).selections(),
                vec![(completed..completed, false)]
            );
            assert_eq!(
                v.group_recipients.as_ref().unwrap().selected,
                BTreeSet::from([b])
            );
            assert_eq!(
                composer_group_targets(
                    &v.data,
                    group,
                    &v.composer.read(cx).value(),
                    v.group_recipients.as_ref()
                )
                .unwrap(),
                vec![unicode]
            );
            // Standard native Tab/Enter activation on the exact candidate.
            view.update(cx, |v, cx| {
                v.composer.update(cx, |input, cx| {
                    input.set_value("@Be", w, cx);
                    input.set_selections(vec![(3..3, false)], cx);
                    input.focus(w, cx);
                })
            });
            w.render_frame(cx);
            assert!(w.find(button(b)).visible());
            let root_focus = view.read(cx).shortcut_focus.clone();
            root_focus.focus(w, cx);
            w.render_frame(cx);
            for _ in 0..96 {
                if w.find(button(b)).focused() == Some(true) {
                    break;
                }
                w.press("tab", cx);
            }
            assert_eq!(w.find(button(b)).focused(), Some(true));
            w.press("enter", cx);
            assert_eq!(view.read(cx).composer.read(cx).value().as_ref(), "@Beta ");
            assert_eq!(
                view.read(cx).group_recipients.as_ref().unwrap().selected,
                BTreeSet::from([b])
            );
            for text in ["user@Be", "alias=@Be", "@Same"] {
                view.update(cx, |v, cx| {
                    v.composer.update(cx, |input, cx| {
                        input.set_value(text, w, cx);
                        input.set_selections(vec![(text.len()..text.len(), false)], cx);
                        input.focus(w, cx);
                    })
                });
                w.render_frame(cx);
                assert!(w.try_find("composer-mention-suggestions").is_none());
            }
            view.update(cx, |v, cx| {
                v.composer.update(cx, |input, cx| {
                    input.set_value("/review", w, cx);
                    input.set_selections(vec![(7..7, false)], cx);
                    input.focus(w, cx);
                })
            });
            w.render_frame(cx);
            assert!(w.find("composer-slash-suggestions").visible());
            assert!(w.try_find("composer-mention-suggestions").is_none());
            view.update(cx, |v, cx| {
                v.composer.update(cx, |input, cx| {
                    input.set_value("@Be", w, cx);
                    input.set_selections(vec![(3..3, false)], cx);
                    input.focus(w, cx);
                })
            });
            w.render_frame(cx);
            w.click("composer-mention-dismiss", cx);
            assert!(w.try_find("composer-mention-suggestions").is_none());
            assert_eq!(view.read(cx).composer.read(cx).value().as_ref(), "@Be");
            view.update(cx, |v, cx| {
                v.composer.update(cx, |input, cx| {
                    input.set_value("@Bet", w, cx);
                    input.set_selections(vec![(4..4, false)], cx);
                });
                let stale = v.composer_mention_pin(cx).unwrap();
                let choice = choices(&v.data, group, &stale.query.query).pop().unwrap();
                v.composer
                    .update(cx, |input, cx| input.set_value("", w, cx));
                v.navigate(Selection::Workspace, w, cx);
                v.navigate(Selection::Room(group), w, cx);
                v.set_group_watch(None);
                v.composer.update(cx, |input, cx| {
                    input.set_value("@Bet", w, cx);
                    input.set_selections(vec![(4..4, false)], cx);
                    input.focus(w, cx);
                });
                v.select_mention(&stale, &choice, w, cx);
                assert_eq!(v.composer.read(cx).value().as_ref(), "@Bet");
                assert!(
                    v.data.rooms[0].messages.is_empty()
                        && v.data.rooms[0].queue.is_empty()
                        && v.data.rooms[0].active.is_none()
                );
                assert!(v.busy.is_empty() && v.credentials.is_empty());
                assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
                cx.notify();
            });
        })
        .unwrap();
    }
}

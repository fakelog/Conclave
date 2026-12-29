//! Source-inspired BotArk numeric and adjacent conversation navigation
//! (workspaceNavigation.ts / shortcuts.ts). Conclave keeps its own dedicated
//! Group chats region and exclusive owner policy. Never use painted rows,
//! their focus order, a collapsed section or rail mode as a route authority.
use super::*;
use conclave::active_route::RouteUse;
use gpui_kit::component::WindowExt as _;

fn logical_targets(data: &Snapshot) -> Option<Vec<Selection>> {
    let direct = data.direct_display_roster();
    let mut seen = BTreeSet::new();
    // Ambiguous current target identities cannot silently change slots.
    if direct.iter().any(|row| !seen.insert(row.account().id))
        || data.rooms.iter().any(|room| !seen.insert(room.id))
    {
        return None;
    }
    let mut result = Vec::new();
    result.extend(
        direct
            .iter()
            .filter(|row| row.pinned())
            .map(|row| Selection::Account(row.account().id)),
    );
    result.extend(
        data.rooms
            .iter()
            .filter(|r| data.is_room_pinned(r.id))
            .map(|r| Selection::Room(r.id)),
    );
    let sections = data.local_sections();
    let mut regular: BTreeSet<_> = direct
        .iter()
        .filter(|row| !row.pinned())
        .map(|row| row.account().id)
        .collect();
    for row in &direct {
        let id = row.account().id;
        if sections.assigned_section(id).is_none() && regular.remove(&id) {
            result.push(Selection::Account(id));
        }
    }
    let orders = data.local_section_account_orders().ok()?;
    for section in sections.sections() {
        for &id in orders.get(&section.id())? {
            if regular.remove(&id) {
                result.push(Selection::Account(id));
            }
        }
    }
    if !regular.is_empty() {
        return None;
    }
    result.extend(
        data.rooms
            .iter()
            .filter(|r| !data.is_room_pinned(r.id))
            .map(|r| Selection::Room(r.id)),
    );
    Some(result)
}

fn digit(event: &KeyDownEvent, mac: bool) -> Option<usize> {
    // A held key can outlive a local pin/order change, not merely a later
    // frame. Do not resolve it again against a changed logical list.
    if event.is_held || event.prefer_character_input {
        return None;
    }
    let modifiers = event.keystroke.modifiers;
    if modifiers.shift
        || modifiers.alt
        || modifiers.function
        || modifiers.control == mac
        || modifiers.platform != mac
    {
        return None;
    }
    match event.keystroke.key.as_bytes() {
        [value @ b'1'..=b'9'] => Some(usize::from(*value - b'1')),
        _ => None,
    }
}

fn adjacent_direction(event: &KeyDownEvent) -> Option<bool> {
    let modifiers = event.keystroke.modifiers;
    if event.is_held
        || event.prefer_character_input
        || !modifiers.alt
        || modifiers.control
        || modifiers.platform
        || modifiers.shift
        || modifiers.function
    {
        return None;
    }
    match event.keystroke.key.as_str() {
        "up" => Some(false),
        "down" => Some(true),
        _ => None,
    }
}

fn adjacent_target(rows: &[Selection], current: Selection, down: bool) -> Option<Selection> {
    // A nonconversation or missing/retired selection provides no anchor.
    // Unlike upstream's incidental -1 arithmetic, don't guess a target.
    let index = rows.iter().position(|target| *target == current)?;
    let target = if down {
        (index + 1) % rows.len()
    } else {
        (index + rows.len() - 1) % rows.len()
    };
    rows.get(target)
        .copied()
        .filter(|target| *target != current)
}

impl View {
    fn workspace_jump_focus(&self, w: &Window, cx: &App, allow_transcript_input: bool) -> bool {
        let stack = w.context_stack();
        let Some(root) = stack.iter().rposition(|c| c.contains("Conclave")) else {
            return false;
        };
        let descendants = &stack[root + 1..];
        // Never intercept menus, lists, dialogs, a custom editor or an
        // unrelated inspector/Settings input. The three existing ordinary
        // transcript text fields retain their own IME/editing context.
        if descendants
            .iter()
            .any(|c| !c.is_empty() && !c.contains("ConclaveTranscript") && !c.contains("Input"))
        {
            return false;
        }
        if descendants.iter().any(|c| c.contains("Input")) {
            if !allow_transcript_input
                || !descendants.iter().any(|c| c.contains("ConclaveTranscript"))
            {
                return false;
            }
            return self.composer.read(cx).focus_handle(cx).is_focused(w)
                || self
                    .direct_search_query
                    .read(cx)
                    .focus_handle(cx)
                    .is_focused(w)
                || self
                    .group_find_query
                    .read(cx)
                    .focus_handle(cx)
                    .is_focused(w);
        }
        true
    }
    fn workspace_jump_available(&self, w: &mut Window, cx: &mut App) -> bool {
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || w.has_active_prompt()
            || !matches!(
                self.selection,
                Selection::Workspace
                    | Selection::LiveRuns
                    | Selection::Account(_)
                    | Selection::Room(_)
            )
            || self.app_settings_open
            || self.group_management
            || self.dot_pane == DotPane::Native
            || self.workbench_page != WorkbenchPage::Chat
            || self.account_lifecycle_dialog.is_some()
            || self.archived_history_dialog.is_some()
            || self.adding
            || self.room_creating
            || self.command_palette.is_some()
            || self.workbench_tool.is_some()
            || self.saved_document.is_some()
            || self.direct_reader.is_some()
            || self.vault_busy
            || self.restored_draft.is_some()
            || (self.selection == Selection::Workspace
                && self.quick_brief.lifecycle_draft_pending(cx))
            || self.dot_picker_request.is_some()
            || self.history_save_picker.is_some()
            || self.workspace_context_chooser.is_some()
            || self.artifact_final_target.is_some()
            || self.memory_snapshot_choice_pending()
            || self.local_memory_editor.pending()
            || self.sealed_memory.lifecycle_work_pending(cx)
            || self.verified_memory_pending.is_some()
            || self.other_profile_runtime_in_flight
            || self.other_profile_runtime_draft.is_some()
            || self.library_url_review_dialog.is_some()
            || self.account_file_picker.is_some()
            || self.account_file_review.is_some()
            || self.history_part_review.is_some()
            || self.remote_preview_review.is_some()
            || self.group_preview_dialog.is_some()
            || self.library_url_worker.is_some()
            || self.account_file_worker.is_some()
            || self.history_part_worker.is_some()
            || self.remote_preview_worker.is_some()
            || self.dot_memory_source_review.is_some()
            || self.dot_memory_draft_origin.is_some()
            || self.dot_memory_save_review.is_some()
            || self.verified_memory_review.is_some()
            || self.dot_goal_change.is_some()
            || self.dot_page_draft.is_some()
            || self.dot_create_draft.is_some()
            || self.dot_delete_draft.is_some()
            || self.dot_runtime_change.is_some()
            || self.dot_outbox_review.is_some()
            || self.group_forward.is_some()
            || self
                .group_recipients
                .as_ref()
                .is_some_and(|r| !r.selected.is_empty())
            || self.goal_editor.lifecycle_work_pending()
            || self.page_editor.lifecycle_work_pending()
            || self.profile_create_editor.lifecycle_work_pending()
            || self.selected_runtime_editor.lifecycle_work_pending()
            || matches!(self.selection, Selection::Account(id) | Selection::Room(id) if self.busy.contains_key(&id))
            || self.composer.read(cx).is_composing()
            || self.direct_search_query.read(cx).is_composing()
            || self.group_find_query.read(cx).is_composing()
        {
            return false;
        }
        // navigate_inner cancels certain scoped previews before its own
        // draft guard. A keyboard jump must perform preflight first.
        !self.app_settings_has_draft(cx)
            && !self.attachment_draft_pending(cx)
            && self.secret.read(cx).value().is_empty()
            && self.edit_proxy.read(cx).value().is_empty()
            && self.dot_workspace_id.read(cx).value().is_empty()
            && self.dot_goal_draft.read(cx).value().is_empty()
            && self.dot_page_title.read(cx).value().is_empty()
            && self.dot_create_name.read(cx).value().is_empty()
            && self.dot_create_color.read(cx).value().is_empty()
            && self.session_name.read(cx).value().is_empty()
            && (self.dot_pane != DotPane::Goals
                || (self.dot_memory_source_path.read(cx).value().is_empty()
                    && self.dot_memory_edit_text.read(cx).value().is_empty()
                    && self.dot_memory_draft_path.read(cx).value().is_empty()))
        // A retained Fast/Verified/Download destination alone isn't a
        // pending approval; don't lock navigation after successful Save.
    }

    pub(super) fn keyboard_workspace_jump(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let numeric = digit(event, cx.platform_info().is_mac());
        let adjacent = adjacent_direction(event);
        if numeric.is_none() && adjacent.is_none() {
            return;
        }
        if w.default_prevented()
            || !self.workspace_jump_focus(w, cx, numeric.is_some())
            || !self.workspace_jump_available(w, cx)
        {
            return;
        }
        let Some(rows) = logical_targets(&self.data) else {
            return;
        };
        let target = if let Some(index) = numeric {
            rows.get(index).copied()
        } else {
            adjacent.and_then(|down| adjacent_target(&rows, self.selection, down))
        };
        let Some(target) = target else {
            return;
        };
        if self.selection == target {
            return;
        }
        // Selection is not authorization. Reacquire current exact scope
        // before existing navigator, never redirect a grouped account DM.
        match target {
            Selection::Account(id) if self.data.active_account(id, RouteUse::Direct).is_ok() => {}
            Selection::Room(id) if self.data.rooms.iter().filter(|r| r.id == id).count() == 1 => {}
            _ => return,
        }
        self.navigate(target, w, cx);
        if self.selection == target {
            w.prevent_default();
            cx.stop_propagation();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn digit_rejects_held_and_extra_modifiers_on_both_platforms() {
        let key = |source: &'static str, is_held| KeyDownEvent {
            keystroke: Keystroke::parse(source).unwrap(),
            is_held,
            prefer_character_input: false,
        };
        assert_eq!(digit(&key("ctrl-1", false), false), Some(0));
        assert_eq!(digit(&key("cmd-9", false), true), Some(8));
        assert_eq!(digit(&key("ctrl-1", true), false), None);
        assert_eq!(digit(&key("cmd-9", true), true), None);
        for source in [
            "ctrl-shift-1",
            "ctrl-alt-1",
            "ctrl-cmd-1",
            "ctrl-0",
            "alt-1",
            "1",
        ] {
            assert_eq!(digit(&key(source, false), false), None);
        }
        assert_eq!(digit(&key("ctrl-1", false), true), None);
        assert_eq!(digit(&key("cmd-1", false), false), None);
    }

    #[::core::prelude::v1::test]
    fn adjacent_wrap_exact_anchor_and_modifier_guards() {
        let key = |source: &'static str, is_held| KeyDownEvent {
            keystroke: Keystroke::parse(source).unwrap(),
            is_held,
            prefer_character_input: false,
        };
        assert_eq!(adjacent_direction(&key("alt-up", false)), Some(false));
        assert_eq!(adjacent_direction(&key("alt-down", false)), Some(true));
        assert_eq!(adjacent_direction(&key("alt-down", true)), None);
        for source in [
            "up",
            "down",
            "ctrl-alt-up",
            "cmd-alt-down",
            "alt-shift-up",
            "alt-1",
        ] {
            assert_eq!(adjacent_direction(&key(source, false)), None);
        }
        let first = Selection::Account(Id::new_v4());
        let last = Selection::Room(Id::new_v4());
        let rows = [first, last];
        assert!(adjacent_target(&rows, last, true) == Some(first));
        assert!(adjacent_target(&rows, first, false) == Some(last));
        assert!(adjacent_target(&rows, Selection::Workspace, true).is_none());
        assert!(adjacent_target(&rows, Selection::Account(Id::new_v4()), false).is_none());
        assert!(adjacent_target(&[first], first, true).is_none());
        assert!(adjacent_target(&[], first, false).is_none());
    }

    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    mod native {
        use super::*;
        use conclave::{
            account_lifecycle::{LifecycleReview, LifecycleState},
            local_sections::{SectionChangeReview, SectionChangeSummary},
        };
        use gpui_kit::{EntityInputHandler as _, test::TestWindowExt as _};
        use std::{cell::RefCell, rc::Rc};

        #[::core::prelude::v1::test]
        fn native_ctrl_digit_logical_order_rail_hidden_and_protected_drafts() {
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
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("workspace.json");
            let store = Store::new(path.clone()).lock().unwrap();
            let mut data = Snapshot::default();
            let mut ids = vec![];
            for name in [
                "Named first",
                "Default",
                "Pin",
                "Hidden member",
                "Named second",
                "Other member",
                "Archived",
            ] {
                let a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
                ids.push(a.id);
                data.add_account(a).unwrap();
            }
            let [n1, default, pin, hidden, n2, other, archived]: [Id; 7] = ids.try_into().unwrap();
            data.set_account_pinned(pin, true).unwrap();
            data.set_account_pinned(hidden, true).unwrap();
            data.set_account_pinned(archived, true).unwrap();
            let pinned_group = data
                .create_owned_room("Pinned group", vec![hidden], RoomMode::Manual)
                .unwrap();
            let group = data
                .create_owned_room("Regular group", vec![other], RoomMode::Manual)
                .unwrap();
            data.set_room_pinned(pinned_group, false, true).unwrap();
            let create = SectionChangeReview::create(&data, "Named").unwrap();
            let section = match create.summary() {
                SectionChangeSummary::Create { section } => section.id(),
                _ => panic!("create section"),
            };
            store
                .confirm_section_change(&mut data, create, true)
                .unwrap();
            for id in [n1, n2, hidden, pin, archived] {
                let review = SectionChangeReview::assign(&data, id, Some(section)).unwrap();
                store
                    .confirm_section_change(&mut data, review, true)
                    .unwrap();
            }
            let reorder =
                SectionChangeReview::reorder_account(&data, section, n2, Some(n1)).unwrap();
            store
                .confirm_section_change(&mut data, reorder, true)
                .unwrap();
            let credentials = Credentials::default();
            let review = LifecycleReview::prepare(
                &data,
                &credentials,
                archived,
                LifecycleState::Archived,
                &BTreeSet::new(),
            )
            .unwrap();
            let review_id = review.id();
            store
                .confirm_account_lifecycle(
                    &mut data,
                    &credentials,
                    review,
                    review_id,
                    &BTreeSet::new(),
                )
                .unwrap();
            let expected = vec![
                Selection::Account(pin),
                Selection::Room(pinned_group),
                Selection::Account(default),
                Selection::Account(n2),
                Selection::Account(n1),
                Selection::Room(group),
            ];
            assert!(logical_targets(&data).unwrap() == expected);
            let baseline = std::fs::read(&path).unwrap();

            let slot = Rc::new(RefCell::new(None::<Entity<View>>));
            let capture = slot.clone();
            let mut cx = gpui_kit::HeadlessAppContext::with_platform(
                gpui_kit::platform::current_platform(true).text_system(),
                Arc::new(gpui_kit::assets::Assets),
                gpui_kit::platform::current_headless_renderer,
            );
            cx.update(|app| {
                gpui_kit::init(app);
                bind_navigation_keys(app);
            });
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
            let view = slot.borrow_mut().take().unwrap();
            let account = |id| SharedString::from(format!("account-{id}"));
            // Actual stock key dispatch: no test-only direct invocation.
            cx.update_window(handle, |_, w, app| {
                w.render_frame(app);
                assert!(
                    w.try_find(account(hidden)).is_none()
                        && w.try_find(account(archived)).is_none()
                );
                view.update(app, |v, cx| v.shortcut_focus.focus(w, cx));
                assert!(view.read(app).selection == Selection::Workspace);
                w.press("alt-down", app);
                w.press("alt-up", app);
                assert!(view.read(app).selection == Selection::Workspace);
                for (key, target) in [
                    ("ctrl-1", expected[0]),
                    ("ctrl-2", expected[1]),
                    ("ctrl-3", expected[2]),
                    ("ctrl-4", expected[3]),
                    ("ctrl-5", expected[4]),
                    ("ctrl-6", expected[5]),
                ] {
                    w.press(key, app);
                    w.render_frame(app);
                    assert!(view.read(app).selection == target);
                }
                w.press("ctrl-9", app);
                w.press("ctrl-shift-1", app);
                w.press("alt-1", app);
                assert!(view.read(app).selection == expected[5]);
                // Explicit Alt navigation wraps and never guesses a grouped DM.
                for (key, target) in [
                    ("alt-down", expected[0]),
                    ("alt-up", expected[5]),
                    ("alt-up", expected[4]),
                    ("alt-down", expected[5]),
                ] {
                    w.press(key, app);
                    w.render_frame(app);
                    assert!(view.read(app).selection == target);
                }
                w.press("alt-shift-up", app);
                w.press("ctrl-alt-down", app);
                assert!(view.read(app).selection == expected[5]);
                assert_eq!(std::fs::read(&path).unwrap(), baseline);
                w.click("sidebar-collapse", app);
                w.render_frame(app);
                assert!(w.find("sidebar-collapsed-rail").visible());
                view.update(app, |v, cx| v.shortcut_focus.focus(w, cx));
                w.press("ctrl-4", app);
                assert!(view.read(app).selection == expected[3]);
                w.press("alt-down", app);
                assert!(view.read(app).selection == expected[4]);
                w.press("alt-up", app);
                assert!(view.read(app).selection == expected[3]);
                w.click("sidebar-expand", app);
                w.render_frame(app);
                w.click(
                    SharedString::from(format!("sidebar-section-toggle-{section}")),
                    app,
                );
                w.render_frame(app);
                assert!(w.try_find(account(n2)).is_none());
                view.update(app, |v, cx| v.shortcut_focus.focus(w, cx));
                w.press("ctrl-3", app);
                w.press("ctrl-4", app);
                w.press("alt-down", app);
                assert!(view.read(app).selection == expected[4]);
                w.press("alt-up", app);
                w.render_frame(app);
                let v = view.read(app);
                assert!(v.selection == expected[3]);
                assert!(
                    v.data
                        .local_sections()
                        .section(section)
                        .unwrap()
                        .collapsed()
                );
                assert!(w.try_find(account(n2)).is_none());
                assert!(logical_targets(&v.data).unwrap() == expected);
            })
            .unwrap();
            cx.run_until_parked();
            // Same physical key held across a genuine order change is inert.
            let baseline = cx
                .update_window(handle, |_, w, app| {
                    view.update(app, |v, cx| {
                        let review =
                            SectionChangeReview::reorder_account(&v.data, section, n1, Some(n2))
                                .unwrap();
                        v.store
                            .confirm_section_change(&mut v.data, review, true)
                            .unwrap();
                        v.shortcut_focus.focus(w, cx);
                        cx.notify();
                    });
                    w.render_frame(app);
                    let event = PlatformInput::KeyDown(KeyDownEvent {
                        keystroke: Keystroke::parse("ctrl-4").unwrap(),
                        is_held: true,
                        prefer_character_input: false,
                    });
                    w.dispatch_event(event, app);
                    let held_adjacent = PlatformInput::KeyDown(KeyDownEvent {
                        keystroke: Keystroke::parse("alt-down").unwrap(),
                        is_held: true,
                        prefer_character_input: false,
                    });
                    w.dispatch_event(held_adjacent, app);
                    assert!(view.read(app).selection == Selection::Account(n2));
                    w.press("ctrl-4", app);
                    assert!(view.read(app).selection == Selection::Account(n1));
                    std::fs::read(&path).unwrap()
                })
                .unwrap();
            cx.run_until_parked();
            cx.update_window(handle, |_, w, app| {
                view.update(app, |v, cx| {
                    // Completed local destinations alone are not a draft.
                    v.dot_download_path.update(cx, |input, cx| {
                        input.set_value("/synthetic/saved.pdf", w, cx)
                    });
                    v.dot_memory_path.update(cx, |input, cx| {
                        input.set_value("/synthetic/saved.md", w, cx)
                    });
                    v.composer.read(cx).focus_handle(cx).focus(w, cx)
                });
                w.render_frame(app);
                // Unlike numbers, Alt movement stays with the editable input
                // even when its text is empty.
                w.press("alt-up", app);
                w.press("alt-down", app);
                assert!(view.read(app).selection == Selection::Account(n1));
                w.press("ctrl-3", app);
                assert!(view.read(app).selection == Selection::Account(default));
                view.update(app, |v, cx| {
                    v.composer.read(cx).focus_handle(cx).focus(w, cx)
                });
                w.render_frame(app);
                w.input("Unsent local draft", app);
                w.press("ctrl-2", app);
                w.press("alt-down", app);
                view.update(app, |v, cx| v.shortcut_focus.focus(w, cx));
                w.render_frame(app);
                w.press("alt-down", app);
                assert!(view.read(app).selection == Selection::Account(default));
                assert_eq!(
                    view.read(app).composer.read(app).value().as_ref(),
                    "Unsent local draft"
                );
                view.update(app, |v, cx| {
                    v.composer.update(cx, |i, cx| {
                        i.set_value("", w, cx);
                        i.replace_and_mark_text_in_range(None, "あ", Some(0..1), w, cx);
                        assert!(i.is_composing());
                    });
                    v.composer.read(cx).focus_handle(cx).focus(w, cx);
                    cx.notify();
                });
                w.render_frame(app);
                w.press("ctrl-2", app);
                w.press("alt-down", app);
                assert!(view.read(app).selection == Selection::Account(default));
                assert!(view.read(app).composer.read(app).is_composing());
                assert_eq!(view.read(app).composer.read(app).value().as_ref(), "あ");
                view.update(app, |v, cx| {
                    v.composer.update(cx, |i, cx| {
                        i.unmark_text(w, cx);
                        i.set_value("", w, cx);
                    });
                    v.shortcut_focus.focus(w, cx);
                    cx.notify();
                });
                w.render_frame(app);
                w.click("add", app);
                w.render_frame(app);
                let modal = view.read(app).add_dialog.unwrap();
                w.press("ctrl-2", app);
                w.press("alt-down", app);
                assert_eq!(view.read(app).add_dialog, Some(modal));
                assert!(view.read(app).selection == Selection::Account(default));
                w.click("cancel-add", app);
                w.render_frame(app);
                let v = view.read(app);
                assert!(v.credentials.is_empty() && v.busy.is_empty());
                assert_eq!(std::fs::read(&path).unwrap(), baseline);
            })
            .unwrap();
        }
    }
}

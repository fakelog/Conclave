//! Local pinned notes in the group Overview, following RoomMemorySection's
//! placement after Members. No automatic memory folding, injection or sending.
use super::*;
use conclave::room_notes::{MAX_NOTE_UNITS, RoomNoteReview, RoomNoteScope};
use gpui_kit::component::{
    ActiveTheme as _, WindowExt as _, collapsible::Collapsible, dialog::DialogId, form::Field,
};

#[derive(Clone)]
struct ReviewedNote {
    change: RoomNoteReview,
    raw: SharedString,
}
pub(super) struct RoomNotesDialog {
    handle: DialogId,
    scope: RoomNoteScope,
    input: Entity<TextareaState>,
    review: Option<ReviewedNote>,
    error: Option<String>,
}
impl View {
    fn room_notes_route_ok(&self, id: Id) -> bool {
        // A local note is not route context. Observers, queue and active
        // turns may continue; selection and exact scope are still enforced.
        self.selection == Selection::Room(id)
            && !self.group_management
            && !self.app_settings_open
            && !self.adding
            && !self.room_creating
            && !self.vault_busy
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.saved_document.is_none()
            && self.workbench_page != WorkbenchPage::Context
    }
    pub(super) fn room_notes_section(
        &self,
        id: Id,
        page: WorkbenchPage,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let open = self.room_notes_closed != Some(id);
        let scope = RoomNoteScope::capture(&self.data, id).ok();
        let prompt_scope = scope.clone();
        let note = self.data.room_note(id).ok().flatten();
        let count = note.map_or(0, |t| t.encode_utf16().count());
        let editable = self.room_notes_route_ok(id) && scope.is_some();
        let body = self
            .inspector_card("room-notes-card", cx)
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("Pinned notes stay local unless you explicitly review including them in one prompt."),
            )
            .when_some(note, |p, text| {
                p.child(
                    div()
                        .id("room-notes-preview")
                        .max_h(rems(7.))
                        .overflow_y_scroll()
                        .child(div().text_sm().whitespace_normal().child(text.to_owned()))
                        .test_support(),
                )
            })
            .when(note.is_none(), |p| {
                p.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("No pinned notes"),
                )
            })
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!("{count} / {MAX_NOTE_UNITS}")),
                    )
                    .child(
                        Button::new("room-notes-edit")
                            .small()
                            .label(if note.is_some() {
                                "Edit notes"
                            } else {
                                "Add notes"
                            })
                            .accessibility_label("Edit pinned local group notes")
                            .disabled(!editable)
                            .on_click(cx.listener(move |v, _, w, cx| {
                                if let Some(scope) = scope.as_ref() {
                                    v.open_room_notes(scope, w, cx)
                                }
                            })),
                    ),
            )
            .when(note.is_some(), |body| {
                body.child(self.room_note_prompt_button(id, prompt_scope, cx))
            });
        Collapsible::new()
            .w_full()
            .open(open)
            .child(
                Self::inspector_section_trigger(
                    "room-notes-section",
                    "Room memory".into(),
                    open,
                    false,
                )
                .on_click(cx.listener(move |v, _, w, cx| {
                    if v.selection != Selection::Room(id)
                        || v.workbench_page != page
                        || !v.room_notes_route_ok(id)
                    {
                        return;
                    }
                    if open {
                        v.close_room_note_prompt(w, cx);
                    }
                    v.room_notes_closed = if open { Some(id) } else { None };
                    cx.notify();
                })),
            )
            .content(body)
    }
    fn room_notes_matches(&self, handle: DialogId) -> bool {
        self.room_notes_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle)
    }
    pub(super) fn close_room_notes(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = self.room_notes_dialog.take() {
            w.close_dialog_by_id(d.handle, cx);
            cx.notify();
        }
    }
    fn room_notes_current(&self, d: &RoomNotesDialog, cx: &App) -> bool {
        self.room_notes_route_ok(d.scope.room())
            && d.scope.matches(&self.data)
            && d.review
                .as_ref()
                .is_some_and(|r| r.raw == d.input.read(cx).value())
    }
    fn open_room_notes(&mut self, scope: &RoomNoteScope, w: &mut Window, cx: &mut Context<Self>) {
        if self.room_notes_dialog.is_some()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || !self.room_notes_route_ok(scope.room())
            || !scope.matches(&self.data)
        {
            return;
        }
        let input = cx.new(|cx| {
            TextareaState::new(w, cx).default_value(scope.text().unwrap_or_default().to_owned())
        });
        cx.observe(&input, |v, observed, cx| {
            if let Some(d) = v
                .room_notes_dialog
                .as_mut()
                .filter(|d| d.input.entity_id() == observed.entity_id())
            {
                if d.review
                    .as_ref()
                    .is_some_and(|r| r.raw != observed.read(cx).value())
                {
                    d.review = None;
                }
                d.error = None;
            }
            cx.notify();
        })
        .detach();
        let weak = cx.weak_entity();
        let cell = std::rc::Rc::new(std::cell::Cell::new(None));
        let close_id = cell.clone();
        let focus_once = std::rc::Rc::new(std::cell::Cell::new(true));
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let Some(handle) = close_id.get() else {
                return dialog;
            };
            let body = weak.upgrade().map(|e| {
                e.update(app, |v, cx| {
                    if !v.room_notes_matches(handle) {
                        return div().into_any_element();
                    }
                    if focus_once.replace(false)
                        && let Some(input) = v.room_notes_dialog.as_ref().map(|d| d.input.clone())
                    {
                        let weak_focus = weak.clone();
                        window.defer(cx, move |w, cx| {
                            if weak_focus
                                .upgrade()
                                .is_some_and(|e| e.read(cx).room_notes_matches(handle))
                            {
                                input.read(cx).focus_handle(cx).focus(w, cx);
                            }
                        });
                    }
                    v.room_notes_body(cx).into_any_element()
                })
            });
            let footer = weak.upgrade().map(|e| {
                e.update(app, |v, cx| {
                    if !v.room_notes_matches(handle) {
                        return div().into_any_element();
                    }
                    let d = v.room_notes_dialog.as_ref().unwrap();
                    let raw = d.input.read(cx).value();
                    let ready = v.room_notes_route_ok(d.scope.room()) && d.scope.matches(&v.data);
                    let valid = raw.encode_utf16().count() <= MAX_NOTE_UNITS
                        && !raw.trim().is_empty()
                        && !raw
                            .chars()
                            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
                        && Some(raw.trim()) != d.scope.text();
                    let current = d.review.as_ref().filter(|_| v.room_notes_current(d, cx));
                    let review_id = current.map(|r| r.change.id());
                    let removing = current.is_some_and(|r| r.change.desired().is_none());
                    let remove_raw = raw.clone();
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .child(Button::new("room-notes-cancel").label("Cancel").on_click(
                            cx.listener(move |v, _, w, cx| {
                                if v.room_notes_matches(handle) {
                                    v.close_room_notes(w, cx)
                                }
                            }),
                        ))
                        .child(
                            Button::new("room-notes-review")
                                .label("Review notes")
                                .disabled(
                                    !ready
                                        || !valid
                                        || current.is_some_and(|r| r.change.desired().is_some()),
                                )
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    v.review_room_notes(handle, &raw, false, cx)
                                })),
                        )
                        .when(d.scope.text().is_some(), |p| {
                            p.child(
                                Button::new("room-notes-remove-review")
                                    .label("Review removal")
                                    .disabled(!ready || removing)
                                    .on_click(cx.listener(move |v, _, _, cx| {
                                        v.review_room_notes(handle, &remove_raw, true, cx)
                                    })),
                            )
                        })
                        .child(
                            Button::new("room-notes-confirm")
                                .label(if removing {
                                    "Remove notes"
                                } else {
                                    "Save notes"
                                })
                                .when(removing, |b| b.danger())
                                .when(!removing, |b| b.primary())
                                .disabled(review_id.is_none())
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    if let Some(review_id) = review_id {
                                        v.confirm_room_notes(handle, review_id, w, cx)
                                    }
                                })),
                        )
                        .into_any_element()
                })
            });
            let on_close = weak.clone();
            dialog
                .title("Pinned group notes")
                .width(window.rem_size() * 32.)
                .overlay_closable(false)
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .footer(footer.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _, app| {
                    let _ = on_close.update(app, |v, cx| {
                        if v.room_notes_matches(handle) {
                            v.room_notes_dialog = None;
                            cx.notify();
                        }
                    });
                })
        });
        cell.set(Some(handle));
        self.room_notes_dialog = Some(RoomNotesDialog {
            handle,
            scope: scope.clone(),
            input,
            review: None,
            error: None,
        });
        cx.notify();
    }
    fn room_notes_body(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut panel = v_flex().id("room-notes-dialog").gap_3().test_support();
        let Some(d) = self.room_notes_dialog.as_ref() else {
            return panel;
        };
        let current = self.room_notes_route_ok(d.scope.room()) && d.scope.matches(&self.data);
        let count = d.input.read(cx).value().encode_utf16().count();
        panel=panel.child(div().text_sm().child(format!("Group: {}",d.scope.name())))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Only this local note is changed. Conversation, group ownership, running work and schedules remain unchanged."))
            .child(Field::new().label("Pinned notes").child(
                div().id("room-notes-input").child(Textarea::new(&d.input).h(rems(7.)).aria_label("Pinned local notes").disabled(!current)).test_support()
            ))
            .child(div().text_xs().text_color(if count>MAX_NOTE_UNITS{cx.theme().danger}else{cx.theme().muted_foreground}).child(format!("{count} / {MAX_NOTE_UNITS}")));
        if !current {
            panel = panel.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child("Group or note changed. Close and reopen before editing."),
            );
        }
        if let Some(review) = d.review.as_ref() {
            let previous = review
                .change
                .previous()
                .unwrap_or("No existing notes")
                .to_owned();
            let desired = review
                .change
                .desired()
                .unwrap_or("Remove only this note")
                .to_owned();
            panel = panel.child(
                v_flex()
                    .id("room-notes-reviewed")
                    .gap_1()
                    .border_1()
                    .border_color(cx.theme().border)
                    .rounded_md()
                    .p_2()
                    .test_support()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Review exact note change"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Previous"),
                    )
                    .child(
                        div()
                            .id("room-notes-previous")
                            .max_h(rems(4.))
                            .overflow_y_scroll()
                            .child(div().text_sm().child(previous))
                            .test_support(),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Proposed"),
                    )
                    .child(
                        div()
                            .id("room-notes-proposed")
                            .max_h(rems(4.))
                            .overflow_y_scroll()
                            .child(div().text_sm().child(desired))
                            .test_support(),
                    ),
            );
        }
        if let Some(e) = d.error.as_ref() {
            panel = panel.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(e.clone()),
            );
        }
        panel
    }
    fn review_room_notes(
        &mut self,
        handle: DialogId,
        raw: &SharedString,
        remove: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.room_notes_matches(handle)
            || self
                .room_notes_dialog
                .as_ref()
                .is_none_or(|d| &d.input.read(cx).value() != raw)
        {
            // A stale painted Review action must not clear a newer review.
            return;
        }
        let result = (|| -> conclave::Result<ReviewedNote> {
            let d = self.room_notes_dialog.as_ref().ok_or(Error::Conflict)?;
            if !self.room_notes_route_ok(d.scope.room())
                || !d.scope.matches(&self.data)
                || &d.input.read(cx).value() != raw
            {
                return Err(Error::Conflict);
            }
            let change = RoomNoteReview::prepare(
                &self.data,
                &d.scope,
                if remove { None } else { Some(raw.as_ref()) },
            )?;
            Ok(ReviewedNote {
                change,
                raw: raw.clone(),
            })
        })();
        let d = self.room_notes_dialog.as_mut().unwrap();
        match result {
            Ok(review) => {
                d.review = Some(review);
                d.error = None;
            }
            Err(e) => {
                d.review = None;
                d.error = Some(format!("Notes not reviewed: {e}"));
            }
        }
        cx.notify();
    }
    fn confirm_room_notes(
        &mut self,
        handle: DialogId,
        review_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.room_notes_matches(handle) {
            return;
        }
        let Some(review) = self
            .room_notes_dialog
            .as_ref()
            .and_then(|d| d.review.as_ref())
            .filter(|r| r.change.id() == review_id)
            .cloned()
        else {
            return;
        };
        let result = (|| -> conclave::Result<()> {
            let d = self.room_notes_dialog.as_ref().ok_or(Error::Conflict)?;
            if !self.room_notes_current(d, cx) {
                return Err(Error::Conflict);
            }
            self.store.save_room_note(&mut self.data, &review.change)
        })();
        match result {
            Ok(()) => {
                self.status = if review.change.desired().is_some() {
                    "Pinned notes saved locally.".into()
                } else {
                    "Pinned notes removed locally.".into()
                };
                self.close_room_notes(w, cx);
            }
            Err(e) => {
                if let Some(d) = self.room_notes_dialog.as_mut() {
                    d.review = None;
                    d.error = Some(format!("Notes not saved: {e}. Review again."));
                }
                cx.notify();
            }
        }
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::{
        component::{Theme, ThemeMode},
        test::TestWindowExt,
    };
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn native_group_notes_exact_review_archive_and_local_only() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            std::thread::Builder::new()
                .name(format!("group-notes-{width}"))
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise(width, height))
                .unwrap()
                .join()
                .unwrap();
        }
    }
    fn exercise(width: f32, height: f32) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut state = Snapshot::default();
        let a = Account::new("Alpha", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let b = Account::new("Beta", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let (member, other) = (a.id, b.id);
        state.add_account(a).unwrap();
        state.add_account(b).unwrap();
        let room = state
            .create_owned_room("Local notes group", vec![member], RoomMode::Manual)
            .unwrap();
        let second = state
            .create_owned_room("Other group", vec![other], RoomMode::Manual)
            .unwrap();
        state
            .append(
                member,
                Message::new(
                    Role::Assistant,
                    "private local history".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        state.rooms[0].messages.push(
            Message::new(
                Role::Assistant,
                "public group history".into(),
                Some(member),
                Delivery::Accepted,
            )
            .unwrap(),
        );
        store.save(&state).unwrap();
        let before = serde_json::to_value(&state).unwrap();
        let cell = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = cell.clone();
        let mut cx = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        cx.update(|cx| Theme::change(ThemeMode::Light, None, cx));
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
                    let v = cx.new(move |cx| View::new(store, state, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        cx.run_until_parked();
        let window = cx.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        let open = |cx: &mut gpui_kit::HeadlessAppContext| {
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                crate::open_inspector_section(w, "room-notes-section", cx);
                crate::reveal_inspector_section(w, "room-notes-edit", cx);
                assert!(w.find("room-notes-edit").visible());
                w.click("room-notes-edit", cx);
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                assert!(w.find("room-notes-dialog").visible());
            })
            .unwrap();
        };
        let input = |cx: &mut gpui_kit::HeadlessAppContext, text: &str| {
            cx.update_window(window, |_, w, cx| {
                w.click("room-notes-input", cx);
                w.press("ctrl-a", cx);
                w.input(text, cx);
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                assert_eq!(
                    view.read(cx)
                        .room_notes_dialog
                        .as_ref()
                        .unwrap()
                        .input
                        .read(cx)
                        .value()
                        .as_ref(),
                    text
                );
            })
            .unwrap();
        };
        let review = |cx: &mut gpui_kit::HeadlessAppContext, remove: bool| {
            cx.update_window(window, |_, w, cx| {
                w.click(
                    if remove {
                        "room-notes-remove-review"
                    } else {
                        "room-notes-review"
                    },
                    cx,
                );
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                assert!(w.find("room-notes-reviewed").visible());
                let d = view.read(cx).room_notes_dialog.as_ref().unwrap();
                (d.handle, d.review.as_ref().unwrap().change.id())
            })
            .unwrap()
        };
        cx.update_window(window, |_, w, cx| {
            w.click(SharedString::from(format!("room-{room}")), cx);
        })
        .unwrap();
        cx.run_until_parked();
        open(&mut cx);
        input(&mut cx, "Pinned local only");
        let (handle, old) = review(&mut cx, false);
        input(&mut cx, "Other note");
        input(&mut cx, "Pinned local only");
        let (_, fresh) = review(&mut cx, false);
        assert_ne!(old, fresh);
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                let flag = Arc::new(AtomicBool::new(false));
                v.busy.insert(member, flag.clone());
                v.confirm_room_notes(handle, old, w, cx);
                assert_eq!(
                    v.room_notes_dialog
                        .as_ref()
                        .unwrap()
                        .review
                        .as_ref()
                        .unwrap()
                        .change
                        .id(),
                    fresh
                );
                assert_eq!(serde_json::to_value(&v.data).unwrap(), before);
                assert!(!flag.load(Ordering::Relaxed));
                cx.notify();
            });
            w.render_frame(cx);
            w.click("room-notes-confirm", cx);
            let v = view.read(cx);
            assert!(v.room_notes_dialog.is_none() && v.busy.contains_key(&member));
            assert!(!v.busy[&member].load(Ordering::Relaxed));
            assert_eq!(v.data.room_note(room).unwrap(), Some("Pinned local only"));
            assert_eq!(v.data.room_note(second).unwrap(), None);
            let mut after = serde_json::to_value(&v.data).unwrap();
            after.as_object_mut().unwrap().remove("room_notes");
            assert_eq!(after, before);
            assert!(v.data.require_direct_owner(member).is_err());
            assert_eq!(
                v.store.load().unwrap().room_note(room).unwrap(),
                Some("Pinned local only")
            );
        })
        .unwrap();
        cx.run_until_parked();
        open(&mut cx);
        let (handle, removal) = review(&mut cx, true);
        // Archive changes membership epoch; old removal cannot consume it.
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.busy.remove(&member);
                v.data.remove_owned_member(room, member).unwrap();
                v.store.save(&v.data).unwrap();
                v.confirm_room_notes(handle, removal, w, cx);
                assert_eq!(v.data.room_note(room).unwrap(), Some("Pinned local only"));
                assert!(v.room_notes_dialog.as_ref().unwrap().review.is_none());
                cx.notify();
            });
            w.click("room-notes-cancel", cx);
        })
        .unwrap();
        cx.run_until_parked();
        open(&mut cx);
        let _ = review(&mut cx, true);
        cx.update_window(window, |_, w, cx| {
            w.click("room-notes-confirm", cx);
            let v = view.read(cx);
            assert!(v.room_notes_dialog.is_none());
            assert_eq!(v.data.room_note(room).unwrap(), None);
            assert_eq!(v.store.load().unwrap().room_note(room).unwrap(), None);
            assert!(
                v.data.rooms[0].members.is_empty() && v.data.require_direct_owner(member).is_ok()
            );
            assert_eq!(v.data.rooms[0].messages[0].text, "public group history");
            assert_eq!(v.data.messages(member)[0].text, "private local history");
            assert_eq!(v.data.room_note(second).unwrap(), None);
            assert!(v.credentials.is_empty() && v.busy.is_empty());
        })
        .unwrap();
        cx.run_until_parked();
    }
}

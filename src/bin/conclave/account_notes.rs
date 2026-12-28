//! Private local per-bot notes in the Dot Overview. No prompt, export,
//! remote memory, group management or member projection access.
use super::*;
use conclave::account_notes::{AccountNoteReview, AccountNoteScope, MAX_ACCOUNT_NOTE_UNITS};
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, dialog::DialogId, form::Field};

#[derive(Clone)]
struct ReviewedNote {
    change: AccountNoteReview,
    raw: SharedString,
}
pub(super) struct AccountNotesDialog {
    handle: DialogId,
    pin: AccountNotePin,
    input: Entity<TextareaState>,
    review: Option<ReviewedNote>,
    error: Option<String>,
}
#[derive(Clone, PartialEq, Eq)]
struct AccountNotePin {
    scope: AccountNoteScope,
    navigation: Id,
    settings: Id,
    credential: Option<Id>,
    pane: DotPane,
}
impl View {
    pub(super) fn account_notes_route_ok(&self, id: Id) -> bool {
        self.selection == Selection::Account(id)
            && self.data.require_direct_owner(id).is_ok()
            && self.details_visible()
            && InspectorCategory::for_dot(self.dot_pane) == InspectorCategory::Overview
            && self.workbench_page == WorkbenchPage::Chat
            && !self.group_management
            && !self.app_settings_open
            && !self.adding
            && !self.room_creating
            && !self.vault_busy
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.saved_document.is_none()
            && self.direct_reader.is_none()
    }
    fn account_notes_pin(&self, id: Id) -> Option<AccountNotePin> {
        if !self.account_notes_route_ok(id) {
            return None;
        }
        Some(AccountNotePin {
            scope: AccountNoteScope::capture(&self.data, id).ok()?,
            navigation: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
            credential: self.credentials.generation(id),
            pane: self.dot_pane,
        })
    }
    fn account_notes_pin_current(&self, pin: &AccountNotePin) -> bool {
        self.account_notes_pin(pin.scope.account().id).as_ref() == Some(pin)
    }
    pub(super) fn reconcile_account_notes(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .account_notes_dialog
            .as_ref()
            .is_some_and(|d| !self.account_notes_pin_current(&d.pin))
        {
            self.close_account_notes(w, cx);
        }
    }
    pub(super) fn account_notes_section(&self, id: Id, cx: &mut Context<Self>) -> impl IntoElement {
        // Never render the private note in a grouped-management scope.
        let pin = self.account_notes_pin(id);
        let note = pin.as_ref().and_then(|p| p.scope.text()).map(str::to_owned);
        let count = note.as_deref().map_or(0, |t| t.encode_utf16().count());
        let editable = pin.is_some();
        self.inspector_card("account-notes-card", cx)
            .child(div().font_weight(FontWeight::SEMIBOLD).child("Private notes"))
            .child(div().text_xs().text_color(cx.theme().muted_foreground)
                .child("Local only. Never included in prompts, group chats, remote memory or transcript exports."))
            .when_some(note.clone(), |p, text| {
                p.child(div().id("account-notes-preview").max_h(rems(7.)).overflow_y_scroll()
                    .child(div().text_sm().whitespace_normal().child(text)).test_support())
            })
            .when(note.is_none(), |p| p.child(div().text_xs().text_color(cx.theme().muted_foreground).child("No private notes")))
            .child(h_flex().gap_1().items_center().justify_between()
                .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("{count} / {MAX_ACCOUNT_NOTE_UNITS}")))
                .child(Button::new("account-notes-edit").small()
                    .label(if note.is_some() {"Edit notes"} else {"Add notes"})
                    .accessibility_label("Edit private local account notes")
                    .disabled(!editable)
                    .on_click(cx.listener(move |v,_,w,cx| {
                        if let Some(pin)=pin.as_ref() {v.open_account_notes(pin,w,cx);}
                    }))))
    }
    fn account_notes_matches(&self, handle: DialogId) -> bool {
        self.account_notes_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle)
    }
    pub(super) fn close_account_notes(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = self.account_notes_dialog.take() {
            w.close_dialog_by_id(d.handle, cx);
            cx.notify();
        }
    }
    fn account_notes_current(&self, d: &AccountNotesDialog, cx: &App) -> bool {
        self.account_notes_pin_current(&d.pin)
            && d.review
                .as_ref()
                .is_some_and(|r| r.raw == d.input.read(cx).value())
    }
    fn open_account_notes(&mut self, pin: &AccountNotePin, w: &mut Window, cx: &mut Context<Self>) {
        if self.account_notes_dialog.is_some()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || !self.account_notes_pin_current(pin)
        {
            return;
        }
        let input = cx.new(|cx| {
            TextareaState::new(w, cx).default_value(pin.scope.text().unwrap_or_default().to_owned())
        });
        cx.observe(&input, |v, observed, cx| {
            if let Some(d) = v
                .account_notes_dialog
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
                    if !v.account_notes_matches(handle) {
                        return div().into_any_element();
                    }
                    if focus_once.replace(false)
                        && let Some(input) =
                            v.account_notes_dialog.as_ref().map(|d| d.input.clone())
                    {
                        let weak_focus = weak.clone();
                        window.defer(cx, move |w, cx| {
                            if weak_focus
                                .upgrade()
                                .is_some_and(|e| e.read(cx).account_notes_matches(handle))
                            {
                                input.read(cx).focus_handle(cx).focus(w, cx);
                            }
                        });
                    }
                    v.account_notes_body(cx).into_any_element()
                })
            });
            let footer = weak.upgrade().map(|e| {
                e.update(app, |v, cx| {
                    if !v.account_notes_matches(handle) {
                        return div().into_any_element();
                    }
                    let d = v.account_notes_dialog.as_ref().unwrap();
                    let raw = d.input.read(cx).value();
                    let ready = v.account_notes_pin_current(&d.pin);
                    let valid = raw.encode_utf16().count() <= MAX_ACCOUNT_NOTE_UNITS
                        && !raw.trim().is_empty()
                        && !raw
                            .chars()
                            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
                        && Some(raw.as_ref()) != d.pin.scope.text();
                    let current = d.review.as_ref().filter(|_| v.account_notes_current(d, cx));
                    let review_id = current.map(|r| r.change.id());
                    let removing = current.is_some_and(|r| r.change.desired().is_none());
                    let remove_raw = raw.clone();
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .child(
                            Button::new("account-notes-cancel")
                                .label("Cancel")
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    if v.account_notes_matches(handle) {
                                        v.close_account_notes(w, cx)
                                    }
                                })),
                        )
                        .child(
                            Button::new("account-notes-review")
                                .label("Review notes")
                                .disabled(
                                    !ready
                                        || !valid
                                        || current.is_some_and(|r| r.change.desired().is_some()),
                                )
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    v.review_account_notes(handle, &raw, false, cx)
                                })),
                        )
                        .when(d.pin.scope.text().is_some(), |p| {
                            p.child(
                                Button::new("account-notes-remove-review")
                                    .label("Review removal")
                                    .disabled(!ready || removing)
                                    .on_click(cx.listener(move |v, _, _, cx| {
                                        v.review_account_notes(handle, &remove_raw, true, cx)
                                    })),
                            )
                        })
                        .child(
                            Button::new("account-notes-confirm")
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
                                        v.confirm_account_notes(handle, review_id, w, cx)
                                    }
                                })),
                        )
                        .into_any_element()
                })
            });
            let on_close = weak.clone();
            dialog
                .title("Private account notes")
                .width(window.rem_size() * 32.)
                .overlay_closable(false)
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .footer(footer.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _, app| {
                    let _ = on_close.update(app, |v, cx| {
                        if v.account_notes_matches(handle) {
                            v.account_notes_dialog = None;
                            cx.notify();
                        }
                    });
                })
        });
        cell.set(Some(handle));
        self.account_notes_dialog = Some(AccountNotesDialog {
            handle,
            pin: pin.clone(),
            input,
            review: None,
            error: None,
        });
        cx.notify();
    }
    fn account_notes_body(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut panel = v_flex().id("account-notes-dialog").gap_3().test_support();
        let Some(d) = self.account_notes_dialog.as_ref() else {
            return panel;
        };
        let current = self.account_notes_pin_current(&d.pin);
        if !current {
            return panel.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child("Account or note changed. Close and reopen before editing."),
            );
        }
        let count = d.input.read(cx).value().encode_utf16().count();
        panel=panel.child(div().text_sm().child(format!("Account: {}",d.pin.scope.account().name)))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Private local metadata only. Conversation, group ownership, running work and schedules remain unchanged."))
            .child(Field::new().label("Private notes").child(
                div().id("account-notes-input").child(Textarea::new(&d.input).h(rems(7.)).aria_label("Private local notes").disabled(!current)).test_support()
            ))
            .child(div().text_xs().text_color(if count>MAX_ACCOUNT_NOTE_UNITS{cx.theme().danger}else{cx.theme().muted_foreground}).child(format!("{count} / {MAX_ACCOUNT_NOTE_UNITS}")));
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
                    .id("account-notes-reviewed")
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
                            .id("account-notes-previous")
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
                            .id("account-notes-proposed")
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
    fn review_account_notes(
        &mut self,
        handle: DialogId,
        raw: &SharedString,
        remove: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.account_notes_matches(handle)
            || self
                .account_notes_dialog
                .as_ref()
                .is_none_or(|d| &d.input.read(cx).value() != raw)
        {
            // A stale painted Review action must not clear a newer review.
            return;
        }
        let result = (|| -> conclave::Result<ReviewedNote> {
            let d = self.account_notes_dialog.as_ref().ok_or(Error::Conflict)?;
            if !self.account_notes_pin_current(&d.pin) || &d.input.read(cx).value() != raw {
                return Err(Error::Conflict);
            }
            let change = AccountNoteReview::prepare(
                &self.data,
                &d.pin.scope,
                if remove { None } else { Some(raw.as_ref()) },
            )?;
            Ok(ReviewedNote {
                change,
                raw: raw.clone(),
            })
        })();
        let d = self.account_notes_dialog.as_mut().unwrap();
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
    fn confirm_account_notes(
        &mut self,
        handle: DialogId,
        review_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.account_notes_matches(handle) {
            return;
        }
        let Some(review) = self
            .account_notes_dialog
            .as_ref()
            .and_then(|d| d.review.as_ref())
            .filter(|r| r.change.id() == review_id)
            .cloned()
        else {
            return;
        };
        let result = (|| -> conclave::Result<()> {
            let d = self.account_notes_dialog.as_ref().ok_or(Error::Conflict)?;
            if !self.account_notes_current(d, cx) {
                return Err(Error::Conflict);
            }
            self.store
                .save_account_note(&mut self.data, review.change.clone(), review_id)
        })();
        match result {
            Ok(()) => {
                self.status = if review.change.desired().is_some() {
                    "Private notes saved locally.".into()
                } else {
                    "Private notes removed locally.".into()
                };
                self.close_account_notes(w, cx);
            }
            Err(e) => {
                if let Some(d) = self.account_notes_dialog.as_mut() {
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
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn native_private_account_notes_exact_review_and_group_privacy() {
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
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut state = Snapshot::default();
        let mut ids = vec![];
        for name in ["Private A", "Private B"] {
            let account =
                Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            ids.push(account.id);
            state.add_account(account).unwrap();
        }
        let (a, b) = (ids[0], ids[1]);
        store.save(&state).unwrap();
        let before = serde_json::to_value(&state).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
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
        let view = slot.borrow_mut().take().unwrap();
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate(Selection::Account(a), w, cx);
                v.inspector = true;
                // Keep the Overview notes accessible while unauthenticated.
                v.dot_pane = DotPane::Chat;
                cx.notify();
            });
        })
        .unwrap();
        cx.run_until_parked();
        let open = |cx: &mut gpui_kit::HeadlessAppContext| {
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                crate::reveal_inspector_section(w, "account-notes-edit", cx);
                assert!(w.find("account-notes-edit").visible());
                w.click("account-notes-edit", cx);
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                assert!(w.find("account-notes-dialog").visible());
            })
            .unwrap();
        };
        let input = |cx: &mut gpui_kit::HeadlessAppContext, text: &str| {
            cx.update_window(window, |_, w, cx| {
                w.click("account-notes-input", cx);
                w.press("ctrl-a", cx);
                w.input(text, cx);
            })
            .unwrap();
            cx.run_until_parked();
        };
        let review = |cx: &mut gpui_kit::HeadlessAppContext, remove: bool| {
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                w.click(
                    if remove {
                        "account-notes-remove-review"
                    } else {
                        "account-notes-review"
                    },
                    cx,
                );
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                assert!(w.find("account-notes-reviewed").visible());
                let d = view.read(cx).account_notes_dialog.as_ref().unwrap();
                (d.handle, d.review.as_ref().unwrap().change.id())
            })
            .unwrap()
        };
        open(&mut cx);
        input(&mut cx, "First draft");
        let (handle, old) = review(&mut cx, false);
        input(&mut cx, "Private local fixture");
        let (_, fresh) = review(&mut cx, false);
        assert_ne!(old, fresh);
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.confirm_account_notes(handle, old, w, cx);
                assert_eq!(
                    v.account_notes_dialog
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
            });
            w.render_frame(cx);
            w.click("account-notes-confirm", cx);
            let v = view.read(cx);
            assert!(v.account_notes_dialog.is_none());
            assert_eq!(
                v.data.account_note(a).unwrap(),
                Some("Private local fixture")
            );
            assert_eq!(v.data.account_note(b).unwrap(), None);
            assert_eq!(
                v.store.load().unwrap().account_note(a).unwrap(),
                Some("Private local fixture")
            );
            let mut after = serde_json::to_value(&v.data).unwrap();
            after.as_object_mut().unwrap().remove("account_notes");
            assert_eq!(after, before);
        })
        .unwrap();
        cx.run_until_parked();
        open(&mut cx);
        let (handle, remove) = review(&mut cx, true);
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                // Exact generation fence even for purely local edits: never let
                // an old account review apply under a replaced route identity.
                v.credentials
                    .set(a, "synthetic-not-a-real-token".into())
                    .unwrap();
                v.confirm_account_notes(handle, remove, w, cx);
                assert_eq!(
                    v.data.account_note(a).unwrap(),
                    Some("Private local fixture")
                );
                v.credentials.remove(a);
                v.close_account_notes(w, cx);
                // Actual navigation ABA invalidates the old painted pin.
                v.navigate(Selection::Account(b), w, cx);
                v.navigate(Selection::Account(a), w, cx);
                v.inspector = true;
                v.dot_pane = DotPane::Chat;
                cx.notify();
            });
        })
        .unwrap();
        cx.run_until_parked();
        open(&mut cx);
        let (handle, remove) = review(&mut cx, true);
        let group = cx
            .update_window(window, |_, w, cx| {
                view.update(cx, |v, cx| {
                    let group = v
                        .data
                        .create_owned_room(
                            "Private ownership fixture",
                            vec![a, b],
                            RoomMode::Manual,
                        )
                        .unwrap();
                    v.confirm_account_notes(handle, remove, w, cx);
                    assert!(v.data.account_note(a).is_err());
                    v.reconcile_account_notes(w, cx);
                    assert!(v.account_notes_dialog.is_none());
                    v.navigate(Selection::Room(group), w, cx);
                    group
                })
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("account-notes-edit").is_none());
            view.update(cx, |v, cx| {
                v.data.remove_owned_member(group, a).unwrap();
                v.navigate(Selection::Account(a), w, cx);
                v.inspector = true;
                v.dot_pane = DotPane::Chat;
                assert_eq!(
                    v.data.account_note(a).unwrap(),
                    Some("Private local fixture")
                );
                assert!(v.credentials.is_empty());
                cx.notify();
            });
        })
        .unwrap();
        cx.run_until_parked();
        open(&mut cx);
        let _ = review(&mut cx, true);
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click("account-notes-confirm", cx);
            let v = view.read(cx);
            assert!(v.account_notes_dialog.is_none());
            assert_eq!(v.data.account_note(a).unwrap(), None);
            assert_eq!(v.store.load().unwrap().account_note(a).unwrap(), None);
        })
        .unwrap();
        cx.run_until_parked();
    }
}

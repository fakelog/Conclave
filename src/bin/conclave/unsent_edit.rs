//! Local text edit of one never-dispatched queue item. No composer or transport.
use super::*;
use conclave::dot_unsent::{MAX_TEXT_BYTES, UnsentEditReview, UnsentItem};
use gpui_kit::component::dialog::DialogId;

#[derive(Clone)]
struct EditPin {
    target: Account,
    row: Id,
    revision: Id,
    opening: Id,
    navigation: Id,
    settings: Id,
    management: Id,
    pane: DotPane,
    page: WorkbenchPage,
}
pub(crate) struct UnsentEditDialog {
    id: Id,
    handle: DialogId,
    focus: FocusHandle,
    pin: EditPin,
    input: Entity<TextareaState>,
    review: Option<UnsentEditReview>,
    error: Option<String>,
}
fn valid_text(raw: &str) -> bool {
    !raw.trim().is_empty() && !raw.contains('\0') && raw.len() <= MAX_TEXT_BYTES
}
impl View {
    fn unsent_edit_pin(&self, item: &UnsentItem) -> Option<EditPin> {
        let pin = EditPin {
            target: item.target().clone(),
            row: item.id(),
            revision: item.revision(),
            opening: self.unsent_edit_generation,
            navigation: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
            management: self.account_fact_scope_generation,
            pane: self.dot_pane,
            page: self.workbench_page,
        };
        (!item.route_invalidated() && self.unsent_edit_scope_current(&pin)).then_some(pin)
    }
    fn unsent_edit_scope_current(&self, pin: &EditPin) -> bool {
        if !self.unsent_ui.open
            || self.vault_busy
            || self.unsent_account(pin.target.id) != Some(&pin.target)
            || self.saved_document.is_some()
            || self.workbench_page != WorkbenchPage::Chat
            || self.workbench_page != pin.page
            || self.dot_pane != pin.pane
            || self.profile_switch_route_generation != pin.navigation
            || self.app_settings_scope_generation != pin.settings
            || self.account_fact_scope_generation != pin.management
        {
            return false;
        }
        let mut rows = self
            .data
            .dot_unsent
            .items()
            .iter()
            .filter(|row| row.id() == pin.row);
        rows.next().is_some_and(|row| {
            row.target() == &pin.target
                && row.revision() == pin.revision
                && !row.route_invalidated()
        }) && rows.next().is_none()
    }
    pub(super) fn unsent_edit_button(
        &self,
        item: &UnsentItem,
        cx: &mut Context<Self>,
    ) -> Option<Button> {
        let pin = self.unsent_edit_pin(item)?;
        Some(
            Button::new(SharedString::from(format!("unsent-edit-{}", pin.row)))
                .small()
                .ghost()
                .label("Edit…")
                .accessibility_label("Edit local unsent text")
                .tooltip("Edit only this local queued text; nothing is sent")
                .disabled(self.unsent_edit_dialog.is_some())
                .on_click(cx.listener(move |v, _, w, cx| {
                    v.open_unsent_edit(&pin, w, cx);
                })),
        )
    }
    fn open_unsent_edit(&mut self, pin: &EditPin, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.unsent_edit_dialog.is_some()
            || pin.opening != self.unsent_edit_generation
            || !self.unsent_edit_scope_current(pin)
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || w.has_active_prompt()
        {
            return false;
        }
        let review = match self
            .store
            .prepare_dot_unsent_edit(&self.data, pin.target.id, pin.row)
        {
            Ok(r) if r.item().revision() == pin.revision => r,
            _ => {
                self.status = "Local edit expired. Select the current unsent item again.".into();
                cx.notify();
                return false;
            }
        };
        let id = Id::new_v4();
        let input =
            cx.new(|cx| TextareaState::new(w, cx).default_value(review.item().text().to_owned()));
        if input.read(cx).value().as_ref() != review.item().text() {
            self.status =
                "The editor cannot represent this exact queued text. Nothing changed.".into();
            cx.notify();
            return false;
        }
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        let weak = cx.weak_entity();
        let previous = w.focused(cx);
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let body = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    if !v.unsent_edit_dialog_id(id) {
                        return div().into_any_element();
                    }
                    v.unsent_edit_body(id, cx).into_any_element()
                })
            });
            let close = weak.clone();
            let escape = weak.clone();
            dialog
                .title("Edit unsent text")
                .width((window.viewport_size().width - px(48.)).clamp(px(280.), px(560.)))
                .overlay_closable(false)
                // Generic Dialog confirmation is never a Save or Send.
                .on_ok(|_, _, _| false)
                .on_cancel(move |_, w, app| {
                    if w.has_active_sheet(app) || w.has_active_prompt() {
                        return false;
                    }
                    escape.upgrade().is_some_and(|entity| {
                        let v = entity.read(app);
                        v.unsent_edit_dialog.as_ref().is_some_and(|d| {
                            d.id == id
                                && d.focus.contains_focused(w, app)
                                && !d.input.read(app).is_composing()
                        })
                    })
                })
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _, app| {
                    let _ = close.update(app, |v, cx| {
                        if v.unsent_edit_dialog_id(id) {
                            v.unsent_edit_dialog = None;
                            v.unsent_edit_generation = Id::new_v4();
                            cx.notify();
                        }
                    });
                })
        });
        let Some(focus) = w.focused(cx).filter(|f| previous.as_ref() != Some(f)) else {
            w.close_dialog_by_id(handle, cx);
            return false;
        };
        self.unsent_ui.review = None;
        self.unsent_ui.cancel = None;
        self.unsent_edit_generation = Id::new_v4();
        self.unsent_edit_dialog = Some(UnsentEditDialog {
            id,
            handle,
            focus,
            pin: pin.clone(),
            input: input.clone(),
            review: Some(review),
            error: None,
        });
        let weak = cx.weak_entity();
        w.defer(cx, move |w, app| {
            if w.has_active_sheet(app) || w.has_active_prompt() {
                return;
            }
            if weak.upgrade().is_some_and(|entity| {
                entity
                    .read(app)
                    .unsent_edit_dialog
                    .as_ref()
                    .is_some_and(|d| d.id == id && d.focus.contains_focused(w, app))
            }) {
                input.read(app).focus_handle(app).focus(w, app);
            }
        });
        cx.notify();
        true
    }
    fn unsent_edit_dialog_id(&self, id: Id) -> bool {
        self.unsent_edit_dialog.as_ref().is_some_and(|d| d.id == id)
    }
    fn unsent_edit_dialog_current(&self, d: &UnsentEditDialog) -> bool {
        self.unsent_edit_scope_current(&d.pin)
            && d.review
                .as_ref()
                .is_none_or(|r| r.matches_current(&self.data))
    }
    fn unsent_edit_owned(&self, id: Id, w: &mut Window, cx: &mut App) -> bool {
        w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
            && !w.has_active_prompt()
            && self
                .unsent_edit_dialog
                .as_ref()
                .is_some_and(|d| d.id == id && d.focus.contains_focused(w, cx))
    }
    fn unsent_edit_body(&self, id: Id, cx: &mut Context<Self>) -> impl IntoElement {
        let d = self
            .unsent_edit_dialog
            .as_ref()
            .expect("owned unsent editor");
        let raw = d.input.read(cx).value();
        let valid = self.unsent_edit_dialog_current(d)
            && d.review.is_some()
            && valid_text(raw.as_ref())
            && !d.input.read(cx).is_composing();
        let bytes = raw.len();
        v_flex()
            .id("unsent-edit-dialog")
            .gap_3()
            .w_full()
            .min_w_0()
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("Only this unsent queue item changes. Saving does not send anything."),
            )
            .child(
                div()
                    .id("unsent-edit-input")
                    .w_full()
                    .min_w_0()
                    .capture_action(cx.listener(
                        move |v, _: &gpui_kit::component::input::Escape, w, cx| {
                            if v.unsent_edit_owned(id, w, cx)
                                && let Some(input) =
                                    v.unsent_edit_dialog.as_ref().map(|d| d.input.clone())
                                && input.read(cx).focus_handle(cx).is_focused(w)
                                && input.read(cx).is_composing()
                            {
                                input.update(cx, |i, cx| i.unmark_text(w, cx));
                                cx.stop_propagation();
                            }
                        },
                    ))
                    .child(
                        Textarea::new(&d.input)
                            .h(rems(10.))
                            .aria_label("Edit unsent text"),
                    )
                    .test_support(),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(if bytes > MAX_TEXT_BYTES {
                        cx.theme().danger
                    } else {
                        cx.theme().muted_foreground
                    })
                    .child(format!("{bytes} / {MAX_TEXT_BYTES} bytes")),
            )
            .when_some(d.error.as_ref(), |p, error| {
                p.child(
                    div()
                        .id("unsent-edit-error")
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .child(error.clone().test_text(error.clone()))
                        .test_support(),
                )
            })
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .justify_end()
                    .child(
                        Button::new("unsent-edit-cancel")
                            .outline()
                            .label("Cancel")
                            .on_click(cx.listener(move |v, _, w, cx| {
                                if v.unsent_edit_owned(id, w, cx) {
                                    v.close_unsent_edit(w, cx);
                                }
                            })),
                    )
                    .child(
                        Button::new("unsent-edit-save")
                            .primary()
                            .label("Save edit")
                            .disabled(!valid)
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.confirm_unsent_edit(id, &raw, w, cx);
                            })),
                    ),
            )
            .test_support()
    }
    fn confirm_unsent_edit(
        &mut self,
        id: Id,
        painted: &SharedString,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.unsent_edit_owned(id, w, cx) {
            return false;
        }
        let Some(d) = self.unsent_edit_dialog.as_ref().filter(|d| {
            self.unsent_edit_dialog_current(d)
                && d.review.is_some()
                && d.input.read(cx).value() == *painted
                && !d.input.read(cx).is_composing()
                && valid_text(painted.as_ref())
        }) else {
            return false;
        };
        let input = d.input.read(cx).value().to_string();
        let Some(review) = self
            .unsent_edit_dialog
            .as_mut()
            .and_then(|d| d.review.take())
        else {
            return false;
        };
        match self
            .store
            .confirm_dot_unsent_edit(&mut self.data, review, input)
        {
            Ok(()) => {
                self.unsent_ui.review = None;
                self.unsent_ui.cancel = None;
                self.status = "Unsent edit saved locally • nothing sent".into();
                self.close_unsent_edit(w, cx);
                true
            }
            Err(e) => {
                if let Some(d) = self.unsent_edit_dialog.as_mut() {
                    d.error = Some(format!(
                        "Not saved: {e}. Copy your edit if needed, then close and reopen."
                    ));
                }
                cx.notify();
                false
            }
        }
    }
    pub(crate) fn close_unsent_edit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.unsent_edit_generation = Id::new_v4();
        if let Some(d) = self.unsent_edit_dialog.take() {
            w.close_dialog_by_id(d.handle, cx);
            cx.notify();
        }
    }
    pub(crate) fn invalidate_unsent_edit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.unsent_edit_dialog.as_ref().is_some_and(|d| {
            !self.unsent_edit_dialog_current(d)
                || !w.has_active_dialog(cx)
                || w.has_active_sheet(cx)
                || w.has_active_prompt()
                || (w.focused(cx).is_some() && !d.focus.contains_focused(w, cx))
        }) {
            self.close_unsent_edit(w, cx);
        }
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc, time::Duration};

    #[::core::prelude::v1::test]
    fn native_unsent_edit_exact_local_text_dialog_and_stale_fence() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            std::thread::Builder::new()
                .name(format!("unsent-edit-{width}"))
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
        // A synthetic credential is installed only to exercise the old
        // Send review fence. Even an erroneous dispatch cannot use a real
        // provider: exact explicit private loopback proxy, no accepted socket.
        let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        proxy.set_nonblocking(true).unwrap();
        let make = |name: &str| {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("fixture-{name}-profile"));
            a.remote_room = Some(format!("fixture-{name}-room"));
            a.proxy = Some(format!("http://{}", proxy.local_addr().unwrap()));
            a
        };
        let account = make("one");
        let id = account.id;
        let other = make("two");
        let other_id = other.id;
        let mut data = Snapshot::default();
        data.add_account(account).unwrap();
        data.add_account(other.clone()).unwrap();
        store.save(&data).unwrap();
        let credentials = Credentials::default();
        let original = format!(
            "First exact line. {}\nLast line: 日本語 🚀",
            "Local queue only. ".repeat(18)
        );
        let first = store
            .enqueue_dot_unsent(&mut data, id, &credentials, original.clone())
            .unwrap();
        let second = store
            .enqueue_dot_unsent(&mut data, id, &credentials, "Second unsent item".into())
            .unwrap();
        let invalid = store
            .enqueue_dot_unsent(
                &mut data,
                other_id,
                &credentials,
                "Old invalidated item".into(),
            )
            .unwrap();
        data.accounts
            .iter_mut()
            .find(|a| a.id == other_id)
            .unwrap()
            .remote_room = Some("temporary-room".into());
        data.reconcile_unsent_routes();
        store.save(&data).unwrap();
        data.accounts
            .iter_mut()
            .find(|a| a.id == other_id)
            .unwrap()
            .remote_room = other.remote_room.clone();
        data.reconcile_unsent_routes();
        store.save(&data).unwrap();
        let other_current = store
            .enqueue_dot_unsent(
                &mut data,
                other_id,
                &credentials,
                "Current other queue item".into(),
            )
            .unwrap();
        let initial_bytes = std::fs::read(&path).unwrap();
        let cell = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = cell.clone();
        let mut app = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        app.update(gpui_kit::init);
        let open = app.update(move |cx| {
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
        app.run_until_parked();
        let window = app.update(|cx| cx.windows().last().copied()).unwrap();
        drop(open);
        let view = cell.borrow_mut().take().unwrap();
        let button = |row: Id| SharedString::from(format!("unsent-edit-{row}"));
        let show_editor = |app: &mut gpui_kit::HeadlessAppContext, row: Id| {
            app.advance_clock(Duration::from_secs(1));
            app.run_until_parked();
            app.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                if !view.read(cx).unsent_ui.open {
                    w.click("unsent-toggle", cx);
                    w.render_frame(cx);
                }
                let b = button(row);
                for _ in 0..6 {
                    let actual = w.find(b.clone());
                    let bounds = actual.bounds();
                    let viewport = w.find("unsent-records").bounds();
                    let center = bounds.center();
                    if center.y > viewport.top() && center.y < viewport.bottom() && actual.visible()
                    {
                        break;
                    }
                    w.scroll(
                        "unsent-records",
                        ScrollDelta::Pixels(point(px(0.), viewport.center().y - center.y)),
                        cx,
                    );
                    w.render_frame(cx);
                }
                assert!(w.find(b.clone()).visible());
                assert_ne!(w.find(b.clone()).disabled(), Some(true));
                w.click(b, cx);
                w.render_frame(cx);
                assert!(w.find("unsent-edit-dialog").visible());
                assert!(w.find("unsent-edit-input").visible());
            })
            .unwrap();
            app.run_until_parked();
        };
        let set_text = |app: &mut gpui_kit::HeadlessAppContext, text: &str| {
            app.update_window(window, |_, w, cx| {
                view.update(cx, |v, cx| {
                    let d = v.unsent_edit_dialog.as_ref().unwrap();
                    d.input.update(cx, |i, cx| i.set_value(text, w, cx));
                    cx.notify();
                });
                w.render_frame(cx);
            })
            .unwrap()
        };
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate(Selection::Account(id), w, cx);
                v.stop_dot_watch();
                v.composer
                    .update(cx, |i, cx| i.set_value("Independent composer draft", w, cx));
                cx.notify();
            });
            w.render_frame(cx);
        })
        .unwrap();
        app.run_until_parked();
        let old_pin = app.update(|cx| {
            let v = view.read(cx);
            // opening pin must be captured in the exact panel state below
            v.data.dot_unsent.items()[0].clone()
        });
        show_editor(&mut app, first);
        let stale_open = app.update(|cx| {
            let d = view.read(cx).unsent_edit_dialog.as_ref().unwrap();
            assert_eq!(d.input.read(cx).value().as_ref(), original.as_str());
            assert_eq!(d.review.as_ref().unwrap().item(), &old_pin);
            assert!(!view.read(cx).credentials.contains(id));
            d.pin.clone()
        });
        set_text(&mut app, "");
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                assert!(!v.toggle_unsent_panel(w, cx));
                assert!(!v.enqueue_unsent_current(id, w, cx));
                assert!(v.unsent_ui.open && v.unsent_edit_dialog.is_some());
                assert_eq!(
                    v.composer.read(cx).value().as_ref(),
                    "Independent composer draft"
                );
            });
            w.press("ctrl-enter", cx);
            w.render_frame(cx);
            assert!(view.read(cx).unsent_edit_dialog.is_some());
            assert_eq!(
                view.read(cx).composer.read(cx).value().as_ref(),
                "Independent composer draft"
            );
            assert_eq!(std::fs::read(&path).unwrap(), initial_bytes);
            assert_eq!(w.find("unsent-edit-save").disabled(), Some(true));
            let (dialog, raw) = {
                let d = view.read(cx).unsent_edit_dialog.as_ref().unwrap();
                (d.id, d.input.read(cx).value())
            };
            view.update(cx, |v, cx| {
                assert!(!v.confirm_unsent_edit(dialog, &raw, w, cx))
            });
            assert_eq!(std::fs::read(&path).unwrap(), initial_bytes);
            // Textarea input Enter is a newline, not Save or Send.
            view.update(cx, |v, cx| {
                let d = v.unsent_edit_dialog.as_ref().unwrap();
                d.input.update(cx, |i, cx| {
                    i.set_value("line", w, cx);
                    i.focus(w, cx);
                });
            });
            w.render_frame(cx);
            w.press("enter", cx);
            w.render_frame(cx);
            assert!(view.read(cx).unsent_edit_dialog.is_some());
            assert!(
                view.read(cx)
                    .unsent_edit_dialog
                    .as_ref()
                    .unwrap()
                    .input
                    .read(cx)
                    .value()
                    .contains('\n')
            );
            assert_eq!(std::fs::read(&path).unwrap(), initial_bytes);
            view.update(cx, |v, cx| {
                let d = v.unsent_edit_dialog.as_ref().unwrap();
                d.input.update(cx, |i, cx| {
                    i.replace_and_mark_text_in_range(None, "あ", Some(0..1), w, cx);
                    assert!(i.is_composing());
                });
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(w.find("unsent-edit-save").disabled(), Some(true));
            let (dialog, raw) = {
                let d = view.read(cx).unsent_edit_dialog.as_ref().unwrap();
                (d.id, d.input.read(cx).value())
            };
            view.update(cx, |v, cx| {
                assert!(!v.confirm_unsent_edit(dialog, &raw, w, cx))
            });
            assert_eq!(std::fs::read(&path).unwrap(), initial_bytes);
            // First actual Escape settles the IME, not the modal.
            w.press("escape", cx);
            w.render_frame(cx);
            assert!(view.read(cx).unsent_edit_dialog.is_some());
            assert_eq!(std::fs::read(&path).unwrap(), initial_bytes);
            assert!(
                !view
                    .read(cx)
                    .unsent_edit_dialog
                    .as_ref()
                    .unwrap()
                    .input
                    .read(cx)
                    .is_composing()
            );
            // A second ordinary Escape cancels the independent local edit.
            w.press("escape", cx);
            w.render_frame(cx);
            assert!(view.read(cx).unsent_edit_dialog.is_none());
            view.update(cx, |v, cx| assert!(!v.open_unsent_edit(&stale_open, w, cx)));
        })
        .unwrap();
        show_editor(&mut app, first);
        let edited = "  Updated multiline\n日本語 🚀\n  trailing spaces  ";
        set_text(&mut app, "old painted draft");
        let (old_dialog, painted) = app.update(|cx| {
            let d = view.read(cx).unsent_edit_dialog.as_ref().unwrap();
            (d.id, d.input.read(cx).value())
        });
        set_text(&mut app, edited);
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                assert!(!v.confirm_unsent_edit(old_dialog, &painted, w, cx))
            });
            assert_eq!(std::fs::read(&path).unwrap(), initial_bytes);
            w.click("unsent-edit-save", cx);
            w.render_frame(cx);
            assert!(view.read(cx).unsent_edit_dialog.is_none());
            assert_eq!(
                view.read(cx).composer.read(cx).value().as_ref(),
                "Independent composer draft"
            );
            assert!(view.read(cx).data.messages(id).is_empty());
            assert!(view.read(cx).busy.is_empty());
            assert!(view.read(cx).unsent_dispatches.is_empty());
        })
        .unwrap();
        let committed_bytes = std::fs::read(&path).unwrap();
        let before: Snapshot = serde_json::from_slice(&initial_bytes).unwrap();
        let after: Snapshot = serde_json::from_slice(&committed_bytes).unwrap();
        assert_eq!(
            after
                .dot_unsent
                .items()
                .iter()
                .map(UnsentItem::id)
                .collect::<Vec<_>>(),
            vec![first, second, invalid, other_current]
        );
        assert_eq!(after.dot_unsent.items()[0].text(), edited);
        assert_ne!(
            after.dot_unsent.items()[0].revision(),
            before.dot_unsent.items()[0].revision()
        );
        assert_ne!(
            after.dot_unsent.items()[1].revision(),
            before.dot_unsent.items()[1].revision()
        );
        let without_changed = |item: &UnsentItem| {
            let mut v = serde_json::to_value(item).unwrap();
            v.as_object_mut().unwrap().remove("revision");
            v.as_object_mut().unwrap().remove("text");
            v
        };
        assert_eq!(
            without_changed(&after.dot_unsent.items()[0]),
            without_changed(&before.dot_unsent.items()[0])
        );
        assert_eq!(
            without_changed(&after.dot_unsent.items()[1]),
            without_changed(&before.dot_unsent.items()[1])
        );
        assert_eq!(
            after.dot_unsent.items()[1].text(),
            before.dot_unsent.items()[1].text()
        );
        assert_eq!(
            &after.dot_unsent.items()[2..],
            &before.dot_unsent.items()[2..]
        );
        // A no-op Save preserves exact durable bytes and revisions.
        show_editor(&mut app, first);
        app.update_window(window, |_, w, cx| {
            w.click("unsent-edit-save", cx);
            w.render_frame(cx);
            assert!(view.read(cx).unsent_edit_dialog.is_none());
        })
        .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), committed_bytes);
        // Cover and replacement stale callbacks must not write.
        show_editor(&mut app, first);
        set_text(&mut app, "covered edit");
        let (covered_id, covered_raw) = app.update(|cx| {
            let d = view.read(cx).unsent_edit_dialog.as_ref().unwrap();
            (d.id, d.input.read(cx).value())
        });
        app.update_window(window, |_, w, cx| {
            let cover = w.open_dialog(cx, |d, _, _| d.title("Synthetic cover"));
            view.update(cx, |v, cx| {
                assert!(!v.confirm_unsent_edit(covered_id, &covered_raw, w, cx))
            });
            w.render_frame(cx);
            assert!(view.read(cx).unsent_edit_dialog.is_none());
            w.close_dialog_by_id(cover, cx);
            w.render_frame(cx);
        })
        .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), committed_bytes);
        show_editor(&mut app, first);
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                assert!(!v.confirm_unsent_edit(covered_id, &covered_raw, w, cx))
            });
            assert!(view.read(cx).unsent_edit_dialog.is_some());
            // An actual reorder via Store invalidates the old row review.
            view.update(cx, |v, cx| {
                v.store
                    .move_dot_unsent(&mut v.data, id, first, QueueMove::Down)
                    .unwrap();
                let d = v.unsent_edit_dialog.as_ref().unwrap();
                let dialog = d.id;
                let raw = d.input.read(cx).value();
                assert!(!v.confirm_unsent_edit(dialog, &raw, w, cx));
                cx.notify();
            });
            w.render_frame(cx);
            assert!(view.read(cx).unsent_edit_dialog.is_none());
        })
        .unwrap();
        // A saved Send review is retired by opening Edit, even if an
        // obsolete callback executes during or after cancellation.
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.credentials.set(id, "FIXTURE_ONLY".into()).unwrap();
                v.stop_dot_watch();
                cx.notify();
            });
            w.render_frame(cx);
            w.click("unsent-review-next", cx);
            assert!(view.read(cx).unsent_ui.review.is_some());
        })
        .unwrap();
        let send = app.update(|cx| {
            view.read(cx)
                .unsent_ui
                .review
                .as_ref()
                .unwrap()
                .action
                .clone()
        });
        show_editor(&mut app, second);
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                assert!(v.unsent_ui.review.is_none());
                v.send_reviewed_unsent(&send, w, cx);
                assert!(v.busy.is_empty());
            });
            w.click("unsent-edit-cancel", cx);
            w.render_frame(cx);
            view.update(cx, |v, cx| v.send_reviewed_unsent(&send, w, cx));
            assert!(view.read(cx).busy.is_empty());
            assert!(view.read(cx).data.messages(id).is_empty());
            view.update(cx, |v, cx| {
                v.credentials.remove(id);
                cx.notify();
            });
        })
        .unwrap();
        let pre_failure = std::fs::read(&path).unwrap();
        show_editor(&mut app, first);
        set_text(&mut app, "retain my unsaved text");
        app.update_window(window, |_, w, cx| {
            // Simulate external replacement of durable prior with invalid
            // bytes. The exact CAS must reject without touching either.
            std::fs::write(&path, b"invalid synthetic prior").unwrap();
            w.click("unsent-edit-save", cx);
            w.render_frame(cx);
            let d = view.read(cx).unsent_edit_dialog.as_ref().unwrap();
            assert!(d.review.is_none() && d.error.is_some());
            assert_eq!(d.input.read(cx).value().as_ref(), "retain my unsaved text");
            assert_eq!(w.find("unsent-edit-save").disabled(), Some(true));
            assert_eq!(std::fs::read(&path).unwrap(), b"invalid synthetic prior");
            assert_eq!(
                view.read(cx)
                    .data
                    .dot_unsent
                    .items()
                    .iter()
                    .find(|i| i.id() == first)
                    .unwrap()
                    .text(),
                edited
            );
            std::fs::write(&path, &pre_failure).unwrap();
            w.click("unsent-edit-cancel", cx);
            w.render_frame(cx);
        })
        .unwrap();
        show_editor(&mut app, first);
        app.update_window(window, |_, w, cx| {
            let dialog = view.read(cx).unsent_edit_dialog.as_ref().unwrap().id;
            // Existing nonempty composer blocks a target change. It must
            // preserve the independent editor instead of silently navigating.
            view.update(cx, |v, cx| {
                v.navigate(Selection::Account(other_id), w, cx);
                assert!(v.unsent_edit_dialog_id(dialog));
                assert!(v.selection == Selection::Account(id));
                assert_eq!(
                    v.composer.read(cx).value().as_ref(),
                    "Independent composer draft"
                );
            });
            w.render_frame(cx);
            w.click("unsent-edit-cancel", cx);
            w.render_frame(cx);
            assert!(view.read(cx).unsent_edit_dialog.is_none());
            view.update(cx, |v, cx| {
                v.composer.update(cx, |i, cx| i.set_value("", w, cx));
                cx.notify();
            });
        })
        .unwrap();
        show_editor(&mut app, first);
        app.update_window(window, |_, w, cx| {
            let (dialog, raw) = {
                let d = view.read(cx).unsent_edit_dialog.as_ref().unwrap();
                (d.id, d.input.read(cx).value())
            };
            view.update(cx, |v, cx| {
                v.navigate(Selection::Account(other_id), w, cx);
                assert!(v.selection == Selection::Account(other_id));
                assert!(v.unsent_edit_dialog.is_none());
                assert!(!v.confirm_unsent_edit(dialog, &raw, w, cx));
                v.stop_dot_watch();
                cx.notify();
            });
            w.render_frame(cx);
        })
        .unwrap();
        app.advance_clock(Duration::from_secs(1));
        app.run_until_parked();
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click("unsent-toggle", cx);
            w.render_frame(cx);
            assert!(w.try_find(button(invalid)).is_none());
            assert!(
                w.find(SharedString::from(format!("unsent-copy-{invalid}")))
                    .visible()
            );
            assert_ne!(
                w.find(SharedString::from(format!("unsent-down-{invalid}")))
                    .disabled(),
                Some(true)
            );
            assert!(view.read(cx).data.messages(id).is_empty());
            assert!(view.read(cx).busy.is_empty());
        })
        .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), pre_failure);
        assert_eq!(
            proxy.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}

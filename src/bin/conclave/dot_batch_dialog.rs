//! Explicit, local, reviewed Dot batch creation from one user paste. No
//! multiline secret widget (native Textarea cannot mask), clipboard polling,
//! browser, refresh, credential persistence or provider requests.
use super::*;
use conclave::dot_account_batch::{MAX_DOT_BATCH_ENTRIES, NewDotBatchReview};
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, dialog::DialogId};
use zeroize::Zeroizing;

#[derive(Clone, PartialEq, Eq)]
enum BatchWorkspaceSelection {
    Shared(SharedString),
    PerEntry(Vec<SharedString>),
}
struct BatchWorkspaceEntry {
    id: Id,
    input: Entity<InputState>,
    observed: SharedString,
}
#[derive(Clone, Copy)]
enum BatchInputEdit {
    Shared,
    PerEntry,
    AddEntry,
    RemoveLastEntry,
}

pub(super) struct DotBatchDialog {
    handle: DialogId,
    origin: account_create::AddOrigin,
    workspace: Entity<InputState>,
    input_id: Id,
    cancel_focus: FocusHandle,
    observed_workspace: SharedString,
    entries: Option<Vec<BatchWorkspaceEntry>>,
    review_selection: Option<BatchWorkspaceSelection>,
    review: Option<NewDotBatchReview>,
    error: Option<String>,
}
impl DotBatchDialog {
    fn selection(&self, cx: &App) -> BatchWorkspaceSelection {
        match &self.entries {
            None => BatchWorkspaceSelection::Shared(self.workspace.read(cx).value()),
            Some(rows) => BatchWorkspaceSelection::PerEntry(
                rows.iter().map(|r| r.input.read(cx).value()).collect(),
            ),
        }
    }
    fn observed_selection(&self) -> BatchWorkspaceSelection {
        match &self.entries {
            None => BatchWorkspaceSelection::Shared(self.observed_workspace.clone()),
            Some(rows) => {
                BatchWorkspaceSelection::PerEntry(rows.iter().map(|r| r.observed.clone()).collect())
            }
        }
    }
    fn selection_matches(&self, selection: &BatchWorkspaceSelection, cx: &App) -> bool {
        self.selection(cx) == *selection && self.observed_selection() == *selection
    }
    fn invalidate_review(&mut self) {
        self.input_id = Id::new_v4();
        self.review = None;
        self.review_selection = None;
        self.error = None;
    }
    fn focus_input(&self, w: &mut Window, cx: &mut Context<View>) {
        let input = self
            .entries
            .as_ref()
            .and_then(|rows| rows.first())
            .map_or(&self.workspace, |r| &r.input);
        input.read(cx).focus_handle(cx).focus(w, cx);
    }
}

impl View {
    fn dot_batch_route_open(&self, cx: &App) -> bool {
        self.app_settings_open
            && self.app_settings_page(cx) == AppSettingsPage::DotAccounts
            && !self.app_settings_has_draft(cx)
            && !self.vault_busy
            && !self.adding
            && !self.room_creating
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.rename_dialog.is_none()
            && self.clear_account_dialog.is_none()
            && self.remove_unused_dialog.is_none()
            && self.sections_dialog.is_none()
            && self.install_account_dialog.is_none()
            && self.group_final_dialog.is_none()
            && self.metadata_dialog.is_none()
            && self.room_caps_dialog.is_none()
            && self.room_rename_dialog.is_none()
            && self.saved_document.is_none()
            && self.memory_migration_dialog.is_none()
    }
    fn dot_batch_matches(&self, handle: DialogId) -> bool {
        self.dot_batch_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle)
    }
    fn dot_batch_scope_current(&self, handle: DialogId, cx: &App) -> bool {
        self.dot_batch_route_open(cx)
            && self
                .dot_batch_dialog
                .as_ref()
                .is_some_and(|d| d.handle == handle && d.origin == self.current_add_origin(cx))
    }
    fn dot_batch_review_current(&self, handle: DialogId, review: Id, cx: &App) -> bool {
        self.dot_batch_scope_current(handle, cx)
            && self.dot_batch_dialog.as_ref().is_some_and(|d| {
                d.review.as_ref().is_some_and(|r| r.id() == review)
                    && d.review_selection
                        .as_ref()
                        .is_some_and(|selection| d.selection_matches(selection, cx))
            })
    }
    pub(super) fn close_dot_batch_dialog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = self.dot_batch_dialog.take() {
            w.close_dialog_by_id(d.handle, cx);
            cx.notify();
        }
    }
    pub(super) fn open_dot_batch_dialog(
        &mut self,
        pin: &app_settings::SettingsScopePin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dot_batch_dialog.is_some()
            || !self.dot_batch_route_open(cx)
            || &self.app_settings_scope_pin(cx) != pin
        {
            return;
        }
        let origin = self.current_add_origin(cx);
        let workspace = cx.new(|cx| InputState::new(w, cx).placeholder("Default / not selected"));
        Self::observe_batch_workspace(&workspace, cx);

        let weak = cx.weak_entity();
        let handle_cell = std::rc::Rc::new(std::cell::Cell::new(None));
        let close_id = handle_cell.clone();
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let Some(handle) = close_id.get() else {
                return dialog;
            };
            let body = weak.upgrade().map(|entity| {
                entity.read(app).dot_batch_body(
                    handle,
                    window.viewport_size().height * 0.52,
                    &weak,
                    app,
                )
            });
            let footer = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    let Some(d) = v.dot_batch_dialog.as_ref().filter(|d| d.handle == handle) else {
                        return div().into_any_element();
                    };
                    let current = v.dot_batch_scope_current(handle, cx);
                    let draft = d.input_id;
                    let selection = d.selection(cx);
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .child(
                            Button::new("dot-batch-cancel")
                                .label("Cancel")
                                .track_focus(&d.cancel_focus)
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    if v.dot_batch_matches(handle) {
                                        v.close_dot_batch_dialog(w, cx);
                                    }
                                })),
                        )
                        .map(|row| {
                            if let Some(review) = d.review.as_ref() {
                                let id = review.id();
                                row.child(
                                    Button::new("dot-batch-back")
                                        .label("Discard review")
                                        .on_click(cx.listener(move |v, _, w, cx| {
                                            v.discard_dot_batch(handle, id, w, cx)
                                        })),
                                )
                                .child(
                                    Button::new("dot-batch-confirm")
                                        .primary()
                                        .label(format!(
                                            "Create {} accounts",
                                            review.accounts().len()
                                        ))
                                        .disabled(!v.dot_batch_review_current(handle, id, cx))
                                        .on_click(cx.listener(move |v, _, w, cx| {
                                            v.confirm_dot_batch(handle, id, w, cx)
                                        })),
                                )
                            } else {
                                row.child(
                                    Button::new("dot-batch-paste")
                                        .primary()
                                        .label("Paste batch for review")
                                        .disabled(!current)
                                        .on_click(cx.listener(move |v, _, w, cx| {
                                            v.paste_dot_batch(handle, draft, &selection, w, cx)
                                        })),
                                )
                            }
                        })
                        .into_any_element()
                })
            });
            let on_close = weak.clone();
            dialog
                .title("Import multiple Dot accounts")
                .width(window.rem_size() * 35.)
                .overlay_closable(false)
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .footer(footer.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _, app| {
                    let _ = on_close.update(app, |v, cx| {
                        if v.dot_batch_matches(handle) {
                            v.dot_batch_dialog = None;
                            cx.notify();
                        }
                    });
                })
        });
        handle_cell.set(Some(handle));
        self.dot_batch_dialog = Some(DotBatchDialog {
            handle,
            origin,
            workspace,
            input_id: Id::new_v4(),
            cancel_focus: cx.focus_handle().tab_stop(true),
            observed_workspace: SharedString::default(),
            entries: None,
            review_selection: None,
            review: None,
            error: None,
        });
        cx.notify();
    }

    fn observe_batch_workspace(input: &Entity<InputState>, cx: &mut Context<Self>) {
        cx.observe(input, |v, observed, cx| {
            let Some(d) = v.dot_batch_dialog.as_mut() else {
                return;
            };
            let value = observed.read(cx).value();
            let slot = if d.workspace.entity_id() == observed.entity_id() {
                Some(&mut d.observed_workspace)
            } else {
                d.entries
                    .as_mut()
                    .and_then(|rows| {
                        rows.iter_mut()
                            .find(|r| r.input.entity_id() == observed.entity_id())
                    })
                    .map(|r| &mut r.observed)
            };
            if let Some(slot) = slot
                && *slot != value
            {
                *slot = value;
                d.invalidate_review();
                cx.notify();
            }
        })
        .detach();
    }

    fn new_batch_workspace(w: &mut Window, cx: &mut Context<Self>) -> BatchWorkspaceEntry {
        let input = cx.new(|cx| InputState::new(w, cx).placeholder("Default / not selected"));
        Self::observe_batch_workspace(&input, cx);
        BatchWorkspaceEntry {
            id: Id::new_v4(),
            input,
            observed: SharedString::default(),
        }
    }

    fn dot_batch_input_current(
        &self,
        handle: DialogId,
        input_id: Id,
        selection: &BatchWorkspaceSelection,
        cx: &App,
    ) -> bool {
        self.dot_batch_scope_current(handle, cx)
            && self.dot_batch_dialog.as_ref().is_some_and(|d| {
                d.input_id == input_id && d.review.is_none() && d.selection_matches(selection, cx)
            })
    }

    fn edit_dot_batch_input(
        &mut self,
        handle: DialogId,
        input_id: Id,
        selection: &BatchWorkspaceSelection,
        edit: BatchInputEdit,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.dot_batch_input_current(handle, input_id, selection, cx) {
            return;
        }
        let d = self.dot_batch_dialog.as_mut().unwrap();
        match edit {
            BatchInputEdit::Shared if d.entries.is_some() => d.entries = None,
            BatchInputEdit::PerEntry if d.entries.is_none() => {
                d.entries = Some(vec![
                    Self::new_batch_workspace(w, cx),
                    Self::new_batch_workspace(w, cx),
                ]);
            }
            BatchInputEdit::AddEntry
                if d.entries
                    .as_ref()
                    .is_some_and(|rows| rows.len() < MAX_DOT_BATCH_ENTRIES) =>
            {
                d.entries
                    .as_mut()
                    .unwrap()
                    .push(Self::new_batch_workspace(w, cx));
            }
            BatchInputEdit::RemoveLastEntry
                if d.entries.as_ref().is_some_and(|rows| rows.len() > 2) =>
            {
                d.entries.as_mut().unwrap().pop();
            }
            _ => return,
        }
        d.invalidate_review();
        cx.notify();
    }

    fn dot_batch_body(
        &self,
        handle: DialogId,
        height: Pixels,
        weak: &WeakEntity<View>,
        cx: &App,
    ) -> AnyElement {
        let Some(d) = self
            .dot_batch_dialog
            .as_ref()
            .filter(|d| d.handle == handle)
        else {
            return div().into_any_element();
        };
        let muted = cx.theme().muted_foreground;
        let mut body = v_flex()
            .id("dot-batch-body")
            .gap_3()
            .min_h_0()
            .min_w_0()
            .max_h(height)
            .overflow_y_scroll()
            .test_support();
        if !self.dot_batch_scope_current(handle, cx) {
            return body
                .child("Settings changed. Close the dialog and reopen it.")
                .into_any_element();
        }
        body = body.child(div().text_sm().child("Creates new local, unbound Dot accounts only. Access tokens remain session-only. No remote authentication or refresh is performed."));
        if let Some(review) = d.review.as_ref() {
            let mixed = matches!(
                d.review_selection.as_ref(),
                Some(BatchWorkspaceSelection::PerEntry(_))
            );
            body = body
                .child(div().font_weight(FontWeight::SEMIBOLD).child(format!("Review {} new accounts", review.accounts().len())))
                .child(div().text_sm().text_color(muted).child(if mixed {
                    "Explicit workspace on each row · Fixed Dot endpoint · Direct network route".to_owned()
                } else {
                    format!("Workspace for every account: {} · Fixed Dot endpoint · Direct network route",
                        review.accounts()[0].account().dot_account_id.as_deref().unwrap_or("Default / not selected"))
                }))
                .child(div().text_xs().text_color(muted).child("Every row will be created together or none will be installed. Different tokens do not prove different remote identities."))
                .children(review.accounts().iter().map(|row| {
                    let account = row.account();
                    v_flex().id(SharedString::from(format!("dot-batch-row-{}",account.id)))
                        .gap_1().p_2().border_1().border_color(cx.theme().border).rounded_md()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(account.name.clone()))
                        .child(div().text_xs().text_color(muted).child(account.id.to_string()))
                        .when(mixed, |row| row.child(div().text_sm().child(format!("Workspace: {}", account.dot_account_id.as_deref().unwrap_or("Default / not selected")))))
                        .child(div().text_xs().text_color(muted).child(row.kind().label()))
                        .test_support()
                }));
        } else {
            let selection = d.selection(cx);
            let draft = d.input_id;
            let valid = d.selection_matches(&selection, cx);
            let edit = |kind| {
                let selection = selection.clone();
                app_settings::settings_click(weak, move |v, w, cx| {
                    v.edit_dot_batch_input(handle, draft, &selection, kind, w, cx);
                })
            };
            body = body.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .flex_wrap()
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(
                        if d.entries.is_some() {
                            "Workspace per entry"
                        } else {
                            "Shared workspace"
                        },
                    ))
                    .child(
                        Button::new("dot-batch-mode")
                            .small()
                            .label(if d.entries.is_some() {
                                "Use shared workspace"
                            } else {
                                "Choose workspace per entry"
                            })
                            .disabled(!valid)
                            .on_click(edit(if d.entries.is_some() {
                                BatchInputEdit::Shared
                            } else {
                                BatchInputEdit::PerEntry
                            })),
                    ),
            );
            if let Some(rows) = d.entries.as_ref() {
                body = body
                    .child(div().text_sm().text_color(muted).child("Choose the exact optional workspace for every entry in clipboard order. Blank means Default. Blank/comment lines in raw mode do not count."))
                    .child(h_flex().gap_2().items_center().flex_wrap()
                        .child(div().id("dot-batch-entry-count").test_support().text_sm().child(format!("{} entries", rows.len())))
                        .child(Button::new("dot-batch-add-entry").small().label("Add entry")
                            .disabled(!valid || rows.len() >= MAX_DOT_BATCH_ENTRIES)
                            .on_click(edit(BatchInputEdit::AddEntry)))
                        .child(Button::new("dot-batch-remove-entry").small().label("Remove last entry")
                            .disabled(!valid || rows.len() <= 2)
                            .on_click(edit(BatchInputEdit::RemoveLastEntry))))
                    .children(rows.iter().enumerate().map(|(ix, row)| {
                        let label = format!("Entry {} workspace ID (optional)", ix + 1);
                        v_flex().gap_1().id(SharedString::from(format!("dot-batch-entry-{}", row.id)))
                            .child(div().text_sm().child(label.clone()))
                            .child(Input::new(&row.input)
                                .id(SharedString::from(format!("dot-batch-entry-input-{}", row.id)))
                                .accessibility_id(format!("conclave.dot-batch.workspace.{}", row.id))
                                .aria_label(label))
                            .test_support()
                    }));
            } else {
                body = body
                    .child(v_flex().gap_1().child(div().text_sm().child("Shared ChatGPT workspace ID (optional)"))
                        .child(Input::new(&d.workspace).id("dot-batch-workspace")
                            .accessibility_id("conclave.dot-batch.workspace")
                            .aria_label("Shared ChatGPT workspace ID (optional)")))
                    .child(div().text_sm().text_color(muted).child("Enter the exact workspace for all entries, or leave it unset. Minimal JSON records must match it."));
            }
            body = body
                .child(div().text_sm().child("Copy 2–16 access-token lines (one per account) or a JSON array of access-token strings / minimal access-token objects. Then choose Paste batch for review."))
                .child(div().text_xs().text_color(muted).child("Only clipboard text is read on that click; it is not displayed, stored on disk, copied back, or sent. Refresh tokens, other JSON shapes and duplicate session tokens are rejected."));
        }
        if let Some(error) = &d.error {
            body = body.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(error.clone()),
            );
        }
        body.into_any_element()
    }

    fn paste_dot_batch(
        &mut self,
        handle: DialogId,
        input_id: Id,
        selection: &BatchWorkspaceSelection,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.dot_batch_input_current(handle, input_id, selection, cx) {
            return;
        }
        // Do not use ClipboardItem::text(): GPUI concatenates entries and
        // can synthesize text from ExternalPaths. Exactly one plain String.
        let result = cx
            .read_from_clipboard()
            .and_then(plain_clipboard_text)
            .ok_or_else(|| "Copy one plain-text batch, then paste for review.".to_owned())
            .and_then(|raw| {
                match selection {
                    BatchWorkspaceSelection::Shared(workspace) => NewDotBatchReview::prepare(
                        raw.as_bytes(),
                        workspace,
                        &self.data,
                        &self.credentials,
                    ),
                    BatchWorkspaceSelection::PerEntry(rows) => {
                        let routes: Vec<_> = rows.iter().map(ToString::to_string).collect();
                        NewDotBatchReview::prepare_with_workspaces(
                            raw.as_bytes(),
                            &routes,
                            &self.data,
                            &self.credentials,
                        )
                    }
                }
                .map_err(|error| error.to_string())
            });
        let d = self.dot_batch_dialog.as_mut().unwrap();
        d.input_id = Id::new_v4(); // invalidate retained Paste action, incl. failures
        match result {
            Ok(review) => {
                d.review = Some(review);
                d.review_selection = Some(selection.clone());
                d.error = None;
                d.cancel_focus.focus(w, cx);
            }
            Err(error) => {
                d.review = None;
                d.review_selection = None;
                d.error = Some(error);
            }
        }
        cx.notify();
    }
    fn discard_dot_batch(
        &mut self,
        handle: DialogId,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(d) = self
            .dot_batch_dialog
            .as_mut()
            .filter(|d| d.handle == handle && d.review.as_ref().is_some_and(|r| r.id() == id))
        {
            d.invalidate_review();
            d.focus_input(w, cx);
            cx.notify();
        }
    }
    fn confirm_dot_batch(
        &mut self,
        handle: DialogId,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.dot_batch_review_current(handle, id, cx) {
            // An obsolete callback may never discard a newer review.
            self.discard_dot_batch(handle, id, w, cx);
            return;
        }
        let Some(review) = self.dot_batch_dialog.as_mut().and_then(|d| d.review.take()) else {
            return;
        };
        match review.commit(&self.store, &mut self.data, &mut self.credentials, true) {
            Ok(ids) => {
                self.close_dot_batch_dialog(w, cx);
                self.status = format!(
                    "Created {} local Dot accounts with session-only credentials. Remote authentication not checked.",
                    ids.len()
                );
            }
            Err(error) => {
                if let Some(d) = self.dot_batch_dialog.as_mut() {
                    d.invalidate_review();
                    d.error = Some(format!(
                        "Batch not confirmed: {error}. No credentials installed; verify local metadata before retrying."
                    ));
                }
            }
        }
        cx.notify();
    }
}

fn plain_clipboard_text(item: ClipboardItem) -> Option<Zeroizing<String>> {
    let mut result = None;
    let mut count = 0;
    for entry in item.into_entries() {
        count += 1;
        if let ClipboardEntry::String(text) = entry {
            let raw = Zeroizing::new(text.text);
            let metadata = text.metadata.map(Zeroizing::new);
            if count == 1 && metadata.is_none() {
                result = Some(raw);
            }
        }
    }
    if count == 1 { result } else { None }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::{TestQueryExt, TestWindowExt};
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn native_dot_batch_clipboard_review_and_stale_scope() {
        std::thread::Builder::new()
            .name("dot-batch-local-fixture".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise)
            .unwrap()
            .join()
            .unwrap();
    }
    #[::core::prelude::v1::test]
    fn native_dot_batch_explicit_per_entry_workspaces() {
        std::thread::Builder::new()
            .name("dot-batch-mixed-workspaces-fixture".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise_mixed)
            .unwrap()
            .join()
            .unwrap();
    }

    fn exercise_mixed() {
        const A: &str = "synthetic-mixed-private-alpha";
        const B: &str = "synthetic-mixed-private-beta";
        const C: &str = "synthetic-mixed-private-gamma";
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let data = Snapshot::default();
        store.save(&data).unwrap();
        let baseline = std::fs::read(&path).unwrap();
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
                        size: size(px(1024.), px(768.)),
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
        cx.run_until_parked();
        let window = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click("app-settings-open", app);
            crate::app_settings::click_settings_page(w, "ChatGPT Dot accounts", app);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click("app-settings-dot-batch", app);
        })
        .unwrap();
        cx.run_until_parked();
        let (handle, first, second) = cx
            .update_window(window, |_, w, app| {
                w.render_frame(app);
                assert!(w.find("dot-batch-workspace").visible());
                w.click("dot-batch-mode", app);
                let (handle, draft, old_selection) = {
                    let d = view.read(app).dot_batch_dialog.as_ref().unwrap();
                    assert_eq!(d.entries.as_ref().unwrap().len(), 2);
                    (d.handle, d.input_id, d.selection(app))
                };
                w.click("dot-batch-add-entry", app);
                view.update(app, |v, cx| {
                    v.edit_dot_batch_input(
                        handle,
                        draft,
                        &old_selection,
                        BatchInputEdit::RemoveLastEntry,
                        w,
                        cx,
                    );
                });
                let d = view.read(app).dot_batch_dialog.as_ref().unwrap();
                let rows = d.entries.as_ref().unwrap();
                assert_eq!(rows.len(), 3);
                let first = SharedString::from(format!("dot-batch-entry-input-{}", rows[0].id));
                let second = SharedString::from(format!("dot-batch-entry-input-{}", rows[1].id));
                (handle, first, second)
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            assert_eq!(
                w.find(first.clone()).label(),
                Some("Entry 1 workspace ID (optional)")
            );
            w.click(first.clone(), app);
            w.input("workspace-a", app);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            // In a compact window the second row can be below the body fold.
            for _ in 0..4 {
                if w.find(second.clone()).visible() {
                    break;
                }
                w.scroll(
                    "dot-batch-body",
                    ScrollDelta::Pixels(point(px(0.), px(-100.))),
                    app,
                );
                w.render_frame(app);
            }
            w.render_frame(app);
            assert_eq!(
                w.find(second.clone()).label(),
                Some("Entry 2 workspace ID (optional)")
            );
            w.click(second.clone(), app);
            w.input("workspace-b", app);
        })
        .unwrap();
        cx.run_until_parked();
        let batch = format!(
            r#"[{{"accessToken":"{A}","chatgptAccountId":"workspace-a"}},{{"accessToken":"{B}","chatgptAccountId":"workspace-b"}},"{C}"]"#
        );
        let first_review = cx
            .update_window(window, |_, w, app| {
                w.render_frame(app);
                app.write_to_clipboard(ClipboardItem::new_string(format!("{A}\n{B}")));
                w.click("dot-batch-paste", app);
                let d = view.read(app).dot_batch_dialog.as_ref().unwrap();
                assert!(d.review.is_none());
                assert!(
                    d.error
                        .as_ref()
                        .unwrap()
                        .contains("pasted batch has 2 entries")
                );
                assert_eq!(std::fs::read(&path).unwrap(), baseline);
                app.write_to_clipboard(ClipboardItem::new_string(batch.clone()));
                w.click("dot-batch-paste", app);
                let d = view.read(app).dot_batch_dialog.as_ref().unwrap();
                let r = d.review.as_ref().unwrap();
                let routes: Vec<_> = r
                    .accounts()
                    .iter()
                    .map(|row| row.account().dot_account_id.as_deref())
                    .collect();
                assert_eq!(routes, vec![Some("workspace-a"), Some("workspace-b"), None]);
                assert!(w.elements().iter().all(|e| {
                    [e.label(), e.description(), e.value()]
                        .into_iter()
                        .flatten()
                        .all(|s| !s.contains(A) && !s.contains(B) && !s.contains(C))
                }));
                assert!(view.read(app).credentials.is_empty());
                assert_eq!(std::fs::read(&path).unwrap(), baseline);
                r.id()
            })
            .unwrap();
        cx.run_until_parked();
        // A stale hidden route mutation cannot confirm a prior review,
        // even before the observer has delivered its invalidation.
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                let input = v
                    .dot_batch_dialog
                    .as_ref()
                    .unwrap()
                    .entries
                    .as_ref()
                    .unwrap()[1]
                    .input
                    .clone();
                input.update(cx, |i, cx| i.set_value("changed", w, cx));
                v.confirm_dot_batch(handle, first_review, w, cx);
            });
            assert!(
                view.read(app)
                    .dot_batch_dialog
                    .as_ref()
                    .unwrap()
                    .review
                    .is_none()
            );
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                let input = v
                    .dot_batch_dialog
                    .as_ref()
                    .unwrap()
                    .entries
                    .as_ref()
                    .unwrap()[1]
                    .input
                    .clone();
                input.update(cx, |i, cx| i.set_value("workspace-b", w, cx));
            });
        })
        .unwrap();
        cx.run_until_parked();
        let expected = cx
            .update_window(window, |_, w, app| {
                w.render_frame(app);
                app.write_to_clipboard(ClipboardItem::new_string(batch));
                w.click("dot-batch-paste", app);
                let r = view
                    .read(app)
                    .dot_batch_dialog
                    .as_ref()
                    .unwrap()
                    .review
                    .as_ref()
                    .unwrap();
                assert_ne!(r.id(), first_review);
                let expected: Vec<_> = r
                    .accounts()
                    .iter()
                    .map(|row| row.account().clone())
                    .collect();
                w.click("dot-batch-confirm", app);
                expected
            })
            .unwrap();
        cx.run_until_parked();
        cx.update(|app| {
            let v = view.read(app);
            assert!(v.dot_batch_dialog.is_none());
            assert_eq!(v.data.accounts, expected);
            for (row, token) in expected.iter().zip([A, B, C]) {
                assert_eq!(v.credentials.get(row.id).unwrap().as_str(), token);
            }
            assert!(v.busy.is_empty());
        });
        let disk = std::fs::read_to_string(path).unwrap();
        assert!(!disk.contains(A) && !disk.contains(B) && !disk.contains(C));
    }

    fn exercise() {
        const FIRST: &str = "synthetic-private-alpha-token";
        const SECOND: &str = "synthetic-private-beta-token";
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let data = Snapshot::default();
        store.save(&data).unwrap();
        let before = std::fs::read(&path).unwrap();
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
                        size: size(px(1024.), px(768.)),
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
        cx.run_until_parked();
        let window = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        // An actual Settings page and native row action. Separate event
        // boundaries allow canonical native page/query scope observer delivery.
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click("app-settings-open", app);
            crate::app_settings::click_settings_page(w, "ChatGPT Dot accounts", app);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            assert!(w.find("app-settings-dot-batch").visible());
            app.write_to_clipboard(ClipboardItem::new_string(format!("{FIRST}\n{SECOND}")));
            w.click("app-settings-dot-batch", app);
        })
        .unwrap();
        cx.run_until_parked();
        let (handle, old_input_id) = cx
            .update_window(window, |_, w, app| {
                w.render_frame(app);
                assert!(w.find("dot-batch-body").visible());
                assert_eq!(
                    w.find("dot-batch-workspace").label(),
                    Some("Shared ChatGPT workspace ID (optional)")
                );
                let d = view.read(app).dot_batch_dialog.as_ref().unwrap();
                assert!(d.review.is_none(), "opening must not read clipboard");
                assert_eq!(std::fs::read(&path).unwrap(), before);
                (d.handle, d.input_id)
            })
            .unwrap();
        cx.update_window(window, |_, w, app| {
            // Metadata-bearing clipboard and refresh-shaped input both reject
            // without a local account or key. Only the paste click reads text.
            app.write_to_clipboard(ClipboardItem::new_string_with_metadata(
                format!("{FIRST}\n{SECOND}"),
                "fixture-metadata".into(),
            ));
            w.click("dot-batch-paste", app);
            assert!(
                view.read(app)
                    .dot_batch_dialog
                    .as_ref()
                    .unwrap()
                    .review
                    .is_none()
            );
            app.write_to_clipboard(ClipboardItem::new_string(format!("{FIRST}\nrt_fixture")));
            w.click("dot-batch-paste", app);
            assert!(
                view.read(app)
                    .dot_batch_dialog
                    .as_ref()
                    .unwrap()
                    .review
                    .is_none()
            );
            assert!(view.read(app).credentials.is_empty());
            assert_eq!(std::fs::read(&path).unwrap(), before);
        })
        .unwrap();
        cx.run_until_parked();
        let old_review = cx
            .update_window(window, |_, w, app| {
                app.write_to_clipboard(ClipboardItem::new_string(format!("{FIRST}\n{SECOND}")));
                // Old rendered input callback may not acquire clipboard again.
                view.update(app, |v, cx| {
                    v.paste_dot_batch(
                        handle,
                        old_input_id,
                        &BatchWorkspaceSelection::Shared(SharedString::default()),
                        w,
                        cx,
                    )
                });
                assert!(
                    view.read(app)
                        .dot_batch_dialog
                        .as_ref()
                        .unwrap()
                        .review
                        .is_none()
                );
                w.render_frame(app);
                w.click("dot-batch-paste", app);
                let d = view.read(app).dot_batch_dialog.as_ref().unwrap();
                let review = d.review.as_ref().unwrap();
                assert_eq!(review.accounts().len(), 2);
                assert!(view.read(app).credentials.is_empty());
                assert_eq!(std::fs::read(&path).unwrap(), before);
                assert!(w.elements().iter().all(|e| {
                    [e.label(), e.description(), e.value()]
                        .into_iter()
                        .flatten()
                        .all(|s| !s.contains(FIRST) && !s.contains(SECOND))
                }));
                review.id()
            })
            .unwrap();
        cx.run_until_parked();
        let current_review = cx
            .update_window(window, |_, w, app| {
                w.render_frame(app);
                assert_eq!(w.find("dot-batch-cancel").focused(), Some(true));
                w.click("dot-batch-back", app);
                assert!(
                    view.read(app)
                        .dot_batch_dialog
                        .as_ref()
                        .unwrap()
                        .review
                        .is_none()
                );
                w.click("dot-batch-paste", app);
                let fresh = view
                    .read(app)
                    .dot_batch_dialog
                    .as_ref()
                    .unwrap()
                    .review
                    .as_ref()
                    .unwrap()
                    .id();
                assert_ne!(old_review, fresh);
                view.update(app, |v, cx| v.confirm_dot_batch(handle, old_review, w, cx));
                assert_eq!(
                    view.read(app)
                        .dot_batch_dialog
                        .as_ref()
                        .unwrap()
                        .review
                        .as_ref()
                        .unwrap()
                        .id(),
                    fresh
                );
                assert_eq!(std::fs::read(&path).unwrap(), before);
                fresh
            })
            .unwrap();
        cx.run_until_parked();
        // Native Settings route changes can originate outside a modal (e.g.
        // programmatic action). They must immediately drop staged credentials.
        cx.update_window(window, |_, _, app| {
            let state = view.read(app).app_settings_state.clone();
            state.update(app, |s, cx| {
                s.set_selected_index(
                    gpui_kit::component::setting::SelectIndex {
                        page_ix: 3,
                        group_ix: None,
                    },
                    cx,
                )
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            assert!(view.read(app).dot_batch_dialog.is_none());
            view.update(app, |v, cx| {
                v.confirm_dot_batch(handle, current_review, w, cx)
            });
            assert_eq!(std::fs::read(&path).unwrap(), before);
            crate::app_settings::click_settings_page(w, "ChatGPT Dot accounts", app);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click("app-settings-dot-batch", app);
        })
        .unwrap();
        cx.run_until_parked();
        let expected = cx
            .update_window(window, |_, w, app| {
                w.render_frame(app);
                app.write_to_clipboard(ClipboardItem::new_string(format!("{FIRST}\n{SECOND}")));
                w.click("dot-batch-paste", app);
                let d = view.read(app).dot_batch_dialog.as_ref().unwrap();
                let expected: Vec<_> = d
                    .review
                    .as_ref()
                    .unwrap()
                    .accounts()
                    .iter()
                    .map(|r| r.account().clone())
                    .collect();
                w.click("dot-batch-confirm", app);
                expected
            })
            .unwrap();
        cx.run_until_parked();
        cx.update(|app| {
            let v = view.read(app);
            assert!(v.dot_batch_dialog.is_none());
            assert!(v.app_settings_open);
            assert_eq!(v.data.accounts, expected);
            assert_eq!(v.credentials.get(expected[0].id).unwrap().as_str(), FIRST);
            assert_eq!(v.credentials.get(expected[1].id).unwrap().as_str(), SECOND);
            assert!(v.busy.is_empty());
        });
        let disk = std::fs::read_to_string(path).unwrap();
        assert!(!disk.contains(FIRST) && !disk.contains(SECOND));
    }
}

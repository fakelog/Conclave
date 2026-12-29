//! Native local-only sidebar section manager and account assignment review.
//! Section preferences do not change any Account, room owner or credential.
use super::*;
use conclave::local_sections::{
    MAX_LOCAL_SECTIONS, SectionAccountRow, SectionChangeReview, SectionChangeSummary,
};
use gpui_kit::component::{
    ActiveTheme as _, WindowExt as _,
    dialog::DialogId,
    menu::{DropdownMenu as _, PopupMenuItem},
};
use std::rc::Rc;

#[derive(Clone, Copy)]
enum EditSection {
    Create,
    Rename(Id),
}
enum SectionScreen {
    List,
    Accounts {
        section: Id,
        rows: Vec<SectionAccountRow>,
    },
    Editor {
        kind: EditSection,
        name: Entity<InputState>,
    },
    Review(Box<SectionChangeReview>),
}
pub(super) struct SectionsDialog {
    handle: DialogId,
    origin: account_create::AddOrigin,
    revision: Option<Id>,
    row: Option<Rc<app_settings::SettingsAccountRowPin>>,
    screen_id: Id,
    screen: SectionScreen,
    cancel_focus: FocusHandle,
    error: Option<String>,
}
fn section_account_label(row: &SectionAccountRow, peers: &[SectionAccountRow]) -> String {
    use conclave::room_ownership::RoomOwner;
    let status = if row.archived {
        " · Archived (retained position)"
    } else {
        match row.owner {
            Some(RoomOwner::Group(_)) => " · group-owned (hidden DM)",
            None => " · ownership conflict (hidden DM)",
            Some(RoomOwner::Direct) if row.pinned => " · pinned",
            Some(RoomOwner::Direct) => "",
        }
    };
    if peers
        .iter()
        .filter(|peer| peer.name == row.name)
        .take(2)
        .count()
        > 1
    {
        format!("{} ({}){status}", row.name, row.account)
    } else {
        format!("{}{status}", row.name)
    }
}
impl View {
    fn sections_route_open(&self, cx: &App) -> bool {
        self.app_settings_open
            && matches!(
                self.app_settings_page(cx),
                AppSettingsPage::Connections | AppSettingsPage::DotAccounts
            )
            && !self.vault_busy
            && !self.adding
            && !self.room_creating
            && self.command_palette.is_none()
            && self.workbench_tool.is_none()
            && self.saved_document.is_none()
            && self.rename_dialog.is_none()
            && self.clear_account_dialog.is_none()
            && self.remove_unused_dialog.is_none()
            && self.install_account_dialog.is_none()
            && self.metadata_dialog.is_none()
            && self.dot_batch_dialog.is_none()
            && self.group_final_dialog.is_none()
            && self.room_caps_dialog.is_none()
            && self.room_rename_dialog.is_none()
            && self.memory_migration_dialog.is_none()
            && self.schedule_delete_dialog.is_none()
            && self.mcp_import_dialog.is_none()
            && self.mcp_remove_dialog.is_none()
    }

    pub(super) fn open_sections_configure(
        &mut self,
        scope: &app_settings::SettingsScopePin,
        revision: Option<Id>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sections_dialog.is_some()
            || !self.sections_route_open(cx)
            || &self.app_settings_scope_pin(cx) != scope
            || self.data.local_sections().revision() != revision
        {
            return;
        }
        self.open_sections_dialog(None, SectionScreen::List, w, cx);
    }

    pub(super) fn section_assignment_button(
        &self,
        id: Id,
        row: Option<Rc<app_settings::SettingsAccountRowPin>>,
        name: &str,
        disabled: bool,
        weak: &WeakEntity<View>,
    ) -> AnyElement {
        let sections = self.data.local_sections();
        let revision = sections.revision();
        let selected = sections.assigned_section(id);
        let choices: Vec<_> = std::iter::once((None, "Bots (default)".to_owned()))
            .chain(
                sections
                    .sections()
                    .iter()
                    .map(|s| (Some(s.id()), s.name().to_owned())),
            )
            .collect();
        let owner = weak.clone();
        Button::new(SharedString::from(format!("app-account-section-{id}")))
            .small()
            .label("Move section")
            .accessibility_label(format!("Move section for {name}"))
            .disabled(disabled || row.is_none() || self.data.is_account_archived(id))
            .dropdown_menu(move |mut menu, _, _| {
                for (section, label) in &choices {
                    let owner = owner.clone();
                    let row = row.clone();
                    let section = *section;
                    menu = menu.item(
                        PopupMenuItem::new(label.clone())
                            .checked(section == selected)
                            .disabled(section == selected)
                            .on_click(move |_, w, app| {
                                if let (Some(entity), Some(row)) = (owner.upgrade(), row.as_ref()) {
                                    entity.update(app, |v, cx| {
                                        v.open_section_assignment(row, revision, section, w, cx)
                                    });
                                }
                            }),
                    );
                }
                menu
            })
            .into_any_element()
    }

    fn open_section_assignment(
        &mut self,
        row: &Rc<app_settings::SettingsAccountRowPin>,
        revision: Option<Id>,
        destination: Option<Id>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sections_dialog.is_some()
            || !self.sections_route_open(cx)
            || !self.settings_account_row_current(row, cx)
            || self.data.local_sections().revision() != revision
        {
            return;
        }
        match SectionChangeReview::assign(&self.data, row.account_id(), destination) {
            Ok(review) => self.open_sections_dialog(
                Some(row.clone()),
                SectionScreen::Review(Box::new(review)),
                w,
                cx,
            ),
            Err(error) => {
                self.status = format!("Local section not changed: {error}");
                cx.notify();
            }
        }
    }

    fn open_sections_dialog(
        &mut self,
        row: Option<Rc<app_settings::SettingsAccountRowPin>>,
        screen: SectionScreen,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let assignment = row.is_some();
        let origin = self.current_add_origin(cx);
        let revision = self.data.local_sections().revision();
        let weak = cx.weak_entity();
        let opening = Rc::new(std::cell::Cell::new(None));
        let close_id = opening.clone();
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let Some(handle) = close_id.get() else {
                return dialog;
            };
            let body = weak.upgrade().map(|entity| {
                entity.read(app).sections_dialog_body(
                    handle,
                    window.viewport_size().height * 0.55,
                    &weak,
                    app,
                )
            });
            let footer = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    let Some(d) = v.sections_dialog.as_ref().filter(|d| d.handle == handle) else {
                        return div().into_any_element();
                    };
                    let current = v.sections_dialog_current(handle, cx);
                    let screen_id = d.screen_id;
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .child(
                            Button::new("sections-cancel")
                                .label(if matches!(d.screen, SectionScreen::List) {
                                    "Done"
                                } else {
                                    "Cancel"
                                })
                                .track_focus(&d.cancel_focus)
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    v.close_sections_dialog(handle, w, cx)
                                })),
                        )
                        .map(|row| match &d.screen {
                            SectionScreen::List => row.child(
                                Button::new("sections-new")
                                    .primary()
                                    .label("New section")
                                    .disabled(
                                        !current
                                            || v.data.local_sections().sections().len()
                                                >= MAX_LOCAL_SECTIONS,
                                    )
                                    .on_click(cx.listener(move |v, _, w, cx| {
                                        v.begin_section_editor(
                                            handle,
                                            screen_id,
                                            EditSection::Create,
                                            w,
                                            cx,
                                        )
                                    })),
                            ),
                            SectionScreen::Accounts { .. } => {
                                row.child(Button::new("sections-back").label("Back").on_click(
                                    cx.listener(move |v, _, w, cx| {
                                        v.back_sections_dialog(handle, screen_id, w, cx)
                                    }),
                                ))
                            }
                            SectionScreen::Editor { name, .. } => {
                                let expected = name.read(cx).value();
                                row.child(Button::new("sections-back").label("Back").on_click(
                                    cx.listener(move |v, _, w, cx| {
                                        v.back_sections_dialog(handle, screen_id, w, cx)
                                    }),
                                ))
                                .child(
                                    Button::new("sections-review-name")
                                        .primary()
                                        .label("Review")
                                        .disabled(!current || expected.trim().is_empty())
                                        .on_click(cx.listener(move |v, _, w, cx| {
                                            v.review_section_editor(
                                                handle, screen_id, &expected, w, cx,
                                            )
                                        })),
                                )
                            }
                            SectionScreen::Review(review) => {
                                let review_id = review.id();
                                let remove =
                                    matches!(review.summary(), SectionChangeSummary::Remove { .. });
                                row.when(!assignment, |row| {
                                    row.child(Button::new("sections-back").label("Back").on_click(
                                        cx.listener(move |v, _, w, cx| {
                                            v.back_sections_dialog(handle, screen_id, w, cx)
                                        }),
                                    ))
                                })
                                .child(
                                    Button::new("sections-confirm")
                                        .map(|b| if remove { b.danger() } else { b.primary() })
                                        .label(if remove {
                                            "Remove section"
                                        } else {
                                            "Confirm section change"
                                        })
                                        .disabled(!current || !review.current(&v.data))
                                        .on_click(cx.listener(move |v, _, w, cx| {
                                            v.confirm_section_dialog(handle, review_id, w, cx)
                                        })),
                                )
                            }
                        })
                        .into_any_element()
                })
            });
            let on_close = weak.clone();
            dialog
                .title(if assignment {
                    "Move account to section"
                } else {
                    "Configure sections"
                })
                .width(window.rem_size() * 34.)
                .overlay_closable(false)
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .footer(footer.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _, app| {
                    let _ = on_close.update(app, |v, cx| {
                        if v.sections_dialog
                            .as_ref()
                            .is_some_and(|d| d.handle == handle)
                        {
                            v.sections_dialog = None;
                            cx.notify();
                        }
                    });
                })
        });
        opening.set(Some(handle));
        self.sections_dialog = Some(SectionsDialog {
            handle,
            origin,
            revision,
            row,
            screen_id: Id::new_v4(),
            screen,
            cancel_focus: cx.focus_handle().tab_stop(true),
            error: None,
        });
        cx.notify();
    }

    fn sections_dialog_current(&self, handle: DialogId, cx: &App) -> bool {
        self.sections_route_open(cx)
            && self.sections_dialog.as_ref().is_some_and(|d| {
                d.handle == handle
                    && d.origin == self.current_add_origin(cx)
                    && d.revision == self.data.local_sections().revision()
                    && d.row.as_ref().is_none_or(|row| {
                        self.settings_account_row_pin(row.account_id(), cx).as_ref()
                            == Some(row.as_ref())
                    })
            })
    }
    fn sections_screen_current(&self, handle: DialogId, screen: Id, cx: &App) -> bool {
        self.sections_dialog_current(handle, cx)
            && self
                .sections_dialog
                .as_ref()
                .is_some_and(|d| d.screen_id == screen)
    }
    fn close_sections_dialog(&mut self, handle: DialogId, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .sections_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle)
        {
            self.sections_dialog = None;
            w.close_dialog_by_id(handle, cx);
            cx.notify();
        }
    }
    pub(super) fn close_sections_review(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(handle) = self.sections_dialog.as_ref().map(|d| d.handle) {
            self.close_sections_dialog(handle, w, cx);
        }
    }

    fn begin_section_editor(
        &mut self,
        handle: DialogId,
        screen_id: Id,
        kind: EditSection,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.sections_screen_current(handle, screen_id, cx)
            || !self
                .sections_dialog
                .as_ref()
                .is_some_and(|d| d.row.is_none() && matches!(d.screen, SectionScreen::List))
        {
            return;
        }
        let name = match kind {
            EditSection::Create
                if self.data.local_sections().sections().len() < MAX_LOCAL_SECTIONS =>
            {
                String::new()
            }
            EditSection::Rename(id) => match self.data.local_sections().section(id) {
                Some(s) => s.name().to_owned(),
                None => return,
            },
            _ => return,
        };
        let input = cx.new(|cx| InputState::new(w, cx).placeholder("Section name"));
        input.update(cx, |i, cx| i.set_value(name.as_str(), w, cx));
        cx.observe(&input,|v,observed,cx|{
            if v.sections_dialog.as_ref().is_some_and(|d|matches!(&d.screen,SectionScreen::Editor{name,..} if name.entity_id()==observed.entity_id())) {
                cx.notify();
            }
        }).detach();
        let d = self.sections_dialog.as_mut().unwrap();
        d.screen = SectionScreen::Editor {
            kind,
            name: input.clone(),
        };
        d.screen_id = Id::new_v4();
        d.error = None;
        input.read(cx).focus_handle(cx).focus(w, cx);
        cx.notify();
    }

    fn review_section_editor(
        &mut self,
        handle: DialogId,
        screen_id: Id,
        expected: &SharedString,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.sections_screen_current(handle, screen_id, cx) {
            return;
        }
        let Some(d) = self.sections_dialog.as_ref() else {
            return;
        };
        let SectionScreen::Editor { kind, name } = &d.screen else {
            return;
        };
        if name.read(cx).value() != *expected {
            return;
        }
        let review = match kind {
            EditSection::Create => SectionChangeReview::create(&self.data, expected),
            EditSection::Rename(id) => SectionChangeReview::rename(&self.data, *id, expected),
        };
        self.set_section_review(review, w, cx);
    }
    fn review_section_remove(
        &mut self,
        handle: DialogId,
        screen_id: Id,
        section: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.sections_screen_current(handle, screen_id, cx)
            || !self
                .sections_dialog
                .as_ref()
                .is_some_and(|d| d.row.is_none() && matches!(d.screen, SectionScreen::List))
        {
            return;
        }
        let review = SectionChangeReview::remove(&self.data, section);
        self.set_section_review(review, w, cx);
    }
    fn begin_section_accounts(
        &mut self,
        handle: DialogId,
        screen_id: Id,
        section: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.sections_screen_current(handle, screen_id, cx)
            || !self
                .sections_dialog
                .as_ref()
                .is_some_and(|d| d.row.is_none() && matches!(d.screen, SectionScreen::List))
        {
            return;
        }
        let Ok(rows) = self.data.local_section_account_rows(section) else {
            return;
        };
        if rows.len() < 2 {
            return;
        }
        let d = self.sections_dialog.as_mut().unwrap();
        d.screen = SectionScreen::Accounts { section, rows };
        d.screen_id = Id::new_v4();
        d.error = None;
        d.cancel_focus.focus(w, cx);
        cx.notify();
    }
    fn review_section_account_reorder(
        &mut self,
        handle: DialogId,
        screen_id: Id,
        account: Id,
        before: Option<Id>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.sections_screen_current(handle, screen_id, cx) {
            return;
        }
        let Some(d) = self.sections_dialog.as_ref() else {
            return;
        };
        let SectionScreen::Accounts { section, rows } = &d.screen else {
            return;
        };
        if !self
            .data
            .local_section_account_rows(*section)
            .is_ok_and(|current| current == *rows)
        {
            cx.notify();
            return;
        }
        let review = SectionChangeReview::reorder_account(&self.data, *section, account, before);
        self.set_section_review(review, w, cx);
    }
    fn review_section_reorder(
        &mut self,
        handle: DialogId,
        screen_id: Id,
        section: Id,
        before: Option<Id>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.sections_screen_current(handle, screen_id, cx)
            || !self
                .sections_dialog
                .as_ref()
                .is_some_and(|d| d.row.is_none() && matches!(d.screen, SectionScreen::List))
        {
            return;
        }
        let review = SectionChangeReview::reorder(&self.data, section, before);
        self.set_section_review(review, w, cx);
    }
    fn set_section_review(
        &mut self,
        review: conclave::Result<SectionChangeReview>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = self.sections_dialog.as_mut() else {
            return;
        };
        match review {
            Ok(review) => {
                d.screen = SectionScreen::Review(Box::new(review));
                d.screen_id = Id::new_v4();
                d.error = None;
                d.cancel_focus.focus(w, cx);
            }
            Err(error) => d.error = Some(format!("Section not changed: {error}")),
        }
        cx.notify();
    }
    fn back_sections_dialog(
        &mut self,
        handle: DialogId,
        screen_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.sections_screen_current(handle, screen_id, cx) {
            return;
        }
        let Some(d) = self
            .sections_dialog
            .as_mut()
            .filter(|d| d.row.is_none() && !matches!(d.screen, SectionScreen::List))
        else {
            return;
        };
        d.screen = SectionScreen::List;
        d.screen_id = Id::new_v4();
        d.error = None;
        d.cancel_focus.focus(w, cx);
        cx.notify();
    }
    fn confirm_section_dialog(
        &mut self,
        handle: DialogId,
        review_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let exact = self.sections_dialog.as_ref().is_some_and(|d| {
            d.handle == handle && matches!(&d.screen,SectionScreen::Review(r) if r.id()==review_id)
        });
        if !exact {
            return;
        }
        if !self.sections_dialog_current(handle, cx) {
            self.close_sections_dialog(handle, w, cx);
            self.status = "Section review expired; nothing changed.".into();
            cx.notify();
            return;
        }
        let d = self.sections_dialog.as_mut().unwrap();
        let SectionScreen::Review(review) = std::mem::replace(&mut d.screen, SectionScreen::List)
        else {
            return;
        };
        let assignment = d.row.is_some();
        let outcome = self
            .store
            .confirm_section_change(&mut self.data, *review, true);
        match outcome {
            Ok(()) => {
                self.status =
                    "Local sidebar section preference saved. No conversation or route changed."
                        .into();
                if assignment {
                    self.close_sections_dialog(handle, w, cx);
                } else if let Some(d) = self.sections_dialog.as_mut() {
                    d.revision = self.data.local_sections().revision();
                    d.screen_id = Id::new_v4();
                    d.error = None;
                    d.cancel_focus.focus(w, cx);
                }
            }
            Err(error) => {
                if assignment {
                    self.close_sections_dialog(handle, w, cx);
                    self.status = format!(
                        "Section change not confirmed: {error}. Verify your workspace before retrying."
                    );
                } else if let Some(d) = self.sections_dialog.as_mut() {
                    d.screen_id = Id::new_v4();
                    d.error = Some(format!(
                        "Section not confirmed: {error}. Verify your workspace before retrying."
                    ));
                }
            }
        }
        cx.notify();
    }

    fn sections_dialog_body(
        &self,
        handle: DialogId,
        height: Pixels,
        weak: &WeakEntity<View>,
        cx: &App,
    ) -> AnyElement {
        let Some(d) = self.sections_dialog.as_ref().filter(|d| d.handle == handle) else {
            return div().into_any_element();
        };
        let muted = cx.theme().muted_foreground;
        let mut body = v_flex()
            .id("sections-dialog-body")
            .gap_3()
            .min_h_0()
            .min_w_0()
            .max_h(height)
            .overflow_y_scroll()
            .test_support();
        if !self.sections_dialog_current(handle, cx) {
            return body.child(div().text_sm().child("The Settings scope or local sections changed. Close this dialog and reopen it.")).into_any_element();
        }
        body=body.child(div().text_sm().text_color(muted).child("Sections organize the local sidebar only. They do not change group chat membership, account routes, credentials or conversation history."));
        match &d.screen {
            SectionScreen::List => {
                let screen = d.screen_id;
                let sections = self.data.local_sections();
                body = body
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Bots (default)"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
                                    .child("Accounts without a named section remain here."),
                            ),
                    )
                    .when(sections.sections().is_empty(), |b| {
                        b.child(div().text_sm().child("No named sections yet."))
                    })
                    .children(
                        sections
                            .sections()
                            .iter()
                            .enumerate()
                            .map(|(position, section)| {
                                let id = section.id();
                                let count = sections.members(id).count();
                                let archived_count = sections.members(id).filter(|account| self.data.is_account_archived(*account)).count();
                                let previous = position
                                    .checked_sub(1)
                                    .and_then(|i| sections.sections().get(i))
                                    .map(|s| s.id());
                                // Moving down means inserting before the section after
                                // the next one (or at the end), not moving ownership.
                                let down_before =
                                    sections.sections().get(position + 2).map(|s| s.id());
                                let can_down = position + 1 < sections.sections().len();
                                h_flex()
                                    .id(SharedString::from(format!("section-row-{id}")))
                                    .test_support()
                                    .gap_2()
                                    .items_center()
                                    .flex_wrap()
                                    .child(
                                        v_flex()
                                            .flex_1()
                                            .min_w_0()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .truncate()
                                                    .child(section.name().to_owned()),
                                            )
                                            .child(div().text_xs().text_color(muted).child(
                                                format!(
                                                    "{count} assigned account{}",
                                                    if count == 1 { "" } else { "s" }
                                                ),
                                            ))
                                            .when(archived_count > 0, |details| details.child(div().text_xs().text_color(muted).child("Restore archived accounts before removing this section.".test_text("Restore archived accounts before removing this section.")))),
                                    )
                                    .when(sections.sections().len() > 1, |row| {
                                        row.child(
                                            h_flex()
                                                .gap_1()
                                                .items_center()
                                                .child(
                                                    Button::new(SharedString::from(format!(
                                                        "section-up-{id}"
                                                    )))
                                                    .small()
                                                    .ghost()
                                                    .icon(gpui_kit::assets::IconName::ArrowUp)
                                                    .accessibility_label(format!(
                                                        "Move section {} up",
                                                        section.name()
                                                    ))
                                                    .tooltip("Move section up")
                                                    .disabled(previous.is_none())
                                                    .on_click(app_settings::settings_click(
                                                        weak,
                                                        move |v, w, cx| {
                                                            if let Some(previous) = previous {
                                                                v.review_section_reorder(
                                                                    handle,
                                                                    screen,
                                                                    id,
                                                                    Some(previous),
                                                                    w,
                                                                    cx,
                                                                );
                                                            }
                                                        },
                                                    )),
                                                )
                                                .child(
                                                    Button::new(SharedString::from(format!(
                                                        "section-down-{id}"
                                                    )))
                                                    .small()
                                                    .ghost()
                                                    .icon(gpui_kit::assets::IconName::ArrowDown)
                                                    .accessibility_label(format!(
                                                        "Move section {} down",
                                                        section.name()
                                                    ))
                                                    .tooltip("Move section down")
                                                    .disabled(!can_down)
                                                    .on_click(app_settings::settings_click(
                                                        weak,
                                                        move |v, w, cx| {
                                                            if can_down {
                                                                v.review_section_reorder(
                                                                    handle,
                                                                    screen,
                                                                    id,
                                                                    down_before,
                                                                    w,
                                                                    cx,
                                                                );
                                                            }
                                                        },
                                                    )),
                                                ),
                                        )
                                    })
                                    .when(count > 1, |row| {
                                        row.child(
                                            Button::new(SharedString::from(format!(
                                                "section-accounts-{id}"
                                            )))
                                            .small()
                                            .ghost()
                                            .label("Order accounts")
                                            .accessibility_label(format!(
                                                "Order accounts in {}",
                                                section.name()
                                            ))
                                            .on_click(app_settings::settings_click(
                                                weak,
                                                move |v, w, cx| {
                                                    v.begin_section_accounts(
                                                        handle, screen, id, w, cx,
                                                    )
                                                },
                                            )),
                                        )
                                    })
                                    .child(
                                        Button::new(SharedString::from(format!(
                                            "section-rename-{id}"
                                        )))
                                        .small()
                                        .label("Rename")
                                        .accessibility_label(format!(
                                            "Rename section {}",
                                            section.name()
                                        ))
                                        .on_click(
                                            app_settings::settings_click(weak, move |v, w, cx| {
                                                v.begin_section_editor(
                                                    handle,
                                                    screen,
                                                    EditSection::Rename(id),
                                                    w,
                                                    cx,
                                                )
                                            }),
                                        ),
                                    )
                                    .child(
                                        Button::new(SharedString::from(format!(
                                            "section-remove-{id}"
                                        )))
                                        .small()
                                        .ghost()
                                        .label("Remove")
                                        .disabled(archived_count > 0)
                                        .accessibility_label(format!(
                                            "Remove section {}",
                                            section.name()
                                        ))
                                        .on_click(
                                            app_settings::settings_click(weak, move |v, w, cx| {
                                                v.review_section_remove(handle, screen, id, w, cx)
                                            }),
                                        ),
                                    )
                            }),
                    );
            }
            SectionScreen::Accounts { section, rows } => {
                let name = self
                    .data
                    .local_sections()
                    .section(*section)
                    .map_or("Named section", |s| s.name());
                body = body.child(div().font_weight(FontWeight::SEMIBOLD).child(format!("Order accounts in {name}")))
                    .child(div().text_xs().text_color(muted).child("This is the display order in this named section only. Pinned or group-owned accounts retain their position for when they return. Archived positions are fixed until restored."));
                let current = self
                    .data
                    .local_section_account_rows(*section)
                    .is_ok_and(|fresh| fresh == *rows);
                if !current {
                    body = body.child(
                        div()
                            .text_sm()
                            .child("The account list changed. Go back and reopen it."),
                    );
                } else {
                    let screen = d.screen_id;
                    body = body.children(rows.iter().enumerate().map(|(position, row)| {
                        let id = row.account;
                        let previous = (!row.archived)
                            .then(|| rows[..position].iter().rev().find(|r| !r.archived))
                            .flatten()
                            .map(|r| r.account);
                        let mut following = rows[position + 1..].iter().filter(|r| !r.archived);
                        let can_down = !row.archived && following.next().is_some();
                        let down_before = following.next().map(|r| r.account);
                        let label = section_account_label(row, rows);
                        let up_label = format!("Move account {label} up");
                        let down_label = format!("Move account {label} down");
                        h_flex()
                            .id(SharedString::from(format!("section-account-row-{id}")))
                            .test_support()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_sm()
                                    .child(label.clone().test_text(label)),
                            )
                            .child(
                                Button::new(SharedString::from(format!("section-account-up-{id}")))
                                    .small()
                                    .ghost()
                                    .icon(gpui_kit::assets::IconName::ArrowUp)
                                    .accessibility_label(up_label)
                                    .tooltip("Move account up")
                                    .disabled(previous.is_none())
                                    .on_click(app_settings::settings_click(
                                        weak,
                                        move |v, w, cx| {
                                            if let Some(previous) = previous {
                                                v.review_section_account_reorder(
                                                    handle,
                                                    screen,
                                                    id,
                                                    Some(previous),
                                                    w,
                                                    cx,
                                                );
                                            }
                                        },
                                    )),
                            )
                            .child(
                                Button::new(SharedString::from(format!(
                                    "section-account-down-{id}"
                                )))
                                .small()
                                .ghost()
                                .icon(gpui_kit::assets::IconName::ArrowDown)
                                .accessibility_label(down_label)
                                .tooltip("Move account down")
                                .disabled(!can_down)
                                .on_click(
                                    app_settings::settings_click(weak, move |v, w, cx| {
                                        if can_down {
                                            v.review_section_account_reorder(
                                                handle,
                                                screen,
                                                id,
                                                down_before,
                                                w,
                                                cx,
                                            );
                                        }
                                    }),
                                ),
                            )
                    }));
                }
            }
            SectionScreen::Editor { kind, name } => {
                body=body
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(match kind {EditSection::Create=>"New section",EditSection::Rename(_)=>"Rename section"}))
                    .child(v_flex().gap_1().child(div().text_sm().child("Section name"))
                        .child(Input::new(name).id("sections-name").aria_label("Section name").accessibility_id("conclave.sections.name")))
                    .child(div().text_xs().text_color(muted).child("Up to 40 characters. Names must be unique; Bots, Pinned and Group chats are reserved."));
            }
            SectionScreen::Review(review) => {
                body = body.child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Review local section change"),
                );
                match review.summary() {
                    SectionChangeSummary::Create { section } => {
                        body = body.child(
                            div()
                                .text_sm()
                                .child(format!("Create section: {}", section.name())),
                        );
                    }
                    SectionChangeSummary::Rename {
                        before,
                        after,
                        assigned,
                    } => {
                        body = body
                            .child(div().text_sm().child(format!(
                                "Rename {} to {}.",
                                before.name(),
                                after.name()
                            )))
                            .child(div().text_sm().child(format!(
                                "{assigned} assigned account(s) stay in this section."
                            )));
                    }
                    SectionChangeSummary::Remove {
                        section,
                        moved_to_default,
                    } => {
                        body=body.child(div().text_sm().child(format!("Remove section {}. {} assigned account(s) return to Bots (default). No accounts or conversations are deleted.",section.name(),moved_to_default.len())))
                            .children(moved_to_default.iter().map(|id|{
                                let label=self.data.account(*id).map_or_else(|_|"Local account".to_owned(),|a|a.name.clone());
                                v_flex().id(SharedString::from(format!("sections-moved-{id}"))).gap_1().child(div().text_sm().child(label)).child(div().text_xs().text_color(muted).child(id.to_string()))
                            }));
                    }
                    SectionChangeSummary::Reorder {
                        section,
                        before,
                        original_order,
                        successor_order,
                    } => {
                        let description = before.as_ref().map_or_else(
                            || format!("Move {} to the end of named sections.", section.name()),
                            |before| format!("Move {} before {}.", section.name(), before.name()),
                        );
                        body = body.child(
                            div()
                                .text_sm()
                                .child(description.clone().test_text(description)),
                        );
                        for (heading, order) in [
                            ("Current order", original_order),
                            ("New order", successor_order),
                        ] {
                            let order = format!(
                                "{heading}: {}",
                                order
                                    .iter()
                                    .map(|s| s.name())
                                    .collect::<Vec<_>>()
                                    .join(" → ")
                            );
                            body =
                                body.child(div().text_sm().child(order.clone().test_text(order)));
                        }
                        body = body.child(div().text_xs().text_color(muted).child("Only named section order changes. Account assignments, collapsed sections, Bots, Pinned and Group chats stay unchanged."));
                    }
                    SectionChangeSummary::ReorderAccount {
                        section,
                        moved,
                        before,
                        original_order,
                        successor_order,
                    } => {
                        let description = before.as_ref().map_or_else(
                            || {
                                format!(
                                    "Move {} to the end of active accounts in {}.",
                                    section_account_label(moved, original_order),
                                    section.name()
                                )
                            },
                            |target| {
                                format!(
                                    "Move {} before {} in {}.",
                                    section_account_label(moved, original_order),
                                    section_account_label(target, original_order),
                                    section.name()
                                )
                            },
                        );
                        body = body.child(
                            div()
                                .text_sm()
                                .child(description.clone().test_text(description)),
                        );
                        for (heading, order) in [
                            ("Current order", original_order),
                            ("New order", successor_order),
                        ] {
                            let text = format!(
                                "{heading}: {}",
                                order
                                    .iter()
                                    .map(|row| section_account_label(row, order))
                                    .collect::<Vec<_>>()
                                    .join(" → ")
                            );
                            body = body.child(div().text_sm().child(text.clone().test_text(text)));
                        }
                        body=body.child(div().text_xs().text_color(muted).child("Only account display order inside this named section changes. Pinned tiles, group ownership, routes and history stay unchanged."));
                    }
                    SectionChangeSummary::Assign {
                        account,
                        name,
                        from,
                        to,
                    } => {
                        let from = from.as_ref().map_or("Bots (default)", |s| s.name());
                        let to = to.as_ref().map_or("Bots (default)", |s| s.name());
                        body = body
                            .child(div().text_sm().child(name.clone()))
                            .child(div().text_xs().text_color(muted).child(account.to_string()))
                            .child(div().text_sm().child(format!("Move from {from} to {to}.")));
                        if self.data.require_direct_owner(*account).is_err() {
                            body=body.child(div().text_sm().text_color(muted).child("The account remains group-owned. Its direct chat stays hidden; this preference applies after leaving the group."));
                        } else if self.data.is_account_pinned(*account) {
                            body=body.child(div().text_sm().text_color(muted).child("The pinned tile remains pinned. This section applies after unpinning."));
                        }
                    }
                }
            }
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
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::{TestQueryExt, TestWindowExt};
    use std::{cell::RefCell, time::Duration};

    #[::core::prelude::v1::test]
    fn native_sections_settings_review_and_assignment() {
        std::thread::Builder::new()
            .name("native-local-sections-fixture".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise)
            .unwrap()
            .join()
            .unwrap();
    }
    #[::core::prelude::v1::test]
    fn native_named_section_reorder_exact_review_and_sidebar_order() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            std::thread::Builder::new()
                .name(format!("section-order-{width}"))
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise_reorder(width, height))
                .unwrap()
                .join()
                .unwrap();
        }
    }

    fn exercise_reorder(width: f32, height: f32) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut ids = Vec::new();
        for name in [
            "Work account",
            "Research account",
            "Personal account",
            "Default account",
            "Grouped account",
            "Pinned account",
        ] {
            let account =
                Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            ids.push(account.id);
            data.add_account(account).unwrap();
        }
        let [a, b, c, default, grouped, pinned]: [Id; 6] = ids.try_into().unwrap();
        let room = data
            .create_owned_room("Pinned group", vec![grouped], RoomMode::Manual)
            .unwrap();
        data.set_account_pinned(pinned, true).unwrap();
        data.set_room_pinned(room, false, true).unwrap();
        store.save(&data).unwrap();
        let unchanged = other_state(&data);
        let mut sections = Vec::new();
        for name in ["Work", "Research", "Personal"] {
            let review = SectionChangeReview::create(&data, name).unwrap();
            let SectionChangeSummary::Create { section } = review.summary() else {
                panic!("create review")
            };
            sections.push(section.id());
            store
                .confirm_section_change(&mut data, review, true)
                .unwrap();
        }
        let [work, research, personal]: [Id; 3] = sections.try_into().unwrap();
        for (account, section) in [
            (a, work),
            (b, research),
            (c, personal),
            (grouped, research),
            (pinned, personal),
        ] {
            let review = SectionChangeReview::assign(&data, account, Some(section)).unwrap();
            store
                .confirm_section_change(&mut data, review, true)
                .unwrap();
        }
        let revision = data.local_sections().revision();
        store
            .toggle_local_section(&mut data, research, revision, false)
            .unwrap();
        let baseline = std::fs::read(&path).unwrap();
        let cell = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = cell.clone();
        let mut cx = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        let opening = cx.update(move |app| {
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
                app,
                move |w, app| {
                    let view = app.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(view.clone());
                    view
                },
            )
        });
        cx.run_until_parked();
        let window = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        let order = |state: &Snapshot| {
            state
                .local_sections()
                .sections()
                .iter()
                .map(|s| s.id())
                .collect::<Vec<_>>()
        };
        let node = |prefix: &str, id: Id| SharedString::from(format!("{prefix}-{id}"));
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            let by = |id| w.find(node("sidebar-section", id)).bounds().origin.y;
            assert!(by(work) < by(research) && by(research) < by(personal));
            w.click("app-settings-open", app);
            crate::app_settings::click_settings_page(w, "ChatGPT Dot accounts", app);
            query(&view, "Configure sections", w, app);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window,|_,w,app|{
            w.render_frame(app);
            w.click("app-settings-configure-sections",app);
            w.render_frame(app);
            assert_eq!(w.find(node("section-up",work)).disabled(),Some(true));
            assert_eq!(w.find(node("section-down",personal)).disabled(),Some(true));
            let button=node("section-up",personal);
            assert!(w.find(button.clone()).visible());
            assert_ne!(w.find(button.clone()).disabled(),Some(true));
            assert_eq!(w.find(button.clone()).label(),Some("Move section Personal up"));
            let d=view.read(app).sections_dialog.as_ref().unwrap();
            let (handle,list_screen)=(d.handle,d.screen_id);
            w.click(button.clone(),app);
            w.render_frame(app);
            let d=view.read(app).sections_dialog.as_ref().unwrap();
            let SectionScreen::Review(review)=&d.screen else {panic!("reorder review")};
            let old_review=review.id();
            assert!(matches!(review.summary(),SectionChangeSummary::Reorder{section,before,..} if section.id()==personal && before.as_ref().map(|s|s.id())==Some(research)));
            let texts=gpui_kit::base::test_support::texts(w);
            assert!(texts.iter().any(|t|t.visible() && t.text()=="Current order: Work → Research → Personal"));
            assert!(texts.iter().any(|t|t.visible() && t.text()=="New order: Work → Personal → Research"));
            assert_eq!(order(&view.read(app).data),vec![work,research,personal]);
            assert_eq!(std::fs::read(&path).unwrap(),baseline);
            w.click("sections-back",app);
            view.update(app,|v,cx|{
                v.review_section_reorder(handle,list_screen,personal,Some(research),w,cx);
                v.confirm_section_dialog(handle,old_review,w,cx);
            });
            assert!(matches!(view.read(app).sections_dialog.as_ref().unwrap().screen,SectionScreen::List));
            assert_eq!(std::fs::read(&path).unwrap(),baseline);
            w.render_frame(app);
            w.click(button,app);
            let d=view.read(app).sections_dialog.as_ref().unwrap();
            let SectionScreen::Review(review)=&d.screen else {panic!("fresh reorder review")};
            let fresh=review.id();
            assert_ne!(fresh,old_review);
            view.update(app,|v,cx|v.confirm_section_dialog(handle,old_review,w,cx));
            assert!(matches!(&view.read(app).sections_dialog.as_ref().unwrap().screen,SectionScreen::Review(review) if review.id()==fresh));
            assert_eq!(std::fs::read(&path).unwrap(),baseline);
            w.render_frame(app);
            w.click("sections-confirm",app);
            assert_eq!(order(&view.read(app).data),vec![work,personal,research]);
        }).unwrap();
        cx.advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        cx.update_window(window,|_,w,app|{
            w.render_frame(app);
            w.click("app-settings-configure-sections",app);
            w.render_frame(app);
            let button=node("section-down",work);
            assert!(w.find(button.clone()).visible());
            assert_ne!(w.find(button.clone()).disabled(),Some(true));
            w.click(button,app);
            w.render_frame(app);
            let d=view.read(app).sections_dialog.as_ref().unwrap();
            let SectionScreen::Review(review)=&d.screen else {panic!("move down review")};
            assert!(matches!(review.summary(),SectionChangeSummary::Reorder{section,before,..} if section.id()==work && before.as_ref().map(|s|s.id())==Some(research)));
            w.click("sections-confirm",app);
            assert_eq!(order(&view.read(app).data),vec![personal,work,research]);
            assert_eq!(other_state(&view.read(app).data),unchanged);
        }).unwrap();
        cx.advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click("app-settings-back", app);
            view.update(app, |v, cx| {
                let saved = v.store.load().unwrap();
                assert_eq!(order(&saved), vec![personal, work, research]);
                assert_eq!(other_state(&saved), unchanged);
                v.data = saved;
                cx.notify();
            });
            w.render_frame(app);
            let by = |id| w.find(node("sidebar-section", id)).bounds().origin.y;
            assert!(w.find("sidebar-section-default").bounds().origin.y < by(personal));
            assert!(by(personal) < by(work) && by(work) < by(research));
            assert!(
                w.within("sidebar-section-default")
                    .find(node("account", default))
                    .visible()
            );
            assert!(
                w.within(node("sidebar-section", personal))
                    .find(node("account", c))
                    .visible()
            );
            assert!(
                w.within(node("sidebar-section", work))
                    .find(node("account", a))
                    .visible()
            );
            assert!(w.try_find(node("account", b)).is_none());
            assert!(w.try_find(node("account", grouped)).is_none());
            assert!(
                w.within("sidebar-pinned-grid")
                    .find(node("account", pinned))
                    .visible()
            );
            assert!(
                w.within("sidebar-pinned-grid")
                    .find(node("room", room))
                    .visible()
            );
            let v = view.read(app);
            assert!(
                v.data
                    .local_sections()
                    .section(research)
                    .unwrap()
                    .collapsed()
            );
            assert_eq!(
                v.data.local_sections().assigned_section(grouped),
                Some(research)
            );
            assert!(v.data.require_group_owner(room, grouped).is_ok());
            assert!(v.credentials.is_empty() && v.busy.is_empty());
        })
        .unwrap();
    }

    #[::core::prelude::v1::test]
    fn native_named_section_account_order_exact_review_and_sidebar() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            std::thread::Builder::new()
                .name(format!("section-account-order-{width}"))
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise_account_order(width, height, false))
                .unwrap()
                .join()
                .unwrap();
        }
    }

    #[::core::prelude::v1::test]
    fn native_archive_section_slot_retained_and_active_order_restored() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            std::thread::Builder::new()
                .name(format!("archived-section-order-{width}"))
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise_account_order(width, height, true))
                .unwrap()
                .join()
                .unwrap();
        }
    }

    fn exercise_account_order(width: f32, height: f32, archive_slot: bool) {
        use conclave::account_lifecycle::{LifecycleReview, LifecycleState};
        use std::collections::BTreeSet;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut ids = Vec::new();
        let names: Vec<_> = if archive_slot {
            vec![
                "Alpha",
                "Archived fixture",
                "Beta",
                "Grouped",
                "Pinned",
                "Default",
            ]
        } else {
            vec!["Alpha", "Beta", "Grouped", "Pinned", "Default"]
        };
        for name in names {
            let account =
                Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            ids.push(account.id);
            data.add_account(account).unwrap();
        }
        let archived = archive_slot.then(|| ids.remove(1));
        let [a, b, grouped, pinned, default]: [Id; 5] = ids.try_into().unwrap();
        let original_order = [Some(a), archived, Some(b), Some(grouped), Some(pinned)]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();
        let successor_order = [Some(b), archived, Some(a), Some(grouped), Some(pinned)]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();
        let room = data
            .create_owned_room("Owned group", vec![grouped], RoomMode::Manual)
            .unwrap();
        data.set_account_pinned(pinned, true).unwrap();
        store.save(&data).unwrap();
        let create = SectionChangeReview::create(&data, "Work").unwrap();
        let SectionChangeSummary::Create { section } = create.summary() else {
            panic!("create section")
        };
        let section = section.id();
        store
            .confirm_section_change(&mut data, create, true)
            .unwrap();
        for id in original_order.iter().copied() {
            let assign = SectionChangeReview::assign(&data, id, Some(section)).unwrap();
            store
                .confirm_section_change(&mut data, assign, true)
                .unwrap();
        }
        if let Some(id) = archived {
            data.append(
                id,
                Message::new(
                    Role::Assistant,
                    "Retained fixture".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
            store.save(&data).unwrap();
            let credentials = Credentials::default();
            let protected = BTreeSet::new();
            let review = LifecycleReview::prepare(
                &data,
                &credentials,
                id,
                LifecycleState::Archived,
                &protected,
            )
            .unwrap();
            let review_id = review.id();
            store
                .confirm_account_lifecycle(&mut data, &credentials, review, review_id, &protected)
                .unwrap();
        }
        let unchanged = other_state(&data);
        let baseline = std::fs::read(&path).unwrap();
        let cell = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = cell.clone();
        let mut app = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        app.update(gpui_kit::init);
        let opening = app.update(move |app| {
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
                app,
                move |w, app| {
                    let view = app.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(view.clone());
                    view
                },
            )
        });
        app.run_until_parked();
        let window = app.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        let node = |prefix: &str, id: Id| SharedString::from(format!("{prefix}-{id}"));
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            let mut by = |id| {
                w.within(node("sidebar-section", section))
                    .find(node("account", id))
                    .bounds()
                    .origin
                    .y
            };
            assert!(by(a) < by(b));
            if let Some(id) = archived {
                assert!(w.try_find(node("account", id)).is_none());
            }
            w.click("app-settings-open", cx);
            crate::app_settings::click_settings_page(w, "ChatGPT Dot accounts", cx);
            query(&view, "Configure sections", w, cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(window,|_,w,cx|{
            w.render_frame(cx);
            w.click("app-settings-configure-sections",cx);
            w.render_frame(cx);
            let entry=node("section-accounts",section);
            assert!(w.find(entry.clone()).visible());
            if archived.is_some() {
                assert_eq!(w.find(node("section-remove",section)).disabled(),Some(true));
                assert!(gpui_kit::base::test_support::texts(w).iter().any(|t|t.text()=="Restore archived accounts before removing this section." && t.visible()));
                assert_eq!(std::fs::read(&path).unwrap(),baseline);
            }
            w.click(entry.clone(),cx);
            w.render_frame(cx);
            let d=view.read(cx).sections_dialog.as_ref().unwrap();
            assert!(matches!(&d.screen,SectionScreen::Accounts{section:s,rows} if *s==section && rows.iter().map(|r|r.account).collect::<Vec<_>>()==original_order));
            let (handle,screen)=(d.handle,d.screen_id);
            assert_eq!(w.find(node("section-account-up",a)).disabled(),Some(true));
            if let Some(id)=archived {
                assert_eq!(w.find(node("section-account-up",id)).disabled(),Some(true));
                assert_eq!(w.find(node("section-account-down",id)).disabled(),Some(true));
                assert!(gpui_kit::base::test_support::texts(w).iter().any(|t|t.visible() && t.text()=="Archived fixture · Archived (retained position)"));
                view.update(cx,|v,cx|v.review_section_account_reorder(handle,screen,id,Some(a),w,cx));
                assert!(matches!(view.read(cx).sections_dialog.as_ref().unwrap().screen,SectionScreen::Accounts{..}));
                assert_eq!(std::fs::read(&path).unwrap(),baseline);
            }
            assert_eq!(w.find(node("section-account-down",pinned)).disabled(),Some(true));
            let texts=gpui_kit::base::test_support::texts(w);
            assert!(texts.iter().any(|t|t.visible()&&t.text()=="Grouped · group-owned (hidden DM)"));
            assert!(texts.iter().any(|t|t.visible()&&t.text()=="Pinned · pinned"));
            let up=node("section-account-up",b);
            assert!(w.find(up.clone()).visible());
            assert_ne!(w.find(up.clone()).disabled(),Some(true));
            assert_eq!(w.find(up.clone()).label(),Some("Move account Beta up"));
            w.click(up.clone(),cx);
            w.render_frame(cx);
            let d=view.read(cx).sections_dialog.as_ref().unwrap();
            let SectionScreen::Review(r)=&d.screen else {panic!("account order review")};
            let old=r.id();
            assert!(matches!(r.summary(),SectionChangeSummary::ReorderAccount{moved,before,..} if moved.account==b && before.as_ref().map(|r|r.account)==Some(a)));
            let texts=gpui_kit::base::test_support::texts(w);
            let before_label = if archived.is_some() {"Current order: Alpha → Archived fixture · Archived (retained position) → Beta"} else {"Current order: Alpha → Beta"};
            let after_label = if archived.is_some() {"New order: Beta → Archived fixture · Archived (retained position) → Alpha"} else {"New order: Beta → Alpha"};
            assert!(texts.iter().any(|t|t.visible() && t.text().starts_with(before_label)));
            assert!(texts.iter().any(|t|t.visible() && t.text().starts_with(after_label)));
            assert_eq!(std::fs::read(&path).unwrap(),baseline);
            w.click("sections-back",cx);
            view.update(cx,|v,cx|{
                v.review_section_account_reorder(handle,screen,b,Some(a),w,cx);
                v.confirm_section_dialog(handle,old,w,cx);
            });
            assert!(matches!(view.read(cx).sections_dialog.as_ref().unwrap().screen,SectionScreen::List));
            assert_eq!(std::fs::read(&path).unwrap(),baseline);
            w.render_frame(cx);
            w.click(entry,cx);
            w.render_frame(cx);
            w.click(up,cx);
            w.render_frame(cx);
            let d=view.read(cx).sections_dialog.as_ref().unwrap();
            let SectionScreen::Review(r)=&d.screen else {panic!("fresh order review")};
            let fresh=r.id();
            assert_ne!(fresh,old);
            view.update(cx,|v,cx|v.confirm_section_dialog(handle,old,w,cx));
            assert!(matches!(&view.read(cx).sections_dialog.as_ref().unwrap().screen,SectionScreen::Review(r) if r.id()==fresh));
            assert_eq!(std::fs::read(&path).unwrap(),baseline);
            w.render_frame(cx);
            w.click("sections-confirm",cx);
            assert_eq!(view.read(cx).data.local_section_account_order(section).unwrap(),successor_order);
            assert_eq!(other_state(&view.read(cx).data),unchanged);
        }).unwrap();
        app.advance_clock(Duration::from_secs(1));
        app.run_until_parked();
        app.update_window(window, |_, w, cx| {
            // The manager may remain in its list view after a successful commit.
            w.render_frame(cx);
            if view.read(cx).sections_dialog.is_some() {
                w.click("sections-cancel", cx);
            }
        })
        .unwrap();
        app.advance_clock(Duration::from_secs(1));
        app.run_until_parked();
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click("app-settings-back", cx);
            view.update(cx, |v, cx| {
                let saved = v.store.load().unwrap();
                assert_eq!(
                    saved.local_section_account_order(section).unwrap(),
                    successor_order
                );
                assert_eq!(other_state(&saved), unchanged);
                v.data = saved;
                cx.notify();
            });
            w.render_frame(cx);
            let mut by = |id| {
                w.within(node("sidebar-section", section))
                    .find(node("account", id))
                    .bounds()
                    .origin
                    .y
            };
            assert!(by(b) < by(a));
            assert!(
                w.within("sidebar-section-default")
                    .find(node("account", default))
                    .visible()
            );
            assert!(w.try_find(node("account", grouped)).is_none());
            assert!(
                w.within("sidebar-pinned-grid")
                    .find(node("account", pinned))
                    .visible()
            );
            let v = view.read(cx);
            assert!(v.data.require_group_owner(room, grouped).is_ok());
            assert!(v.credentials.is_empty() && v.busy.is_empty());
            if let Some(id) = archived {
                assert!(w.try_find(node("account", id)).is_none());
                // Explicit local lifecycle Store transition: no provider,
                // credentials, selection, or section assignment is changed.
                view.update(cx, |v, cx| {
                    let protected = BTreeSet::new();
                    let review = LifecycleReview::prepare(
                        &v.data,
                        &v.credentials,
                        id,
                        LifecycleState::Active,
                        &protected,
                    )
                    .unwrap();
                    let review_id = review.id();
                    v.store
                        .confirm_account_lifecycle(
                            &mut v.data,
                            &v.credentials,
                            review,
                            review_id,
                            &protected,
                        )
                        .unwrap();
                    assert_eq!(
                        v.data.local_section_account_order(section).unwrap(),
                        successor_order
                    );
                    assert!(!v.data.is_account_archived(id));
                    cx.notify();
                });
                w.render_frame(cx);
                let mut by = |id| {
                    w.within(node("sidebar-section", section))
                        .find(node("account", id))
                        .bounds()
                        .origin
                        .y
                };
                assert!(by(b) < by(id) && by(id) < by(a));
            }
        })
        .unwrap();
    }

    fn other_state(state: &Snapshot) -> serde_json::Value {
        let mut value = serde_json::to_value(state).unwrap();
        value.as_object_mut().unwrap().remove("local_sections");
        value
    }
    fn query(view: &Entity<View>, text: &str, w: &mut Window, app: &mut App) {
        let state = view.read(app).app_settings_state.clone();
        state.update(app, |s, cx| s.set_query(text, w, cx));
    }
    fn choose_section(w: &mut Window, app: &mut App, id: Id, name: &str) {
        w.render_frame(app);
        w.click(SharedString::from(format!("app-account-section-{id}")), app);
        w.render_frame(app);
        let item = w
            .find_all_by_label(name)
            .into_iter()
            .find(|item| item.role() == Some(gpui_kit::Role::MenuItem))
            .expect("exact native section menu item");
        assert!(item.visible());
        assert_ne!(item.disabled(), Some(true));
        w.within("popup-menu")
            .click(item.path().last().unwrap().clone(), app);
        w.render_frame(app);
    }
    fn exercise() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut ids = vec![];
        for name in ["Direct fixture", "Grouped fixture", "Pinned fixture"] {
            let a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            ids.push(a.id);
            data.add_account(a).unwrap();
        }
        let (direct, grouped, pinned) = (ids[0], ids[1], ids[2]);
        let room = data
            .create_owned_room("Fixture group", vec![grouped], RoomMode::Manual)
            .unwrap();
        data.set_account_pinned(pinned, true).unwrap();
        data.append(
            direct,
            Message::new(
                Role::Assistant,
                "Retained local message".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
        store.save(&data).unwrap();
        let baseline = std::fs::read(&path).unwrap();
        let unchanged = other_state(&data);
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
            query(&view, "Configure sections", w, app);
        })
        .unwrap();
        cx.run_until_parked();
        let (handle, old_screen) = cx
            .update_window(window, |_, w, app| {
                w.render_frame(app);
                w.click("app-settings-configure-sections", app);
                let d = view.read(app).sections_dialog.as_ref().unwrap();
                (d.handle, d.screen_id)
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click("sections-new", app);
            w.render_frame(app);
            assert_eq!(w.find("sections-name").label(), Some("Section name"));
            w.click("sections-name", app);
            w.input("Discarded", app);
            w.render_frame(app);
            w.click("sections-review-name", app);
            w.render_frame(app);
            let d = view.read(app).sections_dialog.as_ref().unwrap();
            let SectionScreen::Review(review) = &d.screen else {
                panic!("cancel must follow the actual Create review, not an editor");
            };
            assert!(matches!(review.summary(), SectionChangeSummary::Create { section } if section.name()=="Discarded"));
            assert!(view.read(app).data.local_sections().sections().is_empty());
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
            w.click("sections-back", app);
            view.update(app, |v, cx| {
                v.begin_section_editor(handle, old_screen, EditSection::Create, w, cx)
            });
            assert!(matches!(
                view.read(app).sections_dialog.as_ref().unwrap().screen,
                SectionScreen::List
            ));
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
        })
        .unwrap();
        cx.run_until_parked();
        let section = cx
            .update_window(window, |_, w, app| {
                w.render_frame(app);
                w.click("sections-new", app);
                w.render_frame(app);
                w.click("sections-name", app);
                w.input("Research", app);
                w.render_frame(app);
                w.click("sections-review-name", app);
                w.render_frame(app);
                assert!(view.read(app).data.local_sections().sections().is_empty());
                w.click("sections-confirm", app);
                let v = view.read(app);
                assert_eq!(v.data.local_sections().sections().len(), 1);
                assert_eq!(other_state(&v.data), unchanged);
                v.data.local_sections().sections()[0].id()
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click(SharedString::from(format!("section-rename-{section}")), app);
            w.render_frame(app);
            w.click("sections-name", app);
            w.press("ctrl-a", app);
            w.input("Work", app);
            w.render_frame(app);
            w.click("sections-review-name", app);
            w.render_frame(app);
            w.click("sections-confirm", app);
            assert_eq!(
                view.read(app)
                    .data
                    .local_sections()
                    .section(section)
                    .unwrap()
                    .name(),
                "Work"
            );
            w.click("sections-cancel", app);
        })
        .unwrap();
        cx.advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        for (id, label) in [(direct, "Direct fixture"), (grouped, "Grouped fixture")] {
            cx.update_window(window, |_, w, app| query(&view, label, w, app))
                .unwrap();
            cx.run_until_parked();
            cx.update_window(window,|_,w,app|{
                choose_section(w,app,id,"Work");
                let d=view.read(app).sections_dialog.as_ref().unwrap();
                let SectionScreen::Review(review)=&d.screen else{panic!("expected assignment review");};
                assert!(matches!(review.summary(),SectionChangeSummary::Assign{account,..} if *account==id));
                assert!(view.read(app).data.local_sections().assigned_section(id).is_none());
                w.click("sections-confirm",app);
                assert_eq!(view.read(app).data.local_sections().assigned_section(id),Some(section));
            }).unwrap();
            cx.advance_clock(Duration::from_secs(1));
            cx.run_until_parked();
        }
        cx.update_window(window, |_, w, app| {
            query(&view, "Direct fixture", w, app);
        })
        .unwrap();
        cx.run_until_parked();
        // Distinguish stale *revision* from changed Settings scope. Create
        // and remove an unrelated local section via the exact core review
        // while the same account row and query remain selected. A callback
        // retained from the old menu must not move the account.
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                let pin = Rc::new(v.settings_account_row_pin(direct, cx).unwrap());
                let revision = v.data.local_sections().revision();
                let create = SectionChangeReview::create(&v.data, "Revision probe").unwrap();
                let probe = match create.summary() {
                    SectionChangeSummary::Create { section } => section.id(),
                    _ => panic!("expected Create"),
                };
                v.store
                    .confirm_section_change(&mut v.data, create, true)
                    .unwrap();
                assert!(v.settings_account_row_pin(direct, cx).as_ref() == Some(pin.as_ref()));
                assert_ne!(v.data.local_sections().revision(), revision);
                let before = std::fs::read(v.store.path()).unwrap();
                v.open_section_assignment(&pin, revision, None, w, cx);
                assert!(v.sections_dialog.is_none());
                assert_eq!(
                    v.data.local_sections().assigned_section(direct),
                    Some(section)
                );
                assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
                let remove = SectionChangeReview::remove(&v.data, probe).unwrap();
                v.store
                    .confirm_section_change(&mut v.data, remove, true)
                    .unwrap();
                cx.notify();
            });
        })
        .unwrap();
        cx.run_until_parked();
        let old_pin = cx.update(|app| {
            let v = view.read(app);
            (
                Rc::new(v.settings_account_row_pin(direct, app).unwrap()),
                v.data.local_sections().revision(),
            )
        });
        cx.update_window(window, |_, w, app| {
            query(&view, "Configure sections", w, app)
        })
        .unwrap();
        cx.run_until_parked();
        let old_review=cx.update_window(window,|_,w,app|{
            w.render_frame(app);w.click("app-settings-configure-sections",app);
            w.render_frame(app);w.click(SharedString::from(format!("section-remove-{section}")),app);
            let d=view.read(app).sections_dialog.as_ref().unwrap();
            let SectionScreen::Review(review)=&d.screen else{panic!("expected remove review");};
            assert!(matches!(review.summary(),SectionChangeSummary::Remove{moved_to_default,..} if moved_to_default.len()==2));
            (d.handle,review.id())
        }).unwrap();
        let before_cancel = std::fs::read(&path).unwrap();
        // Canonical native settings query change closes this review. A
        // retained modal/menu callback cannot act on a later scope.
        cx.update_window(window, |_, w, app| query(&view, "Direct fixture", w, app))
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            assert!(view.read(app).sections_dialog.is_none());
            view.update(app, |v, cx| {
                v.confirm_section_dialog(old_review.0, old_review.1, w, cx);
                v.open_section_assignment(&old_pin.0, old_pin.1, None, w, cx);
            });
            assert!(view.read(app).sections_dialog.is_none());
            assert_eq!(std::fs::read(&path).unwrap(), before_cancel);
            query(&view, "Configure sections", w, app);
        })
        .unwrap();
        cx.advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click("app-settings-configure-sections", app);
            w.render_frame(app);
            w.click(SharedString::from(format!("section-remove-{section}")), app);
            w.render_frame(app);
            w.click("sections-confirm", app);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|app| {
            let v = view.read(app);
            assert!(v.data.local_sections().sections().is_empty());
            assert!(v.data.local_sections().assigned_section(direct).is_none());
            assert!(v.data.local_sections().assigned_section(grouped).is_none());
            assert_eq!(
                v.data.room_owner(grouped).unwrap(),
                conclave::room_ownership::RoomOwner::Group(room)
            );
            assert!(v.data.is_account_pinned(pinned));
            assert_eq!(other_state(&v.data), unchanged);
            assert!(v.credentials.is_empty() && v.busy.is_empty());
        });
    }
}

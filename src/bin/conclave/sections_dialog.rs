//! Native local-only sidebar section manager and account assignment review.
//! Section preferences do not change any Account, room owner or credential.
use super::*;
use conclave::local_sections::{MAX_LOCAL_SECTIONS, SectionChangeReview, SectionChangeSummary};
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
            .disabled(disabled || row.is_none())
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
                    .children(sections.sections().iter().map(|section| {
                        let id = section.id();
                        let count = sections.members(id).count();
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
                                    .child(div().text_xs().text_color(muted).child(format!(
                                        "{count} assigned account{}",
                                        if count == 1 { "" } else { "s" }
                                    ))),
                            )
                            .child(
                                Button::new(SharedString::from(format!("section-rename-{id}")))
                                    .small()
                                    .label("Rename")
                                    .accessibility_label(format!(
                                        "Rename section {}",
                                        section.name()
                                    ))
                                    .on_click(app_settings::settings_click(
                                        weak,
                                        move |v, w, cx| {
                                            v.begin_section_editor(
                                                handle,
                                                screen,
                                                EditSection::Rename(id),
                                                w,
                                                cx,
                                            )
                                        },
                                    )),
                            )
                            .child(
                                Button::new(SharedString::from(format!("section-remove-{id}")))
                                    .small()
                                    .ghost()
                                    .label("Remove")
                                    .accessibility_label(format!(
                                        "Remove section {}",
                                        section.name()
                                    ))
                                    .on_click(app_settings::settings_click(
                                        weak,
                                        move |v, w, cx| {
                                            v.review_section_remove(handle, screen, id, w, cx)
                                        },
                                    )),
                            )
                    }));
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

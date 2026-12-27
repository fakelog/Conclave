//! Local, explicit literal and reviewed-variable slash suggestions. BotArk's parseSlashQuery
//! (MIT, src/shared/promptTemplates.ts) defines the token boundary.
//! We never read context, expand variables implicitly, send or queue here.
use super::*;
use gpui_kit::component::ActiveTheme as _;
use std::{ops::Range, sync::OnceLock};

#[derive(Clone, PartialEq, Eq)]
struct SlashQuery {
    query: String,
    range: Range<usize>,
}
fn slash_query(text: &str, cursor: usize) -> Option<SlashQuery> {
    static PREFIX: OnceLock<regex::Regex> = OnceLock::new();
    static SUFFIX: OnceLock<regex::Regex> = OnceLock::new();
    if cursor == 0 || text.len() > conclave::model::MAX_TEXT || !text.is_char_boundary(cursor) {
        return None;
    }
    let prefix = PREFIX.get_or_init(|| {
        regex::Regex::new(r"(?:\A|\s)/([\p{L}\p{M}\p{N}_-]*)\z").expect("constant slash regex")
    });
    let suffix = SUFFIX.get_or_init(|| {
        regex::Regex::new(r"\A[\p{L}\p{M}\p{N}_-]*\z").expect("constant suffix regex")
    });
    let query = prefix.captures(&text[..cursor])?.get(1)?.as_str();
    let tail = text[cursor..]
        .split(char::is_whitespace)
        .next()
        .unwrap_or("");
    if query.len() > 512 || tail.len() > 512 || !suffix.is_match(tail) {
        return None;
    }
    Some(SlashQuery {
        query: query.into(),
        range: cursor - query.len() - 1..cursor + tail.len(),
    })
}

#[derive(Clone, PartialEq, Eq)]
enum SlashRoute {
    Direct(Box<Account>, Option<Id>),
    Group {
        room: Id,
        name: String,
        mode: RoomMode,
        caps: conclave::RelayCaps,
        members: Vec<(Account, conclave::MemberEpoch, Option<Id>)>,
        selected: BTreeSet<Id>,
    },
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct SlashPin {
    route: SlashRoute,
    draft: String,
    cursor: usize,
    query: SlashQuery,
}

impl SlashPin {
    pub(super) fn target_label(&self) -> String {
        match &self.route {
            SlashRoute::Direct(account, _) => format!("Direct · {}", account.name),
            SlashRoute::Group { name, .. } => format!("Group · {name}"),
        }
    }
    pub(super) fn replace_expanded(
        &self,
        expanded: prompt_variables::Expanded,
    ) -> conclave::Result<prompt_variables::Expanded> {
        let len = self
            .draft
            .len()
            .checked_sub(self.query.range.len())
            .and_then(|len| len.checked_add(expanded.text.len()))
            .ok_or(Error::Limit)?;
        if len > conclave::model::MAX_TEXT || !expanded.text.is_char_boundary(expanded.cursor) {
            return Err(Error::Limit);
        }
        let cursor = self.query.range.start + expanded.cursor;
        let mut text = self.draft.clone();
        text.replace_range(self.query.range.clone(), &expanded.text);
        Ok(prompt_variables::Expanded { text, cursor })
    }
}
impl View {
    fn slash_route(&self, cx: &App, reviewing: bool) -> Option<SlashRoute> {
        if self.group_management
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || (!reviewing && self.workbench_tool.is_some())
            || self.command_palette.is_some()
            || self.rename_dialog.is_some()
            || self.install_account_dialog.is_some()
            || self.clear_account_dialog.is_some()
            || self.memory_migration_dialog.is_some()
            || self.metadata_dialog.is_some()
            || self.group_final_dialog.is_some()
            || self.room_caps_dialog.is_some()
            || self.room_rename_dialog.is_some()
            || self.saved_document.is_some()
            || self.dot_pane == DotPane::Native
            || self.reply_intent_pending()
            || self.attachment_draft_pending(cx)
            || self.native.has_draft(cx)
            || (!reviewing && self.prompt_fill.is_some())
            || self.restored_draft_stale()
            || self.vault_busy
        {
            return None;
        }
        match self.selection {
            Selection::Account(id) => {
                let account = self
                    .data
                    .active_account(id, conclave::active_route::RouteUse::Direct)
                    .ok()?
                    .account();
                (account.provider == Provider::Dot).then(|| {
                    SlashRoute::Direct(Box::new(account.clone()), self.credentials.generation(id))
                })
            }
            Selection::Room(id) => {
                let room = self.data.rooms.iter().find(|room| room.id == id)?;
                let roster = GroupRecipients::capture(&self.data, id).ok()?;
                let mut members = Vec::with_capacity(room.members.len());
                for member in &room.members {
                    let (account, epoch) = roster.roster.get(member)?;
                    members.push((
                        account.clone(),
                        *epoch,
                        self.credentials.generation(*member),
                    ));
                }
                let selected = self
                    .group_recipients
                    .as_ref()
                    .filter(|selection| selection.matches(&self.data, id))
                    .map(|selection| selection.selected.clone())
                    .unwrap_or_default();
                Some(SlashRoute::Group {
                    room: id,
                    name: room.name.clone(),
                    mode: room.mode,
                    caps: room.caps,
                    members,
                    selected,
                })
            }
            _ => None,
        }
    }
    pub(super) fn composer_slash_pin(&self, cx: &App) -> Option<SlashPin> {
        self.capture_slash_pin(cx, false)
    }
    fn capture_slash_pin(&self, cx: &App, reviewing: bool) -> Option<SlashPin> {
        let input = self.composer.read(cx);
        if input.is_composing() {
            return None;
        }
        let selections = input.selections();
        let [(selection, false)] = selections.as_slice() else {
            return None;
        };
        if !selection.is_empty() {
            return None;
        }
        let cursor = selection.start;
        let draft = input.value().to_string();
        let query = slash_query(&draft, cursor)?;
        let route = self.slash_route(cx, reviewing)?;
        Some(SlashPin {
            route,
            draft,
            cursor,
            query,
        })
    }

    /// Reacquire the exact original unmodified slash draft while its pinned
    /// prompt-library modal is active. No other modal may grant insertion.
    pub(super) fn slash_fill_matches(
        &self,
        pin: &SlashPin,
        dialog: gpui_kit::component::dialog::DialogId,
        cx: &App,
    ) -> bool {
        self.workbench_tool == Some((dialog, self.selection, WorkbenchPage::Prompts))
            && self.prompt_tool_scope_ok(cx)
            && self.capture_slash_pin(cx, true).as_ref() == Some(pin)
    }

    fn visible_slash_pin(&self, cx: &App) -> Option<SlashPin> {
        self.composer_slash_pin(cx)
            .filter(|pin| self.slash_dismissed.as_ref() != Some(pin))
    }

    pub(super) fn has_slash_suggestions(&self, cx: &App) -> bool {
        self.visible_slash_pin(cx).is_some()
    }

    pub(super) fn has_matching_slash_suggestions(&self, cx: &App) -> bool {
        self.visible_slash_pin(cx)
            .and_then(|pin| self.data.prompts.search(&pin.query.query).ok())
            .is_some_and(|items| !items.is_empty())
    }

    pub(super) fn dismiss_slash_suggestions(&mut self, cx: &mut Context<Self>) {
        self.slash_dismissed = self.composer_slash_pin(cx);
        cx.notify();
    }

    pub(super) fn select_slash_template(
        &mut self,
        pin: &SlashPin,
        expected: &conclave::prompts::PromptTemplate,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::WindowExt as _;
        let result = (|| -> conclave::Result<bool> {
            if w.has_active_dialog(cx)
                || w.has_active_sheet(cx)
                || self.visible_slash_pin(cx).as_ref() != Some(pin)
                || self.data.prompts.get(expected.id)? != expected
            {
                return Err(Error::Conflict);
            }
            let parsed = prompt_variables::Template::parse(&expected.draft.body)?;
            if parsed.needs_review {
                self.open_workbench_tool(WorkbenchPage::Prompts, w, cx);
                let Some((dialog, _, WorkbenchPage::Prompts)) = self.workbench_tool else {
                    return Err(Error::Conflict);
                };
                if !self.slash_fill_matches(pin, dialog, cx) {
                    self.close_workbench_tool(w, cx);
                    return Err(Error::Conflict);
                }
                self.begin_prompt_fill(
                    PromptFillTarget::Slash(Box::new(pin.clone())),
                    dialog,
                    expected.clone(),
                    parsed,
                    w,
                    cx,
                );
                return Ok(false);
            }
            let expanded = pin.replace_expanded(prompt_variables::Expanded {
                text: expected.draft.body.clone(),
                cursor: expected.draft.body.len(),
            })?;
            let output = expanded.text;
            let caret = expanded.cursor;
            let mut next = self.data.clone();
            next.prompts.record_reviewed_selection(expected)?;
            self.store.save(&next)?;
            self.data = next;
            self.composer.update(cx, |input, cx| {
                input.set_value(output, w, cx);
                input.set_selections(vec![(caret..caret, false)], cx);
                input.focus(w, cx);
            });
            self.slash_dismissed = self.composer_slash_pin(cx);
            Ok(true)
        })();
        self.status = match result {
            Ok(true) => "Literal prompt inserted at the slash token. Review before sending.".into(),
            Ok(false) => {
                "Fill explicit values and review the complete resulting draft. Nothing inserted."
                    .into()
            }
            Err(e) => format!("Prompt not inserted: {e}. Select a fresh suggestion."),
        };
        cx.notify();
    }

    pub(super) fn composer_slash_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pin = Arc::new(self.visible_slash_pin(cx)?);
        let items = self.data.prompts.search(&pin.query.query).ok()?;
        let count = items.len();
        let (border, background, muted) = (
            cx.theme().border,
            cx.theme().background,
            cx.theme().muted_foreground,
        );
        let mut panel = v_flex()
            .id("composer-slash-suggestions")
            .gap_1()
            .p_2()
            .border_1()
            .border_color(border)
            .rounded_md()
            .bg(background)
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .text_color(muted)
                            .child(if count > 50 {
                                format!("Local prompt templates · first 50 of {count} matches")
                            } else {
                                format!("Local prompt templates · {count} matches")
                            }),
                    )
                    .child(
                        Button::new("composer-slash-dismiss")
                            .small()
                            .ghost()
                            .label("Dismiss")
                            .on_click(
                                cx.listener(|this, _, _, cx| this.dismiss_slash_suggestions(cx)),
                            ),
                    )
                    .child(
                        Button::new("composer-slash-library")
                            .small()
                            .ghost()
                            .label("Library")
                            .on_click(cx.listener(|this, _, w, cx| {
                                this.dismiss_slash_suggestions(cx);
                                this.open_workbench_tool(WorkbenchPage::Prompts, w, cx)
                            })),
                    ),
            );
        if count == 0 {
            panel = panel.child(
                div()
                    .text_xs()
                    .child("No matching local templates. Your text is unchanged."),
            );
        } else {
            panel = panel.child(
                div()
                    .id("composer-slash-list")
                    .max_h(px(132.))
                    .overflow_y_scroll()
                    .child(
                        v_flex()
                            .gap_1()
                            .children(items.into_iter().take(50).map(|t| {
                                let expected = t.clone();
                                let parsed = prompt_variables::Template::parse(&t.draft.body);
                                let valid = parsed.is_ok();
                                let needs_review = parsed.is_ok_and(|parsed| parsed.needs_review);
                                let pin = pin.clone();
                                let label = match &t.draft.trigger {
                                    Some(trigger) => format!("{}  /{}", t.draft.title, trigger),
                                    None => t.draft.title.clone(),
                                };
                                let title = if needs_review {
                                    format!("{label} · fill / review")
                                } else {
                                    label
                                };
                                Button::new(SharedString::from(format!("composer-slash-{}", t.id)))
                                    .small()
                                    .ghost()
                                    .label(title)
                                    .disabled(!valid)
                                    .tooltip(if !valid {
                                        "Template cannot be parsed safely"
                                    } else if needs_review {
                                        "Review the complete local draft with manually typed values"
                                    } else {
                                        "Replace only the slash token in the current draft"
                                    })
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        this.select_slash_template(&pin, &expected, w, cx)
                                    }))
                            })),
                    ),
            );
        }
        Some(panel.test_support().into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn unicode_exact_slash_token_boundaries_and_suffix() {
        let text = "прежде /ревью afterwards";
        let cursor = "прежде /ре".len();
        let q = slash_query(text, cursor).unwrap();
        assert_eq!(q.query, "ре");
        assert_eq!(&text[q.range], "/ревью");
        assert_eq!(
            slash_query("prefix / after", "prefix /".len())
                .unwrap()
                .query,
            ""
        );
        for invalid in [
            "https://host",
            "src/foo",
            "./foo",
            "x/review",
            "/usr/bin",
            "/a.b",
            "/a?",
        ] {
            assert!(slash_query(invalid, invalid.len()).is_none(), "{invalid}");
        }
        assert!(slash_query("好 /提示", 1).is_none());
        assert!(slash_query("prefix /word!", "prefix /wo".len()).is_none());
    }
}

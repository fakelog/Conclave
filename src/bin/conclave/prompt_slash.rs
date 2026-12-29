//! Local, explicit literal and reviewed-variable slash suggestions. BotArk's parseSlashQuery
//! (MIT, src/shared/promptTemplates.ts) defines the token boundary.
//! We never read context, expand variables implicitly, send or queue here.
use super::*;
use gpui_kit::component::{ActiveTheme as _, Selectable as _, WindowExt as _};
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

const MAX_VISIBLE_SLASH: usize = 50;

/// Exact current rendered list, including the disabled rows and existing
/// Library action. The keyboard cursor is local and never persisted.
#[derive(PartialEq, Eq)]
pub(super) struct SlashSuggestions {
    pin: SlashPin,
    items: Vec<conclave::prompts::PromptTemplate>,
    count: usize,
    selectable: Vec<usize>,
    kinds: Vec<SlashKind>,
    navigation: Id,
    settings: Id,
    draft_revision: Id,
    lifecycle: Vec<(Id, Option<Id>)>,
    pane: DotPane,
    page: WorkbenchPage,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum SlashKind {
    Invalid,
    Literal,
    Review,
}
#[derive(Default)]
pub(super) struct SlashKeyboard {
    scope: Option<Arc<SlashSuggestions>>,
    index: usize,
    scroll: ScrollHandle,
}
impl SlashKeyboard {
    pub(super) fn paint_scope(&self) -> Option<Arc<SlashSuggestions>> {
        self.scope
            .as_ref()
            .filter(|s| !s.selectable.is_empty())
            .cloned()
    }
    pub(super) fn reset(&mut self) {
        if self.scope.is_some() {
            *self = Self::default();
        }
    }
    fn sync(&mut self, fresh: Option<SlashSuggestions>) {
        if self.scope.as_deref() != fresh.as_ref() {
            *self = Self {
                scope: fresh.map(Arc::new),
                ..Self::default()
            };
        }
    }
}
#[derive(Clone, Copy)]
pub(super) enum SlashKey {
    Previous,
    Next,
    Insert,
    Dismiss,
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

    fn slash_lifecycle(&self, pin: &SlashPin) -> Option<Vec<(Id, Option<Id>)>> {
        let ids: Vec<_> = match &pin.route {
            SlashRoute::Direct(account, _) => vec![account.id],
            SlashRoute::Group { members, .. } => members.iter().map(|(a, _, _)| a.id).collect(),
        };
        ids.into_iter()
            .map(|id| Some((id, self.data.account_lifecycle_revision(id).ok()?)))
            .collect()
    }
    fn slash_suggestions(&self, cx: &App) -> Option<SlashSuggestions> {
        // The group @ completion has priority in both the visible panel and
        // action capture. The two token grammars are distinct; if a stale
        // menu overlaps, fail closed rather than choose either candidate.
        if self.mention_keyboard.paint_scope().is_some() || self.has_mention_suggestions(cx) {
            return None;
        }
        let pin = self.visible_slash_pin(cx)?;
        let lifecycle = self.slash_lifecycle(&pin)?;
        let results = self.data.prompts.search(&pin.query.query).ok()?;
        let count = results.len();
        let items: Vec<_> = results
            .into_iter()
            .take(MAX_VISIBLE_SLASH)
            .cloned()
            .collect();
        let kinds: Vec<_> = items
            .iter()
            .map(|t| match prompt_variables::Template::parse(&t.draft.body) {
                Ok(parsed) if parsed.needs_review => SlashKind::Review,
                Ok(_) => SlashKind::Literal,
                Err(_) => SlashKind::Invalid,
            })
            .collect();
        let selectable = kinds
            .iter()
            .enumerate()
            .filter_map(|(i, kind)| (*kind != SlashKind::Invalid).then_some(i))
            .collect();
        Some(SlashSuggestions {
            pin,
            items,
            count,
            selectable,
            kinds,
            lifecycle,
            navigation: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
            draft_revision: self.dot_starter_draft_revision,
            pane: self.dot_pane,
            page: self.workbench_page,
        })
    }
    pub(super) fn reconcile_slash_keyboard(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let fresh = if w.has_active_dialog(cx) || w.has_active_sheet(cx) || w.has_active_prompt() {
            None
        } else {
            self.slash_suggestions(cx)
        };
        self.slash_keyboard.sync(fresh);
    }
    pub(super) fn invalidate_slash_keyboard_on_input(&mut self, cx: &App) {
        if self
            .slash_keyboard
            .scope
            .as_ref()
            .is_some_and(|scope| self.visible_slash_pin(cx).as_ref() != Some(&scope.pin))
        {
            self.slash_keyboard.reset();
        }
    }
    fn slash_keyboard_current(&self, painted: &Arc<SlashSuggestions>, cx: &App) -> bool {
        self.slash_keyboard
            .scope
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, painted))
            && self.mention_keyboard.paint_scope().is_none()
            && !self.has_mention_suggestions(cx)
            && self.profile_switch_route_generation == painted.navigation
            && self.app_settings_scope_generation == painted.settings
            && self.dot_starter_draft_revision == painted.draft_revision
            && self.dot_pane == painted.pane
            && self.workbench_page == painted.page
            && self.visible_slash_pin(cx).as_ref() == Some(&painted.pin)
            && self.slash_lifecycle(&painted.pin).as_ref() == Some(&painted.lifecycle)
            && self
                .data
                .prompts
                .search(&painted.pin.query.query)
                .is_ok_and(|items| {
                    items.len() == painted.count
                        && items
                            .into_iter()
                            .take(MAX_VISIBLE_SLASH)
                            .eq(painted.items.iter())
                })
    }
    /// Suppress only the existing Direct secondary Enter queue shortcut
    /// for the exact *current* matching slash token. This negative guard does
    /// not choose a template or require a fresh paint: the stock input emits
    /// PressEnter asynchronously, and a later changed draft is not evidence
    /// that the original key was meant to queue ordinary text.
    pub(super) fn suppress_slash_secondary(
        &self,
        action: &gpui_kit::component::input::Enter,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // The stock key binding has already resolved exact secondary Enter.
        // Window's modifier snapshot is updated by separate platform events,
        // so it is not reliable evidence for this typed action.
        action.secondary
            && !action.shift
            && matches!(self.selection, Selection::Account(_))
            && !w.default_prevented()
            && !w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
            && !w.has_active_prompt()
            && self.composer.read(cx).focus_handle(cx).is_focused(w)
            && self.has_matching_slash_suggestions(cx)
    }
    /// Capture the stock plain Input actions, before its normal edit handler.
    /// No matching rows, modified/IME keys, or other focus retain ordinary
    /// input behavior. Explicit selection calls the same existing review.
    pub(super) fn keyboard_slash(
        &mut self,
        painted: &Arc<SlashSuggestions>,
        key: SlashKey,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if w.default_prevented()
            || w.modifiers().modified()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || w.has_active_prompt()
            || !self.composer.read(cx).focus_handle(cx).is_focused(w)
            || !self.slash_keyboard_current(painted, cx)
            || painted.selectable.is_empty()
        {
            return false;
        }
        let len = painted.selectable.len() + 1; // explicit existing Library, last
        let index = self.slash_keyboard.index;
        if index >= len {
            return false;
        }
        match key {
            SlashKey::Previous | SlashKey::Next => {
                let next = match key {
                    SlashKey::Previous => (index + len - 1) % len,
                    SlashKey::Next => (index + 1) % len,
                    _ => unreachable!(),
                };
                self.slash_keyboard.index = next;
                if let Some(&row) = painted.selectable.get(next) {
                    self.slash_keyboard.scroll.scroll_to_item(row);
                }
                cx.notify();
            }
            SlashKey::Insert => {
                if let Some(&row) = painted.selectable.get(index) {
                    self.select_slash_template(&painted.pin, &painted.items[row], w, cx);
                } else {
                    self.dismiss_slash_suggestions(cx);
                    self.open_workbench_tool(WorkbenchPage::Prompts, w, cx);
                }
                self.slash_keyboard.reset();
            }
            SlashKey::Dismiss => {
                self.dismiss_slash_suggestions(cx);
                self.slash_keyboard.reset();
            }
        }
        true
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
        self.slash_keyboard.reset();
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
        let scope = self.slash_keyboard.scope.clone()?;
        let count = scope.count;
        let selected = self.slash_keyboard.index;
        let selected_row = scope.selectable.get(selected).copied();
        let library_selected = !scope.selectable.is_empty() && selected == scope.selectable.len();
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
                            .selected(library_selected)
                            .aria_selected(library_selected)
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
                v_flex()
                    .id("composer-slash-list")
                    .max_h(px(132.))
                    .overflow_y_scroll()
                    .track_scroll(&self.slash_keyboard.scroll)
                    .gap_1()
                    .children(scope.items.iter().enumerate().map(|(index, t)| {
                        let kind = scope.kinds[index];
                        let valid = kind != SlashKind::Invalid;
                        let needs_review = kind == SlashKind::Review;
                        let scope = scope.clone();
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
                            .selected(selected_row == Some(index))
                            .aria_selected(selected_row == Some(index))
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
                                this.select_slash_template(&scope.pin, &scope.items[index], w, cx)
                            }))
                    }))
                    .test_support(),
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

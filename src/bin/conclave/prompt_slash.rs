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
    fn sync(&mut self, fresh: Option<Arc<SlashSuggestions>>) {
        let unchanged = match (&self.scope, &fresh) {
            (None, None) => true,
            (Some(previous), Some(current)) => Arc::ptr_eq(previous, current),
            _ => false,
        };
        if !unchanged {
            *self = Self {
                scope: fresh,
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
    fn slash_suggestions(&self, cx: &App) -> Option<Arc<SlashSuggestions>> {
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
        // Reacquire every exact route/draft field and current search result
        // before reusing the existing owned slate. An unchanged Arrow-key
        // repaint need not clone or parse up to 50 complete template bodies.
        // Classification is a pure function of the identical full bodies;
        // action-time validation and review still run afresh.
        if let Some(current) = self.slash_keyboard.scope.as_ref().filter(|scope| {
            scope.pin == pin
                && scope.lifecycle == lifecycle
                && scope.navigation == self.profile_switch_route_generation
                && scope.settings == self.app_settings_scope_generation
                && scope.draft_revision == self.dot_starter_draft_revision
                && scope.pane == self.dot_pane
                && scope.page == self.workbench_page
                && scope.count == count
                && results
                    .iter()
                    .copied()
                    .take(MAX_VISIBLE_SLASH)
                    .eq(scope.items.iter())
        }) {
            return Some(current.clone());
        }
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
        Some(Arc::new(SlashSuggestions {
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
        }))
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

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod keyboard_tests {
    use super::*;
    use conclave::prompts::PromptDraft;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn native_slash_keyboard_exact_literal_review_and_stock_passthrough() {
        std::thread::Builder::new()
            .name("slash-keyboard-fixture".into())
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
    // Actual native key events, without TestWindowExt::press's forced
    // render-before/render-after. GPUI may itself draw a dirty window.
    fn raw_key(w: &mut Window, cx: &mut App, key: &str) {
        let keystroke = Keystroke::parse_with_os(key, cx.platform_info().os).unwrap();
        w.dispatch_event(
            PlatformInput::KeyDown(KeyDownEvent {
                keystroke: keystroke.clone(),
                is_held: false,
                prefer_character_input: false,
            }),
            cx,
        );
        w.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
    }
    fn raw_character(w: &mut Window, cx: &mut App, text: &str) -> Keystroke {
        let mut keystroke = Keystroke::parse_with_os(text, cx.platform_info().os).unwrap();
        keystroke.key_char = Some(text.into());
        w.dispatch_keystroke(keystroke.clone(), cx);
        // Release after the subsequent chords; a separate KeyUp dispatch can
        // redraw the dirty window before the stale-paint observation.
        keystroke
    }
    fn exercise(width: f32, height: f32) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut ids = Vec::new();
        for name in ["Direct", "Alpha", "Beta"] {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("fixture-profile-{name}"));
            a.remote_room = Some(format!("fixture-room-{name}"));
            ids.push(a.id);
            data.add_account(a).unwrap();
        }
        let direct = ids[0];
        let group = data
            .create_owned_room("Keyboard fixture", vec![ids[1], ids[2]], RoomMode::Manual)
            .unwrap();
        let literal = data
            .prompts
            .create(
                PromptDraft::new(
                    "Review",
                    "Check exact inputs",
                    None,
                    None,
                    Some("review".into()),
                )
                .unwrap(),
                1,
            )
            .unwrap();
        let invalid_body = (0..21)
            .map(|n| format!("{{{{value{n}}}}}"))
            .collect::<Vec<_>>()
            .join(" ");
        let invalid = data
            .prompts
            .create(
                PromptDraft::new(
                    "Review invalid",
                    &invalid_body,
                    None,
                    None,
                    Some("review-invalid".into()),
                )
                .unwrap(),
                1,
            )
            .unwrap();
        let variable = data
            .prompts
            .create(
                PromptDraft::new(
                    "Review variables",
                    "Review {{clipboard}} / {{date}} {{cursor}} done",
                    None,
                    None,
                    Some("review-fill".into()),
                )
                .unwrap(),
                1,
            )
            .unwrap();
        let mut scroll_ids = Vec::new();
        for i in 0..8 {
            scroll_ids.push(
                data.prompts
                    .create(
                        PromptDraft::new(
                            &format!("Scroll {i:02}"),
                            "Local scroll fixture text",
                            None,
                            None,
                            Some(format!("scroll-{i:02}")),
                        )
                        .unwrap(),
                        1,
                    )
                    .unwrap(),
            );
        }
        store.save(&data).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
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
                    let v = cx.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        app.run_until_parked();
        let handle = app.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        let row = |id| SharedString::from(format!("composer-slash-{id}"));
        let set = |text: &str, caret: usize, w: &mut Window, cx: &mut App| {
            view.update(cx, |v, cx| {
                v.composer.update(cx, |input, cx| {
                    input.set_value(text, w, cx);
                    input.set_selections(vec![(caret..caret, false)], cx);
                    input.focus(w, cx);
                });
                cx.notify();
            });
        };
        let check_clean = |v: &View, round: usize, mark: &str| {
            let r = v.data.rooms.iter().find(|r| r.id == group).unwrap();
            assert!(
                v.data.dot_unsent.is_empty()
                    && v.data.messages(direct).is_empty()
                    && v.busy.is_empty()
                    && r.messages.is_empty()
                    && r.queue.is_empty()
                    && r.active.is_none(),
                "unexpected dispatch at {mark}, round {round}, {width}×{height}: unsent={} direct_rows={} busy={:?} group_rows={} group_queue={} group_active={} status={}",
                v.data.dot_unsent.items().len(),
                v.data.messages(direct).len(),
                v.busy.keys().collect::<Vec<_>>(),
                r.messages.len(),
                r.queue.len(),
                r.active.is_some(),
                v.status
            );
        };
        let original = "Прежде /review afterward";
        let caret = "Прежде /re".len();
        for (round, selection) in [Selection::Account(direct), Selection::Room(group)]
            .into_iter()
            .enumerate()
        {
            app.update_window(handle, |_, w, cx| {
                view.update(cx, |v, cx| {
                    v.composer
                        .update(cx, |input, cx| input.set_value("", w, cx));
                    v.navigate(selection, w, cx);
                    v.set_group_watch(None); // no real provider or credentials
                    v.inspector = false;
                    cx.notify();
                });
                set(original, caret, w, cx);
                w.render_frame(cx);
            })
            .unwrap();
            app.run_until_parked();
            let baseline = std::fs::read(&path).unwrap();
            if round == 0 {
                // Existing composer-local capture must already be installed
                // on the empty/nonmatching frame. The next three actual key
                // events run in a single update with no render between them.
                app.update_window(handle, |_, w, cx| {
                    set("Prefix ", "Prefix ".len(), w, cx);
                    w.render_frame(cx);
                    assert!(view.read(cx).slash_keyboard.paint_scope().is_none());
                    let typed = raw_character(w, cx, "/");
                    let v = view.read(cx);
                    assert!(v.has_matching_slash_suggestions(cx));
                    assert!(
                        v.slash_keyboard
                            .paint_scope()
                            .as_ref()
                            .is_none_or(|p| !v.slash_keyboard_current(p, cx))
                    );
                    raw_key(w, cx, "ctrl-enter");
                    raw_key(w, cx, "shift-enter");
                    w.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke: typed }), cx);
                })
                .unwrap();
                app.run_until_parked();
                app.update_window(handle, |_, w, cx| {
                    check_clean(view.read(cx), round, "new match before any paint");
                    assert_eq!(std::fs::read(&path).unwrap(), baseline);
                    assert_eq!(
                        view.read(cx).composer.read(cx).value().as_ref(),
                        "Prefix /\n"
                    );
                    set("/review", 7, w, cx);
                    w.render_frame(cx);
                    let old = view.read(cx).slash_keyboard.paint_scope().unwrap();
                    // Matching A to matching B, without a new paint. A
                    // negative guard may not rely on the stale A menu.
                    let typed = raw_character(w, cx, "-");
                    let v = view.read(cx);
                    assert!(v.has_matching_slash_suggestions(cx));
                    assert!(!v.slash_keyboard_current(&old, cx));
                    raw_key(w, cx, "ctrl-enter");
                    raw_key(w, cx, "shift-enter");
                    w.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke: typed }), cx);
                })
                .unwrap();
                app.run_until_parked();
                app.update_window(handle, |_, w, cx| {
                    check_clean(view.read(cx), round, "matching A to B before paint");
                    assert_eq!(std::fs::read(&path).unwrap(), baseline);
                    assert_eq!(
                        view.read(cx).composer.read(cx).value().as_ref(),
                        "/review-\n"
                    );
                    set(original, caret, w, cx);
                    w.render_frame(cx);
                })
                .unwrap();
                app.run_until_parked();
            }
            let stale = app
                .update_window(handle, |_, w, cx| {
                    w.render_frame(cx);
                    assert!(w.find("composer-slash-suggestions").visible());
                    assert!(w.try_find("composer-mention-suggestions").is_none());
                    assert_eq!(w.find(row(literal)).selected(), Some(true));
                    assert_eq!(w.find(row(invalid)).disabled(), Some(true));
                    assert!(
                        view.read(cx)
                            .composer
                            .read(cx)
                            .focus_handle(cx)
                            .is_focused(w)
                    );
                    let stale = view.read(cx).slash_keyboard.paint_scope().unwrap();
                    // Wrap to the explicit existing Library action and back;
                    // disabled template cannot receive the selection.
                    w.press("up", cx);
                    w.render_frame(cx);
                    assert_eq!(w.find("composer-slash-library").selected(), Some(true));
                    w.press("down", cx);
                    w.render_frame(cx);
                    assert_eq!(w.find(row(literal)).selected(), Some(true));
                    w.press("down", cx);
                    w.render_frame(cx);
                    assert_eq!(w.find(row(variable)).selected(), Some(true));
                    let frame = w.render_to_image().unwrap();
                    assert!(frame.pixels().any(|p| p.0 != frame.get_pixel(0, 0).0));
                    check_clean(view.read(cx), round, "arrow selection");
                    assert_eq!(view.read(cx).composer.read(cx).value().as_ref(), original);
                    assert_eq!(
                        view.read(cx).composer.read(cx).selections(),
                        vec![(caret..caret, false)]
                    );
                    assert_eq!(std::fs::read(&path).unwrap(), baseline);
                    // Plain Enter invokes the existing variable review, never
                    // inserts unreviewed content or invokes the queue/send.
                    w.press("enter", cx);
                    stale
                })
                .unwrap();
            app.run_until_parked();
            app.update_window(handle, |_, w, cx| {
                w.render_frame(cx);
                let v = view.read(cx);
                assert!(v.prompt_fill.is_some());
                check_clean(v, round, "variable review");
                assert!(w.find("prompt-variable-form").visible());
                assert!(w.try_find("prompt-variable-confirm").is_none());
                assert_eq!(v.composer.read(cx).value().as_ref(), original);
                assert!(
                    v.prompt_fill
                        .as_ref()
                        .unwrap()
                        .fields
                        .iter()
                        .all(|(_, f)| f.read(cx).value().is_empty())
                );
                assert_eq!(std::fs::read(&path).unwrap(), baseline);
                w.click("prompt-variable-cancel", cx);
            })
            .unwrap();
            app.run_until_parked();
            app.advance_clock(std::time::Duration::from_secs(1));
            app.run_until_parked();
            if round == 0 {
                let aba = "Before /rev after";
                let position = "Before /rev".len();
                let prior = app
                    .update_window(handle, |_, w, cx| {
                        set(aba, position, w, cx);
                        w.render_frame(cx);
                        let prior = view.read(cx).slash_keyboard.paint_scope().unwrap();
                        // Actual user edit+undo-equivalent in one dispatch turn.
                        w.input("x", cx);
                        w.press("backspace", cx);
                        prior
                    })
                    .unwrap();
                app.run_until_parked();
                app.update_window(handle, |_, w, cx| {
                    w.render_frame(cx);
                    view.update(cx, |v, cx| {
                        assert_eq!(v.composer.read(cx).value().as_ref(), aba);
                        assert!(!v.keyboard_slash(&prior, SlashKey::Insert, w, cx));
                        let current = v.slash_keyboard.paint_scope().unwrap();
                        v.shortcut_focus.focus(w, cx);
                        assert!(!v.keyboard_slash(&current, SlashKey::Insert, w, cx));
                        v.composer.update(cx, |input, cx| {
                            input.focus(w, cx);
                            input.set_selections(
                                vec![(0..0, false), (position..position, false)],
                                cx,
                            );
                        });
                        assert!(v.composer_slash_pin(cx).is_none());
                        assert!(!v.keyboard_slash(&current, SlashKey::Insert, w, cx));
                        v.composer.update(cx, |input, cx| {
                            input.set_selections(vec![(position..position, false)], cx);
                            input.replace_and_mark_text_in_range(None, "あ", Some(0..1), w, cx);
                        });
                        assert!(v.composer.read(cx).is_composing());
                        assert!(v.composer_slash_pin(cx).is_none());
                        assert!(!v.keyboard_slash(&current, SlashKey::Insert, w, cx));
                        v.composer.update(cx, |input, cx| input.unmark_text(w, cx));
                        cx.notify();
                    });
                    set("Another /rev", 12, w, cx);
                    w.render_frame(cx);
                    w.press("up", cx);
                    w.render_frame(cx);
                    assert_eq!(w.find("composer-slash-library").selected(), Some(true));
                    w.press("enter", cx);
                })
                .unwrap();
                app.run_until_parked();
                app.update_window(handle, |_, w, cx| {
                    w.render_frame(cx);
                    assert!(
                        view.read(cx)
                            .workbench_tool
                            .is_some_and(|(_, _, page)| page == WorkbenchPage::Prompts)
                    );
                    assert!(view.read(cx).prompt_fill.is_none());
                    assert_eq!(std::fs::read(&path).unwrap(), baseline);
                    view.update(cx, |v, cx| v.close_workbench_tool(w, cx));
                })
                .unwrap();
                app.run_until_parked();
                app.advance_clock(std::time::Duration::from_secs(1));
                app.run_until_parked();
            }
            // Reopen a different literal slash query, verify old painted
            // scope/changed caret and stock modified input cannot insert.
            let draft = "До /rev afterward";
            let new_caret = "До /rev".len();
            app.update_window(handle, |_, w, cx| {
                set(draft, new_caret, w, cx);
                w.render_frame(cx);
                view.update(cx, |v, cx| {
                    assert!(v.prompt_fill.is_none() && v.workbench_tool.is_none());
                    assert!(!v.keyboard_slash(&stale, SlashKey::Insert, w, cx));
                    let pin = v.slash_keyboard.paint_scope().unwrap();
                    v.composer.update(cx, |input, cx| {
                        input.set_selections(vec![(0..0, false)], cx)
                    });
                    assert!(!v.keyboard_slash(&pin, SlashKey::Insert, w, cx));
                    v.composer.update(cx, |input, cx| {
                        input.set_selections(vec![(new_caret..new_caret, false)], cx)
                    });
                    cx.notify();
                });
                w.render_frame(cx);
                assert_eq!(std::fs::read(&path).unwrap(), baseline);
                if round == 0 {
                    w.press("ctrl-enter", cx);
                    w.render_frame(cx);
                    assert_eq!(view.read(cx).composer.read(cx).value().as_ref(), draft);
                    check_clean(view.read(cx), round, "immediate ctrl-enter");
                }
                w.press("shift-enter", cx);
                w.render_frame(cx);
                assert!(view.read(cx).composer.read(cx).value().contains('\n'));
                assert_eq!(std::fs::read(&path).unwrap(), baseline);
            })
            .unwrap();
            app.run_until_parked();
            app.update_window(handle, |_, w, cx| {
                check_clean(
                    view.read(cx),
                    round,
                    "after parked modified actions / before Tab",
                );
                assert_eq!(std::fs::read(&path).unwrap(), baseline);
                set(draft, new_caret, w, cx);
                w.render_frame(cx);
                assert_eq!(w.find(row(literal)).selected(), Some(true));
                // Real Tab accepts the selected literal through the exact
                // existing usage-save path, not a send or an indentation.
                w.press("tab", cx);
                w.render_frame(cx);
                let v = view.read(cx);
                assert_eq!(
                    v.composer.read(cx).value().as_ref(),
                    "До Check exact inputs afterward"
                );
                assert_eq!(
                    v.composer.read(cx).selections(),
                    vec![(
                        "До Check exact inputs".len().."До Check exact inputs".len(),
                        false
                    )]
                );
                assert_eq!(
                    v.data.prompts.get(literal).unwrap().usage_count,
                    (round + 1) as u64
                );
                assert_eq!(v.data.prompts.get(variable).unwrap().usage_count, 0);
                check_clean(v, round, "after explicit literal Tab");
                assert_eq!(v.store.load().unwrap().prompts, v.data.prompts);
            })
            .unwrap();
            app.run_until_parked();
            let used = std::fs::read(&path).unwrap();
            app.update_window(handle, |_, w, cx| {
                set("/review-invalid", "/review-invalid".len(), w, cx);
                w.render_frame(cx);
                assert_eq!(w.find(row(invalid)).disabled(), Some(true));
                assert!(view.read(cx).slash_keyboard.paint_scope().is_none());
                assert!(view.read(cx).has_matching_slash_suggestions(cx));
                if round == 0 {
                    w.press("ctrl-enter", cx);
                    w.press("shift-enter", cx);
                } else {
                    w.press("enter", cx);
                }
                w.render_frame(cx);
                assert!(view.read(cx).composer.read(cx).value().contains('\n'));
                set(
                    "Prefix /no-local-match",
                    "Prefix /no-local-match".len(),
                    w,
                    cx,
                );
                w.render_frame(cx);
                assert!(w.find("composer-slash-suggestions").visible());
                assert!(view.read(cx).slash_keyboard.paint_scope().is_none());
                let empty = view.read(cx).slash_keyboard.scope.as_ref().unwrap().clone();
                w.render_frame(cx);
                assert!(Arc::ptr_eq(
                    &empty,
                    view.read(cx).slash_keyboard.scope.as_ref().unwrap(),
                ));
                assert!(view.read(cx).slash_keyboard.paint_scope().is_none());
                w.press("enter", cx);
                w.render_frame(cx);
                assert!(view.read(cx).composer.read(cx).value().contains('\n'));
                assert_eq!(std::fs::read(&path).unwrap(), used);
                set("/rev", 4, w, cx);
                w.render_frame(cx);
                w.press("escape", cx);
                w.render_frame(cx);
                assert!(w.try_find("composer-slash-suggestions").is_none());
                assert_eq!(view.read(cx).composer.read(cx).value().as_ref(), "/rev");
                if round == 0 {
                    set("/scroll", 7, w, cx);
                    w.render_frame(cx);
                    assert_eq!(w.find(row(scroll_ids[0])).selected(), Some(true));
                    let unchanged = view.read(cx).slash_keyboard.paint_scope().unwrap();
                    w.press("up", cx);
                    w.render_frame(cx);
                    assert!(Arc::ptr_eq(
                        &unchanged,
                        &view.read(cx).slash_keyboard.paint_scope().unwrap(),
                    ));
                    assert_eq!(w.find("composer-slash-library").selected(), Some(true));
                    w.press("up", cx);
                    w.render_frame(cx);
                    let last = w.find(row(*scroll_ids.last().unwrap()));
                    let list = w.find("composer-slash-list").bounds();
                    assert_eq!(last.selected(), Some(true));
                    assert!(
                        last.bounds().top() >= list.top()
                            && last.bounds().bottom() <= list.bottom()
                    );
                    assert!(view.read(cx).slash_keyboard.scroll.offset().y < px(0.));
                    w.press("down", cx);
                    w.render_frame(cx);
                    w.press("down", cx);
                    w.render_frame(cx);
                    assert_eq!(w.find(row(scroll_ids[0])).selected(), Some(true));
                    assert_eq!(view.read(cx).slash_keyboard.scroll.offset().y, px(0.));
                    assert!(Arc::ptr_eq(
                        &unchanged,
                        &view.read(cx).slash_keyboard.paint_scope().unwrap(),
                    ));
                    // The current query/draft is unchanged. Body and usage
                    // metadata equality are nevertheless required for reuse.
                    // These are in-memory fixture changes, not user writes.
                    let original_prompts = view.read(cx).data.prompts.clone();
                    view.update(cx, |v, cx| {
                        let mut changed = v.data.prompts.get(scroll_ids[0]).unwrap().draft.clone();
                        changed.body = invalid_body.clone();
                        v.data.prompts.update(scroll_ids[0], changed, 2).unwrap();
                        cx.notify();
                    });
                    w.render_frame(cx);
                    let changed = view.read(cx).slash_keyboard.paint_scope().unwrap();
                    assert!(!Arc::ptr_eq(&unchanged, &changed));
                    assert_eq!(w.find(row(scroll_ids[0])).disabled(), Some(true));
                    assert_eq!(w.find(row(scroll_ids[1])).selected(), Some(true));
                    view.update(cx, |v, cx| {
                        assert!(!v.keyboard_slash(&unchanged, SlashKey::Insert, w, cx));
                        v.data.prompts = original_prompts.clone();
                        cx.notify();
                    });
                    w.render_frame(cx);
                    let restored = view.read(cx).slash_keyboard.paint_scope().unwrap();
                    assert!(!Arc::ptr_eq(&unchanged, &restored));
                    assert!(!Arc::ptr_eq(&changed, &restored));
                    assert_ne!(w.find(row(scroll_ids[0])).disabled(), Some(true));
                    assert_eq!(w.find(row(scroll_ids[0])).selected(), Some(true));

                    view.update(cx, |v, cx| {
                        let exact = v.data.prompts.get(scroll_ids[0]).unwrap().clone();
                        v.data.prompts.record_reviewed_selection(&exact).unwrap();
                        cx.notify();
                    });
                    w.render_frame(cx);
                    let usage = view.read(cx).slash_keyboard.paint_scope().unwrap();
                    assert!(!Arc::ptr_eq(&restored, &usage));
                    assert_eq!(
                        restored.items.iter().map(|t| t.id).collect::<Vec<_>>(),
                        usage.items.iter().map(|t| t.id).collect::<Vec<_>>(),
                    );
                    view.update(cx, |v, cx| {
                        assert!(!v.keyboard_slash(&restored, SlashKey::Insert, w, cx));
                        v.data.prompts = original_prompts.clone();
                        cx.notify();
                    });
                    w.render_frame(cx);
                    let before_count = view.read(cx).slash_keyboard.paint_scope().unwrap();
                    view.update(cx, |v, cx| {
                        v.data
                            .prompts
                            .create(
                                PromptDraft::new(
                                    "Scroll extra",
                                    "Local additional fixture",
                                    None,
                                    None,
                                    Some("scroll-extra".into()),
                                )
                                .unwrap(),
                                2,
                            )
                            .unwrap();
                        cx.notify();
                    });
                    w.render_frame(cx);
                    let after_count = view.read(cx).slash_keyboard.paint_scope().unwrap();
                    assert!(!Arc::ptr_eq(&before_count, &after_count));
                    assert_eq!(after_count.count, before_count.count + 1);
                    view.update(cx, |v, cx| {
                        assert!(!v.keyboard_slash(&before_count, SlashKey::Insert, w, cx));
                        v.data.prompts = original_prompts;
                        cx.notify();
                    });
                    w.render_frame(cx);
                    assert!(!Arc::ptr_eq(
                        &before_count,
                        &view.read(cx).slash_keyboard.paint_scope().unwrap(),
                    ));
                    assert_eq!(std::fs::read(&path).unwrap(), used);
                    w.press("escape", cx);
                    w.render_frame(cx);
                    assert!(w.try_find("composer-slash-suggestions").is_none());
                }
                if round == 1 {
                    set("@Be", 3, w, cx);
                    w.render_frame(cx);
                    assert!(w.find("composer-mention-suggestions").visible());
                    assert!(w.try_find("composer-slash-suggestions").is_none());
                    w.press("enter", cx);
                    w.render_frame(cx);
                    assert_eq!(view.read(cx).composer.read(cx).value().as_ref(), "@Beta ");
                }
                assert_eq!(std::fs::read(&path).unwrap(), used);
            })
            .unwrap();
            app.run_until_parked();
            app.update_window(handle, |_, _, cx| {
                check_clean(
                    view.read(cx),
                    round,
                    "after parked disabled-match / no-match / Escape",
                );
                assert_eq!(std::fs::read(&path).unwrap(), used);
            })
            .unwrap();
        }
        // Separate deliberate ordinary Ctrl+Enter with NO matching slash
        // candidate. Local queue behavior must remain available and exact.
        let unmatched = "/no-local-match";
        app.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.composer
                    .update(cx, |input, cx| input.set_value("", w, cx));
                v.navigate(Selection::Account(direct), w, cx);
                cx.notify();
            });
            set(unmatched, unmatched.len(), w, cx);
            w.render_frame(cx);
            assert!(w.find("composer-slash-suggestions").visible());
            assert!(!view.read(cx).has_matching_slash_suggestions(cx));
            w.press("ctrl-enter", cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, _, cx| {
            let v = view.read(cx);
            let items = v.data.dot_unsent.items();
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].target().id, direct);
            assert_eq!(items[0].text(), unmatched);
            assert_eq!(v.store.load().unwrap().dot_unsent.items(), items);
            assert!(
                v.data.messages(direct).is_empty()
                    && v.busy.is_empty()
                    && v.composer.read(cx).value().is_empty()
            );
        })
        .unwrap();
    }
}

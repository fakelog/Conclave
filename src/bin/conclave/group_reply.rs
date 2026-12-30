//! Exact group-transcript reply actions. No relay, implicit final classification
//! or full-transcript fallback; share only by an explicit local clipboard/file.
use super::*;
use conclave::artifact_gallery::{self as gallery, FinalExportReview, GroupReplyPin, Key};
use gpui_kit::component::{ActiveTheme, WindowExt as _, dialog::DialogId};

/// One exact, session-only presentation of a reviewed group forward.
/// A second preparation always receives a new identity, even if its text
/// and recipient are identical. No review identity is sent or persisted.
pub(super) struct GroupForwardReview {
    id: Id,
    draft: conclave::room_forward::ForwardDraft,
    author_generation: Option<Id>,
    target_generation: Option<Id>,
    route_generation: Id,
    settings_generation: Id,
}
impl GroupForwardReview {
    fn new(draft: conclave::room_forward::ForwardDraft, view: &View) -> Self {
        Self {
            id: Id::new_v4(),
            author_generation: view.credentials.generation(draft.author().id),
            target_generation: view.credentials.generation(draft.target().id),
            route_generation: view.profile_switch_route_generation,
            settings_generation: view.app_settings_scope_generation,
            draft,
        }
    }
    pub(super) fn current_scope(&self, view: &View) -> bool {
        view.group_reply_route_ok(self.draft.room())
            && self.route_generation == view.profile_switch_route_generation
            && self.settings_generation == view.app_settings_scope_generation
            && self.author_generation == view.credentials.generation(self.draft.author().id)
            && self.target_generation == view.credentials.generation(self.draft.target().id)
    }
    pub(super) fn id(&self) -> Id {
        self.id
    }
    pub(super) fn draft(&self) -> &conclave::room_forward::ForwardDraft {
        &self.draft
    }
    pub(super) fn matches(&self, room: Id, review: Id) -> bool {
        self.id == review && self.draft.room() == room
    }
    pub(super) fn into_draft(self) -> conclave::room_forward::ForwardDraft {
        self.draft
    }
}

/// An observed mention is only a cue to review a manual handoff.
#[derive(Clone)]
pub(super) struct MentionHandoffPin {
    source: GroupReplyPin,
    target: Account,
    epoch: conclave::MemberEpoch,
    generation: Option<Id>,
}
impl MentionHandoffPin {
    fn resolve(
        &self,
        data: &Snapshot,
        credentials: &Credentials,
    ) -> conclave::Result<conclave::room_forward::ForwardDraft> {
        let group = self.source.group();
        let author = self
            .source
            .current_dot_author(data)
            .ok_or(Error::Conflict)?;
        let row = self.source.resolve(data).ok_or(Error::Conflict)?;
        let room = data
            .rooms
            .iter()
            .find(|r| r.id == group)
            .ok_or(Error::Conflict)?;
        if author == self.target.id
            || data
                .active_account_for(&self.target, conclave::active_route::RouteUse::Group(group))
                .is_err()
            || room.member_epoch(self.target.id).ok() != Some(self.epoch)
            || credentials.generation(self.target.id) != self.generation
            || !conclave::group_address::group_mentioned_targets(data, group, &row.text)?
                .contains(&self.target.id)
        {
            return Err(Error::Conflict);
        }
        conclave::room_forward::ForwardDraft::prepare(data, group, row.id, self.target.id)
    }
}
pub(super) fn presented_handoffs(
    data: &Snapshot,
    credentials: &Credentials,
    source: &GroupReplyPin,
    row: &Message,
) -> Vec<MentionHandoffPin> {
    if row.id != source.message()
        || row.role != Role::Assistant
        || row.delivery != Delivery::Accepted
        || row.final_deliverable
        || !source.has_current_dot_projection(data)
    {
        return Vec::new();
    }
    let group = source.group();
    let Some(author) = row.member else {
        return Vec::new();
    };
    let Some(room) = data.rooms.iter().find(|r| r.id == group) else {
        return Vec::new();
    };
    let Some(stamp) = room.projection_provenance.get(&row.id) else {
        return Vec::new();
    };
    if stamp.member != author
        || row.remote_id.as_deref() != Some(stamp.remote_id.as_str())
        || data.dot_group_message_deleted_at(group, row.id).is_some()
        || data
            .dot_message_deleted_at(author, &stamp.remote_id)
            .is_some()
    {
        return Vec::new();
    }
    let Ok(targets) = conclave::group_address::group_mentioned_targets(data, group, &row.text)
    else {
        return Vec::new();
    };
    targets
        .into_iter()
        .filter(|target| *target != author)
        .filter_map(|target| {
            let active = data
                .active_account(target, conclave::active_route::RouteUse::Group(group))
                .ok()?;
            let account = active.account();
            if account.provider != Provider::Dot
                || account.remote_profile.is_none()
                || account.remote_room.is_none()
            {
                return None;
            }
            Some(MentionHandoffPin {
                source: source.clone(),
                target: account.clone(),
                epoch: room.member_epoch(target).ok()?,
                generation: credentials.generation(target),
            })
        })
        .collect()
}

/// One exact painted opening for either manual Forward or a mentioned cue.
/// Replacing an existing review is deliberate only when that exact previous
/// review was presented at paint time. No new review is inferred from IDs.
#[derive(Clone)]
enum ForwardOpenKind {
    Manual,
    Mention(Box<MentionHandoffPin>),
}
#[derive(Clone)]
pub(super) struct ForwardOpenPin {
    source: GroupReplyPin,
    author: Account,
    author_epoch: conclave::MemberEpoch,
    author_generation: Option<Id>,
    target: Account,
    target_epoch: conclave::MemberEpoch,
    target_generation: Option<Id>,
    route_generation: Id,
    settings_generation: Id,
    prior_review: Option<Id>,
    // Distinguish an empty review before opening from an empty review after
    // explicit discard. A pre-open callback cannot reopen a discarded review.
    open_generation: Id,
    kind: ForwardOpenKind,
}
impl ForwardOpenPin {
    fn capture(
        view: &View,
        source: &GroupReplyPin,
        row: &Message,
        target: Id,
        kind: ForwardOpenKind,
    ) -> Option<Self> {
        let group = source.group();
        if !view.group_reply_route_ok(group) || row.id != source.message() {
            return None;
        }
        let author = row.member?;
        if author == target {
            return None;
        }
        let room = view.data.rooms.iter().find(|room| room.id == group)?;
        let account = |id| {
            view.data
                .active_account(id, conclave::active_route::RouteUse::Group(group))
                .ok()
                .map(|active| active.account().clone())
        };
        Some(Self {
            source: source.clone(),
            author: account(author)?,
            author_epoch: room.member_epoch(author).ok()?,
            author_generation: view.credentials.generation(author),
            target: account(target)?,
            target_epoch: room.member_epoch(target).ok()?,
            target_generation: view.credentials.generation(target),
            route_generation: view.profile_switch_route_generation,
            settings_generation: view.app_settings_scope_generation,
            prior_review: view.group_forward.as_ref().map(GroupForwardReview::id),
            open_generation: view.group_forward_open_generation,
            kind,
        })
    }
    fn resolve(&self, view: &View) -> conclave::Result<conclave::room_forward::ForwardDraft> {
        let group = self.source.group();
        if self.route_generation != view.profile_switch_route_generation
            || self.settings_generation != view.app_settings_scope_generation
            || self.open_generation != view.group_forward_open_generation
            || self.prior_review != view.group_forward.as_ref().map(GroupForwardReview::id)
            || !view.group_reply_route_ok(group)
        {
            return Err(Error::Conflict);
        }
        let row = self.source.resolve(&view.data).ok_or(Error::Conflict)?;
        let room = view
            .data
            .rooms
            .iter()
            .find(|room| room.id == group)
            .ok_or(Error::Conflict)?;
        if row.member != Some(self.author.id)
            || self.author.id == self.target.id
            || [&self.author, &self.target].into_iter().any(|a| {
                view.data
                    .active_account_for(a, conclave::active_route::RouteUse::Group(group))
                    .is_err()
            })
            || room.member_epoch(self.author.id).ok() != Some(self.author_epoch)
            || room.member_epoch(self.target.id).ok() != Some(self.target_epoch)
            || view.credentials.generation(self.author.id) != self.author_generation
            || view.credentials.generation(self.target.id) != self.target_generation
        {
            return Err(Error::Conflict);
        }
        match &self.kind {
            ForwardOpenKind::Manual => conclave::room_forward::ForwardDraft::prepare(
                &view.data,
                group,
                row.id,
                self.target.id,
            ),
            ForwardOpenKind::Mention(cue) => cue.resolve(&view.data, &view.credentials),
        }
    }
}

/// A painted public reply and current group view. Local export does not
/// require credentials or reinterpret a former public author as current.
#[derive(Clone)]
struct GroupFinalScope {
    source: GroupReplyPin,
    navigation: Id,
    settings: Id,
}
impl GroupFinalScope {
    fn new(view: &View, source: GroupReplyPin) -> Self {
        Self {
            source,
            navigation: view.profile_switch_route_generation,
            settings: view.app_settings_scope_generation,
        }
    }
    fn current_key(&self, view: &View) -> Option<Key> {
        if !view.group_reply_route_ok(self.source.group())
            || self.navigation != view.profile_switch_route_generation
            || self.settings != view.app_settings_scope_generation
        {
            return None;
        }
        self.source.final_key(&view.data)
    }
}
#[derive(Clone, PartialEq, Eq)]
struct GroupFinalActionPin {
    handle: DialogId,
    generation: Id,
    path: String,
}
pub(super) struct GroupFinalDialog {
    handle: DialogId,
    scope: GroupFinalScope,
    key: Key,
    path: Entity<InputState>,
    path_value: String,
    generation: Id,
    chooser: Option<GroupFinalActionPin>,
    chooser_status: Option<&'static str>,
    review: Option<FinalExportReview>,
    error: Option<String>,
}
impl GroupFinalDialog {
    fn action_pin(&self, cx: &App) -> GroupFinalActionPin {
        GroupFinalActionPin {
            handle: self.handle,
            generation: self.generation,
            path: self.path.read(cx).value().to_string(),
        }
    }
    fn retire_actions(&mut self) {
        self.generation = Id::new_v4();
        self.chooser = None;
        self.review = None;
    }
}
/// BotArk RoomView onMentionReply prepares the composer; use exact
/// UUID recipient chips instead of a possibly ambiguous display-name alias.
fn followup_recipients(
    data: &Snapshot,
    group: Id,
    author: Id,
    text: &str,
    prior: Option<&GroupRecipients>,
) -> conclave::Result<GroupRecipients> {
    let mut selection = GroupRecipients::capture(data, group)?;
    if !selection.roster.contains_key(&author) {
        return Err(Error::Conflict);
    }
    if prior.is_some_and(|prior| {
        !prior.matches(data, group)
            || (!prior.selected.is_empty() && prior.selected != BTreeSet::from([author]))
    }) {
        return Err(Error::Invalid("clear conflicting recipient chips first"));
    }
    if group_text_has_explicit_recipient(text)
        && conclave::group_address::group_user_targets(data, group, text).ok() != Some(vec![author])
    {
        return Err(Error::Invalid(
            "resolve conflicting or ambiguous @aliases first",
        ));
    }
    selection.selected.insert(author);
    Ok(selection)
}
#[cfg(test)]
mod followup_recipient_tests {
    use super::followup_recipients;
    use crate::GroupRecipients;
    use conclave::{Account, Provider, RoomMode, Snapshot};
    use std::collections::BTreeSet;

    #[test]
    fn followup_never_guesses_ambiguous_names_or_overwrites_other_choices() {
        let mut state = Snapshot::default();
        let mut members = Vec::new();
        for (index, name) in ["Same Bot", "Same_Bot", "Other"].into_iter().enumerate() {
            let mut account =
                Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            account.remote_profile = Some(format!("profile-{index}"));
            account.remote_room = Some(format!("room-{index}"));
            members.push(account.id);
            state.add_account(account).unwrap();
        }
        let (author, duplicate, other) = (members[0], members[1], members[2]);
        let group = state
            .create_owned_room("Synthetic", members, RoomMode::Manual)
            .unwrap();
        let selection = followup_recipients(&state, group, author, "draft", None).unwrap();
        assert_eq!(selection.selected, BTreeSet::from([author]));
        for input in ["@Same_Bot ambiguous", "@Other conflict", "@missing", "@"] {
            assert!(followup_recipients(&state, group, author, input, None).is_err());
        }
        let mut selection = GroupRecipients::capture(&state, group).unwrap();
        selection.toggle(duplicate).unwrap();
        assert!(followup_recipients(&state, group, author, "draft", Some(&selection)).is_err());
        assert_eq!(selection.selected, BTreeSet::from([duplicate]));
        let selection = followup_recipients(&state, group, other, "@Other keep", None).unwrap();
        assert_eq!(selection.selected, BTreeSet::from([other]));
        state.remove_owned_member(group, other).unwrap();
        state.add_owned_member(group, other).unwrap();
        assert!(followup_recipients(&state, group, other, "draft", Some(&selection)).is_err());
    }
}
#[derive(Clone)]
struct GroupCodePin {
    row: GroupReplyPin,
    route_generation: Id,
    settings_generation: Id,
}

impl View {
    pub(super) fn render_group_code_body(
        &self,
        row: GroupReplyPin,
        source: &str,
        colors: gpui_kit::base::ColorTokens,
        actions: &super::group_transcript_rows::GroupRowActions,
    ) -> Option<Div> {
        if !self.group_reply_route_ok(row.group()) || self.group_final_dialog.is_some() {
            return None;
        }
        let pin = GroupCodePin {
            row,
            route_generation: self.profile_switch_route_generation,
            settings_generation: self.app_settings_scope_generation,
        };
        let owner = actions.owner();
        conclave_markdown::render_group_code(source, colors, colors.surface_foreground, &|range| {
            let expected = pin.clone();
            let weak = owner.clone();
            Button::new(SharedString::from(format!(
                "group-copy-code-{}-{}",
                pin.row.message(),
                range.start
            )))
            .small()
            .ghost()
            .compact()
            .icon(gpui_kit::assets::IconName::Copy)
            .label("Copy code")
            .accessibility_label("Copy this group code block")
            .tooltip("Copy only this public group code block locally; never execute or send")
            .on_click(move |_, w, app| {
                let _ = weak.update(app, |view, cx| {
                    view.copy_group_code(&expected, range.clone(), w, cx)
                });
            })
        })
    }
    fn copy_group_code(
        &mut self,
        pin: &GroupCodePin,
        range: std::ops::Range<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if pin.route_generation != self.profile_switch_route_generation
            || pin.settings_generation != self.app_settings_scope_generation
            || !self.group_reply_route_ok(pin.row.group())
            || self.group_final_dialog.is_some()
            || !self.group_forward_action_visible(pin.row.group(), w, cx)
        {
            return false;
        }
        // Resolve only the group public transcript; never the member DM
        // history, even if it is locally expanded above these rows.
        let Some(code) = pin.row.resolve(&self.data).and_then(|row| {
            conclave_markdown::resolve_fenced_code(gallery::group_reply_text(row), range)
        }) else {
            return false;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(code));
        self.status = "Group code block copied locally".into();
        cx.notify();
        true
    }
    pub(super) fn group_reply_route_ok(&self, group: Id) -> bool {
        self.selection == Selection::Room(group)
            && !self.group_management
            && !self.app_settings_open
            && !self.adding
            && !self.room_creating
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.saved_document.is_none()
    }
    fn copy_group_reply(&mut self, pin: &GroupReplyPin, cx: &mut Context<Self>) {
        if self.group_final_dialog.is_some() || !self.group_reply_route_ok(pin.group()) {
            return;
        }
        self.status = match pin.resolve(&self.data) {
            Some(m) if !gallery::group_reply_text(m).trim().is_empty() => {
                cx.write_to_clipboard(ClipboardItem::new_string(
                    gallery::group_reply_text(m).to_owned(),
                ));
                if m.final_deliverable {
                    "Final answer copied locally".into()
                } else {
                    "Group contribution copied locally".into()
                }
            }
            _ => "Group contribution changed; select it again. Nothing copied.".into(),
        };
        cx.notify();
    }
    fn follow_up_group_reply(
        &mut self,
        pin: &GroupReplyPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let group = pin.group();
        let result = (|| -> conclave::Result<_> {
            if !self.group_reply_route_ok(group)
                || self.group_final_dialog.is_some()
                || self.group_forward.is_some()
                || self.room_caps_dialog.is_some()
                || self.vault_busy
                || self.busy.contains_key(&group)
                || self.restored_draft_stale()
                || self.native.has_draft(cx)
                || self.dot_image.is_some()
                || self.generic_files_pending(cx)
                || self.prompt_fill.is_some()
                || w.has_active_dialog(cx)
                || w.has_active_sheet(cx)
            {
                return Err(Error::Conflict);
            }
            let author = pin.current_dot_author(&self.data).ok_or(Error::Conflict)?;
            let selection = followup_recipients(
                &self.data,
                group,
                author,
                &self.composer.read(cx).value(),
                self.group_recipients.as_ref(),
            )?;
            let name = self.data.account(author)?.name.clone();
            Ok((selection, name))
        })();
        match result {
            Ok((selection, name)) => {
                self.group_recipients = Some(selection);
                self.composer.read(cx).focus_handle(cx).focus(w, cx);
                self.status = format!(
                    "Follow up with {name}: draft preserved, exact recipient selected. Nothing sent."
                );
            }
            Err(error) => {
                self.status =
                    format!("Follow up unavailable: {error}. Draft and recipients unchanged.");
            }
        }
        cx.notify();
    }
    pub(super) fn manual_forward_pin(
        &self,
        source: &GroupReplyPin,
        row: &Message,
        target: Id,
    ) -> Option<ForwardOpenPin> {
        ForwardOpenPin::capture(self, source, row, target, ForwardOpenKind::Manual)
    }
    pub(super) fn mentioned_forward_pin(
        &self,
        cue: MentionHandoffPin,
        row: &Message,
    ) -> Option<ForwardOpenPin> {
        let source = cue.source.clone();
        ForwardOpenPin::capture(
            self,
            &source,
            row,
            cue.target.id,
            ForwardOpenKind::Mention(Box::new(cue)),
        )
    }
    pub(super) fn manual_group_forward_button(
        &self,
        pin: Option<&GroupReplyPin>,
        row: &Message,
        account: &Account,
        busy: bool,
        actions: &super::group_transcript_rows::GroupRowActions,
    ) -> Button {
        let opening = pin.and_then(|pin| self.manual_forward_pin(pin, row, account.id));
        Button::new(SharedString::from(format!(
            "forward-{}-{}",
            row.id, account.id
        )))
        .small()
        .ghost()
        .label(format!("Forward to {}", account.name))
        .disabled(busy || opening.is_none())
        .on_click(actions.listener(move |v, _, w, cx| {
            if let Some(pin) = opening.as_ref() {
                v.prepare_painted_group_forward(pin, w, cx)
            }
        }))
    }
    pub(super) fn prepare_painted_group_forward(
        &mut self,
        pin: &ForwardOpenPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let group = pin.source.group();
        if !self.group_forward_action_visible(group, w, cx)
            || self.vault_busy
            || self.ownership_busy_ids().contains(&group)
        {
            return;
        }
        match pin.resolve(self) {
            Ok(draft) => {
                let review = GroupForwardReview::new(draft, self);
                self.group_forward_open_generation = review.id();
                self.group_forward = Some(review);
                self.status = "Review exact group contribution and recipient before forwarding. Nothing queued or sent.".into();
            }
            Err(e) => {
                self.status = format!(
                    "Forward opening changed or unavailable: {e}. Existing review preserved; nothing sent."
                );
            }
        }
        cx.notify();
    }
    pub(super) fn group_reply_actions(
        &self,
        pin: GroupReplyPin,
        row: &Message,
        actions: &super::group_transcript_rows::GroupRowActions,
    ) -> impl IntoElement {
        let final_deliverable = row.final_deliverable;
        let handoffs = presented_handoffs(&self.data, &self.credentials, &pin, row);
        let handoff_available = self.group_reply_route_ok(pin.group())
            && !self.vault_busy
            && !self.busy.contains_key(&pin.group());
        let id = pin.message();
        let copy_pin = pin.clone();
        let follow_pin = pin.clone();
        let followup_available = !final_deliverable
            && pin.has_current_dot_projection(&self.data)
            && self.group_reply_route_ok(pin.group())
            && !self.vault_busy
            && !self.busy.contains_key(&pin.group())
            && !self.restored_draft_stale()
            && self.group_forward.is_none();
        h_flex()
            .gap_1()
            .items_center()
            .flex_wrap()
            .when(final_deliverable, |p| {
                p.child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Final answer"),
                )
            })
            .child(
                Button::new(SharedString::from(format!("group-copy-reply-{id}")))
                    .small()
                    .ghost()
                    .label(if final_deliverable {
                        "Copy final answer"
                    } else {
                        "Copy contribution"
                    })
                    .on_click(actions.listener(move |v, _, _, cx| v.copy_group_reply(&copy_pin, cx))),
            )
            .when_some(self.group_web_link_button(&pin, row, actions), |p,button| p.child(button))
            .when(!final_deliverable, |p| {
                p.child(
                    Button::new(SharedString::from(format!("group-follow-up-{id}")))
                        .small()
                        .ghost()
                        .label("Follow up")
                        .accessibility_label("Follow up with this contribution's author")
                        .tooltip(if followup_available {
                            "Select this exact member in the composer; nothing sent"
                        } else {
                            "A current, undeleted Dot membership is required"
                        })
                        .disabled(!followup_available)
                        .on_click(actions.listener(move |v, _, w, cx| {
                            v.follow_up_group_reply(&follow_pin, w, cx)
                        })),
                )
            })
            .children(handoffs.into_iter().map(|cue| {
                let target = cue.target.id;
                let name = cue.target.name.clone();
                let opening = self.mentioned_forward_pin(cue, row);
                Button::new(SharedString::from(format!("group-mentioned-handoff-{id}-{target}"))).small().ghost()
                    .label(format!("Review handoff to {name}"))
                    .tooltip("Explicit @recipient in this contribution. Review before forwarding; nothing sent.")
                    .disabled(!handoff_available || opening.is_none())
                    .on_click(actions.listener(move |v,_,w,cx|if let Some(pin)=opening.as_ref(){v.prepare_painted_group_forward(pin,w,cx)}))
            }))
            .when(final_deliverable, |p| {
                let scope = GroupFinalScope::new(self, pin);
                p.child(
                    Button::new(SharedString::from(format!("group-export-final-{id}")))
                        .small()
                        .ghost()
                        .label("Export Markdown")
                        .tooltip("Save only this final to a new local Markdown file")
                        .on_click(
                            actions.listener(move |v, _, w, cx| v.open_group_final_export(&scope, w, cx)),
                        ),
                )
            })
    }
    fn group_final_scope_current(&self, handle: DialogId) -> bool {
        self.group_final_dialog.as_ref().is_some_and(|d| {
            d.handle == handle && d.scope.current_key(self).as_ref() == Some(&d.key)
        })
    }
    fn group_final_action_current(&self, pin: &GroupFinalActionPin, cx: &App) -> bool {
        self.group_final_scope_current(pin.handle)
            && self
                .group_final_dialog
                .as_ref()
                .is_some_and(|d| d.action_pin(cx) == *pin)
    }
    fn group_final_matches(&self, handle: DialogId) -> bool {
        self.group_final_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle)
    }
    pub(super) fn close_group_final_dialog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = self.group_final_dialog.take() {
            w.close_dialog_by_id(d.handle, cx);
            cx.notify();
        }
    }
    fn open_group_final_export(
        &mut self,
        scope: &GroupFinalScope,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.group_final_dialog.is_some() || w.has_active_dialog(cx) || w.has_active_sheet(cx) {
            return;
        }
        let Some(key) = scope.current_key(self) else {
            self.status =
                "Final answer changed or is not classified as a final; nothing exported".into();
            cx.notify();
            return;
        };
        let path = cx.new(|cx| InputState::new(w, cx).placeholder("New absolute .md output path"));
        cx.observe(&path, |this, observed, cx| {
            if let Some(d) = this
                .group_final_dialog
                .as_mut()
                .filter(|d| d.path.entity_id() == observed.entity_id())
            {
                let value = d.path.read(cx).value().to_string();
                if value != d.path_value {
                    d.path_value = value;
                    d.retire_actions();
                    d.error = None;
                    d.chooser_status = None;
                }
            }
            cx.notify();
        })
        .detach();
        let weak = cx.weak_entity();
        let handle_cell = std::rc::Rc::new(std::cell::Cell::new(None));
        let close_id = handle_cell.clone();
        let focus_once = std::rc::Rc::new(std::cell::Cell::new(true));
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let Some(handle) = close_id.get() else {
                return dialog;
            };
            let body = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    if !v.group_final_matches(handle) {
                        return div().into_any_element();
                    }
                    if focus_once.replace(false) {
                        let focus = v.group_final_dialog.as_ref().map(|d| d.path.clone());
                        if let Some(input) = focus {
                            let weak_focus = weak.clone();
                            window.defer(cx, move |w, cx| {
                                if weak_focus.upgrade().is_some_and(|entity| {
                                    entity.read(cx).group_final_matches(handle)
                                }) {
                                    input.read(cx).focus_handle(cx).focus(w, cx);
                                }
                            });
                        }
                    }
                    v.group_final_body(cx).into_any_element()
                })
            });
            let footer = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    if !v.group_final_matches(handle) {
                        return div().into_any_element();
                    }
                    let d = v.group_final_dialog.as_ref().unwrap();
                    let available = v.group_final_scope_current(handle);
                    let pin = d.action_pin(cx);
                    let review_pin = pin.clone();
                    let pending = d.chooser.is_some();
                    let approval = d
                        .review
                        .as_ref()
                        .filter(|r| {
                            available
                                && !pending
                                && r.summary().destination.to_str() == Some(pin.path.as_str())
                        })
                        .map(|r| r.summary().approval_sha256.clone());
                    let reviewed = approval.is_some();
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .child(Button::new("group-final-cancel").label("Cancel").on_click(
                            cx.listener(move |v, _, w, cx| {
                                if v.group_final_matches(handle) {
                                    v.close_group_final_dialog(w, cx);
                                }
                            }),
                        ))
                        .child(
                            Button::new("group-final-review")
                                .label("Review Markdown")
                                .disabled(!available || pending || reviewed)
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    v.review_group_final(&review_pin, cx)
                                })),
                        )
                        .child(
                            Button::new("group-final-confirm")
                                .primary()
                                .label("Save reviewed final")
                                .disabled(!reviewed)
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    if let Some(approval) = &approval {
                                        v.confirm_group_final(&pin, approval, w, cx)
                                    }
                                })),
                        )
                        .into_any_element()
                })
            });
            let on_close = weak.clone();
            dialog
                .title("Export this final answer")
                .width(window.rem_size() * 34.)
                .overlay_closable(false)
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .footer(footer.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _, app| {
                    let _ = on_close.update(app, |v, cx| {
                        if v.group_final_matches(handle) {
                            v.group_final_dialog = None;
                            cx.notify();
                        }
                    });
                })
        });
        handle_cell.set(Some(handle));
        self.group_final_dialog = Some(GroupFinalDialog {
            handle,
            scope: scope.clone(),
            key,
            path,
            path_value: String::new(),
            generation: Id::new_v4(),
            chooser: None,
            chooser_status: None,
            review: None,
            error: None,
        });
        cx.notify();
    }
    fn group_final_body(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut p = v_flex()
            .id("group-final-dialog-body")
            .gap_2()
            .test_support();
        let Some(d) = self.group_final_dialog.as_ref() else {
            return p;
        };
        let current = self.group_final_scope_current(d.handle);
        let pin = d.action_pin(cx);
        let pending = d.chooser.is_some();
        p=p.child(div().text_sm().child("Only the selected final answer will be saved. No other messages, retained private history, attachments or remote sharing."))
            .child(h_flex().min_w_0().gap_2().items_center()
                .child(div().id("group-final-path").flex_1().min_w_0().test_support().child(Input::new(&d.path)))
                .child(Button::new("group-final-choose-destination").small()
                    .label(if pending {"Choosing…"} else {"Choose…"}).disabled(!current || pending)
                    .on_click(cx.listener(move |v,_,w,cx| v.choose_group_final_destination(&pin,w,cx)))));
        if !current {
            return p.child(div().text_sm().child("The selected group or answer changed. Close this review and select the answer again."));
        }
        if let Some(status) = d.chooser_status {
            p = p.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(status),
            );
        }
        if let Some(review) = &d.review {
            let summary = review.summary();
            p = p
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!(
                            "Exact Markdown • {} bytes • SHA-256 {}",
                            summary.bytes, summary.markdown_sha256
                        )),
                )
                .child(
                    div()
                        .id("group-final-markdown-preview")
                        .max_h(rems(11.))
                        .overflow_y_scroll()
                        .child(
                            div()
                                .text_sm()
                                .child(review.markdown().to_owned())
                                .test_text(review.markdown().to_owned()),
                        )
                        .test_support(),
                );
        }
        if let Some(error) = &d.error {
            p = p.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(error.clone()),
            );
        }
        p
    }
    fn choose_group_final_destination(
        &mut self,
        pin: &GroupFinalActionPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.group_final_action_current(pin, cx) {
            return;
        }
        let d = self.group_final_dialog.as_mut().unwrap();
        if d.chooser.is_some() {
            return;
        }
        // Retire the prior destination review. Selection only fills the
        // path; no review, file operation or provider access happens here.
        d.retire_actions();
        d.path_value = pin.path.clone();
        d.error = None;
        let Some(dirs) = directories::BaseDirs::new() else {
            d.chooser_status =
                Some("No local home directory for the system Save chooser. Nothing saved.");
            cx.notify();
            return;
        };
        let pending = d.action_pin(cx);
        d.chooser = Some(pending.clone());
        d.chooser_status = Some("Choose a new local Markdown file. Nothing saved.");
        let response = cx.prompt_for_new_path(dirs.home_dir(), Some("reply.md"));
        cx.notify();
        cx.spawn_in(w, async move |weak, cx| {
            let result = match response.await {
                Ok(Ok(path)) => Ok(path),
                _ => Err(()),
            };
            let _ = weak.update_in(cx, |v, w, cx| {
                v.finish_group_final_destination(&pending, result, w, cx)
            });
        })
        .detach();
    }
    fn finish_group_final_destination(
        &mut self,
        pin: &GroupFinalActionPin,
        result: std::result::Result<Option<std::path::PathBuf>, ()>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self
            .group_final_dialog
            .as_ref()
            .is_some_and(|d| d.chooser.as_ref() == Some(pin))
        {
            return;
        }
        let current = self.group_final_action_current(pin, cx);
        let d = self.group_final_dialog.as_mut().unwrap();
        d.retire_actions();
        if !current {
            d.chooser_status = Some("Group, answer or destination changed. Nothing saved.");
            cx.notify();
            return;
        }
        d.chooser_status = Some(match result {
            Ok(Some(path)) => {
                use std::path::Component;
                let value = path.to_str().filter(|raw| {
                    path.is_absolute()
                        && raw.len() <= 4096
                        && !raw.chars().any(char::is_control)
                        && path.file_name().is_some()
                        && path.extension().and_then(|s| s.to_str()) == Some("md")
                        && !path.components().any(|c| {
                            matches!(
                                c,
                                Component::ParentDir | Component::CurDir | Component::Prefix(_)
                            )
                        })
                });
                if let Some(value) = value {
                    d.path.update(cx, |i, cx| i.set_value(value, w, cx));
                    if d.path.read(cx).value().as_ref() == value {
                        d.path_value = value.to_owned();
                        "Destination selected. Review Markdown before saving."
                    } else {
                        d.path.update(cx, |i, cx| i.set_value(&pin.path, w, cx));
                        d.path_value = d.path.read(cx).value().to_string();
                        "Choose a path that can be represented exactly. Nothing saved."
                    }
                } else {
                    "Choose a new absolute Markdown (.md) path. Nothing saved."
                }
            }
            Ok(None) => "Save chooser cancelled. Nothing saved.",
            Err(()) => {
                #[cfg(target_os = "linux")]
                {
                    "System Save chooser unavailable. Check XDG desktop portal FileChooser support. Nothing saved."
                }
                #[cfg(not(target_os = "linux"))]
                {
                    "System Save chooser unavailable. Nothing saved."
                }
            }
        });
        cx.notify();
    }
    fn review_group_final(&mut self, pin: &GroupFinalActionPin, cx: &mut Context<Self>) {
        if !self.group_final_action_current(pin, cx)
            || self
                .group_final_dialog
                .as_ref()
                .is_some_and(|d| d.chooser.is_some())
        {
            return;
        }
        let d = self.group_final_dialog.as_ref().unwrap();
        let result =
            FinalExportReview::prepare(&self.data, &d.key, std::path::Path::new(&pin.path));
        let d = self.group_final_dialog.as_mut().unwrap();
        d.retire_actions();
        d.path_value = pin.path.clone();
        d.chooser_status = None;
        match result {
            Ok(review) => {
                d.review = Some(review);
                d.error = None;
            }
            Err(e) => d.error = Some(format!("Cannot review final: {e}")),
        }
        cx.notify();
    }
    fn confirm_group_final(
        &mut self,
        pin: &GroupFinalActionPin,
        approval: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The handle-only action could consume a replacement review in the
        // same dialog. Match the rendered approval before taking anything.
        if !self.group_final_dialog.as_ref().is_some_and(|d| {
            d.handle == pin.handle
                && d.generation == pin.generation
                && d.review
                    .as_ref()
                    .is_some_and(|r| r.summary().approval_sha256 == approval)
        }) {
            return;
        }
        let current = self.group_final_action_current(pin, cx);
        let d = self.group_final_dialog.as_mut().unwrap();
        let review = d.review.take().unwrap();
        let result = if current
            && d.chooser.is_none()
            && review.summary().destination.to_str() == Some(pin.path.as_str())
        {
            review.confirm(&self.data, &d.key, approval)
        } else {
            Err(Error::Conflict)
        };
        d.retire_actions();
        match result {
            Ok(()) => {
                self.status = "Saved this final answer to a new local Markdown file".into();
                self.close_group_final_dialog(w, cx);
            }
            Err(e) => {
                d.error = Some(format!("Final not saved: {e}. Review again."));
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
    fn native_group_final_system_save_chooser_exact_public_scope() {
        std::thread::Builder::new()
            .name("group-final-save-chooser-fixture".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                let dispatcher = gpui_kit::TestDispatcher::new(0);
                let mut cx =
                    gpui_kit::TestAppContext::build(dispatcher, Some("group-final-save-chooser"));
                exercise_group_final_chooser(&mut cx);
                cx.run_until_parked();
                cx.quit();
                cx.run_until_parked();
            })
            .unwrap()
            .join()
            .unwrap();
    }
    fn exercise_group_final_chooser(cx: &mut gpui_kit::TestAppContext) {
        use std::path::PathBuf;
        let dir = tempfile::tempdir().unwrap();
        let state_path = dir.path().join("workspace.json");
        let output = dir.path().join("approved.md");
        let stale = dir.path().join("stale.md");
        let edited = dir.path().join("edited.md");
        let store = Store::new(state_path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut ids = Vec::new();
        for suffix in ["one", "two"] {
            let mut a =
                Account::new(suffix, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("fixture-profile-{suffix}"));
            a.remote_room = Some(format!("fixture-room-{suffix}"));
            ids.push(a.id);
            data.add_account(a).unwrap();
        }
        let (author, other) = (ids[0], ids[1]);
        data.append(
            author,
            Message::new(
                Role::Assistant,
                "PRIVATE RETAINED HISTORY".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
        let group = data
            .create_owned_room("Fixture public group", ids, RoomMode::Manual)
            .unwrap();
        let mut contribution = Message::new(
            Role::Assistant,
            "OTHER PUBLIC CONTRIBUTION".into(),
            Some(author),
            Delivery::Accepted,
        )
        .unwrap();
        contribution.final_deliverable = false;
        let row = Message::new(
            Role::Assistant,
            "[FINAL] selected public answer Ω".into(),
            Some(author),
            Delivery::Accepted,
        )
        .unwrap();
        let final_id = row.id;
        assert!(row.final_deliverable);
        data.rooms[0].messages.extend([contribution, row]);
        store.save(&data).unwrap();
        let baseline = std::fs::read(&state_path).unwrap();
        let cell = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = cell.clone();
        cx.update(gpui_kit::init);
        let opening = cx.update(move |cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(px(1440.), px(900.)),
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
        let view = cell.borrow_mut().take().unwrap();
        drop(opening);
        let open_group = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window, |_, w, app| {
                view.update(app, |v, cx| {
                    v.navigate(Selection::Room(group), w, cx);
                    v.set_group_watch(None);
                    cx.notify();
                });
                w.render_frame(app);
            })
            .unwrap();
            cx.run_until_parked();
        };
        let open = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                w.click(
                    SharedString::from(format!("group-export-final-{final_id}")),
                    app,
                );
                w.render_frame(app);
                assert!(w.find("group-final-dialog-body").visible());
            })
            .unwrap();
            cx.run_until_parked();
        };
        let close = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                w.click("group-final-cancel", app);
                assert!(view.read(app).group_final_dialog.is_none());
            })
            .unwrap();
            cx.run_until_parked();
        };
        let choose = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                assert!(w.find("group-final-choose-destination").visible());
                w.click("group-final-choose-destination", app);
                assert!(
                    view.read(app)
                        .group_final_dialog
                        .as_ref()
                        .unwrap()
                        .chooser
                        .is_some()
                );
                w.render_frame(app);
                for control in [
                    "group-final-choose-destination",
                    "group-final-review",
                    "group-final-confirm",
                ] {
                    assert_eq!(w.find(control).disabled(), Some(true));
                }
            })
            .unwrap();
            assert!(cx.did_prompt_for_new_path());
        };
        let answer = |cx: &mut gpui_kit::TestAppContext, path: Option<PathBuf>| {
            cx.simulate_new_path_selection(|_| path);
            cx.run_until_parked();
        };
        let empty = |cx: &mut gpui_kit::TestAppContext| {
            cx.update(|app| {
                let v = view.read(app);
                let d = v.group_final_dialog.as_ref().unwrap();
                assert!(
                    d.chooser.is_none()
                        && d.review.is_none()
                        && d.path.read(app).value().is_empty()
                );
                assert!(!output.exists() && !stale.exists() && !edited.exists());
                assert_eq!(std::fs::read(&state_path).unwrap(), baseline);
                assert!(
                    v.credentials.is_empty()
                        && v.busy.is_empty()
                        && v.group_watch.is_none()
                        && v.dot_watch.is_none()
                        && v.dot_live.is_none()
                );
            })
        };
        open_group(cx);
        open(cx);
        choose(cx);
        answer(cx, None);
        empty(cx);
        cx.update(|app| {
            assert!(
                view.read(app)
                    .group_final_dialog
                    .as_ref()
                    .unwrap()
                    .chooser_status
                    .unwrap()
                    .contains("cancelled")
            )
        });
        choose(cx);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                let pin = v
                    .group_final_dialog
                    .as_ref()
                    .unwrap()
                    .chooser
                    .clone()
                    .unwrap();
                v.finish_group_final_destination(&pin, Err(()), w, cx);
                assert!(
                    v.group_final_dialog
                        .as_ref()
                        .unwrap()
                        .chooser_status
                        .unwrap()
                        .contains("FileChooser support")
                );
            });
        })
        .unwrap();
        answer(cx, Some(stale.clone()));
        empty(cx);
        choose(cx);
        answer(cx, Some(PathBuf::from("relative.md")));
        empty(cx);
        choose(cx);
        for value in [edited.to_str().unwrap(), ""] {
            cx.update_window(window, |_, w, app| {
                view.update(app, |v, cx| {
                    v.group_final_dialog
                        .as_ref()
                        .unwrap()
                        .path
                        .update(cx, |i, cx| i.set_value(value, w, cx))
                });
            })
            .unwrap();
            cx.run_until_parked();
        }
        answer(cx, Some(stale.clone()));
        empty(cx);
        choose(cx);
        close(cx);
        open(cx);
        answer(cx, Some(stale.clone()));
        empty(cx);
        // Settings route ABA without replacing the group dialog.
        choose(cx);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                v.open_app_settings(w, cx);
                v.leave_app_settings(w, cx);
                cx.notify();
            })
        })
        .unwrap();
        answer(cx, Some(stale.clone()));
        empty(cx);
        close(cx);
        open(cx);
        choose(cx);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| v.navigate(Selection::Workspace, w, cx))
        })
        .unwrap();
        open_group(cx);
        open(cx);
        answer(cx, Some(stale.clone()));
        empty(cx);
        // Same roster and public UUID after remove/re-add, but a new member
        // epoch. The old reply scope cannot authorize a chooser result.
        choose(cx);
        cx.update(|app| {
            view.update(app, |v, cx| {
                let before = v.data.rooms[0].member_epoch(other).unwrap();
                v.data.remove_owned_member(group, other).unwrap();
                v.data.add_owned_member(group, other).unwrap();
                assert_eq!(v.data.rooms[0].members, vec![author, other]);
                assert_ne!(before, v.data.rooms[0].member_epoch(other).unwrap());
                cx.notify();
            })
        });
        answer(cx, Some(stale.clone()));
        empty(cx);
        close(cx);
        open(cx);
        // Same public UUID with changed text is not the reviewed source.
        choose(cx);
        cx.update(|app| {
            view.update(app, |v, cx| {
                let row = v.data.rooms[0]
                    .messages
                    .iter_mut()
                    .find(|r| r.id == final_id)
                    .unwrap();
                row.text.push_str(" changed");
                cx.notify();
            })
        });
        answer(cx, Some(stale.clone()));
        empty(cx);
        close(cx);
        open(cx);
        choose(cx);
        answer(cx, Some(output.clone()));
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            let d = view.read(app).group_final_dialog.as_ref().unwrap();
            assert_eq!(d.path.read(app).value().as_ref(), output.to_str().unwrap());
            assert!(d.review.is_none() && !output.exists());
            assert_eq!(w.find("group-final-confirm").disabled(), Some(true));
            w.click("group-final-review", app);
            w.render_frame(app);
            let (pin, approval) = {
                let d = view.read(app).group_final_dialog.as_ref().unwrap();
                (
                    d.action_pin(app),
                    d.review.as_ref().unwrap().summary().approval_sha256.clone(),
                )
            };
            // No stale confirmation after a changed public source.
            view.update(app, |v, cx| {
                let row = v.data.rooms[0]
                    .messages
                    .iter_mut()
                    .find(|r| r.id == final_id)
                    .unwrap();
                row.text.push_str(" again");
                v.confirm_group_final(&pin, &approval, w, cx);
            });
            assert!(!output.exists());
            assert!(
                view.read(app)
                    .group_final_dialog
                    .as_ref()
                    .unwrap()
                    .review
                    .is_none()
            );
        })
        .unwrap();
        close(cx);
        open(cx);
        choose(cx);
        answer(cx, Some(output.clone()));
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click("group-final-review", app);
            w.render_frame(app);
            let preview = view
                .read(app)
                .group_final_dialog
                .as_ref()
                .unwrap()
                .review
                .as_ref()
                .unwrap()
                .markdown()
                .to_owned();
            assert_eq!(
                preview,
                "# Fixture public group\n\nselected public answer Ω changed again\n"
            );
            assert!(!preview.contains("PRIVATE") && !preview.contains("OTHER PUBLIC"));
            assert!(!output.exists());
            w.click("group-final-confirm", app);
            assert_eq!(std::fs::read_to_string(&output).unwrap(), preview);
            assert!(view.read(app).group_final_dialog.is_none());
        })
        .unwrap();
        assert_eq!(std::fs::read(&state_path).unwrap(), baseline);
        assert!(!edited.exists() && !stale.exists());
    }

    #[::core::prelude::v1::test]
    fn native_group_reply_copy_final_export_exact_row() {
        std::thread::Builder::new()
            .name("group-final-smoke".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise)
            .unwrap()
            .join()
            .unwrap();
    }
    fn exercise() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let state_path = root.join("workspace.json");
        let output = root.join("selected.md");
        let stale_path = root.join("stale.md");
        let store = Store::new(state_path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut a = Account::new(
            "Fixture Group Member",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        a.remote_profile = Some("fixture-group-profile".into());
        a.remote_room = Some("fixture-group-room".into());
        let member = a.id;
        data.add_account(a).unwrap();
        data.append(
            member,
            Message::new(
                Role::Assistant,
                "PRIVATE RETAINED HISTORY".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
        let group = data
            .create_owned_room("Fixture Group", vec![member], RoomMode::Manual)
            .unwrap();
        let mut observed = Message::new(
            Role::Assistant,
            "[FINAL] uncorrelated remote text".into(),
            Some(member),
            Delivery::Accepted,
        )
        .unwrap();
        observed.final_deliverable = false;
        let observed_id = observed.id;
        let final_message = Message::new(
            Role::Assistant,
            "[FINAL] exact selected answer Ω\nsecond line".into(),
            Some(member),
            Delivery::Accepted,
        )
        .unwrap();
        let final_id = final_message.id;
        let unknown = Message::new(
            Role::Assistant,
            "[FINAL] unknown delivery".into(),
            Some(member),
            Delivery::Unknown,
        )
        .unwrap();
        let unknown_id = unknown.id;
        let pin = gallery::GroupReplyScope::capture(&data, group)
            .unwrap()
            .pin(&observed)
            .unwrap();
        data.rooms[0]
            .messages
            .extend([observed, final_message, unknown]);
        store.save(&data).unwrap();
        let original = std::fs::read(&state_path).unwrap();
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
                        size: size(px(1024.), px(900.)),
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
        let v = cell.borrow_mut().take().unwrap();
        let button = |prefix: &str, id: Id| SharedString::from(format!("{prefix}-{id}"));
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click(button("room", group), cx);
            v.update(cx, |v, cx| {
                v.group_watch = None;
                cx.notify();
            });
            assert!(v.read(cx).selection == Selection::Room(group));
            assert!(v.read(cx).data.require_direct_owner(member).is_err());
            w.render_frame(cx);
            assert!(
                w.try_find(button("group-export-final", observed_id))
                    .is_none()
            );
            assert!(w.try_find(button("group-copy-reply", unknown_id)).is_none());
            assert!(
                w.try_find(button("group-export-final", unknown_id))
                    .is_none()
            );
            w.click(button("group-copy-reply", observed_id), cx);
            assert_eq!(
                cx.read_from_clipboard().and_then(|c| c.text()).unwrap(),
                "[FINAL] uncorrelated remote text"
            );
            w.click(button("group-copy-reply", final_id), cx);
            assert_eq!(
                cx.read_from_clipboard().and_then(|c| c.text()).unwrap(),
                "exact selected answer Ω\nsecond line"
            );
            w.click(button("group-export-final", final_id), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(v.read(cx).group_final_dialog.is_some());
            assert!(w.find("group-final-dialog-body").visible());
            assert_eq!(w.find("group-final-confirm").disabled(), Some(true));
            v.update(cx, |v, cx| {
                let input = v.group_final_dialog.as_ref().unwrap().path.clone();
                input.update(cx, |i, cx| i.set_value(stale_path.to_str().unwrap(), w, cx));
                cx.notify();
            });
            w.render_frame(cx);
            w.click("group-final-review", cx);
            assert!(w.find("group-final-markdown-preview").visible());
            let d = v.read(cx).group_final_dialog.as_ref().unwrap();
            assert_eq!(
                d.review.as_ref().unwrap().markdown(),
                "# Fixture Group\n\nexact selected answer Ω\nsecond line\n"
            );
            assert!(!stale_path.exists());
            let (old_pin, old_approval) = (
                d.action_pin(cx),
                d.review.as_ref().unwrap().summary().approval_sha256.clone(),
            );
            v.update(cx, |v, cx| {
                let input = v.group_final_dialog.as_ref().unwrap().path.clone();
                input.update(cx, |i, cx| i.set_value(output.to_str().unwrap(), w, cx));
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(w.find("group-final-confirm").disabled(), Some(true));
            v.update(cx, |v, cx| {
                v.confirm_group_final(&old_pin, &old_approval, w, cx)
            });
            assert!(!output.exists() && !stale_path.exists());
            w.render_frame(cx);
            w.click("group-final-review", cx);
            assert_ne!(w.find("group-final-confirm").disabled(), Some(true));
            // Same handle, new exact review. Earlier painted action must
            // not consume the new plan or write its new destination.
            v.update(cx, |v, cx| {
                v.confirm_group_final(&old_pin, &old_approval, w, cx)
            });
            assert!(
                v.read(cx)
                    .group_final_dialog
                    .as_ref()
                    .unwrap()
                    .review
                    .is_some()
            );
            assert!(!output.exists() && !stale_path.exists());
            w.click("group-final-confirm", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(v.read(cx).group_final_dialog.is_none());
            assert_eq!(
                std::fs::read_to_string(&output).unwrap(),
                "# Fixture Group\n\nexact selected answer Ω\nsecond line\n"
            );
            assert!(!stale_path.exists());
            assert_eq!(std::fs::read(&state_path).unwrap(), original);
            w.click("workspace", cx);
            assert!(v.read(cx).selection == Selection::Workspace);
            v.update(cx, |v, cx| v.copy_group_reply(&pin, cx));
            assert_eq!(
                cx.read_from_clipboard().and_then(|c| c.text()).unwrap(),
                "exact selected answer Ω\nsecond line"
            );
            assert!(v.read(cx).credentials.is_empty() && v.read(cx).busy.is_empty());
            assert!(
                v.read(cx).group_watch.is_none()
                    && v.read(cx).dot_watch.is_none()
                    && v.read(cx).dot_live.is_none()
            );
        })
        .unwrap();
        cx.run_until_parked();
        let screen = cx.capture_screenshot(handle).unwrap();
        assert!(screen.pixels().any(|p| p.0 != screen.get_pixel(0, 0).0));
    }
}

#[cfg(test)]
mod mentioned_handoff_tests {
    use super::presented_handoffs;
    use conclave::{
        Account, Credentials, Delivery, Message, Provider, Role, RoomMode, Snapshot,
        artifact_gallery::GroupReplyScope,
        dot_celsius::{CelsiusEvent, CelsiusObservation},
        room_async_projection::RoomProjection,
    };

    #[test]
    fn mentioned_handoff_requires_exact_current_projection_recipient_and_aliases() {
        let mut data = Snapshot::default();
        let mut members = Vec::new();
        for (index, name) in ["Author", "Beta", "Same Bot", "Same_Bot"]
            .into_iter()
            .enumerate()
        {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("fixture-profile-{index}"));
            a.remote_room = Some(format!("fixture-room-{index}"));
            members.push(a.id);
            data.add_account(a).unwrap();
        }
        let author = members[0];
        let beta = members[1];
        let group = data
            .create_owned_room("Synthetic", members, RoomMode::Manual)
            .unwrap();
        let joined = data.rooms[0].member_epoch(author).unwrap().joined_at_ms;
        let account = data.account(author).unwrap().clone();
        let projection = RoomProjection::capture(&data, author, group, joined).unwrap();
        let mut credentials = Credentials::default();
        for (index, (text, count)) in [
            ("@Beta review @Beta please", 1),
            ("Email user@Beta.example", 0),
            ("@Author self only", 0),
            ("@Beta @missing", 0),
            ("@Beta @Same_Bot", 0),
            ("No explicit alias", 0),
        ]
        .into_iter()
        .enumerate()
        {
            let mut message =
                Message::new(Role::Assistant, text.into(), None, Delivery::Accepted).unwrap();
            let remote = format!("fixture-{index}");
            message.remote_id = Some(remote.clone());
            message.created_at_ms = joined + index as u64 + 1;
            projection
                .merge_celsius(
                    &mut data,
                    CelsiusObservation {
                        account: author,
                        profile: account.remote_profile.clone().unwrap(),
                        room: account.remote_room.clone().unwrap(),
                        event: CelsiusEvent::Message {
                            message: Box::new(message),
                            update: false,
                        },
                    },
                )
                .unwrap();
            let row = data.rooms[0]
                .messages
                .iter()
                .find(|m| m.remote_id.as_deref() == Some(&remote))
                .unwrap();
            let pin = GroupReplyScope::capture(&data, group)
                .unwrap()
                .pin(row)
                .unwrap();
            let cues = presented_handoffs(&data, &credentials, &pin, row);
            assert_eq!(cues.len(), count);
            if let Some(cue) = cues.first() {
                let draft = cue.resolve(&data, &credentials).unwrap();
                assert_eq!(draft.target().id, beta);
                credentials.set(beta, "fixture-only".into()).unwrap();
                assert!(cue.resolve(&data, &credentials).is_err());
                credentials.remove(beta);
            }
        }
        let row = data.rooms[0]
            .messages
            .iter()
            .find(|m| m.remote_id.as_deref() == Some("fixture-0"))
            .unwrap();
        let pin = GroupReplyScope::capture(&data, group)
            .unwrap()
            .pin(row)
            .unwrap();
        let cue = presented_handoffs(&data, &credentials, &pin, row)
            .pop()
            .unwrap();
        data.remove_owned_member(group, author).unwrap();
        data.add_owned_member(group, author).unwrap();
        assert!(cue.resolve(&data, &credentials).is_err());
        let row = data.rooms[0]
            .messages
            .iter()
            .find(|m| m.remote_id.as_deref() == Some("fixture-0"))
            .unwrap();
        let pin = GroupReplyScope::capture(&data, group)
            .unwrap()
            .pin(row)
            .unwrap();
        assert!(presented_handoffs(&data, &credentials, &pin, row).is_empty());
        assert!(data.rooms[0].queue.is_empty() && data.rooms[0].active.is_none());
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod group_code_copy_tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn native_public_group_code_copy_does_not_expose_retained_dm() {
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
        let a = Account::new(
            "Code author",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let b = Account::new(
            "Second member",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let (member, other) = (a.id, b.id);
        data.add_account(a).unwrap();
        data.add_account(b).unwrap();
        let private = data
            .append(
                member,
                Message::new(
                    Role::Assistant,
                    "```txt\nPRIVATE RETAINED DM\n```".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        let group = data
            .create_owned_room("Code group", vec![member, other], RoomMode::Manual)
            .unwrap();
        let source = "Public prefix.\n\n```txt\nAnother block\n```\n\n```rust\nlet text = \"日本語\";\n  // indented\n```";
        let start = source.find("```rust").unwrap();
        let range = start..source.len();
        let expected = "let text = \"日本語\";\n  // indented";
        let public = Message::new(
            Role::Assistant,
            source.into(),
            Some(member),
            Delivery::Accepted,
        )
        .unwrap();
        let id = public.id;
        let unknown = Message::new(
            Role::Assistant,
            "```txt\nUnknown delivery\n```".into(),
            Some(other),
            Delivery::Unknown,
        )
        .unwrap();
        let unknown_id = unknown.id;
        data.rooms[0].messages.extend([public, unknown]);
        store.save(&data).unwrap();
        let baseline = std::fs::read(&path).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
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
        let window = cx.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate(Selection::Room(group), w, cx);
                // Synthetic no-credential fixture: no group watch/request.
                v.group_watch = None;
                v.room_history_limits.insert(member, 20);
                cx.notify();
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            let capture = |v: &View| GroupCodePin {
                row: gallery::GroupReplyScope::capture(&v.data, group)
                    .unwrap()
                    .pin(&v.data.rooms[0].messages[0])
                    .unwrap(),
                route_generation: v.profile_switch_route_generation,
                settings_generation: v.app_settings_scope_generation,
            };
            w.render_frame(cx);
            assert!(
                w.try_find(SharedString::from(format!("group-retained-row-{private}")))
                    .is_some()
            );
            assert!(
                w.try_find(SharedString::from(format!("group-copy-code-{private}-0")))
                    .is_none()
            );
            assert!(
                w.try_find(SharedString::from(format!(
                    "group-copy-code-{unknown_id}-0"
                )))
                .is_none()
            );
            let button = SharedString::from(format!("group-copy-code-{id}-{start}"));
            for _ in 0..12 {
                if w.try_find(button.clone()).is_some_and(|r| r.visible()) {
                    break;
                }
                w.scroll(
                    "messages",
                    ScrollDelta::Pixels(point(px(0.), px(-180.))),
                    cx,
                );
            }
            assert!(w.find(button.clone()).visible());
            let old = capture(view.read(cx));
            w.click(button, cx);
            assert_eq!(
                cx.read_from_clipboard().and_then(|c| c.text()).as_deref(),
                Some(expected)
            );
            view.update(cx, |v, cx| {
                assert!(!v.copy_group_code(&old, start + 1..source.len(), w, cx));
                v.navigate(Selection::Workspace, w, cx);
                v.navigate(Selection::Room(group), w, cx);
                v.group_watch = None;
                assert!(!v.copy_group_code(&old, range.clone(), w, cx));
                let epoch_pin = capture(v);
                v.data.remove_owned_member(group, other).unwrap();
                v.data.add_owned_member(group, other).unwrap();
                assert!(!v.copy_group_code(&epoch_pin, range.clone(), w, cx));
                let fresh = capture(v);
                v.data.rooms[0].messages[0].text.push_str("\nChanged");
                assert!(!v.copy_group_code(&fresh, range.clone(), w, cx));
                assert!(v.credentials.is_empty() && v.busy.is_empty() && v.group_watch.is_none());
            });
            assert_eq!(
                cx.read_from_clipboard().and_then(|c| c.text()).as_deref(),
                Some(expected)
            );
        })
        .unwrap();
        assert_eq!(std::fs::read(path).unwrap(), baseline);
    }
}

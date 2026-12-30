//! One active direct transcript's retained viewport. The snapshot remains
//! View-owned. Immutable render data is refreshed only when exact local
//! message contents change; no provider, disk, or group route is invoked.
use super::*;
use conclave::{
    direct_chronology::{self, RowChronology},
    dot_option_picker::{ObservedSelection, PassiveOptionPicker},
    dot_option_send::{OptionSendCardState, OptionSendState},
    schedule::DirectRunProvenance,
};
use gpui_kit::{
    base::ColorTokens,
    component::{
        ActiveTheme as _,
        message_scroller::{MessageScroller, MessageScrollerState},
    },
};

pub(super) const VIRTUAL_THRESHOLD: usize = 256;
#[derive(Clone, Copy)]
pub(super) enum ScrollRequest {
    Message(Id),
    Position { message: Id, offset: Pixels },
    Start,
}

/// Identity of the last bounded eager transcript. The stock ScrollHandle
/// reports indices in that old layout, not the newly prepended transcript.
pub(super) struct EagerMap {
    account: Account,
    scroll_generation: Id,
    navigation: Id,
    settings: Id,
    rows: Vec<Id>,
}
impl EagerMap {
    pub(super) fn capture(
        view: &View,
        account: &Account,
        query: &str,
        filter: bool,
    ) -> Option<Self> {
        let messages = view.data.messages(account.id);
        if messages.is_empty() || messages.len() > VIRTUAL_THRESHOLD {
            return None;
        }
        let hits = filter.then(|| {
            current_direct_message_hits(&view.data, account.id, query)
                .into_iter()
                .collect::<BTreeSet<_>>()
        });
        let rows = messages
            .iter()
            .filter(|m| hits.as_ref().is_none_or(|hits| hits.contains(&m.id)))
            .map(|m| m.id)
            .collect::<Vec<_>>();
        if rows.is_empty() || rows.iter().copied().collect::<BTreeSet<_>>().len() != rows.len() {
            return None;
        }
        Some(Self {
            account: account.clone(),
            scroll_generation: view.direct_scroll_generation,
            navigation: view.profile_switch_route_generation,
            settings: view.app_settings_scope_generation,
            rows,
        })
    }

    pub(super) fn same_unfiltered_source(&self, view: &View, account: &Account) -> bool {
        &self.account == account
            && self.scroll_generation == view.direct_scroll_generation
            && self.navigation == view.profile_switch_route_generation
            && self.settings == view.app_settings_scope_generation
            && view
                .data
                .messages(account.id)
                .iter()
                .map(|m| m.id)
                .eq(self.rows.iter().copied())
    }

    pub(super) fn anchor(&self, view: &View, account: &Account) -> Option<ScrollRequest> {
        if &self.account != account
            || self.scroll_generation != view.direct_scroll_generation
            || self.navigation != view.profile_switch_route_generation
            || self.settings != view.app_settings_scope_generation
            || view.direct_search_scroll.children_count() != self.rows.len()
        {
            return None;
        }
        let (index, distance) = view.direct_search_scroll.logical_scroll_top();
        Some(ScrollRequest::Position {
            message: *self.rows.get(index)?,
            // ScrollHandle reports child top minus viewport top (negative
            // inside an item); ListOffset reports positive pixels into it.
            offset: (-distance).max(px(0.)),
        })
    }
}

/// Settings is a temporary center view, not a navigation to another chat.
/// Retain only the exact local viewport; this pin grants no chat action.
pub(super) struct SettingsScrollPin {
    account: Account,
    navigation: Id,
    scroll: Id,
    credential: Option<Id>,
    lifecycle: Option<Id>,
}
impl SettingsScrollPin {
    pub(super) fn capture(view: &View) -> Option<Self> {
        let account = view.direct_search_account()?;
        if view.room_creating
            || (account.provider == Provider::Dot && view.dot_pane == DotPane::Native)
            || !view.virtual_direct.as_ref()?.matches(account)
        {
            return None;
        }
        Some(Self {
            account: account.clone(),
            navigation: view.profile_switch_route_generation,
            scroll: view.direct_scroll_generation,
            credential: view.credentials.generation(account.id),
            lifecycle: view.data.account_lifecycle_revision(account.id).ok()?,
        })
    }

    pub(super) fn current(&self, view: &View) -> bool {
        view.direct_search_account() == Some(&self.account)
            && !view.room_creating
            && !(self.account.provider == Provider::Dot && view.dot_pane == DotPane::Native)
            && self.navigation == view.profile_switch_route_generation
            && self.scroll == view.direct_scroll_generation
            && self.credential == view.credentials.generation(self.account.id)
            && view.data.account_lifecycle_revision(self.account.id).ok() == Some(self.lifecycle)
            && view
                .virtual_direct
                .as_ref()
                .is_some_and(|t| t.matches(&self.account))
    }
}

/// A single coherent, borrowed model/search projection. Only the retained
/// timeline copies messages, author names or query text when they change.
pub(super) struct DirectProjection<'a> {
    snapshot: &'a Snapshot,
    messages: &'a [Message],
    authors: BTreeMap<Id, &'a str>,
    avatars: account_avatar_ui::AvatarCache,
    query: &'a str,
    filter: bool,
    current: Option<Id>,
    request: Option<ScrollRequest>,
    reply_buttons: Option<bool>,
}
impl<'a> DirectProjection<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        snapshot: &'a Snapshot,
        messages: &'a [Message],
        authors: BTreeMap<Id, &'a str>,
        avatars: account_avatar_ui::AvatarCache,
        query: &'a str,
        filter: bool,
        current: Option<Id>,
        request: Option<ScrollRequest>,
        reply_buttons: Option<bool>,
    ) -> Self {
        Self {
            snapshot,
            messages,
            authors,
            avatars,
            query,
            filter,
            current,
            request,
            reply_buttons,
        }
    }
}

fn requested_match(hits: &[Id], requested: Option<Id>) -> Option<Id> {
    requested
        .filter(|id| hits.contains(id))
        .or_else(|| hits.first().copied())
}

pub(super) struct DirectTimeline {
    account: Account,
    state: Entity<MessageScrollerState>,
    layout_revision: std::cell::Cell<Id>,
    messages: Arc<[Message]>,
    indices: Arc<[usize]>,
    chronology: Arc<[RowChronology]>,
    authors: Arc<BTreeMap<Id, String>>,
    avatars: account_avatar_ui::AvatarCache,
    replies: Arc<BTreeMap<Id, conclave::dot_reply::ReplyDisplay>>,
    option_picker_ids: Arc<BTreeSet<Id>>,
    option_send_states: Arc<BTreeMap<Id, OptionSendCardState>>,
    schedule_provenance: Arc<BTreeMap<Id, DirectRunProvenance>>,
    filter: bool,
    query: String,
    hits: Vec<Id>,
    current: Option<Id>,
    rich_start: usize,
    reply_buttons: Option<bool>,
    #[cfg(test)]
    full_projection_builds: usize,
}

fn project_direct_rows(
    index: &conclave::dot_tombstone::DirectDeletionIndex<'_>,
    raw: &[Message],
) -> Arc<[Message]> {
    raw.iter()
        .map(|m| conclave::export::current_direct_transcript_row(index, m).into_owned())
        .collect::<Vec<_>>()
        .into()
}
fn direct_projection_matches(
    index: &conclave::dot_tombstone::DirectDeletionIndex<'_>,
    raw: &[Message],
    current: &[Message],
) -> bool {
    raw.len() == current.len()
        && raw.iter().zip(current).all(|(raw, projected)| {
            conclave::export::current_direct_transcript_row(index, raw).as_ref() == projected
        })
}

fn index_of(messages: &[Message], indices: &[usize], id: Id) -> Option<usize> {
    indices
        .iter()
        .position(|&index| messages.get(index).is_some_and(|message| message.id == id))
}
fn indices_for(messages: &[Message], filter: bool, hits: &[Id]) -> Arc<[usize]> {
    if !filter {
        return (0..messages.len()).collect::<Vec<_>>().into();
    }
    let hits: BTreeSet<_> = hits.iter().copied().collect();
    messages
        .iter()
        .enumerate()
        .filter_map(|(i, m)| hits.contains(&m.id).then_some(i))
        .collect::<Vec<_>>()
        .into()
}
fn chronology_for(messages: &[Message], indices: &[usize]) -> Arc<[RowChronology]> {
    direct_chronology::project(indices.iter().map(|&index| &messages[index]))
        .map(|(_, metadata)| metadata)
        .collect::<Vec<_>>()
        .into()
}
impl DirectTimeline {
    pub(super) fn matches(&self, account: &Account) -> bool {
        &self.account == account
    }
    pub(super) fn new(
        account: Account,
        projection: DirectProjection<'_>,
        eager_anchor: Option<ScrollRequest>,
        fresh_tail: bool,
        cx: &mut Context<View>,
    ) -> Self {
        let DirectProjection {
            snapshot,
            messages,
            authors,
            avatars,
            query,
            filter,
            current,
            request,
            reply_buttons,
        } = projection;
        let deletion_index = snapshot.dot_direct_deletion_index(account.id);
        let projected = project_direct_rows(&deletion_index, messages);
        let messages = projected.as_ref();
        let hits = direct_message_hits(messages, query);
        let current = requested_match(&hits, current);
        let indices = indices_for(messages, filter, &hits);
        let chronology = chronology_for(messages, &indices);
        let state = cx.new(|cx| MessageScrollerState::new(indices.len(), cx));
        let rich_start = conclave_markdown::rich_start(messages);
        let replies = Arc::new(conclave::dot_reply::direct_labels(snapshot, account.id));
        let (option_picker_ids, option_send_states) =
            conclave::dot_option_send::direct_option_cards(snapshot, account.id).into_parts();
        let schedule_provenance = Arc::new(conclave::schedule::direct_run_provenance(
            snapshot, account.id,
        ));
        let result = Self {
            account,
            state,
            layout_revision: std::cell::Cell::new(Id::new_v4()),
            messages: projected,
            indices,
            chronology,
            authors: Arc::new(
                authors
                    .into_iter()
                    .map(|(id, name)| (id, name.to_owned()))
                    .collect(),
            ),
            replies,
            avatars,
            option_picker_ids: Arc::new(option_picker_ids),
            option_send_states: Arc::new(option_send_states),
            schedule_provenance,
            filter,
            query: query.to_owned(),
            hits,
            current,
            rich_start,
            reply_buttons,
            #[cfg(test)]
            full_projection_builds: 1,
        };
        // Explicit Find wins. A same-route transition keeps the last
        // visible eager row; only a fresh ordinary Dot route starts at tail.
        let eager_anchor = eager_anchor.filter(|anchor| {
            matches!(anchor, ScrollRequest::Position { message, .. }
                if index_of(&result.messages, &result.indices, *message).is_some())
        });
        let explicit = request
            .or(eager_anchor)
            .or(current.map(ScrollRequest::Message));
        if fresh_tail && explicit.is_none() {
            result.state.update(cx, |state, cx| state.scroll_to_end(cx));
        } else {
            result.apply_scroll(explicit.or(Some(ScrollRequest::Start)), cx);
        }
        result
    }
    fn apply_scroll(&self, request: Option<ScrollRequest>, cx: &mut Context<View>) {
        let (index, offset) = match request {
            Some(ScrollRequest::Message(id)) => {
                (index_of(&self.messages, &self.indices, id), px(0.))
            }
            Some(ScrollRequest::Position { message, offset }) => {
                (index_of(&self.messages, &self.indices, message), offset)
            }
            Some(ScrollRequest::Start) => (Some(0), px(0.)),
            None => return,
        };
        if let Some(index) = index.filter(|&i| i < self.indices.len()) {
            self.state.update(cx, |state, cx| {
                state.scroll_to_offset(
                    ListOffset {
                        item_ix: index,
                        offset_in_item: offset,
                    },
                    cx,
                );
            });
        }
    }
    pub(super) fn sync(&mut self, projection: DirectProjection<'_>, cx: &mut Context<View>) {
        let DirectProjection {
            snapshot,
            messages,
            authors,
            avatars,
            query,
            filter,
            current,
            request,
            reply_buttons,
        } = projection;
        let deletion_index = snapshot.dot_direct_deletion_index(self.account.id);
        let source_changed = !direct_projection_matches(&deletion_index, messages, &self.messages);
        let next_messages = if source_changed {
            #[cfg(test)]
            {
                self.full_projection_builds += 1;
            }
            project_direct_rows(&deletion_index, messages)
        } else {
            self.messages.clone()
        };
        let messages = next_messages.as_ref();
        let query_changed = self.query != query;
        let avatars_changed = !self.avatars.same(&avatars);
        let reply_buttons_changed = self.reply_buttons != reply_buttons;
        let filter_changed = self.filter != filter || (filter && query_changed);
        let authors_changed = !self
            .authors
            .iter()
            .map(|(id, name)| (*id, name.as_str()))
            .eq(authors.iter().map(|(id, name)| (*id, *name)));
        // Reuse exact UUID matches unless their input text or query changed.
        // The same results drive both projection and search toolbar.
        let refreshed_hits =
            (source_changed || query_changed).then(|| direct_message_hits(messages, query));
        let hits = refreshed_hits.as_deref().unwrap_or(&self.hits);
        let current = requested_match(hits, current);
        // Current raw owner, identities and tombstones, not merely the
        // redacted immutable projection. A conflicting third row can change
        // the card eligibility with no change to the card's own contents.
        let (next_picker_ids, next_option_send_states) =
            conclave::dot_option_send::direct_option_cards(snapshot, self.account.id).into_parts();
        let picker_ids_changed = self.option_picker_ids.as_ref() != &next_picker_ids;
        let option_send_states_changed =
            self.option_send_states.as_ref() != &next_option_send_states;
        // The retained ledger changes independently from the message bytes.
        let next_schedule_provenance =
            conclave::schedule::direct_run_provenance(snapshot, self.account.id);
        let schedule_provenance_changed =
            self.schedule_provenance.as_ref() != &next_schedule_provenance;
        if !source_changed
            && !picker_ids_changed
            && !option_send_states_changed
            && !schedule_provenance_changed
            && !filter_changed
            && !authors_changed
            && !avatars_changed
            && !reply_buttons_changed
            && self.current == current
        {
            if query_changed {
                self.query = query.to_owned();
            }
            if let Some(hits) = refreshed_hits {
                self.hits = hits;
            }
            self.apply_scroll(request, cx);
            return;
        }
        let next_replies = if source_changed {
            Arc::new(conclave::dot_reply::direct_labels(
                snapshot,
                self.account.id,
            ))
        } else {
            self.replies.clone()
        };
        let next_indices = if source_changed || filter_changed {
            indices_for(messages, filter, hits)
        } else {
            self.indices.clone()
        };
        let next_chronology = if source_changed || filter_changed {
            chronology_for(messages, &next_indices)
        } else {
            self.chronology.clone()
        };
        let next_rich = if source_changed {
            conclave_markdown::rich_start(messages)
        } else {
            self.rich_start
        };
        let old_len = self.indices.len();
        let next_len = next_indices.len();
        let old_current = self.current;
        let (following, offset) = {
            let state = self.state.read(cx);
            (state.is_following_tail(), state.logical_scroll_top())
        };
        let anchor = self
            .indices
            .get(offset.item_ix)
            .and_then(|&i| self.messages.get(i))
            .map(|m| m.id);
        // Exact row equality includes content, previous-run grouping, rich/plain
        // threshold and presentation author map. Never diff just count or IDs.
        let same_geometry = |old_ix: usize, new_ix: usize| {
            let old = self.indices[old_ix];
            let new = next_indices[new_ix];
            !authors_changed
                && !reply_buttons_changed
                && self.messages[old] == next_messages[new]
                // The source can be unchanged while its local quote target
                // is updated/deleted. Remeasure/paint that dependent row.
                && self.replies.get(&self.messages[old].id)==next_replies.get(&next_messages[new].id)
                && self.option_picker_ids.contains(&self.messages[old].id) == next_picker_ids.contains(&next_messages[new].id)
                && self.option_send_states.get(&self.messages[old].id)==next_option_send_states.get(&next_messages[new].id)
                && self.schedule_provenance.get(&self.messages[old].id) == next_schedule_provenance.get(&next_messages[new].id)
                // A new visible predecessor can change the date divider or
                // sender run without changing this message's own content.
                && self.chronology[old_ix] == next_chronology[new_ix]
                && (old == 0) == (new == 0)
                && (old >= self.rich_start) == (new >= next_rich)
        };
        // A photo changes pixels but never the fixed 28px avatar slot.
        // Repaint that row, preserving its exact reading offset.
        let equal = |old_ix: usize, new_ix: usize| {
            let old = self.indices[old_ix];
            let new = next_indices[new_ix];
            same_geometry(old_ix, new_ix)
                && (!avatars_changed
                    || self.messages[old].role != Role::Assistant
                    || self.messages[old].final_deliverable
                    || !self.chronology[old_ix].first_in_run
                    || self
                        .avatars
                        .visual(self.messages[old].member.unwrap_or(self.account.id))
                        == avatars.visual(next_messages[new].member.unwrap_or(self.account.id)))
        };
        let prefix = (0..old_len.min(next_len))
            .take_while(|&i| equal(i, i))
            .count();
        let suffix = (0..(old_len - prefix).min(next_len - prefix))
            .take_while(|&i| equal(old_len - 1 - i, next_len - 1 - i))
            .count();
        let changed = prefix != old_len || prefix != next_len;
        let keep_anchor = anchor
            .and_then(|id| index_of(&next_messages, &next_indices, id))
            .map(|i| {
                let unchanged = offset.item_ix < old_len && same_geometry(offset.item_ix, i);
                (i, unchanged)
            });
        self.messages = next_messages;
        self.avatars = avatars;
        self.replies = next_replies;
        if picker_ids_changed {
            self.option_picker_ids = Arc::new(next_picker_ids);
        }
        if option_send_states_changed {
            self.option_send_states = Arc::new(next_option_send_states);
        }
        if schedule_provenance_changed {
            self.schedule_provenance = Arc::new(next_schedule_provenance);
        }
        self.indices = next_indices;
        self.chronology = next_chronology;
        self.authors = if authors_changed {
            Arc::new(
                authors
                    .into_iter()
                    .map(|(id, name)| (id, name.to_owned()))
                    .collect(),
            )
        } else {
            self.authors.clone()
        };
        self.filter = filter;
        if query_changed {
            self.query = query.to_owned();
        }
        if let Some(hits) = refreshed_hits {
            self.hits = hits;
        }
        self.current = current;
        self.rich_start = next_rich;
        self.reply_buttons = reply_buttons;
        if changed || filter_changed {
            self.layout_revision.set(Id::new_v4());
            self.state.update(cx, |state, cx| {
                // One contiguous splice preserves unmodified measured rows.
                if filter_changed
                    || !state.splice(prefix..old_len - suffix, next_len - prefix - suffix, cx)
                {
                    state.reset(next_len, cx);
                }
                if request.is_none() {
                    if following {
                        state.scroll_to_end(cx);
                    } else if let Some((index, unchanged)) = keep_anchor {
                        if unchanged {
                            state.scroll_to_offset(
                                ListOffset {
                                    item_ix: index,
                                    offset_in_item: offset.offset_in_item,
                                },
                                cx,
                            );
                        } else {
                            state.scroll_to_item(index, cx);
                        }
                    } else if next_len > 0 {
                        state.scroll_to_item(prefix.min(next_len - 1), cx);
                    }
                }
            });
        }
        if old_current != current {
            let repaint = [old_current, current]
                .into_iter()
                .flatten()
                .filter_map(|id| index_of(&self.messages, &self.indices, id))
                .collect::<BTreeSet<_>>();
            self.state.update(cx, |state, cx| {
                for index in repaint {
                    state.remeasure_items(index..index + 1, cx);
                }
            });
        }
        self.apply_scroll(request, cx);
    }
    /// Stock MessageScroller remeasurement preserves the logical item anchor.
    pub(super) fn remeasure_article(&self, id: Id, cx: &mut Context<View>) {
        if let Some(index) = index_of(&self.messages, &self.indices, id) {
            self.layout_revision.set(Id::new_v4());
            self.state.update(cx, |state, cx| {
                state.remeasure_items(index..index + 1, cx);
            });
        }
    }
    /// Already redacted coherent projection for the same render pass.
    /// The owner syncs it from the current immutable snapshot before chat().
    pub(super) fn projected_messages(&self) -> &[Message] {
        &self.messages
    }
    #[cfg(test)]
    pub(super) fn full_projection_builds(&self) -> usize {
        self.full_projection_builds
    }
    pub(super) fn search_hits(&self, query: &str) -> Option<&[Id]> {
        (self.query == query).then_some(self.hits.as_slice())
    }
    pub(super) fn render(
        &self,
        reply_action: Option<super::reply_send::ReplyRowAction>,
        copy_action: Option<super::direct_copy::CopyRowAction>,
        new_observed: Option<String>,
        tail_measure: Option<AnyElement>,
    ) -> impl IntoElement {
        let messages = self.messages.clone();
        let indices = self.indices.clone();
        let chronology = self.chronology.clone();
        let authors = self.authors.clone();
        let avatars = self.avatars.clone();
        let account_id = self.account.id;
        let replies = self.replies.clone();
        let picker_ids = self.option_picker_ids.clone();
        let option_send_states = self.option_send_states.clone();
        let schedule_provenance = self.schedule_provenance.clone();
        let fallback = self.account.name.clone();
        let current = self.current;
        let rich_start = self.rich_start;
        let article_allowed = self.account.provider == Provider::Dot;
        let list_style = div().px(px(32.)).py(px(24.)).style().clone();
        let row_style = div().pb_0().style().clone();
        v_flex()
            .id("messages")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .test_support()
            .child(
                MessageScroller::new(
                    "direct-timeline",
                    self.state.clone(),
                    move |visible_index, _, cx| {
                        let Some(&index) = indices.get(visible_index) else {
                            return div().into_any_element();
                        };
                        let Some(message) = messages.get(index) else {
                            return div().into_any_element();
                        };
                        let name = message
                            .member
                            .and_then(|id| authors.get(&id))
                            .unwrap_or(&fallback);
                        v_flex()
                            .w_full()
                            .items_center()
                            .child(render_row(
                                message,
                                index,
                                chronology[visible_index],
                                current,
                                rich_start,
                                name,
                                &avatars,
                                account_id,
                                cx.theme().color_tokens(),
                                replies.get(&message.id),
                                current_picker_for_row(message, &picker_ids),
                                option_send_states.get(&message.id).copied(),
                                schedule_provenance.get(&message.id).copied(),
                                reply_action.as_ref(),
                                copy_action.as_ref(),
                                article_allowed,
                            ))
                            .into_any_element()
                    },
                )
                .with_list_style(list_style)
                .with_row_style(row_style)
                .with_jump_button_renderer(move |button| {
                    if let Some(label) = new_observed {
                        button
                            .label(label.clone())
                            .tooltip(format!("Jump to latest · {label}"))
                            .accessibility_label(format!("Jump to latest · {label}"))
                    } else {
                        button
                    }
                })
                .with_jump_button_transition(std::time::Duration::ZERO)
                .size_full(),
            )
            .when_some(tail_measure, |view, element| view.relative().child(element))
    }
    pub(super) fn matches_current_projection(
        &self,
        snapshot: &Snapshot,
        account: &Account,
    ) -> bool {
        !self.filter
            && self.matches(account)
            && direct_projection_matches(
                &snapshot.dot_direct_deletion_index(account.id),
                snapshot.messages(account.id),
                &self.messages,
            )
    }
    pub(super) fn layout_revision(&self) -> Id {
        self.layout_revision.get()
    }
    pub(super) fn scroller(&self) -> &Entity<MessageScrollerState> {
        &self.state
    }
    #[cfg(test)]
    pub(super) fn state(&self) -> &Entity<MessageScrollerState> {
        &self.state
    }
    #[cfg(test)]
    pub(super) fn ids(&self) -> Vec<Id> {
        self.indices.iter().map(|&i| self.messages[i].id).collect()
    }
    #[cfg(test)]
    pub(super) fn weak_messages(&self) -> std::sync::Weak<[Message]> {
        Arc::downgrade(&self.messages)
    }
}

/// Literal passive card; no actionable controls or markdown/link rendering.
pub(super) fn render_elicitation(
    id: Id,
    card: &conclave::dot_elicitation::PassiveElicitation,
    colors: ColorTokens,
) -> impl IntoElement {
    v_flex()
        .id(SharedString::from(format!("dot-elicitation-{id}")))
        .min_w_0()
        .w_full()
        .gap_1()
        .p_2()
        .border_1()
        .border_color(colors.border)
        .rounded(px(6.))
        .children(
            card.display_lines()
                .into_iter()
                .enumerate()
                .map(|(index, line)| {
                    div()
                        .text_xs()
                        .when(index == 0, |d| d.font_weight(FontWeight::MEDIUM))
                        .child(line.clone().test_text(line))
                }),
        )
        .test_support()
}
/// Only core-validated current Direct row IDs may reach the passive card.
/// Labels are taken from the same coherent, already projected message; no
/// duplicate label cache, historical route fallback, or presentation heuristic.
pub(super) fn current_picker_for_row<'a>(
    message: &'a Message,
    eligible: &BTreeSet<Id>,
) -> Option<&'a PassiveOptionPicker> {
    if !eligible.contains(&message.id) {
        return None;
    }
    message
        .dot_observation
        .as_ref()?
        .option_picker
        .as_ref()
        .filter(|picker| !matches!(picker, PassiveOptionPicker::Cleared))
}

/// Plain, wrapping observed facts. No hover/focus or choice/button semantics.
fn render_passive_option_picker(
    id: Id,
    picker: &PassiveOptionPicker,
    inspect: Option<Button>,
    choose: Option<Button>,
    send_state: Option<OptionSendCardState>,
    colors: ColorTokens,
) -> impl IntoElement {
    let (status, labels): (String, &[String]) = match picker {
        PassiveOptionPicker::Observed { labels, selection } => {
            let status = match selection {
                ObservedSelection::NoSelectionObserved => {
                    "No selection observed on this card".into()
                }
                ObservedSelection::Answered { index } => {
                    format!("Selection observed: option {}", usize::from(*index) + 1)
                }
                ObservedSelection::Closed => "Closed question observed".into(),
            };
            (status, labels)
        }
        PassiveOptionPicker::Unsupported => ("Options unavailable or ambiguous".into(), &[]),
        PassiveOptionPicker::Cleared => (String::new(), &[]),
    };
    v_flex()
        .id(SharedString::from(format!("dot-option-picker-{id}")))
        .min_w_0()
        .w_full()
        .gap_1()
        .p_2()
        .border_1()
        .border_color(colors.border)
        .rounded(px(6.))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .child("Observed options (read-only)".test_text("Observed options (read-only)")),
        )
        .child(
            div()
                .text_xs()
                .text_color(colors.muted_foreground)
                .child(status.clone().test_text(status)),
        )
        .children(labels.iter().enumerate().map(|(index, label)| {
            let line = format!("Option {}: {label}", index + 1);
            div()
                .min_w_0()
                .text_xs()
                .child(line.clone().test_text(line))
        }))
        .when_some(
            send_state.and_then(|state| match state {
                OptionSendCardState::Available => None,
                OptionSendCardState::Recorded(OptionSendState::Claimed) => {
                    Some("Attempt reserved locally; no new submission.")
                }
                OptionSendCardState::Recorded(OptionSendState::Unknown) => {
                    Some("Previous attempt unconfirmed; this question can’t be sent again here.")
                }
            }),
            |card, text| {
                card.child(
                    div()
                        .text_xs()
                        .text_color(colors.muted_foreground)
                        .child(text.test_text(text)),
                )
            },
        )
        .when(inspect.is_some() || choose.is_some(), |card| {
            card.child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .flex_wrap()
                    .children(inspect)
                    .children(choose),
            )
        })
        .test_support()
}

fn render_reply(
    id: Id,
    reply: &conclave::dot_reply::ReplyDisplay,
    colors: ColorTokens,
) -> impl IntoElement {
    v_flex()
        .id(SharedString::from(format!("dot-reply-{id}")))
        .min_w_0()
        .w_full()
        .gap_1()
        .p_2()
        .rounded(px(6.))
        .border_1()
        .border_color(colors.border)
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .child(reply.label().to_owned().test_text(reply.label())),
        )
        .when_some(reply.snippet(), |p, snippet| {
            p.child(div().text_xs().child(snippet.to_owned().test_text(snippet)))
        })
        .test_support()
}
#[allow(clippy::too_many_arguments)]
pub(super) fn render_row(
    m: &Message,
    index: usize,
    chronology: RowChronology,
    current: Option<Id>,
    rich_start: usize,
    author_name: &str,
    avatars: &account_avatar_ui::AvatarCache,
    account_id: Id,
    colors: ColorTokens,
    reply: Option<&conclave::dot_reply::ReplyDisplay>,
    option_picker: Option<&PassiveOptionPicker>,
    option_send_state: Option<OptionSendCardState>,
    schedule_provenance: Option<DirectRunProvenance>,
    reply_action: Option<&super::reply_send::ReplyRowAction>,
    copy_action: Option<&super::direct_copy::CopyRowAction>,
    article_allowed: bool,
) -> impl IntoElement {
    let author = match m.role {
        Role::User => "You",
        Role::System => "System",
        Role::Assistant => author_name,
    }
    .to_owned();
    let assistant = m.role == Role::Assistant;
    let user = m.role == Role::User;
    let first_in_run = chronology.first_in_run;
    // BotArk ChatMessage roles are user/bot. System notices are not chat
    // messages. For actual visible rows use exactly the retained timestamp,
    // including the tombstone's intentionally preserved recorded time.
    let recorded_clock = (m.role != Role::System)
        .then(|| direct_chronology::recorded_clock(m.created_at_ms))
        .flatten();
    // One digest shared by the card header and ordinary footer actions.
    let actions = copy_action.and_then(|action| action.pin(m).map(|pin| (action, pin)));
    let quote = copy_action
        .and_then(|action| action.quote_text_button(m, actions.as_ref().map(|(_, pin)| pin)));
    let task_inspect = copy_action
        .and_then(|action| action.task_inspect_button(m, actions.as_ref().map(|(_, pin)| pin)));
    let option_inspect = option_picker.and_then(|_| {
        copy_action.and_then(|action| {
            action.option_inspect_button(m, actions.as_ref().map(|(_, pin)| pin))
        })
    });
    let option_choose = (cfg!(target_os = "linux")
        && option_picker.is_some()
        && option_send_state == Some(OptionSendCardState::Available))
    .then(|| {
        copy_action.map(|action| action.option_send_button(m, actions.as_ref().map(|(_, pin)| pin)))
    })
    .flatten();
    // Keep card geometry when an overlay temporarily hides its actions.
    // The actual row/pin is still required by every actionable control.
    let article = if article_allowed
        && assistant
        && m.delivery == Delivery::Accepted
        && m.text != conclave::export::REMOTE_DELETED_NOTICE
    {
        conclave::article::classify(&m.text)
    } else {
        None
    };
    let message_row = h_flex()
        .w_full()
        .max_w(px(796.))
        .min_w_0()
        .gap(px(10.))
        .items_start()
        .mt(px(if chronology.divider.is_some() {
            0.
        } else if first_in_run && index > 0 {
            12.
        } else if index > 0 {
            4.
        } else {
            0.
        }))
        .when(assistant && !m.final_deliverable, |row| {
            row.child(
                div()
                    .w(px(28.))
                    .flex_shrink_0()
                    .mt(px(2.))
                    .when(first_in_run, |avatar| {
                        avatar.child(
                            div()
                                .id(SharedString::from(format!("chat-run-avatar-{}", m.id)))
                                .child(
                                    avatars.avatar(Some(m.member.unwrap_or(account_id)),author.clone())
                                        .with_size(px(28.)),
                                )
                                .test_support(),
                        )
                    }),
            )
        })
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .items_start()
                .when(user, |column| column.items_end())
                .when(m.role == Role::System, |column| column.items_center())
                .child(
                    v_flex()
                        .id(SharedString::from(format!("chat-message-{}", m.id)))
                        .min_w_0()
                        .max_w(relative(if m.final_deliverable {
                            1.0
                        } else if article.is_some() {
                            0.82
                        } else {
                            0.78
                        }))
                        .when(m.final_deliverable || article.is_some(), |bubble| {
                            bubble.w_full()
                        })
                        .px(px(14.))
                        .py(px(8.))
                        .rounded(px(18.))
                        .border_1()
                        .border_color(colors.border)
                        .when(m.final_deliverable, |bubble| {
                            bubble.border_1().border_color(colors.primary)
                        })
                        .when(current == Some(m.id), |bubble| {
                            bubble.border_2().border_color(colors.ring).child(
                                div()
                                    .id("direct-search-current")
                                    .text_xs()
                                    .child("Current search match")
                                    .test_support(),
                            )
                        })
                        .bg(if user {
                            colors.secondary
                        } else {
                            colors.surface
                        })
                        .text_color(if user {
                            colors.secondary_foreground
                        } else {
                            colors.surface_foreground
                        })
                        .gap_1()
                        .when_some(reply, |p, reply| p.child(render_reply(m.id, reply, colors)))
                        .child(if let Some(meta) = article {
                            super::direct_article::render_card(
                                actions.as_ref().map(|(action, pin)| (*action, pin)),
                                m,
                                meta,
                                index >= rich_start,
                                colors,
                            )
                            .into_any_element()
                        } else if assistant
                            && index >= rich_start
                            && m.text != conclave::export::REMOTE_DELETED_NOTICE
                        {
                            conclave_markdown::render_direct(
                                &m.text, colors, colors.surface_foreground,
                                actions.as_ref().map(|(action,pin)| (*action,pin)),
                            ).into_any_element()
                        } else {
                            div()
                                .text_size(px(14.))
                                .line_height(px(24.))
                                .child(m.text.clone().test_text(m.text.clone()))
                                .into_any_element()
                        })
                        .when_some(m.dot_observation.as_ref(), |p, metadata| {
                            p.children(metadata.display_lines().into_iter().enumerate().map(
                                |(line_id, line)| {
                                    div()
                                        .id(SharedString::from(format!(
                                            "dot-observation-label-{}-{line_id}",
                                            m.id
                                        )))
                                        .text_xs()
                                        .text_color(colors.muted_foreground)
                                        .child(line.clone().test_text(line))
                                        .test_support()
                                },
                            ))
                        })
                        .when_some(task_inspect, |p, button| p.child(button))
                        .when_some(
                            m.dot_observation
                                .as_ref()
                                .and_then(|o| o.elicitation.as_ref())
                                .filter(|e| {
                                    !matches!(
                                        e,
                                        conclave::dot_elicitation::PassiveElicitation::Cleared
                                    )
                                }),
                            |p, card| p.child(render_elicitation(m.id, card, colors)),
                        )
                        .when_some(option_picker, |p, picker| p.child(render_passive_option_picker(m.id, picker, option_inspect, option_choose, option_send_state, colors)))
                        .children(m.dot_attachments.iter().map(|att| {
                            h_flex().gap_2().flex_wrap().items_center().child(div()
                                .text_xs()
                                .text_color(colors.muted_foreground)
                                .child(format!(
                                    "Remote attachment: {} • {} • {}",
                                    att.name.as_deref().unwrap_or("unnamed"),
                                    att.mime_type.as_deref().unwrap_or("unknown type"),
                                    att.file_id
                                        .as_deref()
                                        .or(att.attachment_id.as_deref())
                                        .unwrap_or("unidentified")
                                )))
                                .when_some(copy_action.and_then(|action|action.attachment_actions(m,att)),|row,button|row.child(button))
                        }))
                        .when_some(m.dot_file_upload.as_ref(), |p, journal| {
                            p.when(journal.reply_intent.is_some(), |p| {
                                let label = if m.delivery == Delivery::Unknown {
                                    "Reviewed reply with generic files · Delivery unconfirmed; no automatic retry"
                                } else {
                                    "Reviewed reply with generic files"
                                };
                                p.child(
                                    div()
                                        .id(SharedString::from(format!("reply-files-record-{}", m.id)))
                                        .text_xs()
                                        .text_color(colors.muted_foreground)
                                        .child(label.to_owned().test_text(label.to_owned()))
                                        .test_support(),
                                )
                            })
                            .when(journal.botark_signed_request.is_some(), |p| {
                                let label=if m.delivery==Delivery::Unknown {"Reviewed BotArk signed transport · Delivery unconfirmed; no automatic retry"} else {"Reviewed BotArk signed transport"};
                                p.child(div().id(SharedString::from(format!("signed-files-record-{}",m.id))).text_xs().text_color(colors.muted_foreground).child(label.to_owned().test_text(label.to_owned())).test_support())
                            })
                            .when(m.text.is_empty(), |p| {
                                p.child(
                                    div()
                                        .text_xs()
                                        .text_color(colors.muted_foreground)
                                        .child("Files only (no caption)"),
                                )
                            })
                            .children(journal.files.iter().map(|file| {
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child(format!(
                                        "File: {} • {} • {} bytes • SHA-256 {}",
                                        file.name, file.mime_type, file.bytes, file.sha256
                                    ))
                            }))
                        })
                        .when_some(m.image.as_ref(), |p, image| {
                            p.when(m.text.is_empty(), |p| {
                                p.child(
                                    div()
                                        .text_xs()
                                        .text_color(colors.muted_foreground)
                                        .child("Image only (no caption)"),
                                )
                            })
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .child(format!(
                                        "Image: {}×{} • {} bytes • stored only as metadata",
                                        image.width, image.height, image.bytes
                                    )),
                            )
                        })
                        .test_support(),
                )
                .child(
                    h_flex()
                        .gap_1()
                        .when(quote.is_some() || schedule_provenance.is_some() || recorded_clock.is_some(), |footer| footer.flex_wrap())
                        .px(px(6.))
                        .mt_1()
                        .min_h(px(20.))
                        .text_size(px(11.))
                        .line_height(px(16.))
                        .text_color(colors.muted_foreground)
                        .when_some(schedule_provenance, |footer, provenance| {
                            footer.child(div().id(SharedString::from(format!("direct-schedule-provenance-{}",m.id)))
                                .child(gpui_kit::component::tag::Tag::secondary().small()
                                    .child(provenance.label().test_text(provenance.label())))
                                .test_support())
                        })
                        .when_some(recorded_clock, |footer, clock| {
                            footer.child(div().id(SharedString::from(format!("direct-recorded-clock-{}",m.id)))
                                .flex_shrink_0().child(clock.clone().test_text(clock)).test_support())
                        })
                        .child(div().child(format!("{:?}", m.delivery)))
                        .when_some(
                            actions.as_ref().map(|(action, pin)| action.buttons(pin)),
                            |footer, button| footer.child(button),
                        )
                        .when_some(quote, |footer, button| footer.child(button)),
                )
                .when_some(
                    reply_action.and_then(|action| {
                        let pin = copy_action?.reply_pin(m)?;
                        (m.text != conclave::export::REMOTE_DELETED_NOTICE).then_some((action, pin))
                    }),
                    |column, (action, pin)| {
                        let weak = action.owner.clone();
                        let generation = action.generation;
                        let target = m.id;
                        column.child(
                            Button::new(SharedString::from(format!("reply-to-{target}")))
                                .small()
                                .ghost()
                                .label("Reply")
                                .disabled(!action.enabled)
                                .on_click(move |_, w, app| {
                                    let _ = weak.update(app, |this, cx| {
                                        this.begin_dot_reply(&pin, generation, w, cx)
                                    });
                                }),
                        )
                    },
                ),
        );
    // The divider remains inside this UUID's existing row/measurement.
    // The search and scroll indices therefore still count messages only.
    v_flex()
        .w_full()
        .max_w(px(796.))
        .min_w_0()
        .when_some(chronology.divider, |row, day| {
            let label = day.text();
            row.child(
                div()
                    .id(SharedString::from(format!("chat-day-divider-{}", m.id)))
                    .w_full()
                    .py_2()
                    .child(
                        gpui_kit::component::separator::Separator::horizontal()
                            .label(label.clone())
                            .w_full()
                            .test_text(label),
                    )
                    .test_support(),
            )
        })
        .child(message_row)
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod passive_picker_tests {
    use super::*;
    use gpui_kit::{base::test_support::texts, test::TestWindowExt};
    use serde_json::{Value, json};
    use std::{cell::RefCell, rc::Rc};

    const BODY: &str = "Canonical question body";
    const LABEL_A: &str = "Picker private alpha";
    const LABEL_B: &str = "Picker private beta";
    fn wire(remote: &str, body: &str, picker: Value, revision: &str) -> Value {
        json!({"id":remote,"room_id":"fixture-room","account_user_id":"fixture-dot-member","role":"assistant",
            "created_at":"2026-01-01T00:00:00Z","updated_at":revision,
            "content":{"text":body},"message_metadata":{"option_picker":picker}})
    }
    fn observed(selected: Option<i64>) -> Value {
        let mut picker = json!({"options":[LABEL_A,LABEL_B]});
        if let Some(index) = selected {
            picker["selected"] = json!(index);
        }
        picker
    }
    #[::core::prelude::v1::test]
    fn native_passive_picker_current_direct_only_and_literal_read_only() {
        for retained in [false, true] {
            std::thread::Builder::new()
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise(retained))
                .unwrap()
                .join()
                .unwrap();
        }
    }
    fn exercise(retained: bool) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut account = Account::new(
            "Picker fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some("fixture-profile".into());
        account.remote_room = Some("fixture-room".into());
        let aid = account.id;
        data.add_account(account.clone()).unwrap();
        if retained {
            for n in 0..600 {
                data.append(
                    aid,
                    Message::new(
                        Role::User,
                        format!("Earlier cached row {n}"),
                        None,
                        Delivery::Accepted,
                    )
                    .unwrap(),
                )
                .unwrap();
            }
        }
        let legacy = conclave::dot::normalize_message_for_desktop_fixture(
            &wire(
                "legacy-picker",
                "Legacy body",
                observed(None),
                "2026-01-01T00:00:01Z",
            ),
            "fixture-room",
        )
        .unwrap();
        assert_eq!(legacy.role, Role::Assistant);
        let legacy = data.append(aid, legacy).unwrap();
        let make_row = |picker: Value, revision: &str| {
            conclave::dot::verified_message_for_desktop_fixture(
                &account,
                &wire("picker-row", BODY, picker, revision),
            )
            .unwrap()
        };
        let mid = data
            .append(aid, make_row(observed(None), "2026-01-01T00:00:01Z"))
            .unwrap();
        let anchor = data
            .append(
                aid,
                Message::new(
                    Role::User,
                    "Anchor canonical text".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        if retained {
            for n in 0..20 {
                data.append(
                    aid,
                    Message::new(
                        Role::User,
                        format!("Following row {n}"),
                        None,
                        Delivery::Accepted,
                    )
                    .unwrap(),
                )
                .unwrap();
            }
        }
        assert!(conclave::dot_option_picker::current_direct_picker_ids(&data, aid).contains(&mid));
        assert!(
            !conclave::dot_option_picker::current_direct_picker_ids(&data, aid).contains(&legacy)
        );
        let original = data.clone();
        store.save(&data).unwrap();
        let baseline = std::fs::read(&path).unwrap();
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
                        size: size(
                            px(if retained { 1024. } else { 1440. }),
                            px(if retained { 768. } else { 900. }),
                        ),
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
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        let card = SharedString::from(format!("dot-option-picker-{mid}"));
        let legacy_card = SharedString::from(format!("dot-option-picker-{legacy}"));
        let reveal = |w: &mut Window, cx: &mut App| {
            view.update(cx, |v, cx| {
                if v.direct_search.is_none() {
                    v.toggle_direct_search(aid, w, cx);
                }
                v.direct_search_query
                    .update(cx, |input, cx| input.set_value(BODY, w, cx));
                v.direct_search_changed(cx);
                v.scroll_direct_search(None, cx);
                cx.notify();
            });
            w.set_view_retention(false);
            w.render_frame(cx);
        };
        let assert_card = |w: &Window, expected: &str, labels: bool| {
            let actual = w.find(card.clone());
            assert!(actual.visible() && actual.role() != Some(gpui_kit::Role::Button));
            let painted = texts(w);
            for label in ["Observed options (read-only)", expected] {
                assert!(
                    painted.iter().any(|t| t.visible() && t.text() == label),
                    "{label}"
                );
            }
            for label in [
                "Option 1: Picker private alpha",
                "Option 2: Picker private beta",
            ] {
                assert_eq!(
                    painted.iter().any(|t| t.visible() && t.text() == label),
                    labels,
                    "{label}"
                );
            }
            assert!(w.try_find(legacy_card.clone()).is_none());
        };
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate_inner_with_mode(
                    Selection::Account(aid),
                    false,
                    NavigationMode::LocalHistory,
                    w,
                    cx,
                );
                v.dot_pane = DotPane::Chat;
                v.inspector = false;
                cx.notify();
            });
            reveal(w, cx);
            assert_eq!(view.read(cx).virtual_direct.is_some(), retained);
            assert_card(w, "No selection observed on this card", true);
            // No option payload becomes a search hit, export row or outgoing draft.
            let v = view.read(cx);
            assert!(direct_message_hits(v.data.messages(aid), LABEL_A).is_empty());
            assert_eq!(direct_message_hits(v.data.messages(aid), BODY), vec![mid]);
            for format in [
                conclave::direct_export::Format::Markdown,
                conclave::direct_export::Format::Html,
                conclave::direct_export::Format::Json,
            ] {
                let source = conclave::direct_export::SelectedExportReview::prepare(
                    &v.data,
                    aid,
                    conclave::direct_export::Selection::Messages { ids: vec![mid] },
                    format,
                )
                .unwrap();
                assert!(source.body().contains(BODY));
                assert!(!source.body().contains(LABEL_A));
                assert!(!source.body().contains(LABEL_B));
            }
            assert!(
                v.credentials.is_empty()
                    && v.busy.is_empty()
                    && v.dot_watch.is_none()
                    && v.dot_live.is_none()
            );
        })
        .unwrap();
        app.run_until_parked();
        // Same exact canonical body, fresh verified metadata revisions.
        for (picker, state, labels) in [
            (observed(Some(1)), "Selection observed: option 2", true),
            (observed(Some(-1)), "Closed question observed", true),
            (
                json!({"options":[LABEL_A,LABEL_A]}),
                "Options unavailable or ambiguous",
                false,
            ),
            (Value::Null, "", false),
        ] {
            app.update_window(window, |_, w, cx| {
                view.update(cx, |v, cx| {
                    let mut replacement = make_row(picker, "2026-01-01T00:00:02Z");
                    replacement.id = mid;
                    *v.data
                        .conversations
                        .get_mut(&aid)
                        .unwrap()
                        .messages
                        .iter_mut()
                        .find(|r| r.id == mid)
                        .unwrap() = replacement;
                    cx.notify();
                });
                reveal(w, cx);
                if state.is_empty() {
                    assert!(w.try_find(card.clone()).is_none());
                } else {
                    assert_card(w, state, labels);
                }
            })
            .unwrap();
            app.run_until_parked();
        }
        // Existing elicitation presentation takes precedence even with
        // simultaneous option-picker metadata from the same verified actor.
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                let mut raw = wire("picker-row", BODY, observed(None), "2026-01-01T00:00:03Z");
                raw["content"]["elicitation"] = json!({"unsupported":"private raw elicitation"});
                let mut row =
                    conclave::dot::verified_message_for_desktop_fixture(&account, &raw).unwrap();
                row.id = mid;
                *v.data
                    .conversations
                    .get_mut(&aid)
                    .unwrap()
                    .messages
                    .iter_mut()
                    .find(|r| r.id == mid)
                    .unwrap() = row;
                cx.notify();
            });
            reveal(w, cx);
            assert!(w.try_find(card.clone()).is_none());
            assert!(
                w.find(SharedString::from(format!("dot-elicitation-{mid}")))
                    .visible()
            );
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.data = original.clone();
                if v.direct_search.is_some() {
                    v.toggle_direct_search(aid, w, cx);
                }
                cx.notify();
            });
            w.render_frame(cx);
            if retained {
                view.update(cx, |v, cx| {
                    let t = v.virtual_direct.as_ref().unwrap();
                    let index = t.ids().iter().position(|id| *id == anchor).unwrap();
                    t.state().update(cx, |state, cx| {
                        state.scroll_to_offset(
                            ListOffset {
                                item_ix: index,
                                offset_in_item: px(8.),
                            },
                            cx,
                        );
                    });
                    cx.notify();
                });
                w.render_frame(cx);
            }
            let before = if retained {
                let t = view.read(cx).virtual_direct.as_ref().unwrap();
                let offset = t.state().read(cx).logical_scroll_top();
                Some((t.ids()[offset.item_ix], offset.offset_in_item))
            } else {
                None
            };
            if let Some((id, _)) = before {
                assert_eq!(id, anchor);
            }
            // A hidden third-row remote collision invalidates the exact picker
            // even though its own canonical text and verified metadata are unchanged.
            view.update(cx, |v, cx| {
                let mut collision = Message::new(
                    Role::User,
                    "Hidden conflict body".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap();
                collision.remote_id = Some("picker-row".into());
                v.data
                    .conversations
                    .get_mut(&aid)
                    .unwrap()
                    .messages
                    .push(collision);
                cx.notify();
            });
            w.render_frame(cx);
            if let Some(expected) = before {
                let t = view.read(cx).virtual_direct.as_ref().unwrap();
                let offset = t.state().read(cx).logical_scroll_top();
                assert_eq!((t.ids()[offset.item_ix], offset.offset_in_item), expected);
            }
            reveal(w, cx);
            assert!(w.try_find(card.clone()).is_none());
            // Restore exact state and make the body the sole Matches-only hit.
            view.update(cx, |v, cx| {
                v.data = original.clone();
                v.toggle_direct_search_filter(cx);
                cx.notify();
            });
            reveal(w, cx);
            assert_card(w, "No selection observed on this card", true);
            // Only the canonical body is shown by Matches-only. A third row
            // hidden by that filter still invalidates unique remote identity.
            let exact_before = view
                .read(cx)
                .data
                .messages(aid)
                .iter()
                .find(|m| m.id == mid)
                .unwrap()
                .clone();
            view.update(cx, |v, cx| {
                let mut collision = Message::new(
                    Role::User,
                    "Filtered conflict body".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap();
                collision.remote_id = Some("picker-row".into());
                v.data
                    .conversations
                    .get_mut(&aid)
                    .unwrap()
                    .messages
                    .push(collision);
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find(card.clone()).is_none());
            assert_eq!(
                view.read(cx)
                    .data
                    .messages(aid)
                    .iter()
                    .find(|m| m.id == mid),
                Some(&exact_before)
            );
            view.update(cx, |v, cx| {
                v.data.conversations.get_mut(&aid).unwrap().messages.pop();
                cx.notify();
            });
            w.render_frame(cx);
            assert_card(w, "No selection observed on this card", true);
            // Raw conversation binding may become invalid without changing
            // any projected message bytes. Invalidate shape and restore.
            if retained {
                let before_revision = view
                    .read(cx)
                    .virtual_direct
                    .as_ref()
                    .unwrap()
                    .layout_revision();
                view.update(cx, |v, cx| {
                    v.data.conversations.get_mut(&aid).unwrap().account = Id::new_v4();
                    cx.notify();
                });
                w.render_frame(cx);
                assert!(w.try_find(card.clone()).is_none());
                assert_ne!(
                    view.read(cx)
                        .virtual_direct
                        .as_ref()
                        .unwrap()
                        .layout_revision(),
                    before_revision
                );
                view.update(cx, |v, cx| {
                    v.data.conversations.get_mut(&aid).unwrap().account = aid;
                    cx.notify();
                });
                w.render_frame(cx);
                assert_card(w, "No selection observed on this card", true);
            }
            view.update(cx, |v, cx| {
                v.direct_search_query
                    .update(cx, |i, cx| i.set_value(LABEL_A, w, cx));
                v.direct_search_changed(cx);
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find(card.clone()).is_none());
            // Tombstone cannot leave a passive card behind.
            view.update(cx, |v, cx| {
                v.data = original.clone();
                if v.direct_search.is_some() {
                    v.toggle_direct_search(aid, w, cx);
                }
                v.data
                    .merge_dot_page(
                        aid,
                        conclave::dot::tombstone_page_for_desktop_fixture(&account, "picker-row")
                            .unwrap(),
                    )
                    .unwrap();
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find(card.clone()).is_none());
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(window, |_, w, cx| {
            // No private retained option labels are displayed in a group.
            view.update(cx, |v, cx| {
                v.data = original.clone();
                // Make the exact private source itself visible in the stock
                // retained section, not just outside a 600-row viewport.
                v.data
                    .conversations
                    .get_mut(&aid)
                    .unwrap()
                    .messages
                    .retain(|m| m.id == mid || m.id == anchor);
                let room = v
                    .data
                    .create_owned_room("Group fixture", vec![aid], RoomMode::Manual)
                    .unwrap();
                v.navigate_inner_with_mode(
                    Selection::Room(room),
                    false,
                    NavigationMode::LocalHistory,
                    w,
                    cx,
                );
                v.room_history_limits.insert(aid, 200);
                v.set_group_watch(None);
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find(card.clone()).is_none());
            assert!(
                w.find(SharedString::from(format!("group-retained-row-{mid}")))
                    .visible()
            );
            assert!(
                !texts(w)
                    .iter()
                    .any(|t| t.visible() && t.text().contains(LABEL_A))
            );
            let v = view.read(cx);
            assert!(
                v.busy.is_empty()
                    && v.credentials.is_empty()
                    && v.dot_live.is_none()
                    && v.dot_watch.is_none()
                    && v.group_watch.is_none()
            );
        })
        .unwrap();
        assert_eq!(std::fs::read(path).unwrap(), baseline);
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod schedule_provenance_tests {
    use super::*;
    use gpui_kit::{base::test_support::texts, test::TestWindowExt};
    use std::{cell::RefCell, rc::Rc};
    const TIMED: &str = "Canonical timed prompt";
    const MANUAL: &str = "Canonical manual prompt";
    #[::core::prelude::v1::test]
    fn native_direct_schedule_provenance_exact_claim_and_ledger_invalidation() {
        for retained in [false, true] {
            std::thread::Builder::new()
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise(retained))
                .unwrap()
                .join()
                .unwrap();
        }
    }
    fn exercise(retained: bool) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut account = Account::new(
            "Schedule fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some("schedule-profile".into());
        account.remote_room = Some("schedule-room".into());
        let aid = account.id;
        data.add_account(account.clone()).unwrap();
        if retained {
            for n in 0..600 {
                data.append(
                    aid,
                    Message::new(
                        Role::User,
                        format!("Earlier cached {n}"),
                        None,
                        Delivery::Accepted,
                    )
                    .unwrap(),
                )
                .unwrap();
            }
        }
        let timed_job = data
            .add_schedule(
                conclave::schedule::Schedule::new(
                    account.clone(),
                    "Timed fixture",
                    TIMED,
                    0,
                    1,
                    Some(2),
                )
                .unwrap(),
            )
            .unwrap();
        let timed = data
            .claim_schedule(timed_job, 60000, false, true)
            .unwrap()
            .unwrap();
        data.finish_schedule(
            timed_job,
            timed.run,
            Ok(SendOutcome::Accepted {
                remote_id: Some("scheduled-receipt".into()),
            }),
            60001,
        )
        .unwrap();
        data.pause_schedule(timed_job).unwrap();
        let manual_job = data
            .add_schedule(
                conclave::schedule::Schedule::new(
                    account.clone(),
                    "Manual fixture",
                    MANUAL,
                    0,
                    5,
                    Some(2),
                )
                .unwrap(),
            )
            .unwrap();
        let manual = data
            .claim_manual_schedule(manual_job, 120000, false, true)
            .unwrap();
        data.finish_schedule(manual_job, manual.run, Err(Error::Transport), 120001)
            .unwrap();
        data.pause_schedule(manual_job).unwrap();
        let timed_id = timed.run;
        let manual_id = manual.run;
        let same_text = data
            .append(
                aid,
                Message::new(Role::User, TIMED.into(), None, Delivery::Accepted).unwrap(),
            )
            .unwrap();
        let anchor = data
            .append(
                aid,
                Message::new(
                    Role::User,
                    "Reading anchor".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        if retained {
            for n in 0..20 {
                data.append(
                    aid,
                    Message::new(
                        Role::User,
                        format!("Following cached {n}"),
                        None,
                        Delivery::Accepted,
                    )
                    .unwrap(),
                )
                .unwrap();
            }
        }
        let original = data.clone();
        data.validate().unwrap();
        store.save(&data).unwrap();
        let baseline = std::fs::read(&path).unwrap();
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
                        size: size(
                            px(if retained { 1024. } else { 1440. }),
                            px(if retained { 768. } else { 900. }),
                        ),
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
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        let badge = |id| SharedString::from(format!("direct-schedule-provenance-{id}"));
        let reveal = |query: &str, w: &mut Window, cx: &mut App| {
            view.update(cx, |v, cx| {
                if v.direct_search.is_none() {
                    v.toggle_direct_search(aid, w, cx);
                }
                v.direct_search_query
                    .update(cx, |input, cx| input.set_value(query, w, cx));
                v.direct_search_changed(cx);
                v.scroll_direct_search(None, cx);
                cx.notify();
            });
            w.set_view_retention(false);
            w.render_frame(cx);
        };
        let assert_badge = |id: Id, label: &str, w: &Window| {
            let b = w.find(badge(id));
            assert!(b.visible() && b.role() != Some(gpui_kit::Role::Button));
            assert!(texts(w).iter().any(|t| t.visible() && t.text() == label));
        };
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate_inner_with_mode(
                    Selection::Account(aid),
                    false,
                    NavigationMode::LocalHistory,
                    w,
                    cx,
                );
                v.dot_pane = DotPane::Chat;
                v.inspector = false;
                cx.notify();
            });
            reveal(TIMED, w, cx);
            assert_eq!(view.read(cx).virtual_direct.is_some(), retained);
            assert_badge(timed_id, "Scheduled", w);
            assert!(w.try_find(badge(same_text)).is_none());
            reveal(MANUAL, w, cx);
            assert_badge(manual_id, "Manual schedule run", w);
            let v = view.read(cx);
            assert_eq!(
                v.data
                    .messages(aid)
                    .iter()
                    .find(|r| r.id == manual_id)
                    .unwrap()
                    .delivery,
                Delivery::Unknown
            );
            assert!(direct_message_hits(v.data.messages(aid), "Manual schedule run").is_empty());
            assert!(direct_message_hits(v.data.messages(aid), "Scheduled").is_empty());
            for format in [
                conclave::direct_export::Format::Markdown,
                conclave::direct_export::Format::Html,
                conclave::direct_export::Format::Json,
            ] {
                let source = conclave::direct_export::SelectedExportReview::prepare(
                    &v.data,
                    aid,
                    conclave::direct_export::Selection::Messages {
                        ids: vec![timed_id],
                    },
                    format,
                )
                .unwrap();
                assert!(
                    source.body().contains(TIMED)
                        && !source.body().contains("Manual schedule run")
                        && !source.body().contains("Scheduled")
                );
            }
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                if v.direct_search.is_some() {
                    v.toggle_direct_search(aid, w, cx);
                }
                cx.notify();
            });
            w.render_frame(cx);
            if retained {
                view.update(cx, |v, cx| {
                    let t = v.virtual_direct.as_ref().unwrap();
                    let index = t.ids().iter().position(|id| *id == anchor).unwrap();
                    t.state().update(cx, |state, cx| {
                        state.scroll_to_offset(
                            ListOffset {
                                item_ix: index,
                                offset_in_item: px(8.),
                            },
                            cx,
                        )
                    });
                    cx.notify();
                });
                w.render_frame(cx);
            }
            let before = if retained {
                let t = view.read(cx).virtual_direct.as_ref().unwrap();
                let offset = t.state().read(cx).logical_scroll_top();
                Some((
                    t.ids()[offset.item_ix],
                    offset.offset_in_item,
                    t.layout_revision(),
                ))
            } else {
                None
            };
            if let Some((id, _, _)) = before {
                assert_eq!(id, anchor);
            }
            // Supporting ledger deletion, with byte-identical transcript,
            // must update retained row shape and preserve reading anchor.
            let exact = view.read(cx).data.messages(aid).to_vec();
            view.update(cx, |v, cx| {
                v.data.delete_schedule(timed_job).unwrap();
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(view.read(cx).data.messages(aid), exact.as_slice());
            if let Some((anchor, offset, revision)) = before {
                let t = view.read(cx).virtual_direct.as_ref().unwrap();
                let now = t.state().read(cx).logical_scroll_top();
                assert_eq!((t.ids()[now.item_ix], now.offset_in_item), (anchor, offset));
                assert_ne!(t.layout_revision(), revision);
            }
            reveal(TIMED, w, cx);
            assert!(w.try_find(badge(timed_id)).is_none());
            view.update(cx, |v, cx| {
                v.data = original.clone();
                v.toggle_direct_search_filter(cx);
                cx.notify();
            });
            reveal(TIMED, w, cx);
            assert_badge(timed_id, "Scheduled", w);
            // Ledger-only conflicting run UUID in another distinct local job.
            view.update(cx, |v, cx| {
                let duplicate = v
                    .data
                    .schedules
                    .iter()
                    .find(|job| job.id == timed_job)
                    .unwrap()
                    .history[0]
                    .clone();
                let mut conflict = v
                    .data
                    .schedules
                    .iter()
                    .find(|job| job.id == timed_job)
                    .unwrap()
                    .clone();
                conflict.id = Id::new_v4();
                conflict.history = vec![duplicate];
                v.data.schedules.push(conflict);
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find(badge(timed_id)).is_none());
            assert_eq!(view.read(cx).data.messages(aid), exact.as_slice());
            view.update(cx, |v, cx| {
                v.data.schedules.pop();
                cx.notify();
            });
            w.render_frame(cx);
            assert_badge(timed_id, "Scheduled", w);
            // An observed remote deletion strips the label, just as it strips
            // the retained body. No claim metadata is reconstructed.
            view.update(cx, |v, cx| {
                if v.direct_search.is_some() {
                    v.toggle_direct_search(aid, w, cx);
                }
                v.data
                    .merge_dot_page(
                        aid,
                        conclave::dot::tombstone_page_for_desktop_fixture(
                            &account,
                            "scheduled-receipt",
                        )
                        .unwrap(),
                    )
                    .unwrap();
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find(badge(timed_id)).is_none());
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.data = original.clone();
                v.data
                    .conversations
                    .get_mut(&aid)
                    .unwrap()
                    .messages
                    .retain(|r| r.id == timed_id || r.id == manual_id);
                let group = v
                    .data
                    .create_owned_room("Group fixture", vec![aid], RoomMode::Manual)
                    .unwrap();
                v.navigate_inner_with_mode(
                    Selection::Room(group),
                    false,
                    NavigationMode::LocalHistory,
                    w,
                    cx,
                );
                v.room_history_limits.insert(aid, 20);
                v.set_group_watch(None);
                cx.notify();
            });
            w.render_frame(cx);
            assert!(
                w.find(SharedString::from(format!("group-retained-row-{timed_id}")))
                    .visible()
            );
            assert!(
                w.try_find(badge(timed_id)).is_none() && w.try_find(badge(manual_id)).is_none()
            );
            let v = view.read(cx);
            assert!(
                v.credentials.is_empty()
                    && v.busy.is_empty()
                    && v.dot_watch.is_none()
                    && v.dot_live.is_none()
                    && v.group_watch.is_none()
            );
        })
        .unwrap();
        assert_eq!(std::fs::read(path).unwrap(), baseline);
    }
}

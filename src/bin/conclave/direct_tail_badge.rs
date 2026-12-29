//! Session-local count at Jump latest, separate from sidebar unread/Bell.
//! Only successful, already authorized live Direct Dot commits can add IDs.
use super::*;
use gpui_kit::component::WindowExt as _;

const MAX_TRACKED: usize = 256;
const MAX_EAGER_LAYOUT_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone)]
pub(super) struct TailBadgeScope {
    account: Id,
    live: live_notices::LiveBellPin,
    scroll: Id,
    retained: Option<gpui::EntityId>,
}
impl TailBadgeScope {
    fn matches(&self, other: &Self) -> bool {
        self.account == other.account
            && self.live.matches(&other.live)
            && self.scroll == other.scroll
            && self.retained == other.retained
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(super) enum TailLayoutEvidence {
    Eager([u8; 32]),
    Retained(Id),
}
#[derive(Clone)]
pub(super) struct MeasuredTailLayout {
    scope: TailBadgeScope,
    evidence: TailLayoutEvidence,
}

// Hash only bounded eager rows and only for an existing exact live observer.
// The actual row body is never retained by this witness.
struct DigestWriter {
    digest: ring::digest::Context,
    remaining: usize,
}
impl std::io::Write for DigestWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.remaining = self
            .remaining
            .checked_sub(bytes.len())
            .ok_or_else(|| std::io::Error::other("eager layout evidence exceeds local budget"))?;
        self.digest.update(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
fn eager_layout_digest(data: &Snapshot, id: Id) -> Option<[u8; 32]> {
    use std::io::Write as _;
    let mut writer = DigestWriter {
        digest: ring::digest::Context::new(&ring::digest::SHA256),
        remaining: MAX_EAGER_LAYOUT_BYTES,
    };
    let deletion = data.dot_direct_deletion_index(id);
    for row in data.messages(id) {
        let projected = conclave::export::current_direct_transcript_row(&deletion, row);
        serde_json::to_writer(&mut writer, projected.as_ref()).ok()?;
        writer.write_all(b"\n").ok()?;
    }
    writer.digest.finish().as_ref().try_into().ok()
}
pub(super) struct TailBadge {
    scope: TailBadgeScope,
    away_since_ms: u64,
    rows: BTreeMap<Id, String>,
    // Do not show a misleading exact count once the cap is exceeded.
    saturated: bool,
}
impl TailBadge {
    fn retain_visible(&mut self, data: &Snapshot) {
        conclave::observed_unread::retain_live_dot_tail_rows(
            data,
            self.scope.account,
            &mut self.rows,
        );
    }
}
impl View {
    pub(super) fn tail_badge_scope(&self, id: Id) -> Option<TailBadgeScope> {
        let a = self
            .direct_search_account()
            .filter(|a| a.id == id && a.provider == Provider::Dot)?;
        if self.direct_reader.is_some()
            || self.direct_search.is_some()
            || self.search_direct_reveal.is_some()
            || self.virtual_direct_request.is_some()
            || self.direct_settings_scroll.is_some()
            || self.direct_initial_tail.is_some()
            || self
                .data
                .accounts
                .iter()
                .any(|other| conclave::room_dispatch_fence::dot_alias(a, other))
        {
            return None;
        }
        let retained = self
            .virtual_direct
            .as_ref()
            .filter(|t| t.matches(a))
            .map(|t| t.scroller().entity_id());
        Some(TailBadgeScope {
            account: id,
            live: self.live_bell_pin(id)?,
            scroll: self.direct_scroll_generation,
            retained,
        })
    }
    fn tail_badge_scope_current(&self, scope: &TailBadgeScope) -> bool {
        self.tail_badge_scope(scope.account)
            .is_some_and(|p| p.matches(scope))
    }
    /// Source witness for the actual rendered projection. A source mutation
    /// before layout, including same-ID growth, must not borrow old geometry.
    pub(super) fn tail_layout_evidence(
        &self,
        scope: &TailBadgeScope,
    ) -> Option<TailLayoutEvidence> {
        if !self.tail_badge_scope_current(scope) {
            return None;
        }
        let id = scope.account;
        let rows = self.data.messages(id);
        let a = self.direct_search_account()?;
        if let Some(retained) = scope.retained {
            let t = self
                .virtual_direct
                .as_ref()
                .filter(|t| t.scroller().entity_id() == retained)?;
            t.matches_current_projection(&self.data, a)
                .then(|| TailLayoutEvidence::Retained(t.layout_revision()))
        } else {
            if rows.is_empty()
                || rows.len() > virtual_direct::VIRTUAL_THRESHOLD
                || self.virtual_direct.is_some()
                || !self
                    .direct_eager_map
                    .as_ref()
                    .is_some_and(|map| map.same_unfiltered_source(self, a))
            {
                return None;
            }
            eager_layout_digest(&self.data, id).map(TailLayoutEvidence::Eager)
        }
    }
    /// None is stale/unmeasured, never proof of tail or away.
    fn tail_badge_geometry(
        &self,
        scope: &TailBadgeScope,
        evidence: &TailLayoutEvidence,
        cx: &App,
    ) -> Option<bool> {
        if self.tail_layout_evidence(scope).as_ref() != Some(evidence) {
            return None;
        }
        let len = self.data.messages(scope.account).len();
        if let Some(retained) = scope.retained {
            let state = self.virtual_direct.as_ref()?.scroller();
            let read = state.read(cx);
            (state.entity_id() == retained && read.item_count() == len)
                .then(|| read.is_scrolled_up())
        } else {
            let scroll = &self.direct_search_scroll;
            (scroll.children_count() == len && scroll.bounds().size.height > px(0.))
                .then(|| short_direct_jump::away_from_tail(scroll))
        }
    }
    pub(super) fn clear_tail_badge(&mut self) {
        self.direct_tail_badge = None;
        self.direct_tail_layout = None;
    }
    pub(super) fn measure_tail_badge(
        &mut self,
        scope: &TailBadgeScope,
        evidence: &TailLayoutEvidence,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.tail_badge_scope_current(scope) {
            return; // a stale layout/observer cannot clear a newer scope
        }
        if w.has_active_dialog(cx) || w.has_active_sheet(cx) || w.has_active_prompt() {
            if self.direct_tail_badge.is_some() {
                cx.notify();
            }
            self.clear_tail_badge();
            return;
        }
        let Some(away) = self.tail_badge_geometry(scope, evidence, cx) else {
            return;
        };
        self.direct_tail_layout = Some(MeasuredTailLayout {
            scope: scope.clone(),
            evidence: evidence.clone(),
        });
        if !away {
            if self.direct_tail_badge.take().is_some() {
                cx.notify();
            }
            return;
        }
        if self
            .direct_tail_badge
            .as_ref()
            .is_none_or(|b| !b.scope.matches(scope))
        {
            self.direct_tail_badge = Some(TailBadge {
                scope: scope.clone(),
                away_since_ms: conclave::now_ms(),
                rows: BTreeMap::new(),
                saturated: false,
            });
        }
    }
    pub(super) fn reconcile_tail_badge(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .direct_tail_badge
            .as_ref()
            .is_some_and(|b| !self.tail_badge_scope_current(&b.scope))
            || self
                .direct_tail_layout
                .as_ref()
                .is_some_and(|m| !self.tail_badge_scope_current(&m.scope))
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || w.has_active_prompt()
        {
            self.clear_tail_badge();
            return;
        }
        if let Some(badge) = self.direct_tail_badge.as_mut() {
            badge.retain_visible(&self.data);
        }
    }
    /// One inert post-layout witness for the retained stock viewport; never
    /// install a second scroll handler or replace the built-in Jump action.
    pub(super) fn retained_tail_measure(&self, id: Id, cx: &Context<Self>) -> Option<AnyElement> {
        let scope = self.tail_badge_scope(id).filter(|p| p.retained.is_some())?;
        let evidence = self.tail_layout_evidence(&scope)?;
        let weak = cx.weak_entity();
        Some(
            canvas(
                move |_, w, cx| {
                    w.defer(cx, move |w, cx| {
                        let _ =
                            weak.update(cx, |v, cx| v.measure_tail_badge(&scope, &evidence, w, cx));
                    });
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size(px(1.))
            .into_any_element(),
        )
    }
    pub(super) fn tail_badge_label(&self, id: Id) -> Option<String> {
        let badge = self.direct_tail_badge.as_ref()?;
        (badge.scope.account == id
            && !badge.saturated
            && !badge.rows.is_empty()
            && self.tail_badge_scope_current(&badge.scope))
        .then(|| {
            format!(
                "{} new observed message{}",
                badge.rows.len(),
                if badge.rows.len() == 1 { "" } else { "s" }
            )
        })
    }
    /// Called immediately after the unchanged live Store::save, before the
    /// View swaps the canonical snapshot. No failed save can add IDs.
    pub(super) fn record_tail_badge(
        &mut self,
        next: &Snapshot,
        observation: &conclave::observed_unread::Observation<'_>,
        cx: &App,
    ) {
        let Some(badge) = self.direct_tail_badge.as_ref() else {
            return;
        };
        if badge.scope.account != observation.account.id
            || self.credentials.generation(badge.scope.account) != Some(observation.generation)
            || !self.tail_badge_scope_current(&badge.scope)
        {
            self.clear_tail_badge();
            return;
        }
        let id = badge.scope.account;
        let geometry = self
            .direct_tail_layout
            .as_ref()
            .filter(|m| m.scope.matches(&badge.scope))
            .and_then(|m| self.tail_badge_geometry(&badge.scope, &m.evidence, cx));
        match geometry {
            None => return,
            Some(false) => {
                self.clear_tail_badge();
                return;
            }
            Some(true) => {}
        }
        let ids = conclave::observed_unread::fresh_live_dot_tail_ids(
            &self.data,
            next,
            id,
            observation.started_ms,
            badge.away_since_ms,
            observation.now_ms,
        );
        let badge = self.direct_tail_badge.as_mut().expect("checked badge");
        badge.retain_visible(next);
        if badge.saturated {
            return;
        }
        let ids: BTreeSet<_> = ids.into_iter().collect();
        for row in next.messages(id).iter().filter(|row| ids.contains(&row.id)) {
            if badge.rows.len() >= MAX_TRACKED {
                badge.rows.clear();
                badge.saturated = true;
                return;
            }
            if let Some(remote) = &row.remote_id {
                badge.rows.insert(row.id, remote.clone());
            }
        }
    }
    pub(super) fn observe_retained_tail(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.virtual_direct.as_ref().map(|t| t.scroller().clone()) else {
            self.direct_tail_observer = None;
            return;
        };
        self.direct_tail_observer = Some(cx.observe_in(&state, w, |this, state, w, cx| {
            let Selection::Account(id) = this.selection else {
                return;
            };
            let Some(scope) = this
                .tail_badge_scope(id)
                .filter(|p| p.retained == Some(state.entity_id()))
            else {
                return;
            };
            if let Some(measured) = this
                .direct_tail_layout
                .clone()
                .filter(|m| m.scope.matches(&scope))
            {
                this.measure_tail_badge(&scope, &measured.evidence, w, cx);
            }
        }));
    }
}

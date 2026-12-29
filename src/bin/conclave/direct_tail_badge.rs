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

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn eager_layout_evidence_has_fixed_serialized_byte_budget() {
        use std::io::Write as _;
        let mut writer = DigestWriter {
            digest: ring::digest::Context::new(&ring::digest::SHA256),
            remaining: MAX_EAGER_LAYOUT_BYTES,
        };
        for _ in 0..(MAX_EAGER_LAYOUT_BYTES / 1024) {
            writer.write_all(&[b'a'; 1024]).unwrap();
        }
        assert_eq!(writer.remaining, 0);
        assert!(writer.write_all(b"x").is_err());
        assert_eq!(writer.remaining, 0);

        let mut data = Snapshot::default();
        let a = Account::new(
            "bounded local fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let id = a.id;
        data.add_account(a).unwrap();
        data.append(
            id,
            Message::new(Role::Assistant, "short".into(), None, Delivery::Accepted).unwrap(),
        )
        .unwrap();
        let first = eager_layout_digest(&data, id).unwrap();
        data.conversations.get_mut(&id).unwrap().messages[0].text = "changed".into();
        assert_ne!(eager_layout_digest(&data, id).unwrap(), first);
        for _ in 0..16 {
            data.append(
                id,
                Message::new(
                    Role::Assistant,
                    "x".repeat(150_000),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        }
        assert!(eager_layout_digest(&data, id).is_none());
    }

    #[::core::prelude::v1::test]
    fn native_direct_tail_badge_tracks_only_committed_new_verified_suffix() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            for count in [24, 600] {
                std::thread::Builder::new()
                    .name(format!("tail-badge-{width}-{count}"))
                    .stack_size(64 * 1024 * 1024)
                    .spawn(move || exercise(width, height, count))
                    .unwrap()
                    .join()
                    .unwrap();
            }
        }
    }
    fn fixture(a: &Account, remote: &str, millis: u64) -> Message {
        let t = time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(millis) * 1_000_000)
            .unwrap();
        let stamp = format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
            t.year(),
            u8::from(t.month()),
            t.day(),
            t.hour(),
            t.minute(),
            t.second(),
            t.millisecond()
        );
        conclave::dot::verified_message_for_desktop_fixture(
            a,
            &serde_json::json!({
                "id":remote,"room_id":a.remote_room,"account_user_id":"fixture-dot-member",
                "created_at":stamp,"text":"synthetic local observed body"
            }),
        )
        .unwrap()
    }
    fn exercise(width: f32, height: f32, count: usize) {
        let dir = tempfile::tempdir().unwrap();
        let live_dir = dir.path().join("live");
        std::fs::create_dir(&live_dir).unwrap();
        let path = live_dir.join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut a = Account::new(
            "Synthetic direct tail",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        a.remote_profile = Some("fixture-profile".into());
        a.remote_room = Some("fixture-room".into());
        let id = a.id;
        data.add_account(a.clone()).unwrap();
        for n in 0..count {
            data.append(
                id,
                Message::new(
                    Role::Assistant,
                    format!("Synthetic history {n:03}\n\nLocal retained text line"),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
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
        let jump = if count > virtual_direct::VIRTUAL_THRESHOLD {
            ElementId::from((ElementId::from("direct-timeline"), "jump-to-latest"))
        } else {
            ElementId::from("short-direct-jump-latest")
        };
        app.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                // Navigate with no credential, then install only inert synthetic
                // lease; no transport, watcher, worker, or notification backend.
                v.navigate(Selection::Account(id), w, cx);
                v.inspector = false;
                cx.notify();
            });
            w.render_frame(cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.credentials
                    .set(id, "fixture-not-a-real-token".into())
                    .unwrap();
                // Navigating without credentials intentionally opens
                // Connection & credentials. Move to the ordinary Chat pane
                // through the existing local route action before the lease.
                assert!(v.open_inspector_pane(id, DotPane::Chat, w, cx));
                v.dot_live = Some((a.clone(), Arc::new(AtomicBool::new(false))));
                assert!(v.dot_watch.is_none());
                assert!(v.live_bell_pin(id).is_some());
                cx.notify();
            });
            w.render_frame(cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let v = view.read(cx);
            assert!(v.direct_tail_badge.is_none() && v.live_bell_pin(id).is_some());
            let scope = v.tail_badge_scope(id).unwrap();
            assert!(v.tail_layout_evidence(&scope).is_some());
            if count <= virtual_direct::VIRTUAL_THRESHOLD {
                assert!(v.direct_search_scroll.max_offset().y > px(120.));
                assert!(
                    v.direct_search_scroll.max_offset().y + v.direct_search_scroll.offset().y
                        <= px(1.)
                );
            } else {
                assert!(
                    v.virtual_direct
                        .as_ref()
                        .unwrap()
                        .scroller()
                        .read(cx)
                        .is_following_tail()
                );
            }
            w.scroll("messages", ScrollDelta::Pixels(point(px(0.), px(560.))), cx);
        })
        .unwrap();
        app.run_until_parked();
        let (away, generation, scope) = app
            .update_window(handle, |_, w, cx| {
                w.render_frame(cx);
                let v = view.read(cx);
                let scope_probe=v.tail_badge_scope(id);
                let evidence_probe=scope_probe.as_ref().and_then(|scope|v.tail_layout_evidence(scope));
                let geometry_probe=scope_probe.as_ref().zip(evidence_probe.as_ref()).and_then(|(scope,evidence)|v.tail_badge_geometry(scope,evidence,cx));
                assert!(v.direct_tail_badge.is_some(),
                    "actual away measurement missing: retained={} scope={} evidence={} geometry={:?} measured={} max={:?} offset={:?} bounds={:?} children={} initial={} live_pin={} jump={:?}",
                    v.virtual_direct.is_some(),scope_probe.is_some(),evidence_probe.is_some(),geometry_probe,v.direct_tail_layout.is_some(),v.direct_search_scroll.max_offset().y,v.direct_search_scroll.offset().y,v.direct_search_scroll.bounds(),v.direct_search_scroll.children_count(),v.direct_initial_tail.is_some(),v.live_bell_pin(id).is_some(),w.try_find(jump.clone()).map(|e|e.visible()));
                let b=v.direct_tail_badge.as_ref().unwrap();
                assert!(b.rows.is_empty() && w.find(jump.clone()).visible());
                (
                    b.away_since_ms,
                    v.credentials.generation(id).unwrap(),
                    b.scope.clone(),
                )
            })
            .unwrap();
        let observation = || conclave::observed_unread::Observation {
            account: &a,
            generation,
            started_ms: away.saturating_sub(1),
            now_ms: away + 100,
            window_inactive: false,
        };
        // Same-ms, synthetic old history, duplicate no-op and edits never add.
        app.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                let mut next = v.data.clone();
                next.append(id, fixture(&a, "same-ms", away)).unwrap();
                v.commit_live_observation(next, true, observation(), cx)
                    .unwrap();
                cx.notify();
            });
            w.render_frame(cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                assert!(v.direct_tail_badge.as_ref().unwrap().rows.is_empty());
                let mut old = v.data.clone();
                old.append(id, fixture(&a, "old", away - 1)).unwrap();
                // Actual prepend/reorder of old identity; no suffix contribution.
                old.conversations
                    .get_mut(&id)
                    .unwrap()
                    .messages
                    .rotate_right(1);
                v.commit_live_observation(old, true, observation(), cx)
                    .unwrap();
                cx.notify();
            });
            w.render_frame(cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                assert!(v.direct_tail_badge.as_ref().unwrap().rows.is_empty());
                let mut next = v.data.clone();
                next.append(id, fixture(&a, "new-a", away + 1)).unwrap();
                next.append(id, fixture(&a, "new-b", away + 2)).unwrap();
                let moved = dir.path().join("moved");
                std::fs::rename(&live_dir, &moved).unwrap();
                std::fs::create_dir(&live_dir).unwrap();
                assert!(
                    v.commit_live_observation(next.clone(), true, observation(), cx)
                        .is_err()
                );
                assert!(v.direct_tail_badge.as_ref().unwrap().rows.is_empty());
                std::fs::remove_dir(&live_dir).unwrap();
                std::fs::rename(&moved, &live_dir).unwrap();
                v.commit_live_observation(next, true, observation(), cx)
                    .unwrap();
                cx.notify();
            });
            w.render_frame(cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(
                view.read(cx).tail_badge_label(id).as_deref(),
                Some("2 new observed messages")
            );
            assert_eq!(
                w.find(jump.clone()).label(),
                Some("Jump to latest · 2 new observed messages")
            );
            view.update(cx, |v, cx| {
                let known = v.data.clone();
                v.commit_live_observation(known, true, observation(), cx)
                    .unwrap();
                let mut changed = v.data.clone();
                changed
                    .conversations
                    .get_mut(&id)
                    .unwrap()
                    .messages
                    .last_mut()
                    .unwrap()
                    .text
                    .push_str(" local edit");
                let old_measure = v.direct_tail_layout.clone().unwrap();
                v.commit_live_observation(changed, false, observation(), cx)
                    .unwrap();
                // Canonical body changed, but no layout has run. Stale
                // measurement is neither a return-to-tail nor permission to
                // count a second successful commit.
                assert_eq!(
                    v.tail_badge_geometry(&old_measure.scope, &old_measure.evidence, cx),
                    None
                );
                let mut another = v.data.clone();
                another
                    .append(id, fixture(&a, "new-while-layout-stale", away + 3))
                    .unwrap();
                v.commit_live_observation(another, true, observation(), cx)
                    .unwrap();
                v.measure_tail_badge(&old_measure.scope, &old_measure.evidence, w, cx);
                assert_eq!(
                    v.tail_badge_label(id).as_deref(),
                    Some("2 new observed messages")
                );
                cx.notify();
            });
            w.render_frame(cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            assert_eq!(
                view.read(cx).tail_badge_label(id).as_deref(),
                Some("2 new observed messages")
            );
            view.update(cx, |v, cx| {
                let mut deleted = v.data.clone();
                deleted
                    .merge_dot_page(
                        id,
                        conclave::dot::tombstone_page_for_desktop_fixture(&a, "new-a").unwrap(),
                    )
                    .unwrap();
                v.commit_live_observation(deleted, false, observation(), cx)
                    .unwrap();
                cx.notify();
            });
            w.render_frame(cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let v = view.read(cx);
            assert_eq!(
                v.tail_badge_label(id).as_deref(),
                Some("1 new observed message")
            );
            assert!(v.unread_summary(id).is_none() && v.live_bell.is_none());
            let before = std::fs::read(&path).unwrap();
            w.click(jump.clone(), cx);
            w.render_frame(cx);
            assert_eq!(std::fs::read(&path).unwrap(), before);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(
                view.read(cx).tail_badge_label(id).is_none()
                    && view.read(cx).direct_tail_badge.is_none()
            );
            w.scroll("messages", ScrollDelta::Pixels(point(px(0.), px(560.))), cx);
            w.render_frame(cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            view.update(cx, |v, cx| {
                let badge = v.direct_tail_badge.as_ref().unwrap();
                assert!(badge.rows.is_empty());
                let second_away = badge.away_since_ms;
                let mut next = v.data.clone();
                next.append(id, fixture(&a, "new-after-return", second_away + 1))
                    .unwrap();
                v.commit_live_observation(
                    next,
                    true,
                    conclave::observed_unread::Observation {
                        account: &a,
                        generation,
                        started_ms: second_away.saturating_sub(1),
                        now_ms: second_away + 100,
                        window_inactive: true,
                    },
                    cx,
                )
                .unwrap();
                cx.notify();
            });
            w.render_frame(cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(
                view.read(cx).tail_badge_label(id).as_deref(),
                Some("1 new observed message")
            );
            assert_eq!(view.read(cx).unread_summary(id).unwrap().count, 1);
            w.click(jump.clone(), cx);
            w.render_frame(cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(view.read(cx).direct_tail_badge.is_none());
            assert_eq!(view.read(cx).unread_summary(id).unwrap().count, 1);
            w.scroll("messages", ScrollDelta::Pixels(point(px(0.), px(560.))), cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            view.update(cx, |v, cx| {
                assert!(v.direct_tail_badge.as_ref().unwrap().rows.is_empty());
                // A prior navigation/credential pin can never arm again.
                v.credentials
                    .set(id, "fixture-replaced-token".into())
                    .unwrap();
                if let Some(measured) = v.direct_tail_layout.clone() {
                    v.measure_tail_badge(&scope, &measured.evidence, w, cx);
                }
                assert!(v.tail_badge_label(id).is_none());
                v.dot_live = None;
                v.clear_tail_badge();
                cx.notify();
            });
            assert!(view.read(cx).dot_watch.is_none());
        })
        .unwrap();
    }
}

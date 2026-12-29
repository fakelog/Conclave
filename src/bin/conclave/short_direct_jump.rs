//! Explicit scroll-only action for the ordinary (nonvirtual) direct history.
//! Large history continues to use GPUI Kit's builtin MessageScroller action.
use super::*;
use gpui_kit::component::WindowExt as _;
use std::rc::Rc;

#[derive(Clone)]
pub(super) struct JumpPin {
    account: Account,
    generation: Id,
    settings_generation: Id,
    rows: Vec<Id>,
}

/// Explicit fresh ordinary Dot route only. None of the viewport's normal
/// rebuilds, search reveals or Settings return paths can create this pin.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct InitialTailPin {
    account: Account,
    generation: Id,
    navigation: Id,
    settings: Id,
    credential: Option<Id>,
    lifecycle: Option<Id>,
    older_history: Id,
}
impl InitialTailPin {
    fn capture(view: &View) -> Option<Self> {
        let account = view.direct_search_account()?;
        if account.provider != Provider::Dot
            || view.dot_pane == DotPane::Native
            || view.app_settings_open
            || view.room_creating
            || view.adding
            || view.workbench_page != WorkbenchPage::Chat
            || view.workbench_tool.is_some()
            || view.command_palette.is_some()
            || view.saved_document.is_some()
            || view.direct_reader.is_some()
            || view.direct_search.is_some()
            || view.search_direct_reveal.is_some()
            || view.virtual_direct_request.is_some()
            || view.direct_settings_scroll.is_some()
        {
            return None;
        }
        Some(Self {
            account: account.clone(),
            generation: view.direct_scroll_generation,
            navigation: view.profile_switch_route_generation,
            settings: view.app_settings_scope_generation,
            credential: view.credentials.generation(account.id),
            lifecycle: view.data.account_lifecycle_revision(account.id).ok()?,
            older_history: view.older_history_generation,
        })
    }
    pub(super) fn current(&self, view: &View) -> bool {
        Self::capture(view).as_ref() == Some(self)
    }
}

// BotArk MessageList.tsx uses this threshold for the away-from-tail affordance.
// GPUI's offset is negative as the viewport scrolls toward its positive max.
pub(super) fn away_from_tail(scroll: &ScrollHandle) -> bool {
    scroll.max_offset().y + scroll.offset().y >= px(120.)
}

impl View {
    pub(super) fn begin_fresh_direct_tail(&mut self) {
        self.direct_initial_tail = InitialTailPin::capture(self);
    }
    pub(super) fn reset_direct_scroll(&mut self) {
        self.direct_initial_tail = None;
        self.clear_tail_badge();
        self.direct_tail_observer = None;
        self.direct_search_scroll = ScrollHandle::new();
        self.direct_scroll_generation = Id::new_v4();
        self.direct_eager_map = None;
        self.direct_settings_scroll = None;
    }

    fn short_jump_account(&self, id: Id) -> Option<&Account> {
        if self.app_settings_open
            || self.room_creating
            || self.group_management
            || self.virtual_direct.is_some()
        {
            return None;
        }
        let account = self.direct_search_account().filter(|a| a.id == id)?;
        if account.provider == Provider::Dot && self.dot_pane == DotPane::Native {
            return None;
        }
        if self
            .direct_search
            .as_ref()
            .is_some_and(|search| search.account == *account && search.filter)
        {
            return None;
        }
        Some(account)
    }

    pub(super) fn short_direct_jump_pin(&self, id: Id, messages: &[Message]) -> Option<JumpPin> {
        if messages.is_empty() || messages.len() > virtual_direct::VIRTUAL_THRESHOLD {
            return None;
        }
        Some(JumpPin {
            account: self.short_jump_account(id)?.clone(),
            generation: self.direct_scroll_generation,
            settings_generation: self.app_settings_scope_generation,
            rows: messages.iter().map(|m| m.id).collect(),
        })
    }

    fn short_jump_current(&self, pin: &JumpPin) -> bool {
        self.short_jump_account(pin.account.id) == Some(&pin.account)
            && self.direct_scroll_generation == pin.generation
            && self.app_settings_scope_generation == pin.settings_generation
            && !pin.rows.is_empty()
            && pin.rows.len() <= virtual_direct::VIRTUAL_THRESHOLD
            // Current transcript can change between paint and activation;
            // exact visible row IDs/order must still match the presented list.
            && self.data.messages(pin.account.id).iter().map(|m|m.id).eq(pin.rows.iter().copied())
    }

    pub(super) fn apply_short_direct_jump(
        &mut self,
        pin: &JumpPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.short_jump_current(pin)
            || !away_from_tail(&self.direct_search_scroll)
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
        {
            return false;
        }
        self.direct_initial_tail = None;
        self.clear_tail_badge();
        self.direct_search_scroll.scroll_to_bottom();
        // This button disappears at the tail; return focus to the existing
        // conversational input rather than leave it on a removed control.
        if self.direct_search.is_some() {
            self.direct_search_query
                .read(cx)
                .focus_handle(cx)
                .focus(w, cx);
        } else {
            self.composer.read(cx).focus_handle(cx).focus(w, cx);
        }
        cx.notify();
        true
    }

    /// Consume the one-shot before mutating the stock ScrollHandle. A
    /// stale layout, user movement, search or route change never retries it.
    fn apply_initial_eager_tail(
        &mut self,
        initial: &InitialTailPin,
        layout: &JumpPin,
        measured_extent: Pixels,
        measured_offset: Pixels,
        cx: &mut Context<Self>,
    ) {
        if self.direct_initial_tail.as_ref() != Some(initial) {
            return;
        }
        let current = initial.current(self);
        self.direct_initial_tail = None;
        if current
            && self.short_jump_current(layout)
            && measured_offset == px(0.)
            && self.direct_search_scroll.offset().y == measured_offset
            && self.direct_search_scroll.max_offset().y == measured_extent
            && self.direct_search_scroll.children_count() == layout.rows.len()
            && measured_extent > px(0.)
        {
            self.direct_search_scroll.scroll_to_bottom();
        }
        cx.notify();
    }

    pub(super) fn short_direct_jump_view(
        &self,
        id: Id,
        messages: &[Message],
        list: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Empty / Matches only: leave ordinary list exactly as it was.
        let Some(pin) = self.short_direct_jump_pin(id, messages) else {
            return list;
        };
        let pin = Rc::new(pin);
        let away = away_from_tail(&self.direct_search_scroll);
        // The existing away affordance schedules a redraw on its first
        // actual geometry transition. Do not hash a following eager chat.
        let tail_scope = (away || self.direct_tail_badge.is_some())
            .then(|| self.tail_badge_scope(id))
            .flatten()
            .and_then(|scope| {
                self.tail_layout_evidence(&scope)
                    .map(|evidence| (scope, evidence))
            });
        let tail_label = self.tail_badge_label(id);
        let scroll = self.direct_search_scroll.clone();
        let weak = cx.weak_entity();
        let measurement_pin = pin.clone();
        let initial = self
            .direct_initial_tail
            .as_ref()
            .filter(|initial| initial.current(self))
            .cloned();
        v_flex()
            .relative()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(list)
            // max_offset is resolved in the list's prepaint, not on its first
            // render. Correct the affordance on initial layout/resize only
            // if the measured value differs from the rendered value. GPUI's
            // normal scroll-handle dependency handles user wheel movement.
            // This absent drawing registers no pointer/keyboard hitbox.
            .child(
                canvas(
                    move |_, w, cx| {
                        if let Some((scope, evidence)) = tail_scope.clone() {
                            let weak = weak.clone();
                            let layout = measurement_pin.clone();
                            w.defer(cx, move |w, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    if this.short_jump_current(&layout) {
                                        this.measure_tail_badge(&scope, &evidence, w, cx);
                                    }
                                });
                            });
                        }
                        if let Some(initial) = initial.clone() {
                            let measured_extent = scroll.max_offset().y;
                            let measured_offset = scroll.offset().y;
                            let weak = weak.clone();
                            let layout = measurement_pin.clone();
                            w.defer(cx, move |_, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    this.apply_initial_eager_tail(
                                        &initial,
                                        &layout,
                                        measured_extent,
                                        measured_offset,
                                        cx,
                                    );
                                });
                            });
                        } else if away_from_tail(&scroll) != away {
                            w.defer(cx, move |_, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    if this.short_jump_current(&measurement_pin)
                                        && away_from_tail(&this.direct_search_scroll) != away
                                    {
                                        cx.notify();
                                    }
                                });
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size(px(1.)),
            )
            .when(away, |viewport| {
                viewport.child(
                    // Same centered, bottom overlay composition as MessageScroller.
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom(rems(1.))
                        .flex()
                        .justify_center()
                        .child(
                            Button::new("short-direct-jump-latest")
                                .secondary()
                                .small()
                                .icon(gpui_kit::assets::IconName::ArrowDown)
                                .rounded_full()
                                .tooltip("Jump to latest")
                                .accessibility_label("Jump to latest")
                                .when_some(tail_label, |button, label| {
                                    button
                                        .label(label.clone())
                                        .tooltip(format!("Jump to latest · {label}"))
                                        .accessibility_label(format!("Jump to latest · {label}"))
                                })
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.apply_short_direct_jump(&pin, w, cx);
                                })),
                        ),
                )
            })
            .into_any_element()
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn native_fresh_direct_tail_short_virtual_and_exact_overrides() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            std::thread::Builder::new()
                .name(format!("fresh-tail-{width}"))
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
        let mut fixtures = Vec::new();
        for (name, count) in [("short", 40), ("long", 270), ("empty", 0)] {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("profile-{name}"));
            a.remote_room = Some(format!("room-{name}"));
            let id = a.id;
            data.add_account(a).unwrap();
            let mut rows = Vec::new();
            for i in 0..count {
                rows.push(
                    data.append(
                        id,
                        Message::new(
                            if i % 2 == 0 {
                                Role::User
                            } else {
                                Role::Assistant
                            },
                            format!("{name} fixture row {i:03}"),
                            None,
                            Delivery::Accepted,
                        )
                        .unwrap(),
                    )
                    .unwrap(),
                );
            }
            fixtures.push((id, rows));
        }
        let (short, short_rows) = fixtures.remove(0);
        let (long, long_rows) = fixtures.remove(0);
        let (empty, _) = fixtures.remove(0);
        store.save(&data).unwrap();
        let baseline = std::fs::read(&path).unwrap();
        let cell = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = cell.clone();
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
        let view = cell.borrow_mut().take().unwrap();
        let row = |id| SharedString::from(format!("chat-message-{id}"));
        let visible_tail =
            |v: &View| v.direct_search_scroll.max_offset().y + v.direct_search_scroll.offset().y;
        app.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate(Selection::Account(short), w, cx);
                v.inspector = false;
                assert!(v.direct_initial_tail.is_some());
                cx.notify();
            });
            w.render_frame(cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let v = view.read(cx);
            assert!(v.virtual_direct.is_none() && v.direct_initial_tail.is_none());
            assert!(v.direct_search_scroll.max_offset().y > px(120.));
            assert!(
                visible_tail(v) <= px(1.),
                "fresh eager not at tail: {:?}",
                visible_tail(v)
            );
            assert!(w.find(row(*short_rows.last().unwrap())).visible());
            // Actual user scroll away; later model changes must not snap it.
            w.scroll("messages", ScrollDelta::Pixels(point(px(0.), px(560.))), cx);
        })
        .unwrap();
        app.run_until_parked();
        let eager_anchor = app
            .update_window(handle, |_, w, cx| {
                w.render_frame(cx);
                let v = view.read(cx);
                assert!(away_from_tail(&v.direct_search_scroll));
                let (index, _) = v.direct_search_scroll.logical_scroll_top();
                let anchor = v.data.messages(short)[index].id;
                view.update(cx, |v, cx| {
                    v.data
                        .conversations
                        .get_mut(&short)
                        .unwrap()
                        .messages
                        .last_mut()
                        .unwrap()
                        .text
                        .push_str(&"\nSame-ID local growth".repeat(6));
                    v.data
                        .append(
                            short,
                            Message::new(
                                Role::Assistant,
                                "Synthetic appended row while away".into(),
                                None,
                                Delivery::Accepted,
                            )
                            .unwrap(),
                        )
                        .unwrap();
                    cx.notify();
                });
                w.render_frame(cx);
                let v = view.read(cx);
                assert!(away_from_tail(&v.direct_search_scroll));
                let (index, _) = v.direct_search_scroll.logical_scroll_top();
                assert_eq!(v.data.messages(short)[index].id, anchor);
                // Cross exact virtual threshold while away, preserving old
                // measured local row before the new retained timeline is built.
                view.update(cx, |v, cx| {
                    for i in v.data.messages(short).len()..=virtual_direct::VIRTUAL_THRESHOLD {
                        v.data
                            .append(
                                short,
                                Message::new(
                                    Role::Assistant,
                                    format!("threshold fixture {i}"),
                                    None,
                                    Delivery::Accepted,
                                )
                                .unwrap(),
                            )
                            .unwrap();
                    }
                    cx.notify();
                });
                w.render_frame(cx);
                anchor
            })
            .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let v = view.read(cx);
            let retained = v.virtual_direct.as_ref().unwrap();
            let offset = retained.state().read(cx).logical_scroll_top();
            assert_eq!(retained.ids()[offset.item_ix], eager_anchor);
            assert!(!retained.state().read(cx).is_following_tail());
            view.update(cx, |v, cx| v.open_app_settings(w, cx));
            w.render_frame(cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.leave_app_settings(w, cx);
                cx.notify();
            });
            w.render_frame(cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let v = view.read(cx);
            let retained = v.virtual_direct.as_ref().unwrap();
            assert_eq!(
                retained.ids()[retained.state().read(cx).logical_scroll_top().item_ix],
                eager_anchor
            );
            assert!(!retained.state().read(cx).is_following_tail());
            // A separate normal fresh account opens the retained tail.
            view.update(cx, |v, cx| {
                v.navigate(Selection::Account(long), w, cx);
                v.inspector = false;
                cx.notify();
            });
            w.render_frame(cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let v = view.read(cx);
            assert!(
                v.virtual_direct
                    .as_ref()
                    .unwrap()
                    .state()
                    .read(cx)
                    .is_following_tail()
            );
            assert!(w.find(row(*long_rows.last().unwrap())).visible());
            // Existing tail-follow on same-ID growth remains unchanged.
            view.update(cx, |v, cx| {
                v.data
                    .conversations
                    .get_mut(&long)
                    .unwrap()
                    .messages
                    .last_mut()
                    .unwrap()
                    .text
                    .push_str("\nAdditional local content");
                cx.notify();
            });
            w.render_frame(cx);
            assert!(
                view.read(cx)
                    .virtual_direct
                    .as_ref()
                    .unwrap()
                    .state()
                    .read(cx)
                    .is_following_tail()
            );
            // Actual Find opens an old row and its filter wins over tail.
            w.click("direct-search-toggle", cx);
            view.update(cx, |v, cx| {
                v.direct_search_query.update(cx, |input, cx| {
                    input.set_value("long fixture row 003", w, cx)
                });
                v.direct_search_changed(cx);
            });
            w.render_frame(cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.find(row(long_rows[3])).visible());
            assert!(
                !view
                    .read(cx)
                    .virtual_direct
                    .as_ref()
                    .unwrap()
                    .state()
                    .read(cx)
                    .is_following_tail()
            );
            w.click("direct-search-filter", cx);
            w.render_frame(cx);
            assert_eq!(
                view.read(cx).virtual_direct.as_ref().unwrap().ids(),
                vec![long_rows[3]]
            );
            view.update(cx, |v, cx| {
                v.composer
                    .update(cx, |input, cx| input.set_value("Kept local draft", w, cx));
                v.navigate(Selection::Account(empty), w, cx);
                assert!(v.selection == Selection::Account(long));
                assert_eq!(v.composer.read(cx).value().as_ref(), "Kept local draft");
                assert!(v.direct_initial_tail.is_none());
                v.composer
                    .update(cx, |input, cx| input.set_value("", w, cx));
                v.navigate(Selection::Account(empty), w, cx);
                v.inspector = false;
                cx.notify();
            });
            w.render_frame(cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(view.read(cx).direct_initial_tail.is_none());
            let first = view.update(cx, |v, cx| {
                let id = v
                    .data
                    .append(
                        empty,
                        Message::new(
                            Role::Assistant,
                            "First locally available row".into(),
                            None,
                            Delivery::Accepted,
                        )
                        .unwrap(),
                    )
                    .unwrap();
                cx.notify();
                id
            });
            w.render_frame(cx);
            assert!(w.find(row(first)).visible());
            assert!(view.read(cx).direct_initial_tail.is_none());
            // Local-history navigation never arms a fresh-tail request; its
            // exact reveal is exercised independently by search_jump tests.
            view.update(cx, |v, cx| {
                v.navigate_inner_with_mode(
                    Selection::Account(long),
                    false,
                    NavigationMode::LocalHistory,
                    w,
                    cx,
                );
                assert!(v.direct_initial_tail.is_none());
                assert!(
                    v.dot_watch.is_none()
                        && v.dot_live.is_none()
                        && v.group_watch.is_none()
                        && v.busy.is_empty()
                );
                cx.notify();
            });
            w.render_frame(cx);
            assert!(
                !view
                    .read(cx)
                    .virtual_direct
                    .as_ref()
                    .unwrap()
                    .state()
                    .read(cx)
                    .is_following_tail()
            );
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
        })
        .unwrap();
    }
}

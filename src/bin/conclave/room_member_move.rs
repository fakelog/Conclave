//! Exact local ownership move in Members, modeled on BotArk's Move control.
//! No worker cancellation, direct publication, remote request or transcript transfer.
use super::*;
use conclave::{
    active_route::RouteUse, local_drafts::DraftTarget, room_member_move::RoomMemberMoveReview,
};
use gpui_kit::component::{
    ActiveTheme as _, WindowExt as _,
    dialog::DialogId,
    form::Field,
    select::{Select, SelectEvent, SelectItem, SelectState},
};

#[derive(Clone, PartialEq, Eq)]
struct RosterPin {
    id: Id,
    name: String,
    members: Vec<(Account, conclave::MemberEpoch, Option<Id>)>,
}
impl RosterPin {
    fn capture(view: &View, room: Id) -> conclave::Result<Self> {
        let data = &view.data;
        let mut rooms = data.rooms.iter().filter(|r| r.id == room);
        let r = rooms.next().ok_or(Error::NotFound)?;
        if rooms.next().is_some() {
            return Err(Error::Conflict);
        }
        let members = r
            .members
            .iter()
            .map(|&id| {
                Ok((
                    data.active_account(id, RouteUse::Group(room))?
                        .account()
                        .clone(),
                    r.member_epoch(id)?,
                    view.credentials.generation(id),
                ))
            })
            .collect::<conclave::Result<Vec<_>>>()?;
        Ok(Self {
            id: room,
            name: r.name.clone(),
            members,
        })
    }
    fn matches(&self, view: &View) -> bool {
        Self::capture(view, self.id).is_ok_and(|p| p == *self)
    }
    fn member_name(&self, member: Id) -> Option<&str> {
        self.members
            .iter()
            .find(|(a, _, _)| a.id == member)
            .map(|(a, _, _)| a.name.as_str())
    }
}
#[derive(Clone)]
struct TargetChoice {
    pin: RosterPin,
    title: SharedString,
    unavailable: bool,
}
impl SelectItem for TargetChoice {
    type Value = Id;
    fn value(&self) -> &Id {
        &self.pin.id
    }
    fn title(&self) -> SharedString {
        self.title.clone()
    }
    fn disabled(&self) -> bool {
        self.unavailable
    }
}
#[derive(Clone)]
struct ReviewedMove {
    change: RoomMemberMoveReview,
    affected_drafts: Vec<Id>,
}
pub(super) struct RoomMoveDialog {
    handle: DialogId,
    source: RosterPin,
    member: Id,
    targets: Vec<TargetChoice>,
    select: Entity<SelectState<Vec<TargetChoice>>>,
    review: Option<ReviewedMove>,
    error: Option<String>,
}
impl RoomMoveDialog {
    fn selected(&self, cx: &App) -> Option<&TargetChoice> {
        let selected = self.select.read(cx).selected_value()?;
        self.targets.iter().find(|t| &t.pin.id == selected)
    }
}

impl View {
    fn room_move_route_ok(&self, source: Id, cx: &App) -> bool {
        self.room_caps_route_ok(source)
            && self.room_caps_dialog.is_none()
            && self.room_rename_dialog.is_none()
            && self.group_final_dialog.is_none()
            && self.saved_document.is_none()
            && !self.app_settings_has_draft(cx)
            && !self.attachment_draft_pending(cx)
            && self.restored_draft.is_none()
            && self
                .group_recipients
                .as_ref()
                .is_none_or(|r| r.selected.is_empty())
    }
    fn room_move_busy_ids(&self) -> BTreeSet<Id> {
        let mut busy = self.room_caps_busy_ids();
        busy.extend(self.group_watch.as_ref().map(|(room, _, _, _)| *room));
        // Also bind every affected account's native and outbound leases,
        // including aliases and cancelling workers; do not stop them.
        busy.extend(
            self.data
                .accounts
                .iter()
                .filter(|a| self.outbound_session_busy(a.id, false))
                .map(|a| a.id),
        );
        busy
    }
    fn room_move_draft_ids(&self, source: Id, destination: Id) -> Vec<Id> {
        let mut ids = self.kept_drafts.entries().iter().filter(|d| {
            !d.quarantined() && matches!(d.pin().target(), DraftTarget::Group(id) if id == source || id == destination)
        }).map(|d| d.id()).collect::<Vec<_>>();
        ids.sort_unstable();
        ids
    }
    pub(super) fn room_move_button(
        &self,
        source: Id,
        member: Id,
        cx: &mut Context<Self>,
    ) -> Button {
        let pin = RosterPin::capture(self, source)
            .ok()
            .filter(|p| p.member_name(member).is_some());
        let ready = self.room_move_route_ok(source, cx)
            && pin.is_some()
            && self.data.rooms.iter().any(|r| r.id != source)
            && !self.busy.contains_key(&source)
            && !self.busy.contains_key(&member);
        Button::new(SharedString::from(format!("move-member-{member}")))
            .small()
            .label("Move")
            .accessibility_label(format!(
                "Move {} to another group",
                self.data
                    .account(member)
                    .map(|a| a.name.as_str())
                    .unwrap_or("member")
            ))
            .tooltip(if ready {
                "Move to another local group"
            } else {
                "Stop observation, finish work and clear current drafts; another group is required"
            })
            .disabled(!ready)
            .on_click(cx.listener(move |v, _, w, cx| {
                if let Some(pin) = pin.as_ref() {
                    v.open_room_move(pin, member, w, cx);
                }
            }))
    }
    fn room_move_matches(&self, handle: DialogId) -> bool {
        self.room_move_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle)
    }
    pub(super) fn close_room_move(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = self.room_move_dialog.take() {
            w.close_dialog_by_id(d.handle, cx);
            cx.notify();
        }
    }
    fn room_move_target_ok(&self, d: &RoomMoveDialog, destination: Id, cx: &App) -> bool {
        let busy = self.room_move_busy_ids();
        let idle = |pin: &RosterPin| {
            !busy.contains(&pin.id)
                && pin.members.iter().all(|(a, _, _)| !busy.contains(&a.id))
                && self
                    .data
                    .rooms
                    .iter()
                    .find(|r| r.id == pin.id)
                    .is_some_and(|r| r.active.is_none() && r.queue.is_empty())
                && (pin.members.is_empty()
                    || conclave::room_dispatch_fence::require_release(
                        &self.data,
                        pin.id,
                        &pin.members.iter().map(|(a, _, _)| a.id).collect::<Vec<_>>(),
                        &busy,
                    )
                    .is_ok())
        };
        self.room_move_route_ok(d.source.id, cx)
            && idle(&d.source)
            && d.source.matches(self)
            && d.source.member_name(d.member).is_some()
            && d.selected(cx).is_some_and(|t| {
                !t.unavailable && t.pin.id == destination && t.pin.matches(self) && idle(&t.pin)
            })
    }
    fn room_move_review_current(
        &self,
        d: &RoomMoveDialog,
        review: &ReviewedMove,
        cx: &App,
    ) -> bool {
        self.room_move_target_ok(d, review.change.destination(), cx)
            && review.affected_drafts
                == self.room_move_draft_ids(d.source.id, review.change.destination())
    }
    fn open_room_move(
        &mut self,
        source: &RosterPin,
        member: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.room_move_dialog.is_some()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || !self.room_move_route_ok(source.id, cx)
            || !source.matches(self)
            || source.member_name(member).is_none()
        {
            return;
        }
        let busy = self.room_move_busy_ids();
        let alias =
            conclave::group_address::group_alias(source.member_name(member).unwrap_or_default())
                .to_lowercase();
        let targets = self
            .data
            .rooms
            .iter()
            .enumerate()
            .filter_map(|(index, r)| {
                if r.id == source.id {
                    return None;
                }
                let pin = RosterPin::capture(self, r.id).ok()?;
                // Include exact stable local list positions to distinguish equal
                // names without exposing identifiers or other group history.
                let unavailable = pin.members.len() >= 32
                    || pin.members.iter().any(|(a, _, _)| {
                        conclave::group_address::group_alias(&a.name).to_lowercase() == alias
                            || busy.contains(&a.id)
                    })
                    || busy.contains(&r.id)
                    || r.active.is_some()
                    || !r.queue.is_empty();
                let title = format!(
                    "{} · {} members · #{}{}",
                    pin.name,
                    pin.members.len(),
                    index + 1,
                    if unavailable { " · unavailable" } else { "" }
                );
                Some(TargetChoice {
                    pin,
                    title: title.into(),
                    unavailable,
                })
            })
            .collect::<Vec<_>>();
        if targets.iter().all(|t| t.unavailable) {
            self.status = "No other group is available for this member.".into();
            cx.notify();
            return;
        }
        let select = cx.new(|cx| SelectState::new(targets.clone(), None, w, cx));
        cx.subscribe(
            &select,
            |v, observed, _: &SelectEvent<Vec<TargetChoice>>, cx| {
                if let Some(d) = v
                    .room_move_dialog
                    .as_mut()
                    .filter(|d| d.select.entity_id() == observed.entity_id())
                {
                    d.review = None;
                    d.error = None;
                    cx.notify();
                }
            },
        )
        .detach();
        cx.observe(&select, |v, observed, cx| {
            if let Some(d) = v
                .room_move_dialog
                .as_mut()
                .filter(|d| d.select.entity_id() == observed.entity_id())
                && d.review.as_ref().is_some_and(|review| {
                    d.select.read(cx).selected_value() != Some(&review.change.destination())
                })
            {
                d.review = None;
                d.error = None;
            }
            cx.notify();
        })
        .detach();
        let weak = cx.weak_entity();
        let handle_cell = std::rc::Rc::new(std::cell::Cell::new(None));
        let close_id = handle_cell.clone();
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let Some(handle) = close_id.get() else {
                return dialog;
            };
            let body = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    if !v.room_move_matches(handle) {
                        return div().into_any_element();
                    }
                    v.room_move_body(cx).into_any_element()
                })
            });
            let footer = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    if !v.room_move_matches(handle) {
                        return div().into_any_element();
                    }
                    let d = v.room_move_dialog.as_ref().unwrap();
                    let destination = d.selected(cx).map(|t| t.pin.id);
                    let review = d
                        .review
                        .as_ref()
                        .filter(|r| v.room_move_review_current(d, r, cx))
                        .map(|r| r.change.id());
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .child(Button::new("room-move-cancel").label("Cancel").on_click(
                            cx.listener(move |v, _, w, cx| {
                                if v.room_move_matches(handle) {
                                    v.close_room_move(w, cx)
                                }
                            }),
                        ))
                        .child(
                            Button::new("room-move-review")
                                .label("Review move")
                                .disabled(
                                    destination.is_none_or(|id| !v.room_move_target_ok(d, id, cx))
                                        || review.is_some(),
                                )
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    if let Some(destination) = destination {
                                        v.review_room_move(handle, destination, cx)
                                    }
                                })),
                        )
                        .child(
                            Button::new("room-move-confirm")
                                .primary()
                                .label("Move locally")
                                .disabled(review.is_none())
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    if let Some(review) = review {
                                        v.confirm_room_move(handle, review, w, cx)
                                    }
                                })),
                        )
                        .into_any_element()
                })
            });
            let on_close = weak.clone();
            dialog
                .title("Move group member")
                .width(window.rem_size() * 32.)
                .overlay_closable(false)
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .footer(footer.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _, app| {
                    let _ = on_close.update(app, |v, cx| {
                        if v.room_move_matches(handle) {
                            v.room_move_dialog = None;
                            cx.notify();
                        }
                    });
                })
        });
        handle_cell.set(Some(handle));
        self.room_move_dialog = Some(RoomMoveDialog {
            handle,
            source: source.clone(),
            member,
            targets,
            select,
            review: None,
            error: None,
        });
        cx.notify();
    }
    fn room_move_body(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut panel = v_flex().id("room-move-dialog").gap_3().test_support();
        let Some(d) = self.room_move_dialog.as_ref() else {
            return panel;
        };
        let ready = self.room_move_route_ok(d.source.id, cx) && d.source.matches(self);
        panel=panel.child(div().text_sm().child(format!("{} · from {}",d.source.member_name(d.member).unwrap_or("Member"), d.source.name)))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Changes only local ownership. The direct chat stays hidden. Previous group and private histories stay local; no message is sent."))
            .child(Field::new().label("Destination group").required(true).child(Select::new(&d.select).id("room-move-target").placeholder("Choose another group").accessibility_label("Destination group").disabled(!ready)));
        if !ready {
            panel = panel.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child("The source or current work changed. Close and reopen this dialog."),
            );
        }
        if let Some(review) = &d.review {
            let target = d
                .targets
                .iter()
                .find(|t| t.pin.id == review.change.destination());
            panel=panel.child(v_flex().id("room-move-reviewed").gap_1().border_1().border_color(cx.theme().border).rounded_md().p_2().test_support()
                .child(div().font_weight(FontWeight::SEMIBOLD).child("Review exact transfer"))
                .child(div().text_sm().child(format!("{}: {} → {}", review.change.member_name(), review.change.source_name(), target.map(|t|t.title.as_ref()).unwrap_or(review.change.destination_name()))))
                .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("{} retained group draft(s) become copy/discard only. Existing schedules stay paused; no worker is stopped.",review.affected_drafts.len()))));
        }
        if let Some(error) = &d.error {
            panel = panel.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(error.clone()),
            );
        }
        panel
    }
    fn review_room_move(&mut self, handle: DialogId, destination: Id, cx: &mut Context<Self>) {
        if !self.room_move_matches(handle) {
            return;
        }
        let result = (|| -> conclave::Result<ReviewedMove> {
            let d = self.room_move_dialog.as_ref().ok_or(Error::Conflict)?;
            if !self.room_move_target_ok(d, destination, cx) {
                return Err(Error::Conflict);
            }
            let change = RoomMemberMoveReview::prepare(
                &self.data,
                d.source.id,
                d.member,
                destination,
                &self.room_move_busy_ids(),
            )?;
            Ok(ReviewedMove {
                change,
                affected_drafts: self.room_move_draft_ids(d.source.id, destination),
            })
        })();
        let d = self.room_move_dialog.as_mut().unwrap();
        match result {
            Ok(review) => {
                d.review = Some(review);
                d.error = None;
            }
            Err(e) => {
                d.review = None;
                d.error = Some(format!(
                    "Move cannot be reviewed: {e}. Finish work or close and reopen."
                ));
            }
        }
        cx.notify();
    }
    fn confirm_room_move(
        &mut self,
        handle: DialogId,
        review_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.room_move_matches(handle) {
            return;
        }
        let Some(review) = self
            .room_move_dialog
            .as_ref()
            .and_then(|d| d.review.as_ref())
            .filter(|r| r.change.id() == review_id)
            .cloned()
        else {
            return;
        };
        let result = (|| -> conclave::Result<()> {
            let d = self.room_move_dialog.as_ref().ok_or(Error::Conflict)?;
            if !self.room_move_review_current(d, &review, cx) {
                return Err(Error::Conflict);
            }
            let busy = self.room_move_busy_ids();
            self.store
                .save_room_member_move(&mut self.data, &review.change, &busy)?;
            self.kept_drafts
                .quarantine_target(DraftTarget::Group(review.change.source()));
            self.kept_drafts
                .quarantine_target(DraftTarget::Group(review.change.destination()));
            self.reconcile_local_drafts();
            self.room_history_member = None;
            self.room_history_limits.clear();
            self.group_recipients = None;
            self.group_forward = None;
            self.group_overlap.clear();
            self.group_history_gaps.clear();
            Ok(())
        })();
        match result {
            Ok(()) => {
                self.status="Member moved locally. Direct route stays hidden; histories preserved. Nothing sent.".into();
                self.close_room_move(w, cx);
            }
            Err(e) => {
                if let Some(d) = self.room_move_dialog.as_mut() {
                    d.review = None;
                    d.error = Some(format!("Move not saved: {e}. Review again."));
                }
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
    fn native_group_member_move_exact_review_no_direct_route_or_history_transfer() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            std::thread::Builder::new()
                .name(format!("group-move-{width}"))
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise(width, height))
                .unwrap()
                .join()
                .unwrap();
        }
    }
    fn exercise(width: f32, height: f32) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut state = Snapshot::default();
        let mut ids = Vec::new();
        for name in ["Alpha", "Beta", "Gamma"] {
            let a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            ids.push(a.id);
            state.add_account(a).unwrap();
        }
        let [member, b, c]: [Id; 3] = ids.try_into().unwrap();
        let source = state
            .create_owned_room("Source", vec![member], RoomMode::Manual)
            .unwrap();
        let destination = state
            .create_owned_room("Destination", vec![b], RoomMode::Manual)
            .unwrap();
        let alternative = state
            .create_owned_room("Alternative", vec![c], RoomMode::Manual)
            .unwrap();
        let old_epoch = state.rooms[0].member_epoch(member).unwrap();
        state
            .append(
                member,
                Message::new(
                    Role::Assistant,
                    "private local only".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        state.rooms[0].messages.push(
            Message::new(
                Role::Assistant,
                "old public source".into(),
                Some(member),
                Delivery::Accepted,
            )
            .unwrap(),
        );
        store.save(&state).unwrap();
        let before = serde_json::to_value(&state).unwrap();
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
                        size: size(px(width), px(height)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |w, cx| {
                    let v = cx.new(move |cx| View::new(store, state, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        cx.run_until_parked();
        let window = cx.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        let move_button = SharedString::from(format!("move-member-{member}"));
        let direct = SharedString::from(format!("account-{member}"));
        // Select commits via GPUI's defer_in at the end of the current
        // effect cycle. Each real pointer event settles outside the outer
        // HeadlessAppContext update before we inspect or review its value.
        let choose = |cx: &mut gpui_kit::HeadlessAppContext, row: usize, expected: Id| {
            cx.update_window(window, |_, w, cx| {
                w.click("room-move-target", cx);
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                let item = SharedString::from(format!(
                    "list-item-{}",
                    gpui_kit::component::IndexPath::new(row)
                ));
                assert!(w.find(item.clone()).visible());
                w.click(item, cx);
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                let d = view.read(cx).room_move_dialog.as_ref().unwrap();
                assert_eq!(
                    d.select.read(cx).selected_value(),
                    Some(&expected),
                    "stock Select pointer selection must commit before Review"
                );
                assert!(
                    w.try_find(SharedString::from(format!(
                        "list-item-{}",
                        gpui_kit::component::IndexPath::new(row)
                    )))
                    .is_none(),
                    "stock Select must dismiss its popup"
                );
            })
            .unwrap();
        };
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click(SharedString::from(format!("room-{source}")), cx);
            assert!(w.try_find(direct.clone()).is_none());
            crate::open_inspector_section(w, "room-dispatch-section", cx);
            crate::reveal_inspector_section(w, "observe-group", cx);
            if view.read(cx).group_watch.is_some() {
                w.click("observe-group", cx);
            }
            assert!(view.read(cx).group_watch.is_none());
            crate::open_inspector_section(w, "workbench-chat", cx);
            crate::reveal_inspector_section(w, move_button.clone(), cx);
            assert!(w.find(move_button.clone()).visible());
            w.click(move_button.clone(), cx);
            assert!(w.find("room-move-dialog").visible());
            assert_eq!(w.find("room-move-confirm").disabled(), Some(true));
        })
        .unwrap();
        cx.run_until_parked();
        choose(&mut cx, 0, destination);
        cx.update_window(window, |_, w, cx| {
            assert!(w.find("room-move-review").visible());
            w.click("room-move-review", cx);
        })
        .unwrap();
        cx.run_until_parked();
        let (handle, old) = cx
            .update_window(window, |_, w, cx| {
                w.render_frame(cx);
                assert!(w.find("room-move-reviewed").visible());
                let d = view.read(cx).room_move_dialog.as_ref().unwrap();
                (d.handle, d.review.as_ref().unwrap().change.id())
            })
            .unwrap();
        choose(&mut cx, 1, alternative);
        choose(&mut cx, 0, destination);
        cx.update_window(window, |_, w, cx| {
            assert!(
                view.read(cx)
                    .room_move_dialog
                    .as_ref()
                    .unwrap()
                    .review
                    .is_none()
            );
            w.click("room-move-review", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            let fresh = view
                .read(cx)
                .room_move_dialog
                .as_ref()
                .unwrap()
                .review
                .as_ref()
                .unwrap()
                .change
                .id();
            assert_ne!(old, fresh);
            view.update(cx, |v, cx| {
                v.confirm_room_move(handle, old, w, cx);
                assert_eq!(
                    v.room_move_dialog
                        .as_ref()
                        .unwrap()
                        .review
                        .as_ref()
                        .unwrap()
                        .change
                        .id(),
                    fresh
                );
                assert_eq!(serde_json::to_value(&v.data).unwrap(), before);
                // A cancelled but still registered observation lease blocks
                // both rosters until actual worker completion.
                v.group_observation_leases.insert(
                    b,
                    GroupObservationLease {
                        room: destination,
                        generation: Id::new_v4(),
                        flag: Arc::new(AtomicBool::new(true)),
                    },
                );
                v.confirm_room_move(handle, fresh, w, cx);
                assert_eq!(serde_json::to_value(&v.data).unwrap(), before);
                assert!(v.room_move_dialog.as_ref().unwrap().review.is_none());
                v.group_observation_leases.remove(&b);
                cx.notify();
            });
            w.render_frame(cx);
            w.click("room-move-review", cx);
            assert!(w.find("room-move-reviewed").visible());
            w.click("room-move-confirm", cx);
            assert!(view.read(cx).room_move_dialog.is_none());
            assert!(w.try_find(direct.clone()).is_none());
            let v = view.read(cx);
            assert!(v.selection == Selection::Room(source));
            assert!(v.data.require_direct_owner(member).is_err());
            assert!(v.data.require_group_owner(destination, member).is_ok());
            assert!(v.data.rooms[0].members.is_empty());
            assert_eq!(v.data.rooms[0].messages[0].text, "old public source");
            assert!(v.data.rooms[1].messages.is_empty());
            assert_ne!(v.data.rooms[1].member_epoch(member).unwrap(), old_epoch);
            assert_eq!(v.data.messages(member)[0].text, "private local only");
            assert_eq!(
                serde_json::to_value(v.store.load().unwrap()).unwrap(),
                serde_json::to_value(&v.data).unwrap()
            );
            assert!(v.credentials.is_empty() && v.busy.is_empty() && v.group_watch.is_none());
        })
        .unwrap();
        cx.run_until_parked();
    }
}

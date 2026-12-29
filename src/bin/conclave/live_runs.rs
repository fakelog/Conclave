//! Local run ledger, inspired by BotArk LiveRunsPanel. A durable claim is
//! not a remote running turn, and an unknown delivery is never retried here.
use super::*;
use conclave::dot_native_journal::NativeState;
use gpui_kit::component::{ActiveTheme as _, WindowExt as _};
use ring::digest::{SHA256, digest as sha256};

const MAX_ROWS: usize = 128;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum RunKind {
    Direct,
    Group,
    Native,
}

#[derive(Clone, PartialEq, Eq)]
struct RunRow {
    kind: RunKind,
    target: Id,
    record: Id,
    title: String,
    state: String,
    digest: [u8; 32],
    thread: Option<String>,
}

fn digest(value: &impl serde::Serialize) -> Option<[u8; 32]> {
    sha256(&SHA256, &serde_json::to_vec(value).ok()?)
        .as_ref()
        .try_into()
        .ok()
}

fn native_label(state: NativeState) -> Option<&'static str> {
    match state {
        NativeState::Claimed => Some("Native · durable claim"),
        NativeState::Accepted => Some("Native · accepted turn; completion not established"),
        NativeState::Unknown => Some("Native · outcome unknown"),
        NativeState::RemoteFailed => Some("Native · recorded remote failure"),
        NativeState::RemoteCompletedWithoutResult => {
            Some("Native · recorded completion without result")
        }
        NativeState::Completed | NativeState::Interrupted => None,
    }
}

fn runs(data: &Snapshot) -> (Vec<RunRow>, usize) {
    let mut rows = Vec::new();
    let mut count = 0;
    let mut add = |row: RunRow| {
        count += 1;
        if rows.len() < MAX_ROWS {
            rows.push(row);
        }
    };
    // Group routes only expose their own dispatch ledger, never member DMs.
    for room in &data.rooms {
        if room.members.is_empty()
            || room
                .members
                .iter()
                .any(|id| data.require_group_owner(room.id, *id).is_err())
            || (room.active.is_none() && room.queue.is_empty() && room.paused.is_none())
        {
            continue;
        }
        let Some(digest) = digest(&(
            room.id,
            &room.name,
            &room.members,
            &room.member_epochs,
            &room.active,
            &room.queue,
            room.paused,
            room.mode,
            &room.caps,
        )) else {
            continue;
        };
        let mut state = format!(
            "Group · {} active claim · {} queued",
            usize::from(room.active.is_some()),
            room.queue.len()
        );
        if let Some(reason) = room.paused {
            state.push_str(&format!(" · paused ({reason:?})"));
        }
        add(RunRow {
            kind: RunKind::Group,
            target: room.id,
            record: room.id,
            title: room.name.clone(),
            state,
            digest,
            thread: None,
        });
    }
    for account in &data.accounts {
        if account.provider != Provider::Dot
            || data
                .active_account_for(account, conclave::active_route::RouteUse::Direct)
                .is_err()
        {
            continue;
        }
        for message in data.messages(account.id).iter().rev() {
            if message.role != Role::User
                || message.member.is_some()
                || message.outbox_reviewed_at_ms.is_some()
            {
                continue;
            }
            let state = match message.delivery {
                Delivery::Sending => "Direct · durable sending claim",
                Delivery::Unknown => "Direct · delivery unknown",
                _ => continue,
            };
            let Some(digest) = digest(&(account, message)) else {
                continue;
            };
            add(RunRow {
                kind: RunKind::Direct,
                target: account.id,
                record: message.id,
                title: account.name.clone(),
                state: state.into(),
                digest,
                thread: None,
            });
        }
    }
    for record in data.native_journal.records().iter().rev() {
        let Ok(account) = data.account(record.account()) else {
            continue;
        };
        if account.provider != Provider::Dot
            || data
                .active_account_for(account, conclave::active_route::RouteUse::Direct)
                .is_err()
        {
            continue;
        }
        let Some(label) = native_label(record.state()) else {
            continue;
        };
        let Some(digest) = digest(&(account, record)) else {
            continue;
        };
        add(RunRow {
            kind: RunKind::Native,
            target: account.id,
            record: record.id(),
            title: account.name.clone(),
            state: label.into(),
            digest,
            thread: Some(record.thread().into()),
        });
    }
    (rows, count)
}

#[derive(Clone, PartialEq, Eq)]
struct RunPin {
    row: RunRow,
    navigation: Id,
    settings: Id,
    credentials: Vec<(Account, Option<Id>)>,
}

impl View {
    fn run_pin(&self, row: RunRow) -> Option<RunPin> {
        let ids = if row.kind == RunKind::Group {
            self.data
                .rooms
                .iter()
                .find(|room| room.id == row.target)?
                .members
                .clone()
        } else {
            vec![row.target]
        };
        Some(RunPin {
            row,
            navigation: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
            credentials: ids
                .into_iter()
                .map(|id| {
                    Some((
                        self.data.account(id).ok()?.clone(),
                        self.credentials.generation(id),
                    ))
                })
                .collect::<Option<Vec<_>>>()?,
        })
    }

    fn live_runs_jump(&mut self, pin: &RunPin, w: &mut Window, cx: &mut Context<Self>) {
        if self.selection != Selection::LiveRuns
            || self.app_settings_open
            || self.group_management
            || self.room_creating
            || self.adding
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.app_settings_has_draft(cx)
            || !self.secret.read(cx).value().is_empty()
        {
            return;
        }
        let (rows, _) = runs(&self.data);
        let mut matching = rows.into_iter().filter(|row| {
            row.kind == pin.row.kind && row.target == pin.row.target && row.record == pin.row.record
        });
        let Some(row) = matching.next() else { return };
        if matching.next().is_some() || self.run_pin(row).as_ref() != Some(pin) {
            return;
        }
        let target = if pin.row.kind == RunKind::Group {
            Selection::Room(pin.row.target)
        } else {
            Selection::Account(pin.row.target)
        };
        self.navigate(target, w, cx);
        if self.selection != target || self.app_settings_open || self.group_management {
            return;
        }
        if pin.row.kind == RunKind::Native {
            // The existing Native pane exposes the current journal and any
            // eligible explicit interrupt. This action does not resume a turn.
            if self.open_inspector_pane(pin.row.target, DotPane::Native, w, cx)
                && let Some(thread) = pin.row.thread.as_ref()
            {
                self.native_select_journal_thread(pin.row.target, thread.clone(), w, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn open_live_runs(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.app_settings_has_draft(cx)
            || !self.secret.read(cx).value().is_empty()
            || self.dot_picker_request.is_some()
            || self.dot_memory_source_review.is_some()
            || self.dot_memory_save_review.is_some()
            || !self.dot_memory_edit_text.read(cx).value().is_empty()
            || !self.dot_goal_draft.read(cx).value().is_empty()
            || !self.dot_memory_source_path.read(cx).value().is_empty()
            || !self.dot_memory_draft_path.read(cx).value().is_empty()
        {
            self.status = "Finish current reviews and drafts before opening Live runs.".into();
            cx.notify();
            return;
        }
        self.navigate(Selection::LiveRuns, w, cx);
    }

    pub(super) fn live_runs_button(&self, compact: bool, cx: &mut Context<Self>) -> Button {
        let (_, count) = runs(&self.data);
        let label = format!("Live runs · {count} local records");
        let icon = gpui_kit::assets::IconName::GalleryVerticalEnd;
        let selected = self.selection == Selection::LiveRuns;
        Button::new("live-runs-nav")
            .ghost()
            .small()
            .accessibility_label(label.clone())
            .accessibility_id("conclave.sidebar.live-runs")
            .aria_selected(selected)
            .tooltip(label)
            .when(selected, |b| b.primary())
            .when(compact, |b| b.w(px(44.)).h(px(44.)).icon(icon))
            .when(!compact, |b| {
                b.w_full().px_2().child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .items_center()
                        .child(gpui_kit::component::Icon::new(icon).small())
                        .child(div().flex_1().child("Live runs"))
                        .when(count > 0, |row| {
                            row.child(div().text_xs().child(if count > 99 {
                                "99+".into()
                            } else {
                                count.to_string()
                            }))
                        }),
                )
            })
            .on_click(cx.listener(|this, _, w, cx| this.open_live_runs(w, cx)))
    }

    pub(super) fn live_runs_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (rows, count) = runs(&self.data);
        let muted = cx.theme().muted_foreground;
        let border = cx.theme().border;
        v_flex().id("live-runs-panel").test_support().size_full().min_h_0()
            .child(h_flex().h(px(52.)).px_4().items_center().gap_2().border_b_1().border_color(border)
                .child(gpui_kit::component::Icon::new(gpui_kit::assets::IconName::GalleryVerticalEnd).small())
                .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child("Live runs")))
            .child(v_flex().id("live-runs-list").min_h_0().flex_1().overflow_y_scroll().p_4().gap_2()
                .child(div().text_sm().child(format!("{count} local records requiring attention or with outstanding claims")))
                .child(div().text_xs().text_color(muted).child("Local journal only. No live remote activity, completion, or elapsed-time inference. Open the original conversation or Native journal to review."))
                .when(count == 0, |panel| panel.child(div().text_sm().text_color(muted).child("No outstanding local records.")))
                .children(rows.into_iter().map(|row| {
                    let key = format!("{:?}-{}-{}",row.kind,row.target,row.record);
                    let pin = self.run_pin(row.clone());
                    h_flex().id(SharedString::from(format!("live-run-row-{key}"))).test_support().p_2().gap_2().items_center().border_1().border_color(border).rounded_md()
                        .child(v_flex().min_w_0().flex_1().gap_1()
                            .child(div().font_weight(FontWeight::MEDIUM).truncate().child(row.title))
                            .child(div().text_xs().child(row.state)))
                        .child(Button::new(SharedString::from(format!("live-run-open-{key}"))).small().label(if row.kind == RunKind::Native { "Open Native journal" } else { "Open conversation" }).disabled(pin.is_none())
                            .on_click(cx.listener(move|this,_,w,cx| { if let Some(pin)=pin.as_ref() { this.live_runs_jump(pin,w,cx); } })))
                }))
                .when(count > MAX_ROWS, |panel| panel.child(div().text_xs().text_color(muted).child(format!("{} more local records omitted from this bounded view.", count-MAX_ROWS)))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn local_runs_never_include_member_private_dm_or_archived_unknown() {
        let mut data = Snapshot::default();
        let mut a = Account::new("Direct", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some("a".into());
        a.remote_room = Some("room-a".into());
        let a_id = a.id;
        let mut b = Account::new("Member", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        b.remote_profile = Some("b".into());
        b.remote_room = Some("room-b".into());
        let b_id = b.id;
        data.add_account(a).unwrap();
        data.add_account(b).unwrap();
        let r = data
            .create_owned_room("Group", vec![b_id], RoomMode::Manual)
            .unwrap();
        data.append(
            a_id,
            Message::new(Role::User, "private direct".into(), None, Delivery::Sending).unwrap(),
        )
        .unwrap();
        let mut archived =
            Message::new(Role::User, "archived".into(), None, Delivery::Unknown).unwrap();
        archived.outbox_reviewed_at_ms = Some(1);
        data.append(a_id, archived).unwrap();
        data.append(
            b_id,
            Message::new(Role::User, "private member".into(), None, Delivery::Unknown).unwrap(),
        )
        .unwrap();
        data.rooms[0]
            .submit("group prompt".into(), &[b_id])
            .unwrap();
        let (rows, count) = runs(&data);
        assert_eq!(count, 2);
        assert_eq!(rows[0].record, r);
        assert_eq!(rows[1].target, a_id);
        assert!(
            rows.iter()
                .all(|row| !row.state.contains("private") && row.target != b_id)
        );
    }
}

// Check actual native WGPU pixels against the local background, not merely
// the accessibility tree: a button can retain its hitbox with a missing SVG.
#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
pub(super) fn assert_stock_glyph(
    w: &Window,
    center: Point<Pixels>,
    context: &str,
) -> image::Rgba<u8> {
    let frame = w.render_to_image().expect("actual WGPU frame");
    let scale = w.scale_factor();
    let x = (f32::from(center.x) * scale).round() as i32;
    let y = (f32::from(center.y) * scale).round() as i32;
    let offset = (10. * scale).round() as i32;
    let radius = (7. * scale).round() as i32;
    let background = *frame.get_pixel((x + offset) as u32, y as u32);
    let distinct = (y - radius..y + radius)
        .flat_map(|py| (x - radius..x + radius).map(move |px| (px, py)))
        .filter(|(px, py)| {
            let p = frame.get_pixel(*px as u32, *py as u32);
            p.0[..3]
                .iter()
                .zip(&background.0[..3])
                .any(|(a, b)| a.abs_diff(*b) > 50)
        })
        .count();
    assert!(
        distinct >= (5. * scale * scale) as usize,
        "{context}: SVG has no visible contrast ({distinct} pixels)"
    );
    println!("{context}: {distinct} contrasting native glyph pixels, background {background:?}");
    background
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod native_tests {
    use super::*;
    use gpui::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn native_live_runs_local_routes_and_stale_jump() {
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
        let mut ids = vec![];
        for suffix in ["a", "b"] {
            let mut account = Account::new(
                &format!("Fixture {suffix}"),
                Provider::Dot,
                Provider::Dot.default_url(),
                "",
            )
            .unwrap();
            account.remote_profile = Some(format!("profile-{suffix}"));
            account.remote_room = Some(format!("room-{suffix}"));
            ids.push(account.id);
            data.add_account(account).unwrap();
        }
        let (a, b) = (ids[0], ids[1]);
        let group = data
            .create_owned_room("Fixture group", vec![b], RoomMode::Manual)
            .unwrap();
        data.rooms[0]
            .submit("group local queue".into(), &[b])
            .unwrap();
        let row = data
            .append(
                a,
                Message::new(Role::User, "local unknown".into(), None, Delivery::Unknown).unwrap(),
            )
            .unwrap();
        store.save(&data).unwrap();
        let before = std::fs::read(&path).unwrap();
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
                    let view = cx.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(view.clone());
                    view
                },
            )
        });
        cx.run_until_parked();
        let window = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            assert!(w.find("live-runs-nav").visible());
            w.click("sidebar-collapse", app);
            w.render_frame(app);
            assert!(w.find("sidebar-collapsed-rail").visible());
            let rail = w.find("live-runs-nav").bounds();
            assert_eq!(rail.size, size(px(44.), px(44.)));
            assert_stock_glyph(w, rail.center(), "Live runs compact rail");
            w.click("live-runs-nav", app);
            assert!(view.read(app).selection == Selection::LiveRuns);
            w.render_frame(app);
            assert!(w.find("live-runs-panel").visible());
            let panel = w.find("live-runs-panel").bounds();
            assert_stock_glyph(
                w,
                point(panel.origin.x + px(23.), panel.origin.y + px(26.)),
                "Live runs title",
            );
            assert!(w.try_find("workbench-container").is_none());
            let old = view
                .read(app)
                .run_pin(
                    runs(&view.read(app).data)
                        .0
                        .into_iter()
                        .find(|x| x.record == row)
                        .unwrap(),
                )
                .unwrap();
            let direct = SharedString::from(format!("live-run-open-Direct-{a}-{row}"));
            assert!(w.find(direct.clone()).visible());
            w.click(direct, app);
            assert!(view.read(app).selection == Selection::Account(a));
            // Existing composer fence must refuse departure with a local draft.
            view.update(app, |v, cx| {
                v.composer.update(cx, |i, cx| i.set_value("draft", w, cx))
            });
            w.render_frame(app);
            w.click("live-runs-nav", app);
            assert!(view.read(app).selection == Selection::Account(a));
            view.update(app, |v, cx| {
                v.composer.update(cx, |i, cx| i.set_value("", w, cx))
            });
            w.render_frame(app);
            w.click("live-runs-nav", app);
            assert!(view.read(app).selection == Selection::LiveRuns);
            // A -> route B -> A navigation epoch invalidates the old callback.
            view.update(app, |v, cx| v.live_runs_jump(&old, w, cx));
            assert!(view.read(app).selection == Selection::LiveRuns);
            let group_btn = SharedString::from(format!("live-run-open-Group-{group}-{group}"));
            w.render_frame(app);
            assert!(w.find(group_btn.clone()).visible());
            w.click(group_btn, app);
            assert!(view.read(app).selection == Selection::Room(group));
            assert!(!view.read(app).credentials.contains(b));
            assert_eq!(std::fs::read(&path).unwrap(), before);
        })
        .unwrap();
    }
}

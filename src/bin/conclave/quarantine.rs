//! Settings-only recovery of unsent text whose former direct route was
//! invalidated by exclusive group ownership. Never exposes send or reorder.
use super::*;
use conclave::{dot_unsent::UnsentItem, room_ownership::RoomOwner};
use gpui_kit::component::ActiveTheme;

#[derive(Clone, PartialEq, Eq)]
struct GroupPin {
    account: Account,
    group: Id,
    epoch: Id,
    scope: app_settings::SettingsScopePin,
}
#[derive(Default)]
pub(super) struct QuarantineSettings {
    open: Option<GroupPin>,
    remove: Option<UnsentItem>,
}
impl QuarantineSettings {
    pub(super) fn lifecycle_review_pending(&self) -> bool {
        self.remove.is_some()
    }
}
impl View {
    pub(super) fn clear_quarantine_settings(&mut self) {
        self.quarantine_settings = QuarantineSettings::default();
    }
    fn quarantine_pin(&self, id: Id, cx: &App) -> Option<GroupPin> {
        if !self.app_settings_account_visible(id, cx)
            || !matches!(
                self.app_settings_page(cx),
                AppSettingsPage::Connections | AppSettingsPage::DotAccounts
            )
            || self.vault_busy
            || self.adding
            || self.room_creating
            || self.rename_dialog.is_some()
            || self.command_palette.is_some()
            || self.workbench_tool.is_some()
        {
            return None;
        }
        let account = self.data.account(id).ok()?.clone();
        if account.provider != Provider::Dot {
            return None;
        }
        let RoomOwner::Group(group) = self.data.room_owner(id).ok()? else {
            return None;
        };
        self.data.require_group_owner(group, id).ok()?;
        let epoch = self
            .data
            .rooms
            .iter()
            .find(|r| r.id == group)?
            .member_epoch(id)
            .ok()?
            .id;
        Some(GroupPin {
            account,
            group,
            epoch,
            scope: self.app_settings_scope_pin(cx),
        })
    }
    fn quarantined_item(&self, id: Id, item: Id, cx: &App) -> Option<&UnsentItem> {
        let pin = self.quarantine_pin(id, cx)?;
        if self.quarantine_settings.open.as_ref() != Some(&pin) {
            return None;
        }
        self.data
            .dot_unsent
            .items()
            .iter()
            .find(|i| i.target().id == id && i.id() == item && i.route_invalidated())
    }
    fn toggle_quarantine_settings(&mut self, id: Id, cx: &mut Context<Self>) {
        let Some(pin) = self.quarantine_pin(id, cx) else {
            self.clear_quarantine_settings();
            cx.notify();
            return;
        };
        if self.quarantine_settings.open.as_ref() == Some(&pin) {
            self.clear_quarantine_settings();
        } else {
            self.quarantine_settings = QuarantineSettings {
                open: Some(pin),
                remove: None,
            };
        }
        cx.notify();
    }
    fn copy_quarantined_settings(&mut self, id: Id, item: Id, cx: &mut Context<Self>) {
        if let Some(i) = self.quarantined_item(id, item, cx) {
            cx.write_to_clipboard(ClipboardItem::new_string(i.text().to_string()));
            self.status = "Quarantined unsent text copied locally".into();
        } else {
            self.status = "Quarantine changed; open it again".into();
        }
        self.quarantine_settings.remove = None;
        cx.notify();
    }
    fn review_remove_quarantined(&mut self, id: Id, item: Id, cx: &mut Context<Self>) {
        self.quarantine_settings.remove = self.quarantined_item(id, item, cx).cloned();
        cx.notify();
    }
    fn confirm_remove_quarantined(&mut self, id: Id, item: Id, cx: &mut Context<Self>) {
        let reviewed = self.quarantine_settings.remove.take();
        if reviewed.is_none() || self.quarantined_item(id, item, cx) != reviewed.as_ref() {
            self.status = "Quarantine removal review expired; nothing removed".into();
            cx.notify();
            return;
        }
        self.status = match self.store.cancel_dot_unsent(&mut self.data, id, item, true) {
            Ok(()) => "Quarantined unsent text removed locally; conversation unchanged".into(),
            Err(e) => format!("Local removal blocked: {e}"),
        };
        cx.notify();
    }
    pub(super) fn quarantine_settings_panel(
        &self,
        id: Id,
        weak: &WeakEntity<View>,
        cx: &App,
    ) -> Option<AnyElement> {
        // A grouped account has no direct-chat entry point, but its prior
        // permanently invalidated text remains under that exact local ID.
        if !matches!(self.data.room_owner(id), Ok(RoomOwner::Group(_))) {
            return None;
        }
        let items = self
            .data
            .dot_unsent
            .items()
            .iter()
            .filter(|i| i.target().id == id && i.route_invalidated())
            .collect::<Vec<_>>();
        if items.is_empty() {
            return None;
        }
        let pin = self.quarantine_pin(id, cx);
        let open = pin
            .as_ref()
            .is_some_and(|p| self.quarantine_settings.open.as_ref() == Some(p));
        let label = format!(
            "{} quarantined unsent ({})",
            if open { "Hide" } else { "Review" },
            items.len()
        );
        Some(v_flex().id(SharedString::from(format!("settings-quarantine-{id}"))).gap_2().p_2().border_1().border_color(cx.theme().border).rounded_md().w_full()
            .child(Button::new(SharedString::from(format!("settings-quarantine-toggle-{id}"))).small().ghost().label(label).aria_expanded(open).disabled(pin.is_none()).on_click(app_settings::settings_click(weak,move|v,_,cx|v.toggle_quarantine_settings(id,cx))))
            .when(open,|p|p.child(div().text_xs().text_color(cx.theme().muted_foreground).child("These texts belonged to the old direct route. They cannot be sent or moved into the group. Copy or remove them locally.")))
            .when(open,|p|p.child(div().id(SharedString::from(format!("settings-quarantine-scroll-{id}"))).max_h(rems(12.)).overflow_y_scroll().child(v_flex().gap_2().children(items.into_iter().map(|item|{
                let key=item.id();
                let reviewed=self.quarantine_settings.remove.as_ref()==Some(item);
                let full=item.text().to_string();
                let mut excerpt: String=full.chars().take(180).collect();
                if excerpt.len()<full.len(){excerpt.push('…');}
                v_flex().id(SharedString::from(format!("settings-quarantine-row-{key}"))).gap_1().p_2().border_1().border_color(cx.theme().border).rounded_md()
                    .child(div().text_xs().child("Quarantined • never sent"))
                    .child(div().text_sm().child(excerpt))
                    .child(h_flex().gap_1().flex_wrap()
                        .child(Button::new(SharedString::from(format!("settings-quarantine-copy-{key}"))).small().label("Copy exact text").on_click(app_settings::settings_click(weak,move|v,_,cx|v.copy_quarantined_settings(id,key,cx))))
                        .when(!reviewed,|r|r.child(Button::new(SharedString::from(format!("settings-quarantine-remove-{key}"))).small().ghost().label("Review removal").on_click(app_settings::settings_click(weak,move|v,_,cx|v.review_remove_quarantined(id,key,cx))))))
                    .when(reviewed,|r|r.child(v_flex().gap_1()
                        .child(div().text_xs().child("Remove this unsent text only? This does not delete any conversation or group history."))
                        .child(div().id(SharedString::from(format!("settings-quarantine-exact-{key}"))).max_h(rems(5.)).overflow_y_scroll().child(div().text_sm().child(full.clone()).test_text(full)).test_support())
                        .child(h_flex().flex_wrap().gap_1()
                            .child(Button::new(SharedString::from(format!("settings-quarantine-keep-{key}"))).small().label("Keep text").on_click(app_settings::settings_click(weak,|v,_,cx|{v.quarantine_settings.remove=None;cx.notify();})))
                            .child(Button::new(SharedString::from(format!("settings-quarantine-confirm-{key}"))).small().danger().label("Remove unsent text").on_click(app_settings::settings_click(weak,move|v,_,cx|v.confirm_remove_quarantined(id,key,cx)))))))
                    .test_support()
            }))).test_support()))
            .test_support().into_any_element())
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
    fn native_group_quarantine_settings_copy_remove_exact_local_item() {
        std::thread::Builder::new()
            .name("quarantine-smoke".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise)
            .unwrap()
            .join()
            .unwrap();
    }
    fn exercise() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut ids = vec![];
        for name in ["Alpha grouped", "Beta grouped", "Zulu direct"] {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("profile-{}", a.id));
            a.remote_room = Some(format!("room-{}", a.id));
            ids.push(a.id);
            data.add_account(a).unwrap();
        }
        let (member, other, direct) = (ids[0], ids[1], ids[2]);
        data.append(
            member,
            Message::new(
                Role::Assistant,
                "Prior direct history; must survive".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
        let text = format!(
            "Exact quarantined Unicode text Ω {}",
            "private local payload ".repeat(15)
        );
        let keys = Credentials::default();
        let item = store
            .enqueue_dot_unsent(&mut data, member, &keys, text.clone())
            .unwrap();
        let other_item = store
            .enqueue_dot_unsent(&mut data, other, &keys, "Other grouped text".into())
            .unwrap();
        let direct_item = store
            .enqueue_dot_unsent(
                &mut data,
                direct,
                &keys,
                "Still valid direct queue text".into(),
            )
            .unwrap();
        let group = data
            .create_owned_room("Fixture group", vec![member, other], RoomMode::Manual)
            .unwrap();
        store.save(&data).unwrap();
        assert!(data.require_direct_owner(member).is_err());
        assert!(
            data.dot_unsent
                .items()
                .iter()
                .find(|x| x.id() == item)
                .unwrap()
                .route_invalidated()
        );
        let original = std::fs::read(&path).unwrap();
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
            w.click("app-settings-open", cx);
            w.click("app-settings-manage", cx);
            assert!(v.read(cx).selection == Selection::Workspace);
            assert!(w.try_find(button("account", member)).is_none());
            assert!(
                w.try_find(button("settings-quarantine-toggle", direct))
                    .is_none()
            );
            let toggle = button("settings-quarantine-toggle", member);
            assert!(w.find(toggle.clone()).visible());
            w.click(toggle.clone(), cx);
            assert!(w.find(button("settings-quarantine-row", item)).visible());
            assert!(
                w.try_find(button("settings-quarantine-row", other_item))
                    .is_none()
            );
            assert!(w.try_find("unsent-review-next").is_none());
            assert!(w.try_find("unsent-confirm-send").is_none());
            assert!(w.try_find(button("unsent-up", item)).is_none());
            let copy = button("settings-quarantine-copy", item);
            assert!(w.find(copy.clone()).visible());
            w.click(copy, cx);
            assert_eq!(
                cx.read_from_clipboard().and_then(|c| c.text()).unwrap(),
                text
            );
            // Direct invocation with another grouped account and exact other
            // item ID still cannot escape the selected local card.
            v.update(cx, |v, cx| {
                v.copy_quarantined_settings(other, other_item, cx)
            });
            assert_eq!(
                cx.read_from_clipboard().and_then(|c| c.text()).unwrap(),
                text
            );
            assert_eq!(std::fs::read(&path).unwrap(), original);
            let review = button("settings-quarantine-remove", item);
            let confirm = button("settings-quarantine-confirm", item);
            w.click(review.clone(), cx);
            assert!(w.try_find(confirm.clone()).is_some());
            assert_eq!(std::fs::read(&path).unwrap(), original);
            crate::app_settings::click_settings_page(w, "General & Security", cx);
        })
        .unwrap();
        // Native SettingsState notifications are delivered at the end of an
        // app event. Separate actual navigation events, as a user does.
        cx.run_until_parked();
        let toggle = button("settings-quarantine-toggle", member);
        let review = button("settings-quarantine-remove", item);
        let confirm = button("settings-quarantine-confirm", item);
        cx.update_window(handle, |_, w, cx| {
            crate::app_settings::click_settings_page(w, "Bot Connections", cx);
            assert!(w.try_find(confirm.clone()).is_none());
            v.update(cx, |v, cx| v.confirm_remove_quarantined(member, item, cx));
            assert_eq!(std::fs::read(&path).unwrap(), original);
            // Native search can temporarily hide an account. Clearing that
            // query must never revive an old destructive local review.
            w.click(toggle.clone(), cx);
            w.click(review.clone(), cx);
            let state = v.read(cx).app_settings_state.clone();
            state.read(cx).focus_handle(cx).focus(w, cx);
            w.input(&v.read(cx).data.account(direct).unwrap().name.clone(), cx);
            w.render_frame(cx);
            assert!(w.try_find(confirm.clone()).is_none());
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.press("escape", cx);
            w.render_frame(cx);
            assert!(v.read(cx).app_settings_state.read(cx).query(cx).is_empty());
            assert!(w.try_find(confirm.clone()).is_none());
            v.update(cx, |v, cx| v.confirm_remove_quarantined(member, item, cx));
            assert_eq!(std::fs::read(&path).unwrap(), original);
            w.click(toggle, cx);
            w.click(review, cx);
            // The native page virtual list also scrolls, independently of
            // the bounded quarantine excerpt. Move the owning account group
            // first, then scroll the inner reviewed text if needed.
            let account_row = button("app-account-row", member);
            if !w.find(confirm.clone()).visible() && w.find(account_row.clone()).visible() {
                w.scroll(
                    account_row,
                    ScrollDelta::Pixels(point(px(0.), px(-260.))),
                    cx,
                );
                w.render_frame(cx);
            }
            for _ in 0..6 {
                if w.find(confirm.clone()).visible() {
                    break;
                }
                w.scroll(
                    button("settings-quarantine-scroll", member),
                    ScrollDelta::Pixels(point(px(0.), px(-110.))),
                    cx,
                );
                w.render_frame(cx);
            }
            assert!(w.find(confirm.clone()).visible());
            w.click(confirm, cx);
            let view = v.read(cx);
            assert!(view.selection == Selection::Workspace);
            assert_eq!(
                view.data.room_owner(member).unwrap(),
                RoomOwner::Group(group)
            );
            assert!(view.data.require_direct_owner(member).is_err());
            assert!(view.data.dot_unsent.items().iter().all(|i| i.id() != item));
            assert!(
                view.data
                    .dot_unsent
                    .items()
                    .iter()
                    .any(|i| i.id() == other_item && i.route_invalidated())
            );
            assert!(
                view.data
                    .dot_unsent
                    .items()
                    .iter()
                    .any(|i| i.id() == direct_item && !i.route_invalidated())
            );
            assert!(view.credentials.is_empty() && view.busy.is_empty());
            assert!(
                view.dot_watch.is_none() && view.dot_live.is_none() && view.group_watch.is_none()
            );
            assert!(
                w.try_find(button("settings-quarantine-toggle", member))
                    .is_none()
            );
            let mut before: serde_json::Value = serde_json::from_slice(&original).unwrap();
            let mut after: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            let removed_before = before
                .as_object_mut()
                .unwrap()
                .remove("dot_unsent")
                .unwrap();
            let removed_after = after.as_object_mut().unwrap().remove("dot_unsent").unwrap();
            assert_eq!(
                before, after,
                "account, ownership and every conversation preserved byte-for-data"
            );
            let before_items = removed_before["items"].as_array().unwrap();
            let after_items = removed_after["items"].as_array().unwrap();
            assert_eq!(before_items.len(), 3);
            assert_eq!(after_items.len(), 2);
            assert_eq!(
                &before_items[1..],
                after_items.as_slice(),
                "other queued rows unmodified"
            );
        })
        .unwrap();
        cx.run_until_parked();
        let screen = cx.capture_screenshot(handle).unwrap();
        assert!(screen.pixels().any(|p| p.0 != screen.get_pixel(0, 0).0));
    }
}

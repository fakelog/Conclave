//! BotArk CommandPalette.openBot hands keyboard focus to the direct Composer.
//! Navigation is already reviewed; this is only the local post-close focus handoff.
use super::*;
use gpui_kit::component::WindowExt as _;

#[derive(Clone, PartialEq, Eq)]
struct PaletteComposerPin {
    account: Account,
    pane: DotPane,
    navigation: Id,
    settings: Id,
    credential: Option<Id>,
}
impl View {
    fn palette_composer_pin(&self, id: Id) -> Option<PaletteComposerPin> {
        if self.selection != Selection::Account(id)
            || self.group_management
            || self.dot_pane == DotPane::Native
            || self.workbench_page != WorkbenchPage::Chat
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || self.direct_reader.is_some()
        {
            return None;
        }
        let active = self
            .data
            .active_account(id, conclave::active_route::RouteUse::Direct)
            .ok()?;
        Some(PaletteComposerPin {
            account: active.account().clone(),
            pane: self.dot_pane,
            navigation: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
            credential: self.credentials.generation(id),
        })
    }

    fn complete_palette_composer_focus(
        &self,
        pin: &PaletteComposerPin,
        prior_focus: Option<FocusHandle>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.palette_composer_pin(pin.account.id).as_ref() != Some(pin)
            // Never steal focus if another action intervened after closing the
            // palette. Account/route ABA is independently fenced above.
            || w.focused(cx) != prior_focus
        {
            return false;
        }
        self.composer.read(cx).focus_handle(cx).focus(w, cx);
        true
    }

    pub(super) fn defer_palette_composer_focus(
        &self,
        target: Selection,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        let Selection::Account(id) = target else {
            return;
        };
        let Some(pin) = self.palette_composer_pin(id) else {
            return;
        };
        let prior_focus = w.focused(cx);
        let weak = cx.weak_entity();
        // Dialog close restores the old focus synchronously. Complete at the
        // end of the same effect cycle, after the View update has unwound.
        // GPUI's FocusHandle is retained by the existing TextareaState and can
        // be focused before its new direct chat layout paints.
        w.defer(cx, move |w, app| {
            let _ = weak.update(app, |v, cx| {
                v.complete_palette_composer_focus(&pin, prior_focus, w, cx);
            });
        });
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc};
    #[::core::prelude::v1::test]
    fn native_palette_direct_focus_and_immediate_typing() {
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
            "Focus fixture Alpha",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let b = Account::new(
            "Focus fixture Beta",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let (a, b) = (a.id, b.id);
        // Distinct actual local Dot rows, no credentials or provider calls.
        for (id, name) in [(a, "Focus fixture Alpha"), (b, "Focus fixture Beta")] {
            let mut row =
                Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            row.id = id;
            data.add_account(row).unwrap();
        }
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
                    let v = cx.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        cx.run_until_parked();
        let window = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        let select = |cx: &mut gpui_kit::HeadlessAppContext, query: &str, pointer: bool| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                w.click("command-palette", app);
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                w.input(query, app);
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                let command = view.read(app).command_palette.as_ref().unwrap().1.clone();
                assert_eq!(command.read(app).matched_count(), 1);
                if pointer {
                    w.click(command.read(app).selected_index().unwrap(), app);
                } else {
                    w.press("enter", app);
                }
            })
            .unwrap();
            cx.run_until_parked();
        };
        select(&mut cx, "Focus fixture Alpha", false);
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            let v = view.read(app);
            assert!(v.selection == Selection::Account(a) && v.command_palette.is_none());
            assert!(v.composer.read(app).focus_handle(app).is_focused(w));
            w.input("keyboard typed without click", app);
            let v = view.read(app);
            assert_eq!(
                v.composer.read(app).value().as_ref(),
                "keyboard typed without click"
            );
            // Existing draft fence still rejects palette navigation.
            w.press("ctrl-k", app);
            assert!(view.read(app).command_palette.is_none());
            assert_eq!(
                view.read(app).composer.read(app).value().as_ref(),
                "keyboard typed without click"
            );
            view.update(app, |v, cx| {
                v.composer.update(cx, |i, cx| i.set_value("", w, cx))
            });
        })
        .unwrap();
        cx.run_until_parked();
        select(&mut cx, "Focus fixture Beta", true);
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            let v = view.read(app);
            assert!(v.selection == Selection::Account(b) && v.command_palette.is_none());
            assert!(v.composer.read(app).focus_handle(app).is_focused(w));
            w.input("pointer chosen typed without click", app);
            let v = view.read(app);
            assert_eq!(
                v.composer.read(app).value().as_ref(),
                "pointer chosen typed without click"
            );
            view.update(app, |v, cx| {
                v.composer.update(cx, |i, cx| i.set_value("", w, cx));
                let old = v.palette_composer_pin(b).unwrap();
                v.navigate(Selection::Account(a), w, cx);
                v.navigate(Selection::Account(b), w, cx);
                v.shortcut_focus.focus(w, cx);
                let focus = w.focused(cx);
                assert!(!v.complete_palette_composer_focus(&old, focus, w, cx));
                assert!(v.shortcut_focus.is_focused(w));
                let current = v.palette_composer_pin(b).unwrap();
                // Another focused element invalidates the deferred handoff.
                assert!(!v.complete_palette_composer_focus(&current, None, w, cx));
                v.dot_pane = DotPane::Native;
                assert!(v.palette_composer_pin(b).is_none());
                v.dot_pane = DotPane::Chat;
                assert!(v.credentials.is_empty());
            });
            assert_eq!(std::fs::read(&path).unwrap(), before);
        })
        .unwrap();
        cx.run_until_parked();
    }
}

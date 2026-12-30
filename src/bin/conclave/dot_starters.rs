//! BotArk ConversationIntro starters for a verified empty local direct Dot.
//! Deliberately insert a literal draft, not upstream's immediate onSend.
use super::*;
use gpui_kit::component::WindowExt as _;

const STARTERS: [&str; 3] = [
    "What can you help me with?",
    "Draft a short status update for the team",
    "Brainstorm five names for a side project",
];

#[derive(Clone, PartialEq, Eq)]
pub(super) struct StarterPin {
    history: DotEmptyHistoryPin,
    draft_revision: Id,
}
impl View {
    pub(super) fn dot_starter_pin(&self, id: Id, cx: &App) -> Option<StarterPin> {
        if self.dot_pane != DotPane::Chat
            || !self.composer.read(cx).value().is_empty()
            || self.composer.read(cx).is_composing()
            || self.restored_draft.is_some()
            || self.prompt_fill.is_some()
            || self.reply_intent_pending()
            || self.attachment_draft_pending(cx)
            || self.generic_files_pending(cx)
            || self.native.has_draft(cx)
            || self.direct_search.is_some()
            || self.dot_watch.is_some()
            || self.direct_dot_send_blocked(id)
            || self
                .data
                .dot_unsent
                .items()
                .iter()
                .any(|item| item.target().id == id)
            || self.kept_drafts.entries().iter().any(|draft| {
                draft.pin().target() == conclave::local_drafts::DraftTarget::Direct(id)
            })
        {
            return None;
        }
        let history = self.dot_empty_history_pin(id)?;
        // Local absence alone is not a new conversation: insist on exact
        // previously verified recent history for this route and credential.
        // No provider request is started by rendering or choosing a starter.
        if !self
            .last_dot_history_read
            .as_ref()
            .is_some_and(|(account, generation)| {
                account == &history.account && *generation == history.credential_generation
            })
        {
            return None;
        }
        Some(StarterPin {
            history,
            draft_revision: self.dot_starter_draft_revision,
        })
    }

    fn insert_dot_starter(
        &mut self,
        pin: &StarterPin,
        index: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.dot_starter_pin(pin.history.account.id, cx).as_ref() != Some(pin)
        {
            return false;
        }
        let Some(text) = STARTERS.get(index).copied() else {
            return false;
        };
        self.dot_starter_draft_revision = Id::new_v4();
        self.composer
            .update(cx, |input, cx| input.set_value(text, w, cx));
        self.composer.read(cx).focus_handle(cx).focus(w, cx);
        cx.notify();
        true
    }

    pub(super) fn dot_starter_panel(
        &self,
        pin: StarterPin,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        v_flex()
            .id("dot-starter-intro")
            .test_support()
            .w_full()
            .max_w(rems(32.))
            .items_center()
            .gap_3()
            .child(
                self.bot_avatar(pin.history.account.id, pin.history.account.name.clone())
                    .large(),
            )
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(pin.history.account.name.clone()),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("Choose a starter to prepare a local draft."),
            )
            .child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .justify_center()
                    .gap_2()
                    .children(STARTERS.iter().enumerate().map(|(index, text)| {
                        let expected = pin.clone();
                        Button::new(SharedString::from(format!("dot-starter-{index}")))
                            .small()
                            .label(*text)
                            .tooltip("Insert into composer — not sent")
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.insert_dot_starter(&expected, index, w, cx);
                            }))
                    })),
            )
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc};
    #[::core::prelude::v1::test]
    fn native_empty_dot_starters_insert_only_exact_current_draft() {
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
        let mut a = Account::new(
            "Starter fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        a.remote_profile = Some("starter-profile".into());
        a.remote_room = Some("starter-room".into());
        let b = Account::new(
            "Other fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let (id, other) = (a.id, b.id);
        data.add_account(a).unwrap();
        data.add_account(b).unwrap();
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
                    let view = cx.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(view.clone());
                    view
                },
            )
        });
        cx.run_until_parked();
        let window = cx.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate(Selection::Account(id), w, cx);
                // Local synthetic credentials only; no watcher, request,
                // history fetch or adapter construction in this fixture.
                v.credentials
                    .set(id, "synthetic-starter-fixture".into())
                    .unwrap();
                v.dot_pane = DotPane::Chat;
                assert!(v.dot_starter_pin(id, cx).is_none());
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find("dot-starter-intro").is_none());
            assert!(w.find("dot-open-history-controls").visible());
            view.update(cx, |v, cx| {
                let account = v.data.account(id).unwrap().clone();
                v.record_verified_history_read(&account);
                cx.notify();
            });
        })
        .unwrap();
        cx.run_until_parked();
        let old = cx
            .update_window(window, |_, w, cx| {
                w.render_frame(cx);
                assert!(w.find("dot-starter-intro").visible());
                for index in 0..3 {
                    assert!(
                        w.find(SharedString::from(format!("dot-starter-{index}")))
                            .visible()
                    );
                }
                let old = view.read(cx).dot_starter_pin(id, cx).unwrap();
                w.click("dot-starter-1", cx);
                assert_eq!(
                    view.read(cx).composer.read(cx).value().as_ref(),
                    STARTERS[1]
                );
                assert!(
                    view.read(cx)
                        .composer
                        .read(cx)
                        .focus_handle(cx)
                        .is_focused(w)
                );
                assert!(view.read(cx).data.messages(id).is_empty());
                w.render_frame(cx);
                assert!(w.try_find("dot-starter-intro").is_none());
                w.press("ctrl-a", cx);
                w.press("backspace", cx);
                old
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            view.update(cx, |v, cx| {
                assert!(v.composer.read(cx).value().is_empty());
                assert!(!v.insert_dot_starter(&old, 0, w, cx));
                let current = v.dot_starter_pin(id, cx).unwrap();
                v.navigate(Selection::Account(other), w, cx);
                v.navigate(Selection::Account(id), w, cx);
                v.dot_pane = DotPane::Chat;
                assert!(!v.insert_dot_starter(&current, 0, w, cx));
                let current = v.dot_starter_pin(id, cx).unwrap();
                v.credentials
                    .set(id, "replacement-synthetic-token".into())
                    .unwrap();
                assert!(!v.insert_dot_starter(&current, 0, w, cx));
                // Restore exact synthetic observation only to exercise
                // a newly nonempty canonical local history.
                let account = v.data.account(id).unwrap().clone();
                v.record_verified_history_read(&account);
                let fresh = v.dot_starter_pin(id, cx).unwrap();
                v.data
                    .append(
                        id,
                        Message::new(
                            Role::Assistant,
                            "Existing local message".into(),
                            None,
                            Delivery::Accepted,
                        )
                        .unwrap(),
                    )
                    .unwrap();
                assert!(!v.insert_dot_starter(&fresh, 0, w, cx));
                v.credentials.remove(id);
                assert!(v.composer.read(cx).value().is_empty());
                assert!(v.data.dot_unsent.items().is_empty());
                assert!(v.busy.is_empty());
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find("dot-starter-intro").is_none());
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
        })
        .unwrap();
        cx.run_until_parked();
    }
}

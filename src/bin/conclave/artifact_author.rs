//! BotArk's artifact-author filter, scoped to existing local visible results.
//! No account routing, provider operation, or persisted selection.
use super::*;
use conclave::artifact_gallery as gallery;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};

pub(super) struct AuthorFilter {
    selected: Option<Id>,
    revision: Id,
}
impl AuthorFilter {
    pub(super) fn new() -> Self {
        Self {
            selected: None,
            revision: Id::new_v4(),
        }
    }
    pub(super) fn reset(&mut self) {
        *self = Self::new();
    }
    pub(super) fn selected(&self) -> Option<Id> {
        self.selected
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct AuthorFilterPin {
    workspace: WorkspaceHeaderPin,
    revision: Id,
}
impl View {
    fn artifact_author_pin(&self) -> Option<AuthorFilterPin> {
        if !self.workspace_artifacts || self.artifact_open.is_some() {
            return None;
        }
        Some(AuthorFilterPin {
            workspace: self.workspace_header_pin()?,
            revision: self.artifact_author.revision,
        })
    }
    fn choose_artifact_author(
        &mut self,
        pin: &AuthorFilterPin,
        selected: Option<Id>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.artifact_author_pin().as_ref() != Some(pin)
            || !self.workspace_header_current(&pin.workspace, w, cx)
            || selected == self.artifact_author.selected
            || selected.is_some_and(|id| {
                !gallery::collect(&self.data)
                    .items
                    .iter()
                    .any(|item| item.author_id() == Some(id))
            })
        {
            return false;
        }
        self.artifact_author.selected = selected;
        self.artifact_author.revision = Id::new_v4();
        cx.notify();
        true
    }
    pub(super) fn artifact_author_button(
        &self,
        results: &gallery::Gallery,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let selected = self.artifact_author.selected;
        let choices = results.authors();
        let pin = self.artifact_author_pin();
        let label = match selected {
            None => "All authors".to_owned(),
            Some(id) => choices
                .iter()
                .find(|(author, _)| *author == id)
                .map_or_else(
                    || "Author unavailable".to_owned(),
                    |(_, label)| label.clone(),
                ),
        };
        let detail = if let Some(id) =
            selected.filter(|id| !choices.iter().any(|(author, _)| author == id))
        {
            format!(
                "Selected local author {id} is no longer in the recent gallery. Choose All authors to clear."
            )
        } else {
            format!("Filter by author: {label}")
        };
        let weak = cx.weak_entity();
        Button::new("artifact-author-filter")
            .small()
            .label(label)
            .accessibility_label(detail.clone())
            .tooltip(detail)
            .max_w(rems(16.))
            .dropdown_caret(true)
            .disabled(pin.is_none())
            .dropdown_menu(move |mut menu, _, _| {
                for (author, label) in std::iter::once((None, "All authors".to_owned()))
                    .chain(choices.iter().map(|(id, name)| (Some(*id), name.clone())))
                {
                    let target = weak.clone();
                    menu = menu.item(
                        PopupMenuItem::new(label)
                            .checked(author == selected)
                            .disabled(author == selected || pin.is_none())
                            .on_click(move |_, w, app| {
                                if let (Some(view), Some(pin)) = (target.upgrade(), pin) {
                                    view.update(app, |v, cx| {
                                        v.choose_artifact_author(&pin, author, w, cx);
                                    });
                                }
                            }),
                    );
                }
                menu
            })
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::{TestQueryExt, TestWindowExt};
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn native_artifact_author_filter_exact_local_ids_and_stale_scope() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            std::thread::Builder::new()
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise(width, height))
                .unwrap()
                .join()
                .unwrap();
        }
    }

    fn choose(
        cx: &mut gpui_kit::HeadlessAppContext,
        handle: gpui_kit::AnyWindowHandle,
        label: &str,
    ) {
        // Real separate input turns let the stock popup's deferred
        // DismissEvent retire its menu before another user click.
        cx.update_window(handle, |_, w, app| {
            w.render_frame(app);
            w.click("artifact-author-filter", app);
            w.render_frame(app);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, app| {
            w.render_frame(app);
            let item = w
                .find_all_by_label(label)
                .into_iter()
                .find(|item| item.role() == Some(gpui_kit::Role::MenuItem))
                .unwrap_or_else(|| panic!("exact stock author menu item {label}"));
            assert!(item.visible());
            assert_ne!(item.disabled(), Some(true));
            w.within("popup-menu")
                .click(item.path().last().unwrap().clone(), app);
            w.render_frame(app);
        })
        .unwrap();
        cx.run_until_parked();
    }

    fn exercise(width: f32, height: f32) {
        use conclave::artifact_gallery::{Kind, Source};
        let mut data = Snapshot::default();
        let mut ids = Vec::new();
        for name in ["Same", "Same", "Other"] {
            let account =
                Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            ids.push(account.id);
            data.add_account(account).unwrap();
        }
        let (direct, member, other) = (ids[0], ids[1], ids[2]);
        let row = Message::new(
            Role::Assistant,
            "[FINAL] Direct report".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        let direct_row = row.id;
        data.append(direct, row).unwrap();
        let code = Message::new(
            Role::Assistant,
            "Fixture code\n```rust\nfn sample() {}\n```".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        let code_row = code.id;
        data.append(direct, code).unwrap();
        let private = Message::new(
            Role::Assistant,
            "[FINAL] PRIVATE hidden".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        let private_row = private.id;
        data.append(member, private).unwrap();
        let group = data
            .create_owned_room("Public group", vec![member, other], RoomMode::Manual)
            .unwrap();
        let public = Message::new(
            Role::Assistant,
            "[FINAL] Group report".into(),
            Some(member),
            Delivery::Accepted,
        )
        .unwrap();
        let public_row = public.id;
        let unknown = Message::new(
            Role::Assistant,
            "[FINAL] Unassigned".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        let unknown_row = unknown.id;
        data.rooms[0].messages.extend([public, unknown]);
        let before = serde_json::to_vec(&data).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(&data).unwrap();
        let disk = std::fs::read(store.path()).unwrap();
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
        let handle = cx.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        let card = |source: Source, id: Id, kind: Kind| {
            SharedString::from(format!("artifact-source-{source:?}-{id}-{kind:?}"))
        };
        let direct_card = card(Source::Direct(direct), direct_row, Kind::Final);
        let code_card = card(Source::Direct(direct), code_row, Kind::Code);
        let public_card = card(Source::Group(group), public_row, Kind::Final);
        let unassigned_card = card(Source::Group(group), unknown_row, Kind::Final);
        let private_card = card(Source::Direct(member), private_row, Kind::Final);
        let direct_label = format!("Same · local ID {direct}");
        let member_label = format!("Same · local ID {member}");
        let stale = cx
            .update_window(handle, |_, w, cx| {
                w.render_frame(cx);
                w.within("workspace-lens-tabs").click(1usize, cx);
                w.render_frame(cx);
                assert!(w.find("artifact-author-filter").visible());
                assert!(w.find("artifact-query").visible());
                assert!(w.try_find(private_card.clone()).is_none());
                assert!(w.try_find(direct_card.clone()).is_some());
                assert!(w.try_find(public_card.clone()).is_some());
                assert!(w.try_find(unassigned_card.clone()).is_some());
                view.read(cx).artifact_author_pin().unwrap()
            })
            .unwrap();
        cx.run_until_parked();
        choose(&mut cx, handle, &direct_label);
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(view.read(cx).artifact_author.selected(), Some(direct));
            assert!(w.try_find(direct_card.clone()).is_some());
            assert!(w.try_find(code_card.clone()).is_some());
            assert!(w.try_find(public_card.clone()).is_none());
            assert!(w.try_find(unassigned_card.clone()).is_none());
            view.update(cx, |v, cx| {
                assert!(!v.choose_artifact_author(&stale, Some(member), w, cx))
            });
            // Kind and ID filters combine, without changing the existing kind tabs.
            w.within("artifact-kind-tabs").click(3usize, cx);
            w.render_frame(cx);
            assert!(w.try_find(code_card.clone()).is_some());
            assert!(w.try_find(direct_card.clone()).is_none());
        })
        .unwrap();
        cx.run_until_parked();
        choose(&mut cx, handle, &member_label);
        let removed = cx
            .update_window(handle, |_, w, cx| {
                w.render_frame(cx);
                assert_eq!(view.read(cx).artifact_author.selected(), Some(member));
                assert!(w.find("artifact-empty").visible());
                w.within("artifact-kind-tabs").click(1usize, cx);
                w.render_frame(cx);
                assert!(w.try_find(public_card.clone()).is_some());
                assert!(w.try_find(direct_card.clone()).is_none());
                // Query also composes with the selected author and kind.
                view.update(cx, |v, cx| {
                    v.artifact_query
                        .update(cx, |input, cx| input.set_value("Direct", w, cx))
                });
                w.render_frame(cx);
                assert!(w.find("artifact-empty").visible());
                view.update(cx, |v, cx| {
                    v.artifact_query
                        .update(cx, |input, cx| input.set_value("report", w, cx))
                });
                w.render_frame(cx);
                assert!(w.try_find(public_card.clone()).is_some());
                // Removing the visible author from the bounded gallery must not
                // silently broaden selection. Simulate a local model refresh.
                let removed = view.update(cx, |v, cx| {
                    let row = v.data.rooms[0].messages.remove(0);
                    cx.notify();
                    row
                });
                w.render_frame(cx);
                assert_eq!(view.read(cx).artifact_author.selected(), Some(member));
                assert!(w.find("artifact-empty").visible());
                let stale = view.read(cx).artifact_author_pin().unwrap();
                view.update(cx, |v, cx| {
                    assert!(!v.choose_artifact_author(&stale, Some(member), w, cx))
                });
                removed
            })
            .unwrap();
        cx.run_until_parked();
        choose(&mut cx, handle, "All authors");
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(view.read(cx).artifact_author.selected(), None);
            let current = view.read(cx).artifact_author_pin().unwrap();
            view.update(cx, |v, cx| {
                // Present current filter pin, but the selected author no
                // longer occurs in the visible bounded gallery.
                assert!(!v.choose_artifact_author(&current, Some(member), w, cx));
            });
            assert!(w.try_find(direct_card.clone()).is_some());
            view.update(cx, |v, cx| {
                v.data.rooms[0].messages.insert(0, removed);
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.try_find(public_card.clone()).is_some());
            assert!(w.try_find(private_card.clone()).is_none());
            let stale = view.read(cx).artifact_author_pin().unwrap();
            w.within("workspace-lens-tabs").click(0usize, cx);
            w.render_frame(cx);
            view.update(cx, |v, cx| {
                assert!(!v.choose_artifact_author(&stale, Some(direct), w, cx))
            });
            w.within("workspace-lens-tabs").click(1usize, cx);
            w.render_frame(cx);
            view.update(cx, |v, cx| {
                assert!(!v.choose_artifact_author(&stale, Some(direct), w, cx))
            });
            assert_eq!(serde_json::to_vec(&view.read(cx).data).unwrap(), before);
            assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), disk);
            assert!(view.read(cx).credentials.is_empty() && view.read(cx).busy.is_empty());
        })
        .unwrap();
        cx.run_until_parked();
    }
}

//! Local public group web links. Separate from direct/retained history and
//! external URI review; no browser, transport, file, queue or relay action.
use super::*;
use conclave::{
    artifact_gallery::GroupReplyPin,
    group_web_links::{GroupWebLinkPin, GroupWebLinks},
    markdown_source::WebLink,
};
use gpui_kit::component::{WindowExt as _, dialog::DialogId};
#[cfg(all(target_os = "linux", feature = "portal-open"))]
#[path = "group_link_open.rs"]
pub(crate) mod group_link_open;

#[derive(Clone, Copy)]
struct GroupLinkViewScope {
    group: Id,
    navigation: Id,
    settings: Id,
    viewport: Id,
    scroll_intent: Id,
}
impl GroupLinkViewScope {
    fn capture(view: &View, group: Id) -> Self {
        Self {
            group,
            navigation: view.profile_switch_route_generation,
            settings: view.app_settings_scope_generation,
            viewport: view.group_viewport_owner_generation,
            scroll_intent: view.group_scroll_intent,
        }
    }
    fn current(self, view: &View) -> bool {
        view.group_reply_route_ok(self.group)
            && view.workbench_page == WorkbenchPage::Chat
            && !view.vault_busy
            && self.navigation == view.profile_switch_route_generation
            && self.settings == view.app_settings_scope_generation
            && self.viewport == view.group_viewport_owner_generation
            && self.scroll_intent == view.group_scroll_intent
    }
}
#[derive(Clone)]
struct GroupLinksOpenPin {
    source: GroupWebLinkPin,
    scope: GroupLinkViewScope,
    open_generation: Id,
}
#[derive(Clone)]
struct GroupLinksCopyPin {
    handle: DialogId,
    dialog: Id,
    slot: usize,
    candidate: WebLink,
}
pub(super) struct GroupLinksDialog {
    handle: DialogId,
    id: Id,
    focus: FocusHandle,
    scope: GroupLinkViewScope,
    review: GroupWebLinks,
    #[cfg(all(target_os = "linux", feature = "portal-open"))]
    external: group_link_open::GroupLinkExternal,
}

impl View {
    pub(super) fn group_web_link_button(
        &self,
        pin: &GroupReplyPin,
        row: &Message,
        actions: &group_transcript_rows::GroupRowActions,
    ) -> Option<Button> {
        let source = GroupWebLinkPin::painted(&self.data, &self.credentials, pin, row)?;
        let scope = GroupLinkViewScope::capture(self, source.group());
        let opening = GroupLinksOpenPin {
            source,
            scope,
            open_generation: self.group_links_open_generation,
        };
        Some(
            Button::new(SharedString::from(format!("group-links-{}", pin.message())))
                .small()
                .ghost()
                .compact()
                .label("Links")
                .accessibility_label("Copy web links from this public group contribution")
                .tooltip("Review plain web links from this exact public contribution")
                .disabled(!scope.current(self) || self.group_links_dialog.is_some())
                .on_click(actions.listener(move |v, _, w, cx| {
                    v.open_group_links(&opening, w, cx);
                })),
        )
    }

    fn open_group_links(
        &mut self,
        opening: &GroupLinksOpenPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.group_links_dialog.is_some()
            || opening.scope.group != opening.source.group()
            || !opening.scope.current(self)
            || opening.open_generation != self.group_links_open_generation
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || w.has_active_prompt()
            || !self.group_public_row_in_viewport(opening.source.group(), opening.source.message())
        {
            return false;
        }
        let Some(review) = opening.source.open(&self.data, &self.credentials) else {
            return false;
        };
        #[cfg(all(target_os = "linux", feature = "portal-open"))]
        let external = group_link_open::GroupLinkExternal::capture(self, &review, cx);
        let scope = opening.scope;
        let id = Id::new_v4();
        let weak = cx.weak_entity();
        let cell = std::rc::Rc::new(std::cell::Cell::new(None));
        let dialog_id = cell.clone();
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let Some(handle) = dialog_id.get() else {
                return dialog;
            };
            let height = (window.viewport_size().height - window.rem_size() * 14.).max(px(120.));
            let body = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    if !v.group_links_current(handle, id) {
                        return div().into_any_element();
                    }
                    v.group_links_body(handle, id, height, cx)
                })
            });
            let close = weak.clone();
            dialog
                .title("Public group links")
                .width((window.viewport_size().width - window.rem_size() * 4.).max(px(280.)))
                .max_w(window.rem_size() * 40.)
                .overlay_closable(false)
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _w, app| {
                    let _ = close.update(app, |v, cx| {
                        if v.group_links_dialog
                            .as_ref()
                            .is_some_and(|d| d.handle == handle && d.id == id)
                        {
                            #[cfg(all(target_os = "linux", feature = "portal-open"))]
                            v.close_group_link_child(_w, cx);
                            v.group_links_dialog = None;
                            v.group_links_open_generation = Id::new_v4();
                            cx.notify();
                        }
                    });
                })
        });
        cell.set(Some(handle));
        // Stock Dialog owns synchronous initial focus; no deferred
        // application focus request that could steal from a newer overlay.
        let Some(focus) = w.focused(cx) else {
            w.close_dialog_by_id(handle, cx);
            return false;
        };
        self.group_links_open_generation = Id::new_v4();
        self.group_links_dialog = Some(GroupLinksDialog {
            handle,
            id,
            focus,
            scope,
            review,
            #[cfg(all(target_os = "linux", feature = "portal-open"))]
            external,
        });
        cx.notify();
        true
    }

    fn group_links_current(&self, handle: DialogId, id: Id) -> bool {
        self.group_links_dialog.as_ref().is_some_and(|d| {
            d.handle == handle
                && d.id == id
                && d.scope.current(self)
                && d.scope.group == d.review.group()
                && d.review.current(&self.data, &self.credentials)
        })
    }

    pub(super) fn close_group_links(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        #[cfg(all(target_os = "linux", feature = "portal-open"))]
        self.close_group_link_child(w, cx);
        if let Some(dialog) = self.group_links_dialog.take() {
            self.group_links_open_generation = Id::new_v4();
            w.close_dialog_by_id(dialog.handle, cx);
            cx.notify();
        }
    }
    pub(super) fn invalidate_group_links(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        #[cfg(all(target_os = "linux", feature = "portal-open"))]
        self.invalidate_group_link_open(w, cx);
        if self.group_links_dialog.as_ref().is_some_and(|d| {
            !self.group_links_current(d.handle, d.id)
                || !w.has_active_dialog(cx)
                || w.has_active_sheet(cx)
                || w.has_active_prompt()
        }) {
            self.close_group_links(w, cx);
        }
    }

    fn copy_group_web_link(
        &mut self,
        pin: &GroupLinksCopyPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(dialog) = self.group_links_dialog.as_ref().filter(|d| {
            d.handle == pin.handle
                && d.id == pin.dialog
                && d.scope.current(self)
                && d.scope.group == d.review.group()
                && w.has_active_dialog(cx)
                && !w.has_active_sheet(cx)
                && !w.has_active_prompt()
                && d.focus.contains_focused(w, cx)
        }) else {
            return false;
        };
        let Some(literal) = dialog
            .review
            .resolve(&self.data, &self.credentials, pin.slot, &pin.candidate)
            .map(str::to_owned)
        else {
            return false;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(literal));
        self.status = "Public group web link copied locally; not opened.".into();
        cx.notify();
        true
    }

    fn group_links_body(
        &self,
        handle: DialogId,
        id: Id,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(dialog) = self.group_links_dialog.as_ref() else {
            return div().into_any_element();
        };
        let mut list = v_flex()
            .id("group-links-dialog-body")
            .min_w_0().gap_2()
            .child(div().text_xs().text_color(cx.theme().muted_foreground)
                .child("Up to 16 plain web links from this public contribution. Copy the literal URL. Nothing is fetched here."));
        if dialog.review.candidates().is_empty() {
            list = list.child(
                div()
                    .text_sm()
                    .child("No eligible plain web links in this contribution."),
            );
        }
        for (slot, candidate) in dialog.review.candidates().iter().enumerate() {
            let pin = GroupLinksCopyPin {
                handle,
                dialog: id,
                slot,
                candidate: candidate.clone(),
            };
            #[cfg(all(target_os = "linux", feature = "portal-open"))]
            let open_button = self.group_external_open_button(&pin, cx);
            let url = candidate.destination().to_owned();
            list = list.child(
                h_flex()
                    .min_w_0()
                    .gap_2()
                    .items_start()
                    .flex_shrink_0()
                    .child(
                        div()
                            .id(SharedString::from(format!("group-link-{slot}")))
                            .flex_1()
                            .min_w_0()
                            .overflow_x_scroll()
                            .font_family("monospace")
                            .text_sm()
                            .whitespace_nowrap()
                            .child(url.clone().test_text(url))
                            .test_support(),
                    )
                    .child(
                        Button::new(SharedString::from(format!("group-link-copy-{slot}")))
                            .small()
                            .ghost()
                            .compact()
                            .icon(gpui_kit::assets::IconName::Copy)
                            .label("Copy")
                            .accessibility_label(format!("Copy public group web link {}", slot + 1))
                            .tooltip("Copy only this literal web link; not opened")
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.copy_group_web_link(&pin, w, cx);
                            })),
                    )
                    .when_some(
                        {
                            #[cfg(all(target_os = "linux", feature = "portal-open"))]
                            {
                                open_button
                            }
                            #[cfg(not(all(target_os = "linux", feature = "portal-open")))]
                            {
                                None::<Button>
                            }
                        },
                        |row, button| row.child(button),
                    ),
            );
        }
        v_flex()
            .gap_2()
            .max_h(height)
            .min_w_0()
            .child(
                div()
                    .id("group-links-dialog-scroll")
                    .min_h_0()
                    .min_w_0()
                    .overflow_y_scroll()
                    .child(list.test_support()),
            )
            .child(
                h_flex().justify_end().flex_shrink_0().child(
                    Button::new("group-links-close")
                        .small()
                        .label("Close")
                        .on_click(cx.listener(move |v, _, w, cx| {
                            if v.group_links_dialog.as_ref().is_some_and(|d| {
                                d.handle == handle && d.id == id && d.focus.contains_focused(w, cx)
                            }) && !w.has_active_sheet(cx)
                                && !w.has_active_prompt()
                            {
                                v.close_group_links(w, cx);
                            }
                        })),
                ),
            )
            .into_any_element()
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use conclave::{
        RoomMode,
        artifact_gallery::GroupReplyScope,
        dot_celsius::{CelsiusEvent, CelsiusObservation},
        room_async_projection::RoomProjection,
    };
    use gpui_kit::{base::test_support::texts, test::TestWindowExt};
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn native_group_public_links_exact_visible_source_and_dialog_scope() {
        for (width, height, retained) in [(1440., 900., false), (1024., 768., true)] {
            std::thread::Builder::new()
                .name(format!("public-group-links-{width}"))
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise(width, height, retained))
                .unwrap()
                .join()
                .unwrap();
        }
    }
    fn opening(view: &View, group: Id, row: Id) -> GroupLinksOpenPin {
        let message = view
            .data
            .rooms
            .iter()
            .find(|r| r.id == group)
            .unwrap()
            .messages
            .iter()
            .find(|m| m.id == row)
            .unwrap();
        let pin = GroupReplyScope::capture(&view.data, group)
            .unwrap()
            .pin(message)
            .unwrap();
        GroupLinksOpenPin {
            source: GroupWebLinkPin::painted(&view.data, &view.credentials, &pin, message).unwrap(),
            scope: GroupLinkViewScope::capture(view, group),
            open_generation: view.group_links_open_generation,
        }
    }
    fn copied(view: &View, slot: usize) -> GroupLinksCopyPin {
        let dialog = view.group_links_dialog.as_ref().unwrap();
        GroupLinksCopyPin {
            handle: dialog.handle,
            dialog: dialog.id,
            slot,
            candidate: dialog.review.candidates()[slot].clone(),
        }
    }
    fn exercise(width: f32, height: f32, retained: bool) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut account = Account::new(
            "Fixture Dot",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some("group-links-profile".into());
        account.remote_room = Some("group-links-room".into());
        let member = account.id;
        data.add_account(account.clone()).unwrap();
        let make = |remote: &str, text: &str| {
            conclave::dot::verified_message_for_desktop_fixture(&account,&serde_json::json!({
                "id":remote, "room_id":"group-links-room","account_user_id":"fixture-dot-member","created_at":"2026-01-02T00:00:10Z",
                "content":{"text":text}
            })).unwrap()
        };
        let private = data
            .append(
                member,
                make("private", "https://example.invalid/private-only"),
            )
            .unwrap();
        let group = data
            .create_owned_room("Public links fixture", vec![member], RoomMode::Manual)
            .unwrap();
        data.rooms[0]
            .member_epochs
            .get_mut(&member)
            .unwrap()
            .joined_at_ms = 1;
        let projection = RoomProjection::capture(&data, member, group, 1).unwrap();
        let add = |data: &mut Snapshot, remote: &str, text: &str| {
            projection
                .merge_celsius(
                    data,
                    CelsiusObservation {
                        account: member,
                        profile: "group-links-profile".into(),
                        room: "group-links-room".into(),
                        event: CelsiusEvent::Message {
                            message: Box::new(make(remote, text)),
                            update: false,
                        },
                    },
                )
                .unwrap();
        };
        add(
            &mut data,
            "public",
            "[Label](https://example.invalid/public) https://example.net/two [signed](https://example.invalid/file?signature=synthetic)",
        );
        let public = data.rooms[0].messages[0].id;
        let source = data.rooms[0].projection_provenance[&public].source_id;
        add(
            &mut data,
            "other-public",
            "https://example.invalid/unrelated-public",
        );
        let other = data.rooms[0].messages[1].id;
        // Stable previous-row geometry for the simultaneous key-splice
        // witness: insertion at the start cannot change public's predecessor.
        for index in 0..2 {
            let preceding = Message::new(
                Role::System,
                format!("Earlier public note {index}"),
                None,
                Delivery::Accepted,
            )
            .unwrap();
            data.rooms[0].messages.insert(index, preceding);
        }
        let legacy = Message::new(
            Role::Assistant,
            "https://example.invalid/legacy".into(),
            Some(member),
            Delivery::Accepted,
        )
        .unwrap();
        let legacy_id = legacy.id;
        let mut final_row = Message::new(
            Role::Assistant,
            "[FINAL] https://example.invalid/final".into(),
            Some(member),
            Delivery::Accepted,
        )
        .unwrap();
        final_row.final_deliverable = true;
        let final_id = final_row.id;
        let unknown = Message::new(
            Role::Assistant,
            "https://example.invalid/unknown".into(),
            Some(member),
            Delivery::Unknown,
        )
        .unwrap();
        let unknown_id = unknown.id;
        data.rooms[0].messages.extend([legacy, final_row, unknown]);
        for index in 0..if retained {
            conclave::group_timeline::VIRTUAL_GROUP_THRESHOLD
        } else {
            25
        } {
            data.rooms[0].messages.push(
                Message::new(
                    Role::System,
                    format!("Public filler {index}"),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            );
        }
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
        let open = app.update(move |cx| {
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
        let window = app.update(|cx| cx.windows().last().copied()).unwrap();
        drop(open);
        let view = cell.borrow_mut().take().unwrap();
        let button = |row: Id| SharedString::from(format!("group-links-{row}"));
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                // No provider credential ever installed; immediately stop
                // ordinary polling before exercising any local UI.
                v.navigate(Selection::Room(group), w, cx);
                v.set_group_watch(None);
                v.room_history_limits.insert(member, 20);
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(view.read(cx).virtual_group.is_some(), retained);
            // At the tail the first public row is offscreen. A retained old
            // callback cannot open an unrelated/hidden viewport row.
            assert!(!view.read(cx).group_public_row_in_viewport(group, public));
            let hidden = opening(view.read(cx), group, public);
            view.update(cx, |v, cx| assert!(!v.open_group_links(&hidden, w, cx)));
            assert!(view.read(cx).group_links_dialog.is_none());
            // Reveal the private retained section, proving it has no Links action.
            view.update(cx, |v, cx| {
                if let Some(t) = v.virtual_group.as_ref() {
                    t.state().scroll_to(ListOffset {
                        item_ix: 0,
                        offset_in_item: px(0.),
                    });
                } else {
                    v.group_eager_follow = false;
                    v.group_find_scroll.set_offset(point(px(0.), px(0.)));
                }
                cx.notify();
            });
            w.render_frame(cx);
            assert!(
                w.find(SharedString::from(format!("group-retained-row-{private}")))
                    .visible()
            );
            assert!(w.try_find(button(private)).is_none());
            view.update(cx, |v, cx| {
                v.composer
                    .update(cx, |input, cx| input.set_value("Draft stays local", w, cx));
                let mut recipients = GroupRecipients::capture(&v.data, group).unwrap();
                recipients.selected.insert(member);
                v.group_recipients = Some(recipients);
                v.keyboard_open_group_find(group, w, cx);
                v.group_find_query.update(cx, |input, cx| {
                    input.set_value("example.invalid/public", w, cx)
                });
                cx.notify();
            });
            w.render_frame(cx);
        })
        .unwrap();
        app.run_until_parked();
        let reveal = |app: &mut gpui_kit::HeadlessAppContext, id: Id| {
            app.update_window(window, |_, w, cx| {
                view.update(cx, |v, cx| {
                    v.request_group_reveal(group, id, virtual_group::GroupReveal::Goal);
                    cx.notify();
                });
                w.render_frame(cx);
            })
            .unwrap();
            app.run_until_parked();
        };
        for id in [legacy_id, final_id, unknown_id] {
            reveal(&mut app, id);
            app.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                assert!(
                    w.find(SharedString::from(format!("chat-message-{id}")))
                        .visible()
                );
                assert!(w.try_find(button(id)).is_none());
            })
            .unwrap();
        }
        reveal(&mut app, other);
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.find(button(other)).visible());
        })
        .unwrap();
        reveal(&mut app, public);
        if retained {
            app.update_window(window, |_, w, cx| {
                view.update(cx, |v, cx| {
                    let map = conclave::group_timeline::GroupItemMap::capture(
                        &v.data,
                        group,
                        &BTreeSet::from([member]),
                    )
                    .unwrap();
                    let index = map.public_position(public).unwrap();
                    v.virtual_group
                        .as_ref()
                        .unwrap()
                        .state()
                        .scroll_to(ListOffset {
                            item_ix: index,
                            offset_in_item: px(7.),
                        });
                    cx.notify();
                });
                w.render_frame(cx);
            })
            .unwrap();
            app.run_until_parked();
        }
        let (old_open, old_copy, before_scroll) = app
            .update_window(window, |_, w, cx| {
                w.render_frame(cx);
                assert!(w.find(button(public)).visible());
                assert!(view.read(cx).group_public_row_in_viewport(group, public));
                assert_eq!(view.read(cx).group_find_selected(group), Some(public));
                let before_scroll = view
                    .read(cx)
                    .virtual_group
                    .as_ref()
                    .map(|t| t.state().logical_scroll_top())
                    .map(|o| (o.item_ix, o.offset_in_item))
                    .unwrap_or_else(|| view.read(cx).group_find_scroll.logical_scroll_top());
                let old_open = opening(view.read(cx), group, public);
                w.click(button(public), cx);
                w.render_frame(cx);
                assert!(w.find("group-links-dialog-body").visible());
                let dialog = view.read(cx).group_links_dialog.as_ref().unwrap();
                assert_eq!(dialog.review.message(), public);
                assert_eq!(
                    dialog
                        .review
                        .candidates()
                        .iter()
                        .map(WebLink::destination)
                        .collect::<Vec<_>>(),
                    ["https://example.invalid/public", "https://example.net/two"]
                );
                assert!(
                    texts(w)
                        .iter()
                        .any(|t| t.text() == "https://example.invalid/public")
                );
                assert!(
                    texts(w)
                        .iter()
                        .any(|t| t.text() == "https://example.net/two")
                );
                assert!(w.try_find("group-link-copy-2").is_none());
                let old_copy = copied(view.read(cx), 0);
                let cover = w.open_dialog(cx, |d, _, _| {
                    d.title("Cover fixture").child(div().child("Covered"))
                });
                w.render_frame(cx);
                cx.write_to_clipboard(ClipboardItem::new_string("covered-sentinel".into()));
                view.update(cx, |v, cx| {
                    assert!(!v.copy_group_web_link(&old_copy, w, cx))
                });
                assert_eq!(
                    cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                    Some("covered-sentinel")
                );
                w.close_dialog_by_id(cover, cx);
                w.render_frame(cx);
                w.click("group-link-copy-0", cx);
                assert_eq!(
                    cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                    Some("https://example.invalid/public")
                );
                w.click("group-links-close", cx);
                w.render_frame(cx);
                assert!(view.read(cx).group_links_dialog.is_none());
                (old_open, old_copy, before_scroll)
            })
            .unwrap();
        app.run_until_parked();
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            let v = view.read(cx);
            assert_eq!(v.composer.read(cx).value().as_str(), "Draft stays local");
            assert_eq!(
                v.group_recipients.as_ref().unwrap().selected,
                BTreeSet::from([member])
            );
            assert_eq!(
                v.group_find_query.read(cx).value().as_str(),
                "example.invalid/public"
            );
            assert_eq!(v.group_find_selected(group), Some(public));
            let after_scroll = v
                .virtual_group
                .as_ref()
                .map(|t| t.state().logical_scroll_top())
                .map(|o| (o.item_ix, o.offset_in_item))
                .unwrap_or_else(|| v.group_find_scroll.logical_scroll_top());
            assert_eq!(after_scroll, before_scroll);
            cx.write_to_clipboard(ClipboardItem::new_string("stale-modal-sentinel".into()));
            view.update(cx, |v, cx| {
                assert!(!v.open_group_links(&old_open, w, cx));
                assert!(!v.copy_group_web_link(&old_copy, w, cx));
            });
            assert_eq!(
                cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                Some("stale-modal-sentinel")
            );
            w.click(button(public), cx);
            w.render_frame(cx);
            w.click("group-link-copy-1", cx);
            assert_eq!(
                cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                Some("https://example.net/two")
            );
            if retained {
                let before = view
                    .read(cx)
                    .virtual_group
                    .as_ref()
                    .unwrap()
                    .state()
                    .logical_scroll_top();
                let map = conclave::group_timeline::GroupItemMap::capture(
                    &view.read(cx).data,
                    group,
                    &BTreeSet::from([member]),
                )
                .unwrap();
                assert_eq!(
                    map.keys().get(before.item_ix),
                    Some(&conclave::group_timeline::GroupItemKey::Public(public))
                );
                assert_eq!(before.offset_in_item, px(7.));
                let inserted = Message::new(
                    Role::System,
                    "Synthetic preceding row".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap();
                let inserted_id = inserted.id;
                view.update(cx, |v, cx| {
                    // Same update: close changes link action generation AND
                    // a preceding public insertion shifts typed item keys.
                    v.close_group_links(w, cx);
                    v.data.rooms[0].messages.insert(0, inserted);
                    cx.notify();
                });
                w.render_frame(cx);
                let after = view
                    .read(cx)
                    .virtual_group
                    .as_ref()
                    .unwrap()
                    .state()
                    .logical_scroll_top();
                let map = conclave::group_timeline::GroupItemMap::capture(
                    &view.read(cx).data,
                    group,
                    &BTreeSet::from([member]),
                )
                .unwrap();
                assert_eq!(
                    map.keys().get(after.item_ix),
                    Some(&conclave::group_timeline::GroupItemKey::Public(public))
                );
                assert_eq!(after.item_ix, before.item_ix + 1);
                assert_eq!(after.offset_in_item, before.offset_in_item);
                view.update(cx, |v, cx| {
                    v.data.rooms[0].messages.retain(|m| m.id != inserted_id);
                    cx.notify();
                });
                w.render_frame(cx);
                let restored = view
                    .read(cx)
                    .virtual_group
                    .as_ref()
                    .unwrap()
                    .state()
                    .logical_scroll_top();
                assert_eq!(restored.item_ix, before.item_ix);
                assert_eq!(restored.offset_in_item, before.offset_in_item);
                w.click(button(public), cx);
                w.render_frame(cx);
            }
            let stale = copied(view.read(cx), 1);
            view.update(cx, |v, cx| {
                // Same visible public text; changed exact canonical source
                // revision. Stale modal must reject before next paint.
                let canonical = v
                    .data
                    .conversations
                    .get_mut(&member)
                    .unwrap()
                    .messages
                    .iter_mut()
                    .find(|m| m.id == source)
                    .unwrap();
                let metadata = canonical.dot_observation.as_mut().unwrap();
                metadata.turn_metadata_observed = !metadata.turn_metadata_observed;
                cx.write_to_clipboard(ClipboardItem::new_string("source-sentinel".into()));
                assert!(!v.copy_group_web_link(&stale, w, cx));
                assert_eq!(
                    cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                    Some("source-sentinel")
                );
                cx.notify();
            });
            w.render_frame(cx);
            assert!(view.read(cx).group_links_dialog.is_none());
            view.update(cx, |v, cx| {
                let canonical = v
                    .data
                    .conversations
                    .get_mut(&member)
                    .unwrap()
                    .messages
                    .iter_mut()
                    .find(|m| m.id == source)
                    .unwrap();
                let metadata = canonical.dot_observation.as_mut().unwrap();
                metadata.turn_metadata_observed = !metadata.turn_metadata_observed;
                v.composer
                    .update(cx, |input, cx| input.set_value("", w, cx));
                v.group_recipients = None;
                v.navigate(Selection::Workspace, w, cx);
                v.navigate(Selection::Room(group), w, cx);
                v.set_group_watch(None);
                assert!(!v.open_group_links(&old_open, w, cx));
                assert!(!v.copy_group_web_link(&stale, w, cx));
                assert!(v.group_links_dialog.is_none());
                assert!(v.busy.is_empty() && v.credentials.is_empty() && v.group_watch.is_none());
                assert!(v.data.rooms[0].queue.is_empty() && v.data.rooms[0].active.is_none());
                cx.notify();
            });
        })
        .unwrap();
        app.run_until_parked();
        assert_eq!(std::fs::read(path).unwrap(), baseline);
    }
}

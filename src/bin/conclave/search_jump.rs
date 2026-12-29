//! Explicit local history navigation from an exact cached search result.
use super::*;
use conclave::search::{JumpKey, Source};

#[derive(Clone)]
pub(super) struct JumpPin {
    key: JumpKey,
    revision: Id,
    query: SharedString,
    navigation: Id,
    settings: Id,
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct ArtifactJumpPin {
    artifact: conclave::artifact_gallery::Key,
    header: WorkspaceHeaderPin,
    final_revision: Id,
    key: JumpKey,
}
#[derive(Clone, PartialEq, Eq)]
struct WorkspaceDeliveryJumpPin {
    header: WorkspaceHeaderPin,
    key: JumpKey,
}
pub(super) struct DirectReveal {
    key: JumpKey,
    navigation: Id,
    settings: Id,
}
impl DirectReveal {
    pub(super) fn current(&self, view: &View, account: Id) -> bool {
        view.selection == Selection::Account(account)
            && self.key.source() == &Source::Account(account)
            && view.profile_switch_route_generation == self.navigation
            && view.app_settings_scope_generation == self.settings
            && self.key.current(&view.data)
    }
    pub(super) fn message(&self) -> Id {
        self.key.message()
    }
}
impl View {
    pub(super) fn search_query_changed(&mut self, force: bool, cx: &mut Context<Self>) {
        let query = self.search_query.read(cx).value();
        if force || query != self.search_query_observed {
            self.search_query_observed = query;
            self.search_revision = Id::new_v4();
            self.search_result_query = None;
            self.search_results = Default::default();
            self.search_open = None;
        }
        cx.notify();
    }
    pub(super) fn search_jump_pins(&self, cx: &App) -> Vec<Option<JumpPin>> {
        let query = self.search_query.read(cx).value();
        if self.selection != Selection::Search
            || self.search_busy
            || self.search_result_query.as_ref() != Some(&query)
        {
            return vec![None; self.search_results.hits.len()];
        }
        let keys = self
            .search_results
            .hits
            .iter()
            .map(|hit| hit.jump.as_ref())
            .collect::<Vec<_>>();
        let current = JumpKey::current_batch(&self.data, &keys);
        keys.into_iter()
            .zip(current)
            .map(|(key, valid)| {
                if !valid {
                    return None;
                }
                Some(JumpPin {
                    key: key?.clone(),
                    query: query.clone(),
                    revision: self.search_revision,
                    navigation: self.profile_switch_route_generation,
                    settings: self.app_settings_scope_generation,
                })
            })
            .collect()
    }
    fn local_history_jump_ready(&self, cx: &App) -> bool {
        !self.app_settings_has_draft(cx)
            && !self.attachment_draft_pending(cx)
            && self.dot_picker_request.is_none()
            && self.group_forward.is_none()
    }
    fn workspace_delivery_jump_ready(&self, cx: &App) -> bool {
        !self.workspace_artifacts
            && self.local_history_jump_ready(cx)
            && !self.quick_brief.lifecycle_draft_pending(cx)
            && !self.room_file_save_active()
            && !self.account_file_save_active()
            && !self.history_media_save_active()
            && self.library_url_picker.is_none()
    }
    fn workspace_delivery_jump_pin_for_key(
        &self,
        key: JumpKey,
        cx: &App,
    ) -> Option<WorkspaceDeliveryJumpPin> {
        self.workspace_delivery_jump_ready(cx)
            .then_some(WorkspaceDeliveryJumpPin {
                header: self.workspace_header_pin()?,
                key,
            })
    }
    fn workspace_delivery_jump_pin(&self, id: Id, cx: &App) -> Option<WorkspaceDeliveryJumpPin> {
        self.workspace_delivery_jump_pin_for_key(
            conclave::workspace_status::latest_direct_delivery_jump(&self.data, id)?,
            cx,
        )
    }
    fn open_workspace_delivery_jump(
        &mut self,
        pin: &WorkspaceDeliveryJumpPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Source::Account(id) = *pin.key.source() else {
            return false;
        };
        if !self.workspace_header_current(&pin.header, w, cx)
            || !self.workspace_jump_available(w, cx)
            || self.workspace_delivery_jump_pin(id, cx).as_ref() != Some(pin)
        {
            return false;
        }
        self.open_local_history_jump(&pin.key, w, cx)
    }
    pub(super) fn workspace_delivery_record_button(
        &self,
        id: Id,
        cx: &mut Context<Self>,
    ) -> Option<Button> {
        let key = conclave::workspace_status::latest_direct_delivery_jump(&self.data, id)?;
        let pin = self.workspace_delivery_jump_pin_for_key(key, cx);
        Some(Button::new(SharedString::from(format!("workspace-delivery-{id}")))
            .small().outline().label("Open latest delivery record")
            .tooltip("Reveal the latest eligible local Failed or unreviewed Unknown message. No retry, acknowledgement or observation.")
            .disabled(pin.is_none())
            .on_click(cx.listener(move|v,_,w,cx|{
                if let Some(pin)=pin.as_ref(){v.open_workspace_delivery_jump(pin,w,cx);}
            })))
    }
    pub(super) fn artifact_jump_pin(
        &self,
        artifact: &conclave::artifact_gallery::Key,
        cx: &App,
    ) -> Option<ArtifactJumpPin> {
        if !self.workspace_artifacts
            || self.artifact_open.as_ref() != Some(artifact)
            || self.artifact_final_target.is_some()
            || self.artifact_final_review.is_some()
            || self.artifact_final_chooser.is_some()
            || !self.local_history_jump_ready(cx)
        {
            return None;
        }
        conclave::artifact_gallery::resolve(&self.data, artifact)?;
        let source = match artifact.source {
            conclave::artifact_gallery::Source::Direct(id) => Source::Account(id),
            conclave::artifact_gallery::Source::Group(id) => Source::Room(id),
        };
        Some(ArtifactJumpPin {
            artifact: artifact.clone(),
            header: self.workspace_header_pin()?,
            final_revision: self.artifact_final_revision,
            key: JumpKey::capture(&self.data, source, artifact.message)?,
        })
    }
    pub(super) fn open_artifact_jump(
        &mut self,
        pin: &ArtifactJumpPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.artifact_jump_pin(&pin.artifact, cx).as_ref() != Some(pin) {
            return false;
        }
        self.open_local_history_jump(&pin.key, w, cx)
    }
    pub(super) fn open_search_jump(
        &mut self,
        pin: &JumpPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.selection != Selection::Search
            || self.search_busy
            || self.search_revision != pin.revision
            || self.profile_switch_route_generation != pin.navigation
            || self.app_settings_scope_generation != pin.settings
            || self.search_result_query.as_ref() != Some(&pin.query)
            || self.search_query.read(cx).value() != pin.query
            || !self
                .search_results
                .hits
                .iter()
                .any(|hit| hit.jump.as_ref() == Some(&pin.key))
        {
            return false;
        }
        self.open_local_history_jump(&pin.key, w, cx)
    }
    fn open_local_history_jump(
        &mut self,
        key: &JumpKey,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.keyboard_find_available(w, cx)
            || !self.local_history_jump_ready(cx)
            || !key.current(&self.data)
        {
            return false;
        }
        let target = match key.source() {
            Source::Account(id) => Selection::Account(*id),
            Source::Room(id) => Selection::Room(*id),
            Source::Archived(_) => return false,
        };
        // Never route a grouped private result through the normal alias-to-group
        // conversion, or arm a passive group watch even briefly. All checks
        // precede navigation's ordinary cleanup/mutation.
        self.navigate_inner_with_mode(target, false, NavigationMode::LocalHistory, w, cx);
        if self.selection != target || self.group_management {
            return false;
        }
        match target {
            Selection::Account(_) => {
                self.search_direct_reveal = Some(DirectReveal {
                    key: key.clone(),
                    navigation: self.profile_switch_route_generation,
                    settings: self.app_settings_scope_generation,
                });
            }
            Selection::Room(room) => self.request_group_reveal(
                room,
                key.message(),
                virtual_group::GroupReveal::Search(key.clone()),
            ),
            _ => return false,
        }
        self.status = "Opened exact local message. Observation remains stopped.".into();
        cx.notify();
        true
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc};
    #[::core::prelude::v1::test]
    fn native_workspace_latest_delivery_record_reveals_exact_local_row() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            for count in [24, 600] {
                std::thread::Builder::new()
                    .name(format!("workspace-delivery-{width}-{count}"))
                    .stack_size(64 * 1024 * 1024)
                    .spawn(move || exercise_delivery_record(width, height, count))
                    .unwrap()
                    .join()
                    .unwrap();
            }
        }
    }
    fn exercise_delivery_record(width: f32, height: f32, count: usize) {
        use gpui_kit::component::WindowExt as _;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut account = Account::new(
            "Direct delivery",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some("fixture-profile".into());
        account.remote_room = Some("fixture-room".into());
        let direct = account.id;
        data.add_account(account.clone()).unwrap();
        let member = Account::new(
            "Grouped private delivery",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let member_id = member.id;
        data.add_account(member).unwrap();
        data.append(
            member_id,
            Message::new(
                Role::User,
                "Grouped journal".into(),
                None,
                Delivery::Unknown,
            )
            .unwrap(),
        )
        .unwrap();
        data.create_owned_room("Group", vec![member_id], RoomMode::Manual)
            .unwrap();
        let other = Account::new(
            "Non-Dot",
            Provider::OpenAiCompatible,
            Provider::OpenAiCompatible.default_url(),
            "fixture",
        )
        .unwrap();
        let other_id = other.id;
        data.add_account(other).unwrap();
        data.append(
            other_id,
            Message::new(
                Role::User,
                "Other provider failure".into(),
                None,
                Delivery::Failed,
            )
            .unwrap(),
        )
        .unwrap();
        let index = count / 3;
        let mut target = None;
        let mut previous = None;
        for i in 0..count {
            let (role, delivery) = if i == 2 {
                (Role::User, Delivery::Failed)
            } else if i == index {
                (Role::User, Delivery::Unknown)
            } else {
                (Role::Assistant, Delivery::Accepted)
            };
            let mut row = Message::new(role, format!("Synthetic row {i}"), None, delivery).unwrap();
            row.created_at_ms = i as u64 + 1;
            if i == index {
                row.remote_id = Some("fixture-unknown".into());
                target = Some(row.id);
            }
            if i == 2 {
                previous = Some(row.id);
            }
            data.append(direct, row).unwrap();
        }
        let target = target.unwrap();
        let previous = previous.unwrap();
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
        let opening = cx.update(move |app| {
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
                app,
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
        let button = SharedString::from(format!("workspace-delivery-{direct}"));
        let old = cx
            .update_window(window, |_, w, app| {
                view.update(app, |v, cx| v.navigate(Selection::Workspace, w, cx));
                w.render_frame(app);
                assert!(
                    w.try_find(SharedString::from(format!(
                        "workspace-route-Account({direct})"
                    )))
                    .is_some()
                );
                assert!(
                    w.try_find(SharedString::from(format!(
                        "workspace-delivery-{member_id}"
                    )))
                    .is_none()
                );
                assert!(
                    w.try_find(SharedString::from(format!("workspace-delivery-{other_id}")))
                        .is_none()
                );
                let old = view
                    .read(app)
                    .workspace_delivery_jump_pin(direct, app)
                    .unwrap();
                assert_eq!(old.key.message(), target);
                old
            })
            .unwrap();
        cx.update_window(window,|_,w,app|{
            view.update(app,|v,cx|{
                let original=v.data.clone();
                let row=Message::new(Role::User,"New failure".into(),None,Delivery::Failed).unwrap();
                v.data.append(direct,row).unwrap();
                assert!(!v.open_workspace_delivery_jump(&old,w,cx));
                v.data=original.clone();
                v.data.conversations.get_mut(&direct).unwrap().messages[index].outbox_reviewed_at_ms=Some(1);
                assert_eq!(v.workspace_delivery_jump_pin(direct,cx).unwrap().key.message(),previous);
                assert!(!v.open_workspace_delivery_jump(&old,w,cx));
                v.data=original.clone();
                v.data.merge_dot_page(direct,conclave::dot::tombstone_page_for_desktop_fixture(&account,"fixture-unknown").unwrap()).unwrap();
                assert_eq!(v.workspace_delivery_jump_pin(direct,cx).unwrap().key.message(),previous);
                assert!(!v.open_workspace_delivery_jump(&old,w,cx));
                v.data=original.clone();
                let mut alias=account.clone();alias.id=Id::new_v4();alias.name="Alias".into();v.data.add_account(alias).unwrap();
                assert!(!v.open_workspace_delivery_jump(&old,w,cx));
                v.data=original.clone();
                v.data.create_owned_room("Changed group",vec![direct],RoomMode::Manual).unwrap();
                assert!(!v.open_workspace_delivery_jump(&old,w,cx));
                v.data=original.clone();
                let mut json=serde_json::to_value(&v.data).unwrap();
                json["account_lifecycle"]=serde_json::json!([{"account":direct,"revision":Id::new_v4(),"state":"active"}]);
                v.data=serde_json::from_value(json).unwrap();v.data.validate().unwrap();
                assert!(!v.open_workspace_delivery_jump(&old,w,cx));
                v.data=original;
                v.composer.update(cx,|i,cx|i.set_value("keep unrelated draft",w,cx));
                assert!(!v.open_workspace_delivery_jump(&old,w,cx));
                assert_eq!(v.composer.read(cx).value().as_ref(),"keep unrelated draft");
                v.composer.update(cx,|i,cx|i.set_value("",w,cx));
                assert!(v.selection==Selection::Workspace);
                cx.notify();
            });
            w.render_frame(app);w.click("quick-brief-input",app);w.input("Keep quick brief",app);
            w.render_frame(app);
            assert_eq!(w.find(button.clone()).disabled(),Some(true));
            view.update(app,|v,cx|assert!(!v.open_workspace_delivery_jump(&old,w,cx)));
            assert!(view.read(app).quick_brief.lifecycle_draft_pending(app));
            w.press("ctrl-a",app);w.press("backspace",app);
        }).unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            assert!(!view.read(app).quick_brief.lifecycle_draft_pending(app));
            let modal = w.open_dialog(app, |d, _, _| d.title("Synthetic covering decision"));
            view.update(app, |v, cx| {
                assert!(!v.open_workspace_delivery_jump(&old, w, cx))
            });
            w.close_dialog_by_id(modal, app);
        })
        .unwrap();
        cx.advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                v.navigate(Selection::Search, w, cx);
                v.navigate(Selection::Workspace, w, cx);
                assert!(!v.open_workspace_delivery_jump(&old, w, cx));
            });
            w.render_frame(app);
            // Real pointer wheel, not only registered or clipped visibility.
            for _ in 0..20 {
                let row = w.find(button.clone());
                let pane = w.find("workspace-overview-scroll").bounds();
                let center = row.bounds().center();
                if row.visible()
                    && center.y > pane.origin.y + px(2.)
                    && center.y < pane.origin.y + pane.size.height - px(2.)
                {
                    break;
                }
                let delta = (pane.center().y - center.y).clamp(px(-180.), px(180.));
                w.scroll(
                    "workspace-overview-scroll",
                    ScrollDelta::Pixels(point(px(0.), delta)),
                    app,
                );
                w.render_frame(app);
            }
            let row = w.find(button.clone());
            let pane = w.find("workspace-overview-scroll").bounds();
            assert!(
                row.visible()
                    && row.bounds().center().y > pane.origin.y
                    && row.bounds().center().y < pane.origin.y + pane.size.height
            );
            assert_ne!(row.disabled(), Some(true));
            w.click(button, app);
            w.render_frame(app);
            let v = view.read(app);
            assert!(v.selection == Selection::Account(direct));
            assert!(
                w.find(SharedString::from(format!("chat-message-{target}")))
                    .visible()
            );
            assert_eq!(v.data.messages(direct)[index].delivery, Delivery::Unknown);
            assert!(
                v.data.messages(direct)[index]
                    .outbox_reviewed_at_ms
                    .is_none()
            );
            assert!(v.dot_watch.is_none() && v.dot_live.is_none() && v.group_watch.is_none());
            assert!(
                v.dot_watch_leases.is_empty()
                    && v.group_observation_leases.is_empty()
                    && v.busy.is_empty()
            );
            assert!(v.credentials.is_empty() && v.data.messages(member_id).len() == 1);
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
        })
        .unwrap();
    }
    #[::core::prelude::v1::test]
    fn native_global_search_reveals_exact_local_direct_and_public_group() {
        for (width, height, count) in [(1440., 900., 600), (1024., 768., 24)] {
            std::thread::Builder::new()
                .name(format!("global-local-jump-{width}"))
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise(width, height, count))
                .unwrap()
                .join()
                .unwrap();
        }
    }
    fn exercise(width: f32, height: f32, direct_count: usize) {
        let direct_index: usize = if direct_count > 256 { 203 } else { 12 };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let a = Account::new(
            "Direct fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let b = Account::new(
            "Member fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let (direct, member) = (a.id, b.id);
        data.add_account(a).unwrap();
        data.add_account(b).unwrap();
        let private = data
            .append(
                member,
                Message::new(
                    Role::Assistant,
                    "Needle private".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        let group = data
            .create_owned_room("Group fixture", vec![member], RoomMode::Manual)
            .unwrap();
        let mut direct_hit = None;
        let mut group_hit = None;
        for i in 0..600 {
            let mut row = Message::new(
                Role::Assistant,
                if i == direct_index {
                    "Needle direct".into()
                } else {
                    format!("Direct row {i}")
                },
                None,
                Delivery::Accepted,
            )
            .unwrap();
            row.created_at_ms = i as u64 + 1;
            if i == direct_index {
                direct_hit = Some(row.id);
            }
            if i < direct_count {
                data.append(direct, row).unwrap();
            }
            let mut row = Message::new(
                Role::User,
                if i == 417 {
                    "Needle public".into()
                } else {
                    format!("Public row {i}")
                },
                None,
                Delivery::Accepted,
            )
            .unwrap();
            row.created_at_ms = i as u64 + 1;
            if i == 417 {
                group_hit = Some(row.id);
            }
            data.rooms[0].messages.push(row);
        }
        let (direct_hit, group_hit) = (direct_hit.unwrap(), group_hit.unwrap());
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
        let opening = cx.update(move |app| {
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
                app,
                move |w, app| {
                    let v = app.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        cx.run_until_parked();
        let window = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| v.navigate(Selection::Search, w, cx));
            w.render_frame(app);
            w.click("global-search-query", app);
            w.input("needle", app);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click("run-search", app);
        })
        .unwrap();
        for _ in 0..100 {
            cx.run_until_parked();
            if !cx.update(|app| view.read(app).search_busy) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let row_id = |id| SharedString::from(format!("chat-message-{id}"));
        let (direct_button, group_button, private_button, old) = cx
            .update_window(window, |_, w, app| {
                w.render_frame(app);
                let v = view.read(app);
                assert!(!v.search_busy);
                let index = |id| {
                    v.search_results
                        .hits
                        .iter()
                        .position(|h| h.message == id)
                        .unwrap()
                };
                let (d, g, p) = (index(direct_hit), index(group_hit), index(private));
                assert!(
                    w.try_find(SharedString::from(format!("search-jump-{p}")))
                        .is_none()
                );
                let private_read = SharedString::from(format!("search-hit-{p}"));
                assert!(w.find(private_read.clone()).visible());
                let old = v.search_jump_pins(app)[d].clone().unwrap();
                (
                    SharedString::from(format!("search-jump-{d}")),
                    SharedString::from(format!("search-jump-{g}")),
                    private_read,
                    old,
                )
            })
            .unwrap();
        let fresh = cx
            .update_window(window, |_, w, app| {
                w.click(private_button, app);
                w.render_frame(app);
                assert_eq!(
                    view.read(app).search_open,
                    Some((Source::Account(member), private))
                );
                assert!(w.find("close-search-hit").visible());
                w.click("close-search-hit", app);
                assert!(view.read(app).search_open.is_none());
                view.update(app, |v, cx| {
                    v.composer
                        .update(cx, |i, cx| i.set_value("keep draft", w, cx));
                    assert!(!v.open_search_jump(&old, w, cx));
                    assert!(v.selection == Selection::Search);
                    assert_eq!(v.composer.read(cx).value().as_ref(), "keep draft");
                    v.composer.update(cx, |i, cx| i.set_value("", w, cx));
                    let original = v.data.messages(direct)[direct_index].text.clone();
                    v.data.conversations.get_mut(&direct).unwrap().messages[direct_index]
                        .text
                        .push_str(" changed");
                    assert!(!v.open_search_jump(&old, w, cx));
                    v.data.conversations.get_mut(&direct).unwrap().messages[direct_index].text =
                        original;
                    cx.notify();
                });
                w.render_frame(app);
                w.click(direct_button.clone(), app);
                w.render_frame(app);
                assert!(view.read(app).selection == Selection::Account(direct));
                assert!(w.find(row_id(direct_hit)).visible());
                assert!(view.read(app).group_watch.is_none());
                assert!(view.read(app).dot_watch.is_none());
                view.update(app, |v, cx| v.navigate(Selection::Search, w, cx));
                w.render_frame(app);
                view.update(app, |v, cx| assert!(!v.open_search_jump(&old, w, cx)));
                w.render_frame(app);
                w.click(group_button.clone(), app);
                w.render_frame(app);
                assert!(view.read(app).selection == Selection::Room(group));
                assert!(w.find(row_id(group_hit)).visible());
                assert!(!view.read(app).group_eager_follow);
                assert!(w.find("group-jump-latest").visible());
                assert!(view.read(app).group_watch.is_none());
                assert!(view.read(app).group_observation_leases.is_empty());
                assert!(view.read(app).dot_watch_leases.is_empty());
                assert!(view.read(app).credentials.is_empty() && view.read(app).busy.is_empty());
                view.update(app, |v, cx| v.navigate(Selection::Search, w, cx));
                w.render_frame(app);
                let fresh = {
                    let v = view.read(app);
                    let index = v
                        .search_results
                        .hits
                        .iter()
                        .position(|h| h.message == group_hit)
                        .unwrap();
                    v.search_jump_pins(app)[index].clone().unwrap()
                };
                w.click("global-search-query", app);
                w.press("ctrl-a", app);
                w.input("changed query", app);
                fresh
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            assert_eq!(
                view.read(app).search_query.read(app).value().as_ref(),
                "changed query"
            );
            assert!(view.read(app).search_results.hits.is_empty());
            w.press("ctrl-a", app);
            w.input("needle", app);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            view.update(app, |v, cx| {
                assert_eq!(v.search_query.read(cx).value().as_ref(), "needle");
                assert!(v.search_results.hits.is_empty());
                assert!(!v.open_search_jump(&fresh, w, cx));
                assert!(v.selection == Selection::Search);
            });
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
        })
        .unwrap();
    }
}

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

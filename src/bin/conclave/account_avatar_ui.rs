//! Local bot photo editor and coherent stock avatar image cache.
use super::*;
use conclave::account_avatar::{AccountAvatarReview, AccountAvatarScope, AvatarPhoto};
use gpui_kit::component::{WindowExt as _, avatar::Avatar, dialog::DialogId};
use std::path::PathBuf;

struct CachedPhoto {
    revision: Id,
    digest: String,
    image: Arc<Image>,
    // Local paint identity also changes if malformed in-memory state reuses a
    // revision for different canonical bytes.
    visual: Id,
}
#[derive(Clone, Default)]
pub(super) struct AvatarCache {
    entries: Arc<BTreeMap<Id, CachedPhoto>>,
}
impl AvatarCache {
    pub(super) fn sync(&mut self, data: &Snapshot) {
        let current = data.account_avatar_photos();
        let equal = |old: &CachedPhoto, revision: Id, photo: &AvatarPhoto| {
            old.revision == revision && old.digest == photo.sha256()
        };
        if current.len() == self.entries.len()
            && current.iter().all(|(id, (revision, photo))| {
                self.entries
                    .get(id)
                    .is_some_and(|old| equal(old, *revision, photo))
            })
        {
            return;
        }
        self.entries = Arc::new(
            current
                .into_iter()
                .map(|(id, (revision, photo))| {
                    let cached = self
                        .entries
                        .get(&id)
                        .filter(|old| equal(old, revision, photo));
                    (
                        id,
                        CachedPhoto {
                            revision,
                            digest: photo.sha256().to_owned(),
                            image: cached
                                .map(|old| old.image.clone())
                                .unwrap_or_else(|| photo_image(photo)),
                            visual: cached.map(|old| old.visual).unwrap_or_else(Id::new_v4),
                        },
                    )
                })
                .collect(),
        );
    }
    pub(super) fn visual(&self, id: Id) -> Option<Id> {
        self.entries.get(&id).map(|e| e.visual)
    }
    pub(super) fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.entries, &other.entries)
    }
    pub(super) fn avatar(&self, id: Option<Id>, name: impl Into<SharedString>) -> Avatar {
        Avatar::new()
            .name(name)
            .when_some(id.and_then(|id| self.entries.get(&id)), |p, photo| {
                p.src(photo.image.clone())
            })
    }
}
fn photo_image(photo: &AvatarPhoto) -> Arc<Image> {
    Arc::new(Image::from_bytes(ImageFormat::Png, photo.png().to_vec()))
}

#[derive(Clone, PartialEq, Eq)]
struct PhotoScope {
    row: app_settings::SettingsAccountRowPin,
    core: AccountAvatarScope,
    navigation: Id,
    management_revision: Id,
    selection: Selection,
    group_management: bool,
}
enum Phase {
    Idle,
    Choosing(Id),
    Decoding(Id),
    Review(Box<AccountAvatarReview>, Option<Arc<Image>>),
}
pub(super) struct PhotoDialog {
    id: Id,
    handle: DialogId,
    focus: FocusHandle,
    scope: PhotoScope,
    action: Id,
    phase: Phase,
    error: Option<&'static str>,
}
#[derive(Clone, PartialEq, Eq)]
struct PickerPin {
    dialog: Id,
    action: Id,
    scope: PhotoScope,
}
enum PickerFailure {
    Count,
    Unavailable,
}
impl View {
    pub(super) fn bot_avatar(&self, id: Id, name: impl Into<SharedString>) -> Avatar {
        self.avatar_cache.avatar(Some(id), name)
    }

    fn photo_scope_current(&self, scope: &PhotoScope, cx: &App) -> bool {
        self.profile_switch_route_generation == scope.navigation
            && self.account_fact_scope_generation == scope.management_revision
            && self.selection == scope.selection
            && self.group_management == scope.group_management
            && self.settings_account_row_current(&scope.row, cx)
            && scope.core.matches_current(&self.data)
    }
    fn photo_dialog_current(&self, id: Id, cx: &App) -> bool {
        self.avatar_dialog
            .as_ref()
            .is_some_and(|d| d.id == id && self.photo_scope_current(&d.scope, cx))
    }
    fn photo_action_current(&self, id: Id, w: &mut Window, cx: &mut Context<Self>) -> bool {
        self.photo_dialog_current(id, cx)
            && w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
            && !w.has_active_prompt()
            && self
                .avatar_dialog
                .as_ref()
                .is_some_and(|d| d.focus.contains_focused(w, cx))
    }
    pub(super) fn open_account_photo(
        &mut self,
        row: &app_settings::SettingsAccountRowPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.avatar_dialog.is_some()
            || !self.settings_account_row_current(row, cx)
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || w.has_active_prompt()
        {
            return false;
        }
        let Ok(core) = AccountAvatarScope::capture(&self.data, row.account_id()) else {
            return false;
        };
        let scope = PhotoScope {
            row: row.clone(),
            core,
            navigation: self.profile_switch_route_generation,
            management_revision: self.account_fact_scope_generation,
            selection: self.selection,
            group_management: self.group_management,
        };
        let id = Id::new_v4();
        let weak = cx.weak_entity();
        let previous_focus = w.focused(cx);
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let body = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    if !v.photo_dialog_current(id, cx) {
                        return div().into_any_element();
                    }
                    v.account_photo_body(id, cx).into_any_element()
                })
            });
            let close = weak.clone();
            dialog
                .title("Bot photo")
                .width((window.viewport_size().width - px(48.)).clamp(px(280.), px(400.)))
                .overlay_closable(false)
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _, app| {
                    let _ = close.update(app, |v, cx| {
                        if v.avatar_dialog.as_ref().is_some_and(|d| d.id == id) {
                            v.avatar_dialog = None;
                            cx.notify();
                        }
                    });
                })
        });
        let Some(focus) = w.focused(cx).filter(|f| previous_focus.as_ref() != Some(f)) else {
            w.close_dialog_by_id(handle, cx);
            return false;
        };
        self.avatar_dialog = Some(PhotoDialog {
            id,
            handle,
            focus,
            scope,
            action: Id::new_v4(),
            phase: Phase::Idle,
            error: None,
        });
        cx.notify();
        true
    }
    fn account_photo_body(&self, id: Id, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.avatar_dialog.as_ref().expect("current photo editor");
        let aid = state.scope.core.account_id();
        let name = self
            .data
            .account(aid)
            .map(|a| a.name.clone())
            .unwrap_or_default();
        let saved = self.data.account_avatar(aid).is_some();
        let (avatar, review, reset) = match &state.phase {
            Phase::Review(review, preview) => {
                let avatar = Avatar::new()
                    .name(name.clone())
                    .when_some(preview.as_ref(), |a, image| a.src(image.clone()));
                (avatar, Some(review.id()), review.photo().is_none())
            }
            _ => (self.bot_avatar(aid, name.clone()), None, false),
        };
        let busy = matches!(state.phase, Phase::Choosing(_) | Phase::Decoding(_));
        let action = state.action;
        let mut body = v_flex()
            .gap_3()
            .items_center()
            .min_w_0()
            .w_full()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name),
            )
            .child(
                div()
                    .id("account-photo-preview")
                    .child(avatar.with_size(px(96.)))
                    .test_support(),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(if review.is_some() {
                        if reset {
                            "Preview: default avatar. Nothing changed until you confirm."
                        } else {
                            "Preview: local cropped photo. Nothing changed until saved."
                        }
                    } else if busy {
                        if matches!(state.phase, Phase::Choosing(_)) {
                            "Choose one PNG or JPEG file."
                        } else {
                            "Reading selected image…"
                        }
                    } else {
                        "Local appearance only. No photo is uploaded."
                    }),
            );
        if let Some(error) = state.error {
            body = body.child(
                div()
                    .id("account-photo-error")
                    .text_xs()
                    .text_color(cx.theme().danger)
                    .child(error.test_text(error))
                    .test_support(),
            );
        }
        body.child(
            h_flex()
                .gap_2()
                .justify_center()
                .items_center()
                .flex_wrap()
                .child(
                    Button::new("account-photo-pick")
                        .outline()
                        .small()
                        .label(if saved || review.is_some() {
                            "Change photo"
                        } else {
                            "Add a photo"
                        })
                        .disabled(busy)
                        .on_click(cx.listener(move |v, _, w, cx| {
                            v.choose_account_photo(id, action, w, cx);
                        })),
                )
                .when(saved && !reset, |p| {
                    p.child(
                        Button::new("account-photo-reset")
                            .outline()
                            .small()
                            .label("Reset")
                            .disabled(busy)
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.prepare_photo_reset(id, action, w, cx);
                            })),
                    )
                }),
        )
        .child(
            h_flex()
                .w_full()
                .gap_2()
                .justify_end()
                .flex_wrap()
                .child(
                    Button::new("account-photo-cancel")
                        .outline()
                        .label("Cancel")
                        .on_click(cx.listener(move |v, _, w, cx| {
                            v.close_account_photo(id, w, cx);
                        })),
                )
                .child(
                    Button::new("account-photo-save")
                        .primary()
                        .label(if reset { "Reset photo" } else { "Save photo" })
                        .disabled(review.is_none() || busy)
                        .on_click(cx.listener(move |v, _, w, cx| {
                            if let Some(review) = review {
                                v.confirm_account_photo(id, review, w, cx);
                            }
                        })),
                ),
        )
    }
    fn choose_account_photo(
        &mut self,
        id: Id,
        action: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.photo_action_current(id, w, cx) {
            return false;
        }
        let Some(d) = self.avatar_dialog.as_mut().filter(|d| {
            d.action == action && !matches!(d.phase, Phase::Choosing(_) | Phase::Decoding(_))
        }) else {
            return false;
        };
        d.action = Id::new_v4();
        d.phase = Phase::Choosing(d.action);
        d.error = None;
        let pin = PickerPin {
            dialog: id,
            action: d.action,
            scope: d.scope.clone(),
        };
        let response = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose bot photo".into()),
        });
        cx.spawn_in(w, async move |weak, cx| {
            let result = match response.await {
                Ok(Ok(Some(mut paths))) if paths.len() == 1 => Ok(paths.pop()),
                Ok(Ok(None)) => Ok(None),
                Ok(Ok(Some(_))) => Err(PickerFailure::Count),
                _ => Err(PickerFailure::Unavailable),
            };
            let _ = weak.update_in(cx, |v, w, cx| {
                v.finish_account_photo_picker(&pin, result, w, cx)
            });
        })
        .detach();
        cx.notify();
        true
    }
    fn photo_pin_current(&self, pin: &PickerPin, w: &mut Window, cx: &mut Context<Self>) -> bool {
        self.photo_action_current(pin.dialog, w, cx)
            && self
                .avatar_dialog
                .as_ref()
                .is_some_and(|d| d.action == pin.action && d.scope == pin.scope)
    }
    fn finish_account_photo_picker(
        &mut self,
        pin: &PickerPin,
        result: std::result::Result<Option<PathBuf>, PickerFailure>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.avatar_dialog.as_ref().is_some_and(|d| {
            d.id == pin.dialog
                && d.action == pin.action
                && matches!(d.phase,Phase::Choosing(n) if n==pin.action)
        }) {
            return;
        }
        if !self.photo_pin_current(pin, w, cx) {
            self.close_account_photo(pin.dialog, w, cx);
            return;
        }
        let d = self.avatar_dialog.as_mut().expect("current picker");
        let path = match result {
            Ok(Some(path)) => path,
            other => {
                d.action = Id::new_v4();
                d.phase = Phase::Idle;
                d.error = match other {
                    Ok(None) => None,
                    Err(PickerFailure::Count) => Some("Choose exactly one image."),
                    _ => Some("File chooser unavailable."),
                };
                cx.notify();
                return;
            }
        };
        d.phase = Phase::Decoding(pin.action);
        let job = cx.background_executor().spawn(async move {
            // The only input capability is the exact selected picker path.
            // No source path or metadata is retained or displayed.
            AvatarPhoto::open_picker_selection(&path, &path, true)
        });
        let pin = pin.clone();
        cx.spawn_in(w, async move |weak, cx| {
            let result = job.await;
            let _ = weak.update_in(cx, |v, w, cx| {
                v.finish_account_photo_decode(&pin, result, w, cx)
            });
        })
        .detach();
        cx.notify();
    }
    fn finish_account_photo_decode(
        &mut self,
        pin: &PickerPin,
        result: conclave::Result<AvatarPhoto>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.avatar_dialog.as_ref().is_some_and(|d| {
            d.id == pin.dialog
                && d.action == pin.action
                && matches!(d.phase,Phase::Decoding(n) if n==pin.action)
        }) {
            return;
        }
        if !self.photo_pin_current(pin, w, cx) {
            self.close_account_photo(pin.dialog, w, cx);
            return;
        }
        let review = result.and_then(|photo| {
            AccountAvatarReview::prepare_set(pin.scope.core.clone(), &self.data, photo)
        });
        let d = self.avatar_dialog.as_mut().expect("current decoder");
        d.action = Id::new_v4();
        match review {
            Ok(review) => {
                let image = review.photo().map(photo_image);
                d.phase = Phase::Review(Box::new(review), image);
                d.error = None;
            }
            Err(_) => {
                d.phase = Phase::Idle;
                d.error = Some(
                    "Image unavailable, unchanged, or unsupported. Choose a valid PNG or JPEG.",
                );
            }
        }
        cx.notify();
    }
    fn prepare_photo_reset(
        &mut self,
        id: Id,
        action: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.photo_action_current(id, w, cx) {
            return false;
        }
        let Some(d) = self.avatar_dialog.as_mut().filter(|d| {
            d.action == action && !matches!(d.phase, Phase::Choosing(_) | Phase::Decoding(_))
        }) else {
            return false;
        };
        let Ok(review) = AccountAvatarReview::prepare_reset(d.scope.core.clone(), &self.data)
        else {
            return false;
        };
        d.action = Id::new_v4();
        d.phase = Phase::Review(Box::new(review), None);
        d.error = None;
        cx.notify();
        true
    }
    fn confirm_account_photo(
        &mut self,
        id: Id,
        review_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.photo_action_current(id, w, cx) {
            return false;
        }
        let Some(d)=self.avatar_dialog.as_mut().filter(|d|matches!(&d.phase,Phase::Review(review,_) if review.id()==review_id&&review.matches_current(&self.data))) else{return false;};
        let Phase::Review(review, _) = std::mem::replace(&mut d.phase, Phase::Idle) else {
            return false;
        };
        d.action = Id::new_v4();
        match self
            .store
            .confirm_account_avatar(&mut self.data, *review, review_id, true)
        {
            Ok(()) => {
                self.avatar_cache.sync(&self.data);
                self.close_account_photo(id, w, cx);
                true
            }
            Err(_) => {
                if let Some(d) = self.avatar_dialog.as_mut() {
                    d.error = Some("Photo not saved. Review again.");
                }
                cx.notify();
                false
            }
        }
    }
    fn close_account_photo(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if self.avatar_dialog.as_ref().is_some_and(|d| d.id == id)
            && let Some(d) = self.avatar_dialog.take()
        {
            w.close_dialog_by_id(d.handle, cx);
            cx.notify();
        }
    }
    pub(super) fn close_current_account_photo(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.avatar_dialog.as_ref().map(|d| d.id) {
            self.close_account_photo(id, w, cx);
        }
    }
    pub(super) fn invalidate_account_photo(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .avatar_dialog
            .as_ref()
            .is_some_and(|d| !self.photo_dialog_current(d.id, cx))
            && let Some(d) = self.avatar_dialog.take()
        {
            w.defer(cx, move |w, cx| w.close_dialog_by_id(d.handle, cx));
        }
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc, thread, time::Duration};
    fn fixture(path: &std::path::Path, color: [u8; 3]) {
        ::image::RgbImage::from_pixel(72, 48, ::image::Rgb(color))
            .save(path)
            .unwrap();
    }
    fn account(data: &mut Snapshot, name: &str, route: &str) -> Id {
        let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some(format!("fixture-profile-{route}"));
        a.remote_room = Some(format!("fixture-room-{route}"));
        let id = a.id;
        data.add_account(a).unwrap();
        id
    }
    #[::core::prelude::v1::test]
    fn native_photo_system_chooser_preview_save_reset_exact_scope() {
        for (w, h, mode) in [
            (1440., 900., ThemeMode::Light),
            (1024., 768., ThemeMode::Dark),
        ] {
            thread::Builder::new()
                .stack_size(64 * 1024 * 1024)
                .spawn(move || {
                    let mut app = gpui_kit::TestAppContext::build(
                        gpui_kit::TestDispatcher::new(0),
                        Some("avatar-chooser"),
                    );
                    exercise_picker(&mut app, w, h, mode);
                    app.run_until_parked();
                    app.quit();
                    app.run_until_parked();
                })
                .unwrap()
                .join()
                .unwrap();
        }
    }
    fn exercise_picker(
        app: &mut gpui_kit::TestAppContext,
        width: f32,
        height: f32,
        mode: ThemeMode,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let png = dir.path().join("синтетический-портрет.png");
        let jpg = dir.path().join("second.jpg");
        let invalid = dir.path().join("not-image.png");
        fixture(&png, [240, 18, 31]);
        fixture(&jpg, [20, 224, 39]);
        std::fs::write(&invalid, b"not an image").unwrap();
        let expected_png = AvatarPhoto::decode(&std::fs::read(&png).unwrap()).unwrap();
        let expected_jpg = AvatarPhoto::decode(&std::fs::read(&jpg).unwrap()).unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        data.local_settings.appearance = if mode.is_dark() {
            AppearancePreference::Dark
        } else {
            AppearancePreference::Light
        };
        let a = account(&mut data, "Same name", "one");
        let b = account(&mut data, "Same name", "two");
        let c = account(&mut data, "Group member", "three");
        let room = data
            .create_owned_room("Local fixture group", vec![c], RoomMode::Manual)
            .unwrap();
        let accounts = data.accounts.clone();
        store.save(&data).unwrap();
        let baseline = std::fs::read(&path).unwrap();
        let cell = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = cell.clone();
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
        let window = app.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        let photo = SharedString::from(format!("app-account-photo-{a}"));
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate_inner_with_mode(
                    Selection::Room(room),
                    false,
                    NavigationMode::LocalHistory,
                    w,
                    cx,
                );
                v.open_app_settings(w, cx);
            });
            w.render_frame(cx);
            crate::app_settings::click_settings_page(w, "Bot Connections", cx);
            view.update(cx, |v, cx| {
                v.app_settings_state
                    .update(cx, |state, cx| state.set_query(a.to_string(), w, cx))
            });
            w.render_frame(cx);
        })
        .unwrap();
        app.run_until_parked();
        let open = |app: &mut gpui_kit::TestAppContext| {
            app.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                assert!(w.find(photo.clone()).visible());
                assert_ne!(w.find(photo.clone()).disabled(), Some(true));
                w.click(photo.clone(), cx);
                w.render_frame(cx);
                assert!(w.find("account-photo-preview").visible());
                assert_eq!(w.find("account-photo-save").disabled(), Some(true));
            })
            .unwrap();
            app.run_until_parked();
        };
        let choose = |app: &mut gpui_kit::TestAppContext| {
            app.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                w.click("account-photo-pick", cx);
                w.render_frame(cx);
                assert!(matches!(
                    view.read(cx).avatar_dialog.as_ref().unwrap().phase,
                    Phase::Choosing(_)
                ));
                assert_eq!(w.find("account-photo-save").disabled(), Some(true));
            })
            .unwrap();
            assert!(app.did_prompt_for_paths());
        };
        let answer = |app: &mut gpui_kit::TestAppContext, paths: Option<Vec<PathBuf>>| {
            app.simulate_path_prompt_response(|o| {
                assert!(o.files && !o.directories && !o.multiple);
                paths
            });
            app.run_until_parked();
        };
        open(app);
        choose(app);
        answer(app, None);
        app.update(|cx| {
            assert!(matches!(
                view.read(cx).avatar_dialog.as_ref().unwrap().phase,
                Phase::Idle
            ));
        });
        choose(app);
        // Stock test platform enforces multiple=false and cannot return
        // two paths. Inject the defensive typed error at its exact current
        // pending callback; retire the outstanding simulated chooser.
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                let d = v.avatar_dialog.as_ref().unwrap();
                let pin = PickerPin {
                    dialog: d.id,
                    action: d.action,
                    scope: d.scope.clone(),
                };
                v.finish_account_photo_picker(&pin, Err(PickerFailure::Count), w, cx);
                assert!(v.avatar_dialog.as_ref().unwrap().error.is_some());
            })
        })
        .unwrap();
        answer(app, None);
        choose(app);
        answer(app, Some(vec![invalid.clone()]));
        app.update(|cx| {
            assert!(
                view.read(cx)
                    .avatar_dialog
                    .as_ref()
                    .unwrap()
                    .error
                    .is_some()
            );
        });
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        choose(app);
        let cover = app
            .update_window(window, |_, w, cx| {
                w.open_dialog(cx, |d, _, _| d.title("Synthetic chooser cover"))
            })
            .unwrap();
        answer(app, Some(vec![png.clone()]));
        app.update(|cx| assert!(view.read(cx).avatar_dialog.is_none()));
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        app.update_window(window, |_, w, cx| w.close_dialog_by_id(cover, cx))
            .unwrap();
        app.run_until_parked();
        open(app);
        choose(app);
        // Park a synthetic decoded result at the exact production callback.
        // The covered dialog cannot accept this result or commit any bytes.
        app.update_window(window, |_, w, cx| {
            let pin = view.update(cx, |v, _| {
                let d = v.avatar_dialog.as_mut().unwrap();
                let pin = PickerPin {
                    dialog: d.id,
                    action: d.action,
                    scope: d.scope.clone(),
                };
                d.phase = Phase::Decoding(pin.action);
                pin
            });
            let cover = w.open_dialog(cx, |d, _, _| d.title("Synthetic decoder cover"));
            view.update(cx, |v, cx| {
                v.finish_account_photo_decode(&pin, Ok(expected_png.clone()), w, cx)
            });
            assert!(view.read(cx).avatar_dialog.is_none());
            w.close_dialog_by_id(cover, cx);
        })
        .unwrap();
        answer(app, None);
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        open(app);
        // A late chooser response after an exact closed/reopened dialog
        // neither reads nor changes the new editor.
        choose(app);
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| v.close_current_account_photo(w, cx))
        })
        .unwrap();
        app.run_until_parked();
        open(app);
        answer(app, Some(vec![png.clone()]));
        app.update(|cx| {
            assert!(matches!(
                view.read(cx).avatar_dialog.as_ref().unwrap().phase,
                Phase::Idle
            ));
        });
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        choose(app);
        // Real UI ownership mutation paths with actual Store commits. Both
        // return the account to Direct before the stale picker callback.
        app.update_window(window, |_, _, cx| {
            view.update(cx, |v, cx| {
                let old = v.avatar_dialog.as_ref().unwrap().scope.clone();
                v.change_group_member(room, a, true, cx);
                assert_eq!(
                    v.data.room_owner(a).unwrap(),
                    conclave::room_ownership::RoomOwner::Group(room)
                );
                v.change_group_member(room, a, false, cx);
                assert_eq!(
                    v.data.room_owner(a).unwrap(),
                    conclave::room_ownership::RoomOwner::Direct
                );
                assert!(old.core.matches_current(&v.data));
                assert_ne!(v.account_fact_scope_generation, old.management_revision);
            })
        })
        .unwrap();
        let after_aba = std::fs::read(&path).unwrap();
        answer(app, Some(vec![png.clone()]));
        app.update(|cx| {
            assert!(view.read(cx).avatar_dialog.is_none());
            assert!(view.read(cx).data.account_avatar(a).is_none());
        });
        assert_eq!(std::fs::read(&path).unwrap(), after_aba);
        open(app);
        choose(app);
        answer(app, Some(vec![png.clone()]));
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            let v = view.read(cx);
            let d = v.avatar_dialog.as_ref().unwrap();
            assert!(matches!(&d.phase,Phase::Review(r,Some(_)) if r.photo()==Some(&expected_png)));
            assert!(v.data.account_avatar(a).is_none());
            assert_eq!(std::fs::read(&path).unwrap(), after_aba);
            assert_ne!(w.find("account-photo-save").disabled(), Some(true));
            let id = d.id;
            let review = match &d.phase {
                Phase::Review(r, _) => r.id(),
                _ => panic!("no review"),
            };
            let cover = w.open_dialog(cx, |d, _, _| d.title("Synthetic Save cover"));
            view.update(cx, |v, cx| {
                assert!(!v.confirm_account_photo(id, review, w, cx))
            });
            assert_eq!(std::fs::read(&path).unwrap(), after_aba);
            w.close_dialog_by_id(cover, cx);
        })
        .unwrap();
        app.run_until_parked();
        // The real Store must refuse an externally replaced synthetic file.
        // Restore the exact fixture only after proving it was not overwritten.
        std::fs::write(&path, b"invalid synthetic store").unwrap();
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click("account-photo-save", cx);
            assert!(view.read(cx).data.account_avatar(a).is_none());
            assert!(
                view.read(cx)
                    .avatar_dialog
                    .as_ref()
                    .unwrap()
                    .error
                    .is_some()
            );
        })
        .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"invalid synthetic store");
        std::fs::write(&path, &after_aba).unwrap();
        choose(app);
        answer(app, Some(vec![png.clone()]));
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click("account-photo-save", cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update(|cx| {
            let v = view.read(cx);
            assert_eq!(v.data.account_avatar(a).unwrap().1, &expected_png);
            assert!(v.data.account_avatar(b).is_none() && v.avatar_cache.visual(b).is_none());
            assert!(v.avatar_cache.visual(a).is_some());
            assert_eq!(v.data.accounts, accounts);
            let raw = std::fs::read(&path).unwrap();
            let persisted: Snapshot = serde_json::from_slice(&raw).unwrap();
            assert_eq!(persisted.account_avatar(a).unwrap().1, &expected_png);
            assert!(!String::from_utf8_lossy(&raw).contains("синтетический-портрет"));
        });
        // Current photo remains unchanged in the replacement review.
        open(app);
        choose(app);
        answer(app, Some(vec![jpg.clone()]));
        app.update_window(window,|_,w,cx|{
            w.render_frame(cx);
            let v=view.read(cx);
            assert_eq!(v.data.account_avatar(a).unwrap().1,&expected_png);
            assert!(matches!(&v.avatar_dialog.as_ref().unwrap().phase,Phase::Review(r,Some(_)) if r.photo()==Some(&expected_jpg)));
            w.click("account-photo-save",cx);
        }).unwrap();
        app.run_until_parked();
        let old_visual = app.update(|cx| view.read(cx).avatar_cache.visual(a).unwrap());
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.render_frame(cx);
            assert_eq!(view.read(cx).avatar_cache.visual(a), Some(old_visual));
            assert_eq!(
                view.read(cx).data.account_avatar(a).unwrap().1,
                &expected_jpg
            );
        })
        .unwrap();
        open(app);
        app.update_window(window,|_,w,cx|{
            w.click("account-photo-reset",cx);w.render_frame(cx);
            assert!(matches!(&view.read(cx).avatar_dialog.as_ref().unwrap().phase,Phase::Review(r,None) if r.photo().is_none()));
            assert_eq!(view.read(cx).data.account_avatar(a).unwrap().1,&expected_jpg);
            w.click("account-photo-cancel",cx);
        }).unwrap();
        app.run_until_parked();
        open(app);
        app.update_window(window, |_, w, cx| {
            w.click("account-photo-reset", cx);
            w.render_frame(cx);
            w.click("account-photo-save", cx);
            w.render_frame(cx);
            assert!(view.read(cx).data.account_avatar(a).is_none());
            assert!(view.read(cx).avatar_cache.visual(a).is_none());
            let raw: Snapshot = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert!(raw.account_avatar(a).is_none());
            assert_eq!(raw.accounts, accounts);
            assert!(view.read(cx).credentials.is_empty() && view.read(cx).busy.is_empty());
            assert!(view.read(cx).dot_live.is_none() && view.read(cx).dot_watch.is_none());
        })
        .unwrap();
    }
    #[::core::prelude::v1::test]
    fn native_photo_exact_bot_pixel_at_eager_virtual_and_group_rows() {
        for (width, height, mode, retained) in [
            (1440., 900., ThemeMode::Light, false),
            (1024., 768., ThemeMode::Dark, true),
        ] {
            thread::Builder::new()
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise_pixels(width, height, mode, retained))
                .unwrap()
                .join()
                .unwrap();
        }
    }
    fn photo_pixels(
        image: &::image::RgbaImage,
        bounds: Bounds<Pixels>,
        scale: f32,
        green: bool,
    ) -> usize {
        let left = (f32::from(bounds.left()) * scale).round().max(0.) as u32;
        let right = ((f32::from(bounds.right()) * scale).round() as u32).min(image.width());
        let top = (f32::from(bounds.top()) * scale).round().max(0.) as u32;
        let bottom = ((f32::from(bounds.bottom()) * scale).round() as u32).min(image.height());
        (top..bottom)
            .flat_map(|y| (left..right).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let [r, g, b, _] = image.get_pixel(x, y).0;
                if green {
                    g > 180 && r < 70 && b < 80
                } else {
                    r > 200 && g < 65 && b < 75
                }
            })
            .count()
    }
    fn exercise_pixels(width: f32, height: f32, mode: ThemeMode, retained: bool) {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("synthetic.png");
        fixture(&source, [240, 18, 31]);
        let photo = AvatarPhoto::decode(&std::fs::read(&source).unwrap()).unwrap();
        let red = photo.clone();
        let replacement = dir.path().join("replacement.png");
        fixture(&replacement, [20, 224, 39]);
        let green = AvatarPhoto::decode(&std::fs::read(&replacement).unwrap()).unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut data = Snapshot::default();
        data.local_settings.appearance = if mode.is_dark() {
            AppearancePreference::Dark
        } else {
            AppearancePreference::Light
        };
        let a = account(&mut data, "Same name", "one");
        let b = account(&mut data, "Same name", "two");
        if retained {
            for n in 0..600 {
                data.append(
                    a,
                    Message::new(
                        Role::User,
                        format!("Earlier row {n}"),
                        None,
                        Delivery::Accepted,
                    )
                    .unwrap(),
                )
                .unwrap();
            }
        }
        let direct = data
            .append(
                a,
                Message::new(
                    Role::Assistant,
                    "Exact direct photo author".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        if retained {
            for n in 0..50 {
                data.append(
                    a,
                    Message::new(
                        Role::User,
                        format!("Later local row {n}"),
                        None,
                        Delivery::Accepted,
                    )
                    .unwrap(),
                )
                .unwrap();
            }
        }
        store.save(&data).unwrap();
        let review = AccountAvatarReview::prepare_set(
            AccountAvatarScope::capture(&data, a).unwrap(),
            &data,
            photo,
        )
        .unwrap();
        let nonce = review.id();
        store
            .confirm_account_avatar(&mut data, review, nonce, true)
            .unwrap();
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
        let window = app.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        let direct_id = SharedString::from(format!("chat-run-avatar-{direct}"));
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate_inner_with_mode(
                    Selection::Account(a),
                    false,
                    NavigationMode::LocalHistory,
                    w,
                    cx,
                );
                v.inspector = false;
            })
        })
        .unwrap();
        app.run_until_parked();
        app.advance_clock(Duration::from_secs(1));
        app.run_until_parked();
        let (a_bounds, b_bounds, header, row, scale) = app
            .update_window(window, |_, w, cx| {
                w.render_frame(cx);
                if retained {
                    view.update(cx, |v, cx| {
                        let t = v.virtual_direct.as_ref().unwrap();
                        let index = t.ids().iter().position(|id| *id == direct).unwrap();
                        t.state().update(cx, |state, cx| {
                            state.scroll_to_offset(
                                ListOffset {
                                    item_ix: index,
                                    offset_in_item: px(8.),
                                },
                                cx,
                            )
                        });
                        cx.notify();
                    });
                    w.render_frame(cx);
                }
                for _ in 0..12 {
                    if w.try_find(direct_id.clone()).is_some_and(|e| e.visible()) {
                        break;
                    }
                    w.scroll(
                        "messages",
                        ScrollDelta::Pixels(point(px(0.), px(-200.))),
                        cx,
                    );
                    w.render_frame(cx);
                }
                assert_eq!(view.read(cx).virtual_direct.is_some(), retained);
                assert!(w.find(direct_id.clone()).visible());
                (
                    w.find(SharedString::from(format!("account-{a}"))).bounds(),
                    w.find(SharedString::from(format!("account-{b}"))).bounds(),
                    w.find("conversation-identity-pill").bounds(),
                    w.find(direct_id.clone()).bounds(),
                    w.scale_factor(),
                )
            })
            .unwrap();
        app.run_until_parked();
        let frame = app.capture_screenshot(window).unwrap();
        for bounds in [a_bounds, header, row] {
            assert!(photo_pixels(&frame, bounds, scale, false) > 40);
        }
        assert_eq!(photo_pixels(&frame, b_bounds, scale, false), 0);
        if retained {
            let exact = app.update(|cx| view.read(cx).data.messages(a).to_vec());
            let anchor = app.update(|cx| {
                let t = view.read(cx).virtual_direct.as_ref().unwrap();
                let offset = t.state().read(cx).logical_scroll_top();
                (t.ids()[offset.item_ix], offset.offset_in_item)
            });
            assert_eq!(anchor.0, direct);
            assert!(anchor.1 > px(0.));
            for (next, expect_red, expect_green) in [
                (Some(green), false, true),
                (None, false, false),
                (Some(red), true, false),
            ] {
                let (bounds, scale) = app
                    .update_window(window, |_, w, cx| {
                        view.update(cx, |v, cx| {
                            let scope = AccountAvatarScope::capture(&v.data, a).unwrap();
                            let review = if let Some(photo) = next {
                                AccountAvatarReview::prepare_set(scope, &v.data, photo).unwrap()
                            } else {
                                AccountAvatarReview::prepare_reset(scope, &v.data).unwrap()
                            };
                            let nonce = review.id();
                            v.store
                                .confirm_account_avatar(&mut v.data, review, nonce, true)
                                .unwrap();
                            cx.notify();
                        });
                        w.render_frame(cx);
                        let v = view.read(cx);
                        let t = v.virtual_direct.as_ref().unwrap();
                        let offset = t.state().read(cx).logical_scroll_top();
                        assert_eq!((t.ids()[offset.item_ix], offset.offset_in_item), anchor);
                        assert_eq!(v.data.messages(a), exact);
                        (w.find(direct_id.clone()).bounds(), w.scale_factor())
                    })
                    .unwrap();
                app.run_until_parked();
                app.advance_clock(Duration::from_secs(1));
                app.run_until_parked();
                let frame = app.capture_screenshot(window).unwrap();
                assert_eq!(photo_pixels(&frame, bounds, scale, false) > 40, expect_red);
                assert_eq!(photo_pixels(&frame, bounds, scale, true) > 40, expect_green);
            }
        }

        let (group, one, two) = app
            .update_window(window, |_, w, cx| {
                view.update(cx, |v, cx| {
                    let mut next = v.data.clone();
                    let group = next
                        .create_owned_room("Public photo group", vec![a, b], RoomMode::Manual)
                        .unwrap();
                    let room = next.rooms.iter_mut().find(|r| r.id == group).unwrap();
                    if retained {
                        for n in 0..600 {
                            room.messages.push(
                                Message::new(
                                    Role::User,
                                    format!("Earlier public row {n}"),
                                    None,
                                    Delivery::Accepted,
                                )
                                .unwrap(),
                            );
                        }
                    }
                    let first = Message::new(
                        Role::Assistant,
                        "Exact photo group author".into(),
                        Some(a),
                        Delivery::Accepted,
                    )
                    .unwrap();
                    let second = Message::new(
                        Role::Assistant,
                        "Other same-name group author".into(),
                        Some(b),
                        Delivery::Accepted,
                    )
                    .unwrap();
                    let one = first.id;
                    let two = second.id;
                    room.messages.extend([first, second]);
                    v.store.save(&next).unwrap();
                    v.data = next;
                    v.reconcile_local_drafts();
                    v.navigate_inner_with_mode(
                        Selection::Room(group),
                        false,
                        NavigationMode::LocalHistory,
                        w,
                        cx,
                    );
                    (group, one, two)
                })
            })
            .unwrap();
        app.run_until_parked();
        app.advance_clock(Duration::from_secs(1));
        app.run_until_parked();
        let (one_bounds, two_bounds, scale) = app
            .update_window(window, |_, w, cx| {
                w.render_frame(cx);
                let one_id = SharedString::from(format!("group-run-avatar-{one}"));
                let two_id = SharedString::from(format!("group-run-avatar-{two}"));
                if retained {
                    view.update(cx, |v, cx| {
                        let t = v.virtual_group.as_ref().expect("retained group");
                        t.state().scroll_to_end();
                        cx.notify();
                    });
                    w.render_frame(cx);
                }
                for _ in 0..12 {
                    if w.try_find(one_id.clone()).is_some_and(|e| e.visible())
                        && w.try_find(two_id.clone()).is_some_and(|e| e.visible())
                    {
                        break;
                    }
                    w.scroll(
                        "messages",
                        ScrollDelta::Pixels(point(px(0.), px(-200.))),
                        cx,
                    );
                    w.render_frame(cx);
                }
                assert!(w.find(one_id.clone()).visible() && w.find(two_id.clone()).visible());
                assert!(view.read(cx).selection == Selection::Room(group));
                (
                    w.find(one_id).bounds(),
                    w.find(two_id).bounds(),
                    w.scale_factor(),
                )
            })
            .unwrap();
        app.run_until_parked();
        let frame = app.capture_screenshot(window).unwrap();
        assert!(photo_pixels(&frame, one_bounds, scale, false) > 40);
        assert_eq!(photo_pixels(&frame, two_bounds, scale, false), 0);
        app.update(|cx| {
            let v = view.read(cx);
            assert!(v.data.account_avatar(a).is_some() && v.data.account_avatar(b).is_none());
            assert!(v.credentials.is_empty() && v.busy.is_empty());
            assert!(v.dot_live.is_none() && v.dot_watch.is_none() && v.group_watch.is_none());
        });
    }
}

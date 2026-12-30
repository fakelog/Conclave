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

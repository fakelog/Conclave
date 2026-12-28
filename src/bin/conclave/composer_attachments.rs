//! Direct Dot composer attachment chips. Selection/preview are local only.
//! The established Media review remains the sole route to an explicit send.
use super::*;
use gpui_kit::component::{ActiveTheme, WindowExt as _};

#[derive(Clone, PartialEq, Eq)]
struct ManualPathPin {
    route: conclave::local_drafts::RoutePin,
    navigation: Id,
    settings: Id,
}

#[derive(Clone, PartialEq, Eq)]
struct FileChip {
    path: std::path::PathBuf,
    name: String,
    mime: String,
}
impl FileChip {
    fn stable_id(&self) -> SharedString {
        // Name/path are private local input; stable authoring identity is
        // hash-based, not an index or disclosed filesystem path.
        let raw = serde_json::to_vec(&(
            self.path.as_os_str().to_string_lossy(),
            &self.name,
            &self.mime,
        ))
        .unwrap_or_default();
        let digest = ring::digest::digest(&ring::digest::SHA256, &raw);
        let key: String = digest.as_ref().iter().map(|b| format!("{b:02x}")).collect();
        format!("composer-remove-file-{key}").into()
    }
    fn row(&self) -> String {
        format!("{} | {} | {}", self.path.display(), self.name, self.mime)
    }
}
fn chips(selection: &str) -> conclave::Result<Vec<FileChip>> {
    let rows = DotFilesDraft::parse_rows(selection)?;
    let mut names = BTreeSet::new();
    rows.into_iter()
        .map(|row| {
            if !names.insert(row.name) {
                return Err(Error::Conflict);
            }
            Ok(FileChip {
                path: row.path.to_owned(),
                name: row.name.to_owned(),
                mime: row.mime_type.to_owned(),
            })
        })
        .collect()
}
fn matching_picker(picked: &PickedDotFiles, account: &Account, chips: &[FileChip]) -> bool {
    !picked.image
        && picked.target == *account
        && !picked.paths.is_empty()
        && picked.paths.len() == chips.len()
        && picked
            .paths
            .iter()
            .zip(chips)
            .all(|(path, chip)| path == &chip.path)
}

impl View {
    fn composer_attachment_route(&self, id: Id) -> Option<&Account> {
        if self.selection != Selection::Account(id)
            || self.group_management
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.install_account_dialog.is_some()
            || self.clear_account_dialog.is_some()
            || self.workbench_tool.is_some()
        {
            return None;
        }
        self.data
            .active_account(id, conclave::active_route::RouteUse::Direct)
            .ok()
            .map(|active| active.account())
            .filter(|a| a.provider == Provider::Dot)
    }
    /// The composer accepts external paths only while an exact direct Dot
    /// draft destination is visible and there is no existing attachment grant
    /// or review to replace. A file-manager drop grants the listed paths,
    /// never their parent directory.
    pub(super) fn composer_drop_pin(
        &self,
        id: Id,
        cx: &App,
    ) -> Option<conclave::local_drafts::RoutePin> {
        self.composer_attachment_route(id)?;
        if self.proxy_locked(id)
            || self.reply_intent_pending()
            || self.generic_files_pending(cx)
            || self.dot_image.is_some()
            || self.restored_draft_stale()
            || self.rename_dialog.is_some()
            || self.command_palette.is_some()
            || self.memory_migration_dialog.is_some()
            || self.saved_document.is_some()
        {
            return None;
        }
        self.current_draft_pin().ok()
    }

    // Direct manual entry is only an alternate way to reach the existing
    // Media review fields. It does not acquire a portal grant, inspect
    // environment variables, enumerate files, or call the native chooser.
    fn manual_path_pin(&self, id: Id, cx: &App) -> Option<ManualPathPin> {
        if self.workbench_page != WorkbenchPage::Chat
            || self.direct_reader.is_some()
            || self.prompt_fill.is_some()
            || self.reply_files_local_active()
            || self.signed_files_dialog.is_some()
            || self.history_part_review.is_some()
            || self.account_file_review.is_some()
            || self.remote_preview_review.is_some()
            || self.library_url_review_dialog.is_some()
            || self.account_notes_dialog.is_some()
            || self.native.has_draft(cx)
            || self.vault_busy
        {
            return None;
        }
        Some(ManualPathPin {
            route: self.composer_drop_pin(id, cx)?,
            navigation: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
        })
    }
    pub(super) fn manual_attachment_path_button(&self, id: Id, cx: &mut Context<Self>) -> Button {
        let painted = self.manual_path_pin(id, cx);
        Button::new("chat-attach-path")
            .small()
            .ghost()
            .label("Path")
            .tooltip("Enter an already-accessible attachment path")
            .accessibility_label("Enter attachment path")
            .disabled(painted.is_none())
            .on_click(cx.listener(move |this, _, w, cx| {
                if let Some(pin) = painted.as_ref() {
                    this.open_manual_attachment_path(id, pin, w, cx);
                }
            }))
    }
    fn open_manual_attachment_path(
        &mut self,
        id: Id,
        pin: &ManualPathPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.manual_path_pin(id, cx).as_ref() != Some(pin)
        {
            return;
        }
        if !self.open_inspector_pane(id, DotPane::Media, w, cx) {
            return;
        }
        self.inspector = true;
        // The existing inputs retain exactly what the user typed. No path
        // is synthesized, read, or granted by this navigation-only action.
        self.workspace_root.read(cx).focus_handle(cx).focus(w, cx);
        self.status="Enter an approved absolute folder and exact file rows in Files & images, then review. Nothing read or uploaded.".into();
        cx.notify();
    }

    pub(super) fn drop_composer_paths(
        &mut self,
        id: Id,
        expected: &conclave::local_drafts::RoutePin,
        paths: &ExternalPaths,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.composer_drop_pin(id, cx).as_ref() != Some(expected) {
            return;
        }
        // Bound the incoming payload before cloning. The existing classifier
        // validates exact path/name/MIME and sanitized-image eligibility;
        // it does not stat, read, decode or upload any file.
        if paths.paths().is_empty()
            || paths.paths().len() > conclave::dot_upload::MAX_FILES
            || paths
                .paths()
                .iter()
                .any(|path| path.as_os_str().len() > 4096)
        {
            self.status = "No files selected: invalid attachment count or path length.".into();
            cx.notify();
            return;
        }
        let Some(account) = self.composer_attachment_route(id).cloned() else {
            return;
        };
        self.status = match PickedDotFiles::classify(account, paths.paths().to_vec()) {
            Ok(PickedDotSelection::Generic(picked, rows)) => {
                self.picked_dot_files = Some(picked);
                self.dot_files_input
                    .update(cx, |input, cx| input.set_value(rows, w, cx));
                "Files dropped. Review selected files before sending; nothing read or uploaded."
                    .into()
            }
            Ok(PickedDotSelection::Image(picked)) => {
                self.picked_dot_files = Some(picked);
                "Image dropped. Preview the sanitized image before sending; nothing read or uploaded.".into()
            }
            Ok(PickedDotSelection::Mixed(choice)) => {
                if !self.open_inspector_pane(id, DotPane::Media, w, cx) {
                    return;
                }
                self.inspector = true;
                let pin = self.mixed_picker_pin(id, cx);
                self.open_mixed_attachment(choice, pin.as_ref(), w, cx)
            }
            Err(e) => format!("No files selected: {e}. Choose supported files and try again."),
        };
        cx.notify();
    }
    fn composer_attachment_chips(&self, id: Id, cx: &App) -> conclave::Result<Vec<FileChip>> {
        let account = self.composer_attachment_route(id).ok_or(Error::Conflict)?;
        let rows = chips(&self.dot_files_input.read(cx).value())?;
        if let Some(picked) = self.picked_dot_files.as_ref()
            && !matching_picker(picked, account, &rows)
        {
            return Err(Error::Conflict);
        }
        Ok(rows)
    }
    fn remove_composer_file(
        &mut self,
        id: Id,
        expected_selection: &str,
        chip: &FileChip,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.proxy_locked(id)
            || self.dot_picker_request.is_some()
            || self.dot_image.is_some()
            || self.picked_image().is_some()
            || self.dot_files_input.read(cx).value().as_ref() != expected_selection
        {
            return;
        }
        let Ok(mut rows) = self.composer_attachment_chips(id, cx) else {
            return;
        };
        let Some(index) = rows.iter().position(|current| current == chip) else {
            return;
        };
        // Shrink the exact chooser grant, never replace it with a broad root.
        if let Some(picked) = self.picked_dot_files.as_mut() {
            picked.paths.remove(index);
        }
        rows.remove(index);
        self.dot_files = None; // no partial reuse of reviewed bytes/digest
        if rows.is_empty() {
            self.picked_dot_files = None;
        }
        let replacement = rows
            .iter()
            .map(FileChip::row)
            .collect::<Vec<_>>()
            .join("\n");
        self.dot_files_input
            .update(cx, |input, cx| input.set_value(replacement, w, cx));
        self.status = if rows.is_empty() {
            "Attachment removed. Nothing uploaded.".into()
        } else {
            "Attachment removed. Review the remaining files again; nothing uploaded.".into()
        };
        cx.notify();
    }
    fn remove_composer_image(&mut self, id: Id, _w: &mut Window, cx: &mut Context<Self>) {
        if self.composer_attachment_route(id).is_none() || self.proxy_locked(id) {
            return;
        }
        if self.picked_image().is_some() {
            // The chooser grant and its preview belong together.
            self.picked_dot_files = None;
        }
        self.dot_image = None;
        // Do not erase an independently typed generic selection.
        self.status = "Chosen image removed. Nothing uploaded.".into();
        cx.notify();
    }
    fn open_composer_attachment_review(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if self.composer_attachment_route(id).is_none()
            || self.proxy_locked(id)
            || self.dot_picker_request.is_some()
        {
            return;
        }
        if !self.open_inspector_pane(id, DotPane::Media, w, cx) {
            return;
        }
        self.inspector = true;
        // Do not reread already-reviewed immutable bytes on navigation.
        // The user may inspect exact SHA/caption and explicitly Send there.
        cx.notify();
    }
    pub(super) fn composer_attachments_panel(
        &self,
        id: Id,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let border = cx.theme().border;
        let account = self.composer_attachment_route(id);
        let idle = account.is_some() && !self.proxy_locked(id);
        let path_picker_pending = self.dot_picker_request.is_some();
        let image_picker = self.picked_image();
        let image_review = self
            .dot_image
            .as_ref()
            .filter(|d| account == Some(&d.target));
        let image_mode = image_picker.is_some() || self.dot_image.is_some();
        let invalid_image = image_picker
            .is_some_and(|p| p.paths.len() != 1 || account != Some(&p.target))
            || self
                .dot_image
                .as_ref()
                .is_some_and(|d| account != Some(&d.target));
        let selection = self.dot_files_input.read(cx).value().to_string();
        let file_rows = if image_mode || path_picker_pending {
            None
        } else {
            self.composer_attachment_chips(id, cx).ok()
        };
        let reviewed = self.dot_files.as_ref().filter(|draft| {
            account.is_some_and(|a| {
                draft.matches(
                    a,
                    &self.workspace_root.read(cx).value(),
                    &selection,
                    &self.composer.read(cx).value(),
                )
            })
        });
        let count = if image_mode {
            1
        } else {
            file_rows.as_ref().map_or(0, Vec::len)
        };
        let heading = if path_picker_pending {
            "Choosing attachments…".into()
        } else if count > 0 {
            format!("{count} attachment{}", if count == 1 { "" } else { "s" })
        } else {
            "Attachment selection needs attention".into()
        };
        let target = account.map_or_else(
            || "Exact target unavailable".into(),
            |a| {
                format!(
                    "Target: {} · room {}",
                    a.name,
                    a.remote_room.as_deref().unwrap_or("not selected")
                )
            },
        );
        let mut panel = v_flex()
            .id("composer-attachments")
            .gap_1()
            .min_w_0()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .id("composer-attachment-count")
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(heading.clone().test_text(heading))
                            .test_support(),
                    )
                    .child(
                        div()
                            .id("composer-attachment-target")
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(muted)
                            .text_ellipsis()
                            .child(target.clone().test_text(target))
                            .test_support(),
                    )
                    .child(
                        Button::new("composer-attachment-review")
                            .small()
                            .label(if image_mode {
                                if image_review.is_some() {
                                    "Open image review"
                                } else {
                                    "Review image"
                                }
                            } else if reviewed.is_some() {
                                "Open file review"
                            } else {
                                "Review files"
                            })
                            .disabled(!idle || path_picker_pending)
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.open_composer_attachment_review(id, w, cx)
                            })),
                    ),
            )
            .when(path_picker_pending, |p| {
                p.child(
                    div()
                        .text_xs()
                        .text_color(muted)
                        .child("No bytes have been read. Finish or cancel the file chooser."),
                )
            });
        if image_mode {
            if self.nonimage_generic_files_pending(cx) {
                panel=panel.child(div().text_xs().text_color(muted).child("Other file rows are also pending. Remove the image or discard those rows in Media."));
            }
            let label = image_picker
                .and_then(|p| p.paths.first())
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .unwrap_or("image.png")
                .to_owned();
            let detail = if invalid_image {
                "Selection invalidated; remove and choose again".into()
            } else if let Some(d) = image_review {
                let r = d.image.receipt();
                format!(
                    "Reviewed locally · {}×{} · {} bytes PNG",
                    r.width, r.height, r.bytes
                )
            } else {
                "Selected · preview required".into()
            };
            panel = panel.child(
                h_flex()
                    .id("composer-image-chip")
                    .gap_2()
                    .items_center()
                    .min_w_0()
                    .border_1()
                    .border_color(border)
                    .rounded_md()
                    .p_2()
                    .when_some(image_review, |p, d| {
                        p.child(
                            img(d.preview.clone())
                                .size(px(36.))
                                .object_fit(ObjectFit::Contain)
                                .flex_shrink_0(),
                        )
                    })
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .text_ellipsis()
                                    .child(label.clone().test_text(label.clone())),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(detail.clone().test_text(detail)),
                            ),
                    )
                    .child(
                        Button::new("composer-remove-image")
                            .small()
                            .ghost()
                            .label("Remove")
                            .accessibility_label(format!("Remove {label}"))
                            .disabled(!idle)
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.remove_composer_image(id, w, cx)
                            })),
                    )
                    .test_support(),
            );
        } else if let Some(rows) = file_rows {
            // Compact wrap matches the composer attachment hierarchy.
            // Bound the scroll region so eight chips cannot obscure chat.
            panel = panel.child(
                div()
                    .id("composer-file-chips")
                    .min_w_0()
                    .max_h(px(108.))
                    .overflow_y_scroll()
                    .child(h_flex().flex_wrap().gap_2().items_center().children(
                        rows.into_iter().enumerate().map(|(i, chip)| {
                            let name = chip.name.clone();
                            let detail = if let Some(receipt) =
                                reviewed.and_then(|d| d.journal.files.get(i))
                            {
                                format!(
                                    "Reviewed locally · {} bytes · {}",
                                    receipt.bytes, receipt.mime_type
                                )
                            } else {
                                format!("Selected · {}", chip.mime)
                            };
                            let remove = chip.stable_id();
                            let expected = selection.clone();
                            h_flex()
                                .id(SharedString::from(format!("composer-chip-{remove}")))
                                .gap_2()
                                .items_center()
                                .border_1()
                                .border_color(border)
                                .rounded_md()
                                .p_2()
                                .flex_shrink_0()
                                .child(
                                    v_flex()
                                        .gap_1()
                                        .min_w_0()
                                        .max_w(px(210.))
                                        .child(
                                            div()
                                                .text_sm()
                                                .text_ellipsis()
                                                .child(name.clone().test_text(name.clone())),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(muted)
                                                .text_ellipsis()
                                                .child(detail.clone().test_text(detail)),
                                        ),
                                )
                                .child(
                                    Button::new(remove)
                                        .small()
                                        .ghost()
                                        .label("Remove")
                                        .accessibility_label(format!("Remove {name}"))
                                        .disabled(!idle)
                                        .on_click(cx.listener(move |this, _, w, cx| {
                                            this.remove_composer_file(id, &expected, &chip, w, cx)
                                        })),
                                )
                                .test_support()
                        }),
                    ))
                    .test_support(),
            );
        } else if !path_picker_pending {
            panel=panel.child(div().text_xs().text_color(muted).child("Selection is invalid or changed. Open Media to inspect or discard it; no bytes are approved."));
        }
        panel
            .when(!image_mode, |p| {
                p.child(
                    Button::new("composer-attachments-discard")
                        .small()
                        .ghost()
                        .label(if path_picker_pending {
                            "Cancel selection"
                        } else {
                            "Discard all"
                        })
                        .disabled(!idle)
                        .on_click(cx.listener(move |this, _, w, cx| {
                            if this.composer_attachment_route(id).is_some()
                                && !this.proxy_locked(id)
                            {
                                this.discard_dot_files(w, cx);
                            }
                        })),
                )
            })
            .test_support()
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod manual_path_tests {
    use super::*;
    use gpui_kit::{
        component::{Theme, ThemeMode},
        test::TestWindowExt,
    };
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn native_composer_manual_attachment_path_uses_existing_review_without_picker() {
        std::thread::Builder::new()
            .name("manual-attachment-path".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise)
            .unwrap()
            .join()
            .unwrap();
    }
    fn exercise() {
        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().join("workspace.json");
        // Synthetic Bundle-shaped virtual paths, not a real grant or mount.
        let virtual_root = dir.path().join("runtime/doc");
        let file = virtual_root.join("fixture-document/note.txt");
        let store = Store::new(workspace.clone()).lock().unwrap();
        let mut state = Snapshot::default();
        let mut account = Account::new(
            "Synthetic manual attachment",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.set_dot_account_id("fixture-workspace").unwrap();
        account.remote_profile = Some("fixture-profile".into());
        account.remote_room = Some("fixture-room".into());
        let id = account.id;
        state.add_account(account).unwrap();
        store.save(&state).unwrap();
        let baseline = std::fs::read(&workspace).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
        let mut cx = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        cx.update(|app| Theme::change(ThemeMode::Light, None, app));
        let opening = cx.update(move |app| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(px(1440.), px(900.)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                app,
                move |w, cx| {
                    let v = cx.new(move |cx| View::new(store, state, w, cx));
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
            view.update(app, |v, cx| {
                // Navigate before installing synthetic credentials; no observer
                // or provider request is started by this fixture.
                v.navigate(Selection::Account(id), w, cx);
                v.credentials
                    .set(id, "synthetic-old-no-provider".into())
                    .unwrap();
                let old = v.manual_path_pin(id, cx).unwrap();
                let prior = v.dot_pane;
                v.credentials
                    .set(id, "synthetic-new-no-provider".into())
                    .unwrap();
                v.open_manual_attachment_path(id, &old, w, cx);
                assert!(v.dot_pane == prior);
                assert!(
                    v.dot_picker_request.is_none() && v.dot_files.is_none() && v.busy.is_empty()
                );
                v.composer.update(cx, |input, cx| {
                    input.set_value("Exact attachment caption", w, cx)
                });
                cx.notify();
            })
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            assert!(w.find("chat-attach-image").visible());
            assert!(w.find("chat-attach-path").visible());
            assert_ne!(w.find("chat-attach-path").disabled(), Some(true));
            w.click("chat-attach-path", app);
            let v = view.read(app);
            assert!(v.dot_pane == DotPane::Media && v.inspector);
            assert!(
                v.dot_picker_request.is_none()
                    && v.picked_dot_files.is_none()
                    && v.dot_files.is_none()
                    && v.busy.is_empty()
            );
            assert_eq!(
                v.composer.read(app).value().as_ref(),
                "Exact attachment caption"
            );
            assert!(!virtual_root.exists());
        })
        .unwrap();
        assert_eq!(std::fs::read(&workspace).unwrap(), baseline);
        // Explicitly create a harmless local fixture only after navigation.
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let bytes = b"manual virtual path fixture";
        std::fs::write(&file, bytes).unwrap();
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                v.workspace_root.update(cx, |i, cx| {
                    i.set_value(virtual_root.display().to_string(), w, cx)
                });
                v.dot_files_input.update(cx, |i, cx| {
                    i.set_value(format!("{} | note.txt | text/plain", file.display()), w, cx)
                });
                cx.notify();
            });
            w.render_frame(app);
            crate::reveal_inspector_section(w, "dot-manual-attachment-root", app);
            assert!(w.try_find("dot-manual-attachment-root").is_some());
            crate::reveal_inspector_section(w, "dot-files-review", app);
            assert_ne!(w.find("dot-files-review").disabled(), Some(true));
            w.click("dot-files-review", app);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|app| {
            let v = view.read(app);
            let draft = v.dot_files.as_ref().expect("existing local review");
            assert_eq!(draft.journal.files[0].name, "note.txt");
            assert_eq!(draft.journal.files[0].mime_type, "text/plain");
            assert_eq!(
                draft.journal.files[0].sha256,
                ring::digest::digest(&ring::digest::SHA256, bytes)
                    .as_ref()
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>()
            );
            assert_eq!(draft.prompt, "Exact attachment caption");
            assert!(
                v.dot_picker_request.is_none() && v.picked_dot_files.is_none() && v.busy.is_empty()
            );
            assert!(v.data.messages(id).is_empty());
        });
        assert_eq!(std::fs::read(&workspace).unwrap(), baseline);
    }
}

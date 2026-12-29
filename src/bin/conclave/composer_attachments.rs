//! Direct Dot composer attachment chips. Selection/preview are local only.
//! The established Media review remains the sole route to an explicit send.
use super::*;
use gpui_kit::component::{ActiveTheme, WindowExt as _, collapsible::Collapsible};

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

/// Local presentation only: no approval, path grant, file read or upload.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct MetadataDisclosureScope {
    account: Account,
    lifecycle: Option<Id>,
    navigation: Id,
    settings: Id,
    native: bool,
}

/// Exact unreviewed native grant. A second chooser may extend it only
/// after revalidating the full original route, caption and raw row metadata.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct AppendPin {
    picked: PickedDotFiles,
    rows: SharedString,
    revision: Id,
    caption: SharedString,
    caption_revision: Id,
    root: SharedString,
    lifecycle: Option<Id>,
    credential: Option<Id>,
    navigation: Id,
    settings: Id,
    pane: DotPane,
    inspector: bool,
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct ChooserActionPin {
    account: Account,
    lifecycle: Option<Id>,
    credential: Option<Id>,
    navigation: Id,
    settings: Id,
    pane: DotPane,
    inspector: bool,
    rows_revision: Id,
    append: Option<AppendPin>,
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct DropPin {
    route: conclave::local_drafts::RoutePin,
    append: Option<AppendPin>,
}
fn append_selection(
    pin: &AppendPin,
    paths: Vec<std::path::PathBuf>,
) -> conclave::Result<(PickedDotFiles, String)> {
    if paths.is_empty()
        || paths.len() > conclave::dot_upload::MAX_FILES.saturating_sub(pin.picked.paths.len())
        || paths.iter().any(|p| p.as_os_str().len() > 4096)
    {
        return Err(Error::Limit);
    }
    let PickedDotSelection::Generic(mut added, new_rows) =
        PickedDotFiles::classify(pin.picked.target.clone(), paths)?
    else {
        return Err(Error::Invalid(
            "add generic files only; images and mixed batches need a separate selection",
        ));
    };
    let mut combined = pin.picked.clone();
    let mut unique = combined.paths.iter().cloned().collect::<BTreeSet<_>>();
    if !added.paths.iter().all(|p| unique.insert(p.clone())) {
        return Err(Error::Conflict);
    }
    combined.paths.append(&mut added.paths);
    let rows = format!(
        "{}{}{}",
        pin.rows,
        if pin.rows.ends_with('\n') { "" } else { "\n" },
        new_rows
    );
    let parsed = chips(&rows)?;
    if !matching_picker(&combined, &combined.target, &parsed) {
        return Err(Error::Conflict);
    }
    Ok((combined, rows))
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
    fn attachment_metadata_scope(&self, id: Id) -> Option<MetadataDisclosureScope> {
        let account = self.composer_attachment_route(id)?.clone();
        if self.dot_pane != DotPane::Media
            || !self.inspector
            || self.workbench_section_closed
                == Some((self.selection, self.dot_pane, self.workbench_page))
        {
            return None;
        }
        Some(MetadataDisclosureScope {
            account,
            lifecycle: self.data.account_lifecycle_revision(id).ok()?,
            navigation: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
            native: self.picked_dot_files.as_ref().is_some_and(|p| !p.image),
        })
    }
    fn attachment_metadata_forced_open(&self, id: Id, cx: &App) -> bool {
        let raw = self.dot_files_input.read(cx).value();
        if let Some(picker) = self.picked_dot_files.as_ref().filter(|p| !p.image) {
            // A malformed or invalidated native grant stays visible and
            // native; never reinterpret its rows as a manual-root request.
            !self.data.account(id).is_ok_and(|account| {
                chips(&raw).is_ok_and(|rows| matching_picker(picker, account, &rows))
            })
        } else {
            // A manual draft (even malformed/whitespace-only) is not hidden.
            !raw.is_empty()
        }
    }
    pub(super) fn attachment_metadata_controls(
        &self,
        id: Id,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let scope = self.attachment_metadata_scope(id);
        let native = self.picked_dot_files.as_ref().is_some_and(|p| !p.image);
        let forced = self.attachment_metadata_forced_open(id, cx);
        let open = forced
            || scope
                .as_ref()
                .is_some_and(|pin| self.attachment_metadata_open.as_ref() == Some(pin));
        let label = if native {
            "Edit upload metadata"
        } else {
            "Advanced local input"
        };
        let trigger =
            Self::inspector_section_trigger("dot-file-metadata-toggle", label.into(), open, false)
                .disabled(scope.is_none() || forced)
                .tooltip(if forced {
                    "Current input remains visible until corrected or discarded."
                } else if native {
                    "Show or hide upload name and MIME; chosen paths stay fixed."
                } else {
                    "Show or hide the existing approved-folder local input."
                })
                .on_click(cx.listener(move |this, _, w, cx| {
                    let Some(pin) = scope.as_ref() else { return };
                    if w.has_active_dialog(cx)
                        || w.has_active_sheet(cx)
                        || w.has_active_prompt()
                        || this.attachment_metadata_scope(id).as_ref() != Some(pin)
                        || this.attachment_metadata_forced_open(id, cx)
                        || (this.attachment_metadata_open.as_ref() == Some(pin)) != open
                    {
                        return;
                    }
                    this.attachment_metadata_open = if open { None } else { Some(pin.clone()) };
                    cx.notify();
                }));
        Collapsible::new()
            .w_full()
            .open(open)
            .child(trigger)
            .content(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(if native {
                                "Chosen paths are fixed. Edit upload name or MIME only."
                            } else {
                                "Approved folder and rows: absolute path | upload name | MIME."
                            }),
                    )
                    .when(!native, |body| {
                        body.child(div().id("dot-file-metadata-root").test_support().child(
                            Input::new(&self.workspace_root).aria_label("Approved local folder"),
                        ))
                    })
                    .child(
                        div().id("dot-file-metadata-rows").test_support().child(
                            Textarea::new(&self.dot_files_input)
                                .h(px(105.))
                                .aria_label("Upload metadata rows"),
                        ),
                    ),
            )
    }
    pub(super) fn attachment_rows_changed(&mut self, force: bool, cx: &App) {
        // Actual edit events (not programmatic picker installation) keep a
        // visible metadata editor open through correction. In particular a
        // forced-open malformed row must not disappear as it becomes valid.
        if force
            && let Selection::Account(id) = self.selection
            && let Some(scope) = self.attachment_metadata_scope(id)
        {
            self.attachment_metadata_open = Some(scope);
        }
        let rows = self.dot_files_input.read(cx).value();
        if force || rows != self.dot_files_observed_rows {
            self.dot_files_observed_rows = rows;
            self.dot_files_selection_revision = Id::new_v4();
        }
    }
    pub(super) fn attachment_append_pin(&self, id: Id, cx: &App) -> Option<AppendPin> {
        let account = self.composer_attachment_route(id)?;
        if self.dot_picker_request.is_some()
            || self.dot_files.is_some()
            || self.dot_image.is_some()
            || self.signed_files_dialog.is_some()
            || self.mixed_attachment_active()
            || self.reply_files_local_active()
            || self.reply_intent_pending()
            || self.native.has_draft(cx)
            || self.prompt_fill.is_some()
            || self.restored_draft_stale()
            || self.dot_pane == DotPane::Native
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || self.rename_dialog.is_some()
            || self.memory_migration_dialog.is_some()
            || self.direct_dot_send_blocked(id)
        {
            return None;
        }
        let picked = self.picked_dot_files.as_ref()?;
        if picked.image || picked.paths.len() >= conclave::dot_upload::MAX_FILES {
            return None;
        }
        let rows = self.dot_files_input.read(cx).value();
        if !matching_picker(picked, account, &chips(&rows).ok()?) {
            return None;
        }
        Some(AppendPin {
            picked: picked.clone(),
            rows,
            revision: self.dot_files_selection_revision,
            caption: self.composer.read(cx).value(),
            caption_revision: self.dot_starter_draft_revision,
            root: self.workspace_root.read(cx).value(),
            lifecycle: self.data.account_lifecycle_revision(id).ok()?,
            credential: self.credentials.generation(id),
            navigation: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
            pane: self.dot_pane,
            inspector: self.inspector,
        })
    }
    pub(super) fn attachment_choose_reason(&self, id: Id, cx: &App) -> Option<&'static str> {
        if self.composer_attachment_route(id).is_none()
            || self.proxy_locked(id)
            || self.reply_intent_pending()
            || self.reply_files_local_active()
        {
            return Some("Attachment selection unavailable for this route or active work.");
        }
        if self.dot_picker_request.is_some() {
            return Some("Finish the system chooser or ignore its result in Conclave.");
        }
        if self.room_file_save_active() {
            return Some("Finish the current room-file save first.");
        }
        if self.account_file_save_active() {
            return Some("Finish the current account-file save first.");
        }
        if self.history_media_save_active() {
            return Some("Finish the current history attachment save first.");
        }
        if (self.generic_files_pending(cx) || self.dot_image.is_some())
            && self.attachment_append_pin(id, cx).is_none()
        {
            return Some(if self.dot_files.is_some() {
                "Files already reviewed. Discard the selection to choose a new batch."
            } else if self
                .picked_dot_files
                .as_ref()
                .is_some_and(|p| !p.image && p.paths.len() >= conclave::dot_upload::MAX_FILES)
            {
                "Maximum 8 files selected. Remove a file before adding more."
            } else {
                "Only an unreviewed native generic selection can be extended. Discard the existing selection to choose a new batch."
            });
        }
        None
    }
    pub(super) fn attachment_chooser_action_pin(
        &self,
        id: Id,
        cx: &App,
    ) -> Option<ChooserActionPin> {
        if self.attachment_choose_reason(id, cx).is_some() {
            return None;
        }
        let account = self.composer_attachment_route(id)?.clone();
        Some(ChooserActionPin {
            account,
            lifecycle: self.data.account_lifecycle_revision(id).ok()?,
            credential: self.credentials.generation(id),
            navigation: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
            pane: self.dot_pane,
            inspector: self.inspector,
            rows_revision: self.dot_files_selection_revision,
            append: self.attachment_append_pin(id, cx),
        })
    }
    pub(super) fn choose_attachment_action(
        &mut self,
        id: Id,
        pin: &ChooserActionPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.attachment_chooser_action_pin(id, cx).as_ref() == Some(pin) {
            self.choose_dot_files(id, w, cx);
        }
    }
    pub(super) fn append_attachment_paths(
        &mut self,
        id: Id,
        pin: &AppendPin,
        paths: Vec<std::path::PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> String {
        if self.attachment_append_pin(id, cx).as_ref() != Some(pin) {
            return "Add files discarded because the target or selection changed. Existing selection unchanged.".into();
        }
        match append_selection(pin, paths) {
            Ok((picked, rows)) => {
                self.dot_files_selection_revision = Id::new_v4();
                self.dot_files_input
                    .update(cx, |i, cx| i.set_value(rows.clone(), w, cx));
                if self.dot_files_input.read(cx).value().as_ref() != rows {
                    self.dot_files_input
                        .update(cx, |i, cx| i.set_value(pin.rows.clone(), w, cx));
                    return "No files added: exact row text could not be retained. Existing path grant unchanged; nothing read or uploaded.".into();
                }
                self.picked_dot_files = Some(picked);
                "Files added to the existing selection. Review all files before sending; nothing read or uploaded.".into()
            }
            Err(e) => format!("No files added: {e}. Existing selection unchanged."),
        }
    }
    pub(super) fn cancel_attachment_chooser(&mut self, expected: Id, cx: &mut Context<Self>) {
        if self.dot_picker_request == Some(expected) {
            self.dot_picker_request = None;
            self.status = "Conclave will ignore this chooser result. Existing selection unchanged; use the system dialog's Cancel to close it if still open. Nothing uploaded.".into();
            cx.notify();
        }
    }
    /// An exact direct Dot route accepts an initial selection or an append
    /// to its unreviewed native generic grant. A file-manager drop grants
    /// only the listed paths, never their parent directory.
    pub(super) fn composer_drop_pin(&self, id: Id, cx: &App) -> Option<DropPin> {
        self.composer_attachment_route(id)?;
        let append = self.attachment_append_pin(id, cx);
        if self.proxy_locked(id)
            || self.account_file_save_active()
            || self.reply_intent_pending()
            || ((self.generic_files_pending(cx) || self.dot_image.is_some()) && append.is_none())
            || self.restored_draft_stale()
            || self.rename_dialog.is_some()
            || self.command_palette.is_some()
            || self.memory_migration_dialog.is_some()
            || self.saved_document.is_some()
        {
            return None;
        }
        Some(DropPin {
            route: self.current_draft_pin().ok()?,
            append,
        })
    }

    pub(super) fn drop_composer_paths(
        &mut self,
        id: Id,
        expected: &DropPin,
        paths: &ExternalPaths,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.composer_drop_pin(id, cx).as_ref() != Some(expected) {
            return;
        }
        use gpui_kit::component::WindowExt as _;
        if w.has_active_dialog(cx) || w.has_active_sheet(cx) {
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
        if let Some(pin) = expected.append.as_ref() {
            self.status = self.append_attachment_paths(id, pin, paths.paths().to_vec(), w, cx);
            cx.notify();
            return;
        }
        let Some(account) = self.composer_attachment_route(id).cloned() else {
            return;
        };
        self.status = match PickedDotFiles::classify(account, paths.paths().to_vec()) {
            Ok(PickedDotSelection::Generic(picked, rows)) => {
                self.dot_files_selection_revision = Id::new_v4();
                self.picked_dot_files = Some(picked);
                self.dot_files_input
                    .update(cx, |input, cx| input.set_value(rows, w, cx));
                "Files dropped. Review selected files before sending; nothing read or uploaded."
                    .into()
            }
            Ok(PickedDotSelection::Image(picked)) => {
                self.dot_image_source_revision = Id::new_v4();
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
        revision: Id,
        chip: &FileChip,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.proxy_locked(id)
            || self.dot_picker_request.is_some()
            || self.dot_image.is_some()
            || self.picked_image().is_some()
            || self.dot_files_selection_revision != revision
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
        self.dot_files_selection_revision = Id::new_v4();
        self.dot_files = None; // no partial reuse of reviewed bytes/digest
        if rows.is_empty() {
            self.picked_dot_files = None;
            self.attachment_metadata_open = None;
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
        self.dot_image_source_revision = Id::new_v4();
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
        let picker_token = self.dot_picker_request;
        let path_picker_pending = picker_token.is_some();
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
        let file_rows = if image_mode || (path_picker_pending && self.picked_dot_files.is_none()) {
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
            if self.picked_dot_files.is_some() {
                "Choosing more attachments…".into()
            } else {
                "Choosing attachments…".into()
            }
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
                p.child(div().text_xs().text_color(muted).child(
                    "No bytes have been read. Finish the system chooser or ignore its result.",
                ))
            });
        if image_mode {
            if self.nonimage_generic_files_pending(cx) {
                panel=panel.child(div().text_xs().text_color(muted).child("Other file rows are also pending. Remove the image or discard those rows in Media."));
            }
            let revision = self.dot_image_source_revision;
            let reviewed_image = self.dot_image.as_ref().map(|draft| draft.image.clone());
            let label = if self.clipboard_image_present() {
                "Clipboard image".to_owned()
            } else {
                image_picker
                    .and_then(|p| p.paths.first())
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str())
                    .unwrap_or("image.png")
                    .to_owned()
            };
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
                                if this.image_discard_current(revision, reviewed_image.as_ref()) {
                                    this.remove_composer_image(id, w, cx)
                                }
                            })),
                    )
                    .test_support(),
            );
        } else if let Some(rows) = file_rows {
            // Compact wrap matches the composer attachment hierarchy.
            // Let two ordinary chip rows fit in the compact inspector layout;
            // keep higher counts bounded and scrollable so chat stays visible.
            panel = panel.child(
                div()
                    .id("composer-file-chips")
                    .min_w_0()
                    .max_h(px(144.))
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
                            let revision = self.dot_files_selection_revision;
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
                                        .disabled(!idle || path_picker_pending)
                                        .on_click(cx.listener(move |this, _, w, cx| {
                                            this.remove_composer_file(
                                                id, &expected, revision, &chip, w, cx,
                                            )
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
        let discard_revision = self.dot_files_selection_revision;
        let discard_rows = selection.clone();
        panel
            .when(!image_mode, |p| {
                p.child(
                    Button::new("composer-attachments-discard")
                        .small()
                        .ghost()
                        .label(if path_picker_pending {
                            "Ignore result"
                        } else {
                            "Discard all"
                        })
                        .tooltip(if path_picker_pending {
                            "Ignore the response in Conclave; the system chooser may remain open."
                        } else {
                            "Discard all selected attachments"
                        })
                        .disabled(!idle)
                        .on_click(cx.listener(move |this, _, w, cx| {
                            if this.composer_attachment_route(id).is_some()
                                && !this.proxy_locked(id)
                            {
                                if let Some(token) = picker_token {
                                    this.cancel_attachment_chooser(token, cx);
                                } else if this.dot_picker_request.is_none()
                                    && this.dot_files_selection_revision == discard_revision
                                    && this.dot_files_input.read(cx).value().as_ref()
                                        == discard_rows
                                {
                                    this.discard_dot_files(w, cx);
                                }
                            }
                        })),
                )
            })
            .test_support()
    }
}

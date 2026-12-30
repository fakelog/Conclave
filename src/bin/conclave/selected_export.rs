//! BotArk's message Share entry, with explicit local-only selected/range
//! review. No automatic preceding prompt, no remote sharing or HTML engine.
use super::{
    direct_copy::{self, DirectCopyPin},
    direct_reader::ReaderExportOrigin,
    *,
};
use conclave::direct_export::{
    self, DestinationReview, Format, SelectedExportReview, Selection as ExportSelection,
};
use gpui_kit::component::{
    ActiveTheme as _, IndexPath, WindowExt as _,
    dialog::DialogId,
    form::{Field, Form},
    select::{SearchableVec, Select, SelectItem, SelectState},
    tab::{Tab, TabBar},
};
use std::{cell::Cell, path::PathBuf, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Single,
    Range,
    ReferencedPair,
}
#[derive(Clone, PartialEq, Eq)]
struct FilterPin {
    matches_only: bool,
    query: String,
}
#[derive(Clone)]
struct BoundaryChoice {
    id: Id,
    label: SharedString,
}
impl SelectItem for BoundaryChoice {
    type Value = Id;
    fn value(&self) -> &Id {
        &self.id
    }
    fn title(&self) -> SharedString {
        self.label.clone()
    }
}
type BoundaryState = SelectState<SearchableVec<BoundaryChoice>>;

#[derive(Clone, PartialEq, Eq)]
struct DestinationChooser {
    handle: DialogId,
    generation: Id,
    format: Format,
    approval: String,
    path: String,
}

pub(super) struct SelectedExportDialog {
    handle: DialogId,
    generation: Id,
    pin: DirectCopyPin,
    filter: Option<FilterPin>,
    mode: Mode,
    format: Format,
    // Independent of the range endpoints: changing a range never silently
    // changes the single message that will be reviewed.
    single: Entity<BoundaryState>,
    single_choice: Option<Id>,
    first: Entity<BoundaryState>,
    last: Entity<BoundaryState>,
    boundaries: (Option<Id>, Option<Id>),
    // Captured only from the verified direct edge of the pinned origin.
    // Never inferred from the adjacent row or from a changed Single picker.
    referenced_user: Option<Id>,
    revisions: BTreeMap<Id, [u8; 32]>,
    path: Entity<InputState>,
    path_value: String,
    preview: Entity<TextareaState>,
    source: Option<SelectedExportReview>,
    copy_requested: bool,
    destination: Option<DestinationReview>,
    chooser: Option<DestinationChooser>,
    chooser_status: Option<&'static str>,
    error: Option<String>,
}
impl SelectedExportDialog {
    fn range_allowed(&self) -> bool {
        !self.filter.as_ref().is_some_and(|f| f.matches_only)
    }
    fn pair_choice(&self) -> Option<Id> {
        if !self.range_allowed() || self.single_choice != Some(self.pin.message_id()) {
            return None;
        }
        self.referenced_user
            .filter(|id| *id != self.pin.message_id())
    }
    fn chosen(&self) -> Option<ExportSelection> {
        match self.mode {
            Mode::Single => {
                let id = self.single_choice?;
                if !self.range_allowed() && id != self.pin.message_id() {
                    return None;
                }
                Some(ExportSelection::Messages { ids: vec![id] })
            }
            Mode::Range if self.range_allowed() => Some(ExportSelection::Range {
                first: self.boundaries.0?,
                last: self.boundaries.1?,
            }),
            Mode::Range => None,
            Mode::ReferencedPair => Some(ExportSelection::Messages {
                ids: vec![self.pair_choice()?, self.pin.message_id()],
            }),
        }
    }
    fn controls_match(&self, cx: &App) -> bool {
        self.single_choice == self.single.read(cx).selected_value().copied()
            && self.boundaries
                == (
                    self.first.read(cx).selected_value().copied(),
                    self.last.read(cx).selected_value().copied(),
                )
            && self.path.read(cx).value().as_ref() == self.path_value
    }
    fn source_matches_controls(&self, cx: &App) -> bool {
        self.controls_match(cx)
            && self.source.as_ref().is_some_and(|source| {
                self.chosen().as_ref() == Some(source.summary().selection())
                    && self.format == source.summary().format()
                    && self.preview.read(cx).value().as_ref() == source.body()
            })
    }
    fn destination_matches_controls(&self, cx: &App) -> bool {
        self.source_matches_controls(cx)
            && self
                .destination
                .as_ref()
                .zip(self.source.as_ref())
                .is_some_and(|(d, s)| {
                    d.summary().source() == s.summary()
                        && d.summary().destination().to_str() == Some(self.path_value.as_str())
                })
    }
    fn clear_source(&mut self, w: &mut Window, cx: &mut Context<View>) {
        self.source = None;
        self.copy_requested = false;
        self.destination = None;
        self.chooser = None;
        self.chooser_status = None;
        self.error = None;
        self.generation = Id::new_v4();
        self.preview
            .update(cx, |input, cx| input.set_value("", w, cx));
    }
}
fn boundary_label(row: &Message, account: &Account, ordinal: usize) -> SharedString {
    let author = if row.role == Role::User {
        "You"
    } else {
        account.name.as_str()
    };
    let date = conclave::direct_chronology::row(None, row)
        .divider
        .map(|d| d.text())
        .unwrap_or_else(|| "Date unavailable".into());
    let excerpt = row
        .text
        .trim()
        .chars()
        .take(65)
        .map(|c| {
            if c.is_whitespace() {
                ' '
            } else if c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
            {
                '�'
            } else {
                c
            }
        })
        .collect::<String>();
    let excerpt = if excerpt.is_empty() {
        "Attachment metadata only"
    } else {
        excerpt.as_str()
    };
    format!("{}. {} · {} · {}", ordinal, author, date, excerpt).into()
}
impl View {
    fn selected_export_filter(&self, cx: &App) -> Option<FilterPin> {
        self.direct_search.as_ref().map(|s| FilterPin {
            matches_only: s.filter,
            query: self.direct_search_query.read(cx).value().to_string(),
        })
    }
    // The caller has already checked the pinned origin's exact visible row.
    // Other candidates must still match the revisions from dialog opening.
    fn selected_export_candidate_current(&self, d: &SelectedExportDialog, id: Id) -> bool {
        if id == d.pin.message_id() {
            return true;
        }
        let mut rows = self
            .data
            .messages(d.pin.account_id())
            .iter()
            .filter(|m| m.id == id);
        let Some(row) = rows.next() else {
            return false;
        };
        rows.next().is_none()
            && direct_copy::revision(row).as_ref() == d.revisions.get(&id)
            && !conclave::export::is_remote_deleted(
                &self.data,
                conclave::export_html::TranscriptTarget::DirectAccount(d.pin.account_id()),
                row,
            )
    }

    fn selected_export_pair_current(&self, d: &SelectedExportDialog) -> bool {
        // Even unchanged selected row bytes cannot authorize this scope if
        // a new third row makes the verified direct relation ambiguous.
        d.pair_choice().is_some_and(|user| {
            self.selected_export_candidate_current(d, user)
                && conclave::dot_reply::direct_user_reference(
                    &self.data,
                    d.pin.account_id(),
                    d.pin.message_id(),
                ) == Some(user)
        })
    }

    fn selected_export_scope_ok(&self, d: &SelectedExportDialog, cx: &App) -> bool {
        if self.resolve_current_direct_row(&d.pin, cx).is_none()
            || self.selected_export_filter(cx) != d.filter
        {
            return false;
        }
        if d.mode == Mode::ReferencedPair {
            if !self.selected_export_pair_current(d) {
                return false;
            }
        } else {
            // Both single picker and range boundary labels were prepared
            // from exact current local rows, even before review.
            let candidates = match d.chosen() {
                Some(ExportSelection::Messages { ids }) if ids.len() == 1 => [Some(ids[0]), None],
                Some(ExportSelection::Range { first, last }) => [Some(first), Some(last)],
                _ => return false,
            };
            if !candidates
                .into_iter()
                .flatten()
                .all(|id| self.selected_export_candidate_current(d, id))
            {
                return false;
            }
        }
        d.source
            .as_ref()
            .is_none_or(|source| source.matches_current(&self.data))
    }
    fn selected_export_action_ok(&self, handle: DialogId, generation: Id, cx: &App) -> bool {
        self.selected_export_dialog.as_ref().is_some_and(|d| {
            d.handle == handle
                && d.generation == generation
                && d.controls_match(cx)
                && self.selected_export_scope_ok(d, cx)
        })
    }
    pub(super) fn close_selected_export(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = self.selected_export_dialog.take() {
            w.close_dialog_by_id(d.handle, cx);
            cx.notify();
        }
    }
    pub(super) fn invalidate_selected_export(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let stale = self
            .selected_export_dialog
            .as_ref()
            .is_some_and(|d| !self.selected_export_scope_ok(d, cx));
        if stale && let Some(d) = self.selected_export_dialog.take() {
            let handle = d.handle;
            self.status =
                "Selected export changed; review the message again. Nothing saved.".into();
            w.defer(cx, move |w, cx| w.close_dialog_by_id(handle, cx));
        }
    }
    pub(super) fn open_selected_export(
        &mut self,
        pin: &DirectCopyPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_selected_export_inner(pin, None, w, cx);
    }
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    pub(super) fn reader_export_fresh_fixture(
        &self,
        handle: DialogId,
        pin: &DirectCopyPin,
        cx: &App,
    ) -> bool {
        self.selected_export_dialog.as_ref().is_some_and(|d| {
            d.handle == handle
                && d.pin == *pin
                && d.mode == Mode::Single
                && d.format == Format::Html
                && d.chosen()
                    == Some(ExportSelection::Messages {
                        ids: vec![pin.message_id()],
                    })
                && d.controls_match(cx)
                && d.source.is_none()
                && d.destination.is_none()
                && d.chooser.is_none()
                && !d.copy_requested
                && d.preview.read(cx).value().is_empty()
                && d.path_value.is_empty()
        })
    }
    pub(super) fn selected_export_matches_reader(
        &self,
        handle: DialogId,
        pin: &DirectCopyPin,
    ) -> bool {
        self.selected_export_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle && d.pin == *pin)
    }
    pub(super) fn open_selected_export_from_reader(
        &mut self,
        pin: &DirectCopyPin,
        origin: ReaderExportOrigin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<DialogId> {
        self.open_selected_export_inner(pin, Some(origin), w, cx)
    }
    fn open_selected_export_inner(
        &mut self,
        pin: &DirectCopyPin,
        reader_origin: Option<ReaderExportOrigin>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<DialogId> {
        if self.selected_export_dialog.is_some()
            || self.mixed_attachment_active()
            || w.has_active_sheet(cx)
            || self.resolve_current_direct_row(pin, cx).is_none()
            || match reader_origin {
                Some(origin) => !self.reader_export_source_current(origin, pin, w, cx),
                None => w.has_active_dialog(cx),
            }
        {
            return None;
        }
        let filter = self.selected_export_filter(cx);
        let range_allowed = !filter.as_ref().is_some_and(|f| f.matches_only);
        let id = pin.account_id();
        let origin = pin.message_id();
        let Ok(account) = self.data.account(id) else {
            return None;
        };
        let Ok(eligible) = direct_export::eligible_rows(&self.data, id) else {
            return None;
        };
        let ordinal: BTreeMap<_, _> = self
            .data
            .messages(id)
            .iter()
            .enumerate()
            .map(|(i, m)| (m.id, i + 1))
            .collect();
        let mut choices = Vec::new();
        let mut revisions = BTreeMap::new();
        for row in eligible
            .into_iter()
            .filter(|m| range_allowed || m.id == origin)
        {
            let Some(revision) = direct_copy::revision(row) else {
                return None;
            };
            let Some(ordinal) = ordinal.get(&row.id) else {
                return None;
            };
            revisions.insert(row.id, revision);
            choices.push(BoundaryChoice {
                id: row.id,
                label: boundary_label(row, account, *ordinal),
            });
        }
        let referenced_user = if range_allowed {
            conclave::dot_reply::direct_user_reference(&self.data, id, origin)
                .filter(|user| *user != origin && revisions.contains_key(user))
        } else {
            None
        };
        let Some(initial) = choices.iter().position(|row| row.id == origin) else {
            self.status = "This message is not eligible for selected export.".into();
            cx.notify();
            return None;
        };
        // Eligibility, exact revisions, and all choices are complete. A
        // failed preflight leaves the reader and its exact expanded modal
        // untouched. Only now may the caller retire that owned modal.
        if let Some(origin) = reader_origin
            && !self.retire_reader_for_export(origin, pin, w, cx)
        {
            return None;
        }
        let single = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(choices.clone()),
                Some(IndexPath::new(initial)),
                w,
                cx,
            )
            .searchable(true)
        });
        let first = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(choices.clone()),
                Some(IndexPath::new(initial)),
                w,
                cx,
            )
            .searchable(true)
        });
        let last = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(choices),
                Some(IndexPath::new(initial)),
                w,
                cx,
            )
            .searchable(true)
        });
        let path = cx.new(|cx| InputState::new(w, cx).placeholder("New absolute output path"));
        let preview = cx.new(|cx| TextareaState::new(w, cx));
        cx.observe_in(&single, w, |v, observed, w, cx| {
            v.selected_export_bounds_changed(observed.entity_id(), w, cx)
        })
        .detach();
        cx.observe_in(&first, w, |v, observed, w, cx| {
            v.selected_export_bounds_changed(observed.entity_id(), w, cx)
        })
        .detach();
        cx.observe_in(&last, w, |v, observed, w, cx| {
            v.selected_export_bounds_changed(observed.entity_id(), w, cx)
        })
        .detach();
        cx.observe(&path, |v, observed, cx| {
            let Some(d) = v
                .selected_export_dialog
                .as_mut()
                .filter(|d| d.path.entity_id() == observed.entity_id())
            else {
                return;
            };
            let value = d.path.read(cx).value().to_string();
            if d.path_value != value {
                d.path_value = value;
                d.destination = None;
                d.chooser = None;
                d.chooser_status = None;
                d.copy_requested = false;
                d.error = None;
                d.generation = Id::new_v4();
                cx.notify();
            }
        })
        .detach();
        let weak = cx.weak_entity();
        let cell = Rc::new(Cell::new(None));
        let close_id = cell.clone();
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let Some(handle) = close_id.get() else {
                return dialog;
            };
            let body = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    v.selected_export_body(handle, cx).into_any_element()
                })
            });
            let footer = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    v.selected_export_footer(handle, cx).into_any_element()
                })
            });
            let on_close = weak.clone();
            dialog
                .title("Share conversation locally")
                .width(window.rem_size() * 38.)
                .overlay_closable(false)
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .footer(footer.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _, app| {
                    let _ = on_close.update(app, |v, cx| {
                        if v.selected_export_dialog
                            .as_ref()
                            .is_some_and(|d| d.handle == handle)
                        {
                            v.selected_export_dialog = None;
                            cx.notify();
                        }
                    });
                })
        });
        cell.set(Some(handle));
        self.selected_export_dialog = Some(SelectedExportDialog {
            handle,
            generation: Id::new_v4(),
            pin: pin.clone(),
            filter,
            mode: Mode::Single,
            format: Format::Html,
            single,
            single_choice: Some(origin),
            first,
            last,
            boundaries: (Some(origin), Some(origin)),
            referenced_user,
            revisions,
            path,
            path_value: String::new(),
            preview,
            source: None,
            copy_requested: false,
            destination: None,
            chooser: None,
            chooser_status: None,
            error: None,
        });
        cx.notify();
        Some(handle)
    }
    fn selected_export_bounds_changed(
        &mut self,
        entity: EntityId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = self.selected_export_dialog.as_mut().filter(|d| {
            d.single.entity_id() == entity
                || d.first.entity_id() == entity
                || d.last.entity_id() == entity
        }) else {
            return;
        };
        let now = (
            d.first.read(cx).selected_value().copied(),
            d.last.read(cx).selected_value().copied(),
        );
        let single = d.single.read(cx).selected_value().copied();
        if now != d.boundaries || single != d.single_choice {
            d.boundaries = now;
            d.single_choice = single;
            d.clear_source(w, cx);
            cx.notify();
        }
    }
    fn selected_export_mode(
        &mut self,
        handle: DialogId,
        generation: Id,
        mode: Mode,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.selected_export_action_ok(handle, generation, cx) {
            return;
        }
        let d = self.selected_export_dialog.as_ref().unwrap();
        if mode == Mode::ReferencedPair {
            if d.pair_choice().is_none() {
                return;
            }
            if !self.selected_export_pair_current(d) {
                let d = self.selected_export_dialog.as_mut().unwrap();
                d.referenced_user = None;
                d.clear_source(w, cx);
                d.error = Some(
                    "Referenced message changed. Select the original message again to review."
                        .into(),
                );
                cx.notify();
                return;
            }
        }
        let d = self.selected_export_dialog.as_mut().unwrap();
        if d.mode != mode && (mode == Mode::Single || d.range_allowed()) {
            d.mode = mode;
            d.clear_source(w, cx);
            cx.notify();
        }
    }
    fn selected_export_format(
        &mut self,
        handle: DialogId,
        generation: Id,
        format: Format,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.selected_export_action_ok(handle, generation, cx) {
            return;
        }
        let d = self.selected_export_dialog.as_mut().unwrap();
        if d.format != format {
            d.format = format;
            d.clear_source(w, cx);
            cx.notify();
        }
    }
    fn review_selected_source(
        &mut self,
        handle: DialogId,
        generation: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.selected_export_action_ok(handle, generation, cx) {
            return;
        }
        let d = self.selected_export_dialog.as_ref().unwrap();
        let result = d
            .chosen()
            .ok_or(Error::Invalid(
                "choose the message or both range boundaries",
            ))
            .and_then(|selection| {
                SelectedExportReview::prepare(&self.data, d.pin.account_id(), selection, d.format)
            });
        let d = self.selected_export_dialog.as_mut().unwrap();
        d.clear_source(w, cx);
        match result {
            Ok(source) => {
                d.preview
                    .update(cx, |input, cx| input.set_value(source.body(), w, cx));
                if d.preview.read(cx).value().as_ref() == source.body() {
                    d.source = Some(source);
                } else {
                    d.preview.update(cx, |input, cx| input.set_value("", w, cx));
                    d.error = Some(
                        "The literal preview could not preserve the exact body. Nothing reviewed."
                            .into(),
                    );
                }
            }
            Err(error) => {
                d.error = Some(format!(
                    "{error}. A range cannot include an ineligible gap."
                ))
            }
        }
        cx.notify();
    }
    /// Copy only the exact literal Markdown body of the currently reviewed
    /// selection. The painted approval and dialog generation are both
    /// required; an old action cannot copy a newer review.
    fn copy_selected_markdown(
        &mut self,
        handle: DialogId,
        generation: Id,
        approval: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.selected_export_action_ok(handle, generation, cx) {
            return false;
        }
        let d = self.selected_export_dialog.as_ref().unwrap();
        if d.format != Format::Markdown || !d.source_matches_controls(cx) {
            return false;
        }
        let source = d.source.as_ref().unwrap();
        let Ok(body) = source.verify(&self.data, approval) else {
            return false;
        };
        // GPUI's clipboard API has no delivery receipt. Request a local
        // clipboard write only; do not send, save or read the clipboard.
        cx.write_to_clipboard(ClipboardItem::new_string(body.to_owned()));
        self.selected_export_dialog.as_mut().unwrap().copy_requested = true;
        cx.notify();
        true
    }

    fn choose_selected_destination(
        &mut self,
        handle: DialogId,
        generation: Id,
        approval: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.selected_export_action_ok(handle, generation, cx) {
            return;
        }
        let d = self.selected_export_dialog.as_mut().unwrap();
        if d.chooser.is_some() || !d.source_matches_controls(cx) {
            return;
        }
        let source = d.source.as_ref().unwrap();
        if source.summary().approval_sha256() != approval {
            return;
        }
        // A new chooser retires any previously painted destination commit.
        // The reviewed source (and independent Clipboard action) is retained.
        d.generation = Id::new_v4();
        d.destination = None;
        d.error = None;
        let Some(dirs) = directories::BaseDirs::new() else {
            d.chooser_status =
                Some("No local home directory for the system Save chooser. Nothing saved.");
            cx.notify();
            return;
        };
        let pin = DestinationChooser {
            handle,
            generation: d.generation,
            format: d.format,
            approval: approval.to_owned(),
            path: d.path_value.clone(),
        };
        d.chooser = Some(pin.clone());
        d.chooser_status = Some("Choose a new local file. Nothing saved.");
        let name = match pin.format {
            Format::Html => "conversation.html",
            Format::Markdown => "conversation.md",
            Format::Json => "conversation.json",
        };
        let response = cx.prompt_for_new_path(dirs.home_dir(), Some(name));
        cx.notify();
        cx.spawn_in(w, async move |weak, cx| {
            let result = match response.await {
                Ok(Ok(path)) => Ok(path),
                _ => Err(()),
            };
            let _ = weak.update_in(cx, |v, w, cx| {
                v.finish_selected_destination(&pin, result, w, cx);
            });
        })
        .detach();
    }

    fn finish_selected_destination(
        &mut self,
        pin: &DestinationChooser,
        result: std::result::Result<Option<PathBuf>, ()>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self
            .selected_export_dialog
            .as_ref()
            .is_some_and(|d| d.chooser.as_ref() == Some(pin))
        {
            return;
        }
        let current = self.selected_export_action_ok(pin.handle, pin.generation, cx)
            && self.selected_export_dialog.as_ref().is_some_and(|d| {
                d.format == pin.format
                    && d.path_value == pin.path
                    && d.source_matches_controls(cx)
                    && d.source
                        .as_ref()
                        .is_some_and(|s| s.summary().approval_sha256() == pin.approval)
            });
        let d = self.selected_export_dialog.as_mut().unwrap();
        d.chooser = None;
        d.generation = Id::new_v4();
        if !current {
            d.chooser_status = Some("Selection changed. Nothing saved.");
            cx.notify();
            return;
        }
        d.chooser_status = Some(match result {
            Ok(Some(path)) if path.is_absolute() => {
                if let Some(value) = path.to_str().filter(|s| !s.contains(['\r', '\n', '\0'])) {
                    d.path.update(cx, |input, cx| input.set_value(value, w, cx));
                    if d.path.read(cx).value().as_ref() == value {
                        d.path_value = value.to_owned();
                        "Destination selected. Review destination before saving."
                    } else {
                        d.path
                            .update(cx, |input, cx| input.set_value(&pin.path, w, cx));
                        "Choose a path that can be represented exactly. Nothing saved."
                    }
                } else {
                    "Choose a path that can be represented exactly. Nothing saved."
                }
            }
            Ok(Some(_)) => "Choose an absolute local path. Nothing saved.",
            Ok(None) => "Save chooser cancelled. Nothing saved.",
            Err(()) => {
                #[cfg(target_os = "linux")]
                {
                    "System Save chooser unavailable. Check XDG desktop portal FileChooser support. Nothing saved."
                }
                #[cfg(not(target_os = "linux"))]
                {
                    "System Save chooser unavailable. Nothing saved."
                }
            }
        });
        cx.notify();
    }

    fn review_selected_destination(
        &mut self,
        handle: DialogId,
        generation: Id,
        cx: &mut Context<Self>,
    ) {
        if !self.selected_export_action_ok(handle, generation, cx) {
            return;
        }
        let d = self.selected_export_dialog.as_ref().unwrap();
        if d.chooser.is_some() || !d.source_matches_controls(cx) {
            return;
        }
        let source = d.source.as_ref().unwrap();
        let result = DestinationReview::prepare(
            &self.data,
            source,
            source.summary().approval_sha256(),
            &PathBuf::from(&d.path_value),
        );
        let d = self.selected_export_dialog.as_mut().unwrap();
        d.generation = Id::new_v4();
        d.destination = None;
        d.copy_requested = false;
        d.error = None;
        match result {
            Ok(review) => d.destination = Some(review),
            Err(error) => d.error = Some(error.to_string()),
        }
        cx.notify();
    }
    fn save_selected_export(
        &mut self,
        handle: DialogId,
        generation: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.selected_export_action_ok(handle, generation, cx) {
            return;
        }
        let d = self.selected_export_dialog.as_mut().unwrap();
        if d.chooser.is_some() || !d.destination_matches_controls(cx) {
            return;
        }
        let Some(destination) = d.destination.take() else {
            return;
        };
        let approval = destination.summary().approval_sha256().to_owned();
        let result = destination.confirm(
            &self.data,
            d.source.as_ref().unwrap(),
            &PathBuf::from(&d.path_value),
            &approval,
        );
        match result {
            Ok(saved) => {
                self.status = format!(
                    "Saved {} selected messages locally to a new file.",
                    saved.source().message_count()
                );
                self.close_selected_export(w, cx);
            }
            Err(error) => {
                if let Some(d) = self.selected_export_dialog.as_mut() {
                    d.generation = Id::new_v4();
                    d.error = Some(format!("{error}. Review destination again before saving."));
                }
                cx.notify();
            }
        }
    }
    fn selected_export_body(&self, handle: DialogId, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = v_flex()
            .id("selected-export-dialog-body")
            .gap_3()
            .max_h(rems(33.))
            .overflow_y_scroll()
            .test_support();
        let Some(d) = self
            .selected_export_dialog
            .as_ref()
            .filter(|d| d.handle == handle && self.selected_export_scope_ok(d, cx))
        else {
            return panel.child("Selection changed. Close and select the message again.");
        };
        let generation = d.generation;
        let account = self.data.account(d.pin.account_id()).ok();
        let name = account.map_or("Dot", |a| a.name.as_str());
        let muted = cx.theme().muted_foreground;
        let scope_index = match d.mode {
            Mode::Single => 0,
            Mode::Range => 1,
            Mode::ReferencedPair => 2,
        };
        let (format_index, destination_label) = match d.format {
            Format::Html => (0, "Destination (new absolute .html path)"),
            Format::Markdown => (1, "Destination (new absolute .md path)"),
            Format::Json => (2, "Destination (new absolute .json path)"),
        };
        panel.child(h_flex().gap_2().items_center()
            .child(gpui_kit::component::avatar::Avatar::new().name(name.to_owned()).small())
            .child(v_flex().gap_1().min_w_0().child(div().font_weight(FontWeight::SEMIBOLD).child(name.to_owned()))
                .child(div().text_xs().text_color(muted).child("ChatGPT Dot · selected local messages"))))
            .child(div().text_xs().text_color(muted).child("Nothing is uploaded or shared remotely. Only the explicitly selected message, range, or verified referenced pair is exported. Use the chat header for an entire transcript."))
            .child(TabBar::new("selected-export-scope").segmented().small()
                .selected_index(scope_index)
                .child(Tab::new().aria_label("Single message").child(div().id("selected-export-single").child("Single message").test_support()))
                .child(Tab::new().aria_label("Message range").disabled(!d.range_allowed()).child(div().id("selected-export-range").child("Message range").test_support()))
                .when(d.range_allowed() && d.referenced_user.is_some(), |bar| bar.child(
                    Tab::new().aria_label("Include referenced message").disabled(d.pair_choice().is_none())
                        .child(div().id("selected-export-referenced-pair").child("Referenced pair").test_support())))
                .on_click(cx.listener(move|v,index:&usize,w,cx|match *index{
                    0=>v.selected_export_mode(handle,generation,Mode::Single,w,cx),
                    1=>v.selected_export_mode(handle,generation,Mode::Range,w,cx),
                    2=>v.selected_export_mode(handle,generation,Mode::ReferencedPair,w,cx),
                    _=>{}
                })))
            .when(!d.range_allowed(),|p|p.child(div().text_xs().text_color(muted).child("Matches only: this exact message is fixed. Close this review and show all messages to choose a different message or range.")))
            .when(d.mode==Mode::Single && d.range_allowed(),|p|p.child(Form::new()
                .child(Field::new().label("Message").required(true).child(Select::new(&d.single).id("selected-export-message").accessibility_label("Message").w_full()))))
            .when(d.mode==Mode::ReferencedPair, |p| p.child(
                div().id("selected-export-pair-summary").test_support().text_xs().text_color(muted)
                    .child("Only this original reply and its directly referenced earlier user message. No intervening messages. Review before including their contents.")))
            .when(d.mode==Mode::Range,|p|p.child(Form::new().columns(2)
                .child(Field::new().label("From message").required(true).child(Select::new(&d.first).id("selected-export-first").accessibility_label("From message").w_full()))
                .child(Field::new().label("Through message").required(true).child(Select::new(&d.last).id("selected-export-last").accessibility_label("Through message").w_full()))))
            .child(TabBar::new("selected-export-format").segmented().small()
                .selected_index(format_index)
                .child(Tab::new().aria_label("HTML").child(div().id("selected-export-html").child("HTML").test_support()))
                .child(Tab::new().aria_label("Markdown").child(div().id("selected-export-markdown").child("Markdown").test_support()))
                .child(Tab::new().aria_label("JSON").child(div().id("selected-export-json").child("JSON").test_support()))
                .on_click(cx.listener(move|v,index:&usize,w,cx|match *index{
                    0=>v.selected_export_format(handle,generation,Format::Html,w,cx),
                    1=>v.selected_export_format(handle,generation,Format::Markdown,w,cx),
                    2=>v.selected_export_format(handle,generation,Format::Json,w,cx),
                    _=>{}
                })))
            .when_some(d.source.as_ref().filter(|_|d.source_matches_controls(cx)),|p,source|{
                let summary=source.summary();
                p.child(v_flex().gap_1()
                    .child(h_flex().gap_2().flex_wrap().items_center()
                        .child(div().id("selected-export-source-summary").test_support().text_sm().child(format!("{} selected messages · {} bytes",summary.message_count(),summary.bytes())))
                        .when(summary.format()==Format::Markdown,|row|{
                            let approval=summary.approval_sha256().to_owned();
                            row.child(Button::new("selected-export-copy-markdown").small().label("Copy reviewed Markdown")
                                .on_click(cx.listener(move|v,_,_,cx|{
                                    v.copy_selected_markdown(handle,generation,&approval,cx);
                                })))
                        }))
                    .when(d.copy_requested,|p|p.child(div().id("selected-export-copy-status").test_support().text_xs().text_color(muted)
                        .child("Clipboard copy requested. Nothing saved or sent.".test_text("Clipboard copy requested. Nothing saved or sent."))))
                    .child(div().text_xs().text_color(muted).child(format!("Body SHA-256: {}",summary.body_sha256())))
                    .child(div().text_xs().text_color(muted).child(format!("Source approval SHA-256: {}",summary.approval_sha256())))
                    .child(div().id("selected-export-literal-preview").test_support()
                        .child(Textarea::new(&d.preview).readonly(true).h(rems(12.)).aria_label("Exact literal selected export body"))))
            })
            .child(Form::new().child(Field::new().label(destination_label).required(true)
                .child(h_flex().gap_2().items_center()
                    .child(div().id("selected-export-path").test_support().flex_1().min_w_0().child(Input::new(&d.path).aria_label("New absolute output path")))
                    .when_some(d.source.as_ref().filter(|_|d.source_matches_controls(cx)),|row,source|{
                        let approval=source.summary().approval_sha256().to_owned();
                        row.child(Button::new("selected-export-choose-destination").small().label("Choose destination…")
                            .disabled(d.chooser.is_some())
                            .on_click(cx.listener(move|v,_,w,cx|v.choose_selected_destination(handle,generation,&approval,w,cx))))
                    }))))
            .when_some(d.chooser_status,|p,status|p.child(div().id("selected-export-chooser-status").test_support().text_xs().text_color(muted).child(status.test_text(status))))
            .when_some(d.destination.as_ref().filter(|_|d.destination_matches_controls(cx)),|p,destination|{
                let summary=destination.summary();
                p.child(v_flex().id("selected-export-destination-summary").test_support().gap_1().text_xs().text_color(muted)
                    .child(format!("New local file: {}",summary.destination().display()))
                    .child(format!("Destination approval SHA-256: {}",summary.approval_sha256())))
            })
            .when_some(d.error.as_ref(),|p,error|p.child(div().id("selected-export-error").test_support().text_sm().text_color(cx.theme().danger).child(error.clone())))
    }
    fn selected_export_footer(&self, handle: DialogId, cx: &mut Context<Self>) -> impl IntoElement {
        let footer = h_flex().gap_2().flex_wrap();
        let Some(d) = self
            .selected_export_dialog
            .as_ref()
            .filter(|d| d.handle == handle)
        else {
            return footer;
        };
        let generation = d.generation;
        let available = self.selected_export_scope_ok(d, cx) && d.controls_match(cx);
        let source = available && d.source_matches_controls(cx);
        let destination = source && d.destination_matches_controls(cx);
        footer
            .child(
                Button::new("selected-export-cancel")
                    .label("Cancel")
                    .on_click(cx.listener(move |v, _, w, cx| {
                        if v.selected_export_dialog
                            .as_ref()
                            .is_some_and(|d| d.handle == handle)
                        {
                            v.close_selected_export(w, cx);
                        }
                    })),
            )
            .child(
                Button::new("selected-export-review-source")
                    .label("Review selection")
                    .disabled(!available || source)
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.review_selected_source(handle, generation, w, cx)
                    })),
            )
            .child(
                Button::new("selected-export-review-destination")
                    .label("Review destination")
                    .disabled(
                        d.chooser.is_some() || !source || destination || d.path_value.is_empty(),
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.review_selected_destination(handle, generation, cx)
                    })),
            )
            .child(
                Button::new("selected-export-save")
                    .primary()
                    .label("Save reviewed")
                    .disabled(d.chooser.is_some() || !destination)
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.save_selected_export(handle, generation, w, cx)
                    })),
            )
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod native_tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, fs, os::unix::fs::PermissionsExt, sync::Arc};

    #[::core::prelude::v1::test]
    fn native_selected_direct_export_single_range_and_stale_guards() {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise)
            .unwrap()
            .join()
            .unwrap();
    }
    #[::core::prelude::v1::test]
    fn native_selected_export_system_destination_exact_async_scope() {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                let dispatcher = gpui_kit::TestDispatcher::new(0);
                let mut cx = gpui_kit::TestAppContext::build(
                    dispatcher,
                    Some("selected-export-system-destination"),
                );
                exercise_system_destination(&mut cx);
                cx.run_until_parked();
                cx.quit();
                cx.run_until_parked();
            })
            .unwrap()
            .join()
            .unwrap();
    }

    fn reveal_destination_control(w: &mut Window, cx: &mut App, id: &'static str) {
        for _ in 0..20 {
            let target = w.find(id);
            let b = target.bounds();
            let pane = w.find("selected-export-dialog-body").bounds();
            if target.visible()
                && b.origin.y >= pane.origin.y
                && b.origin.y + b.size.height <= pane.origin.y + pane.size.height
            {
                return;
            }
            let dy = if b.origin.y < pane.origin.y {
                120.
            } else {
                -120.
            };
            w.scroll(
                "selected-export-dialog-body",
                ScrollDelta::Pixels(point(px(0.), px(dy))),
                cx,
            );
            w.render_frame(cx);
        }
        panic!("Cannot reveal selected export action {id}");
    }

    #[::core::prelude::v1::test]
    fn native_selected_export_explicit_single_picker_at_both_sizes() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            std::thread::Builder::new()
                .stack_size(64 * 1024 * 1024)
                .spawn(move || {
                    let dispatcher = gpui_kit::TestDispatcher::new(0);
                    let mut cx = gpui_kit::TestAppContext::build(
                        dispatcher,
                        Some("selected-export-explicit-single"),
                    );
                    exercise_single_picker(&mut cx, width, height);
                    cx.run_until_parked();
                    cx.quit();
                    cx.run_until_parked();
                })
                .unwrap()
                .join()
                .unwrap();
        }
    }
    fn exercise_single_picker(cx: &mut gpui_kit::TestAppContext, width: f32, height: f32) {
        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().join("workspace.json");
        let store = Store::new(workspace.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut account = Account::new(
            "Single picker fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some("single-picker-profile".into());
        account.remote_room = Some("single-picker-room".into());
        let account_id = account.id;
        data.add_account(account).unwrap();
        let human = "Exact older human text Ω";
        let anchor = "Exact selected anchor";
        let unrelated = "NEVER_INCLUDE_NEIGHBOR_PRIVATE_PROMPT";
        let mut ids = Vec::new();
        for (role, text) in [
            (Role::User, human),
            (Role::User, unrelated),
            (Role::Assistant, anchor),
        ] {
            let row = Message::new(role, text.into(), None, Delivery::Accepted).unwrap();
            ids.push(row.id);
            data.append(account_id, row).unwrap();
        }
        // Metadata-only user row is valid only with its typed local
        // approved file journal. Do not manufacture a blank legacy row.
        let account = data.account(account_id).unwrap();
        let journal = conclave::DotFileJournal::new(
            account,
            "",
            &[conclave::dot_upload::FileReceipt {
                name: "exact-single-file.txt".into(),
                mime_type: "text/plain".into(),
                bytes: 1,
                sha256: "a".repeat(64),
                sanitized_image: None,
            }],
        )
        .unwrap();
        let mut file = Message::new_dot_file(account, String::new(), journal).unwrap();
        file.delivery = Delivery::Accepted;
        file.remote_id = Some("single-file-row".into());
        ids.push(file.id);
        data.append(account_id, file).unwrap();
        store.save(&data).unwrap();
        let baseline = fs::read(&workspace).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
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
        let share = SharedString::from(format!("direct-share-message-{}", ids[2]));
        let open = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                w.click(share.clone(), app);
            })
            .unwrap();
            cx.run_until_parked();
        };
        let choose = |cx: &mut gpui_kit::TestAppContext, control: &'static str, index: usize| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                reveal_destination_control(w, app, control);
                w.click(control, app);
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                w.click(
                    SharedString::from(format!("list-item-{}", IndexPath::new(index))),
                    app,
                );
            })
            .unwrap();
            cx.run_until_parked();
        };
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click(SharedString::from(format!("account-{account_id}")), app);
        })
        .unwrap();
        open(cx);
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            assert!(w.find("selected-export-message").visible());
            let d = view.read(app).selected_export_dialog.as_ref().unwrap();
            assert_eq!(d.single_choice, Some(ids[2]));
            assert_eq!(
                d.chosen(),
                Some(ExportSelection::Messages { ids: vec![ids[2]] })
            );
            w.click("selected-export-range", app);
        })
        .unwrap();
        choose(cx, "selected-export-first", 1);
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            assert_eq!(
                view.read(app)
                    .selected_export_dialog
                    .as_ref()
                    .unwrap()
                    .boundaries
                    .0,
                Some(ids[1])
            );
            w.click("selected-export-single", app);
        })
        .unwrap();
        cx.run_until_parked();
        let (old_handle, old_generation) = cx.update(|app| {
            let d = view.read(app).selected_export_dialog.as_ref().unwrap();
            assert_eq!(d.single_choice, Some(ids[2]));
            (d.handle, d.generation)
        });
        choose(cx, "selected-export-message", 0);
        let (old_gen, old_approval, body) = cx
            .update_window(window, |_, w, app| {
                w.render_frame(app);
                view.update(app, |v, cx| {
                    v.review_selected_source(old_handle, old_generation, w, cx);
                    assert!(v.selected_export_dialog.as_ref().unwrap().source.is_none());
                });
                reveal_destination_control(w, app, "selected-export-markdown");
                w.click("selected-export-markdown", app);
                w.render_frame(app);
                w.click("selected-export-review-source", app);
                w.render_frame(app);
                let d = view.read(app).selected_export_dialog.as_ref().unwrap();
                let source = d.source.as_ref().unwrap();
                assert_eq!(source.summary().message_ids(), &[ids[0]]);
                assert!(source.body().contains(human));
                assert!(!source.body().contains(anchor) && !source.body().contains(unrelated));
                let body = source.body().to_owned();
                let approval = source.summary().approval_sha256().to_owned();
                let generation = d.generation;
                reveal_destination_control(w, app, "selected-export-copy-markdown");
                w.click("selected-export-copy-markdown", app);
                assert_eq!(
                    app.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                    Some(body.as_str())
                );
                (generation, approval, body)
            })
            .unwrap();
        choose(cx, "selected-export-message", 3);
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            app.write_to_clipboard(ClipboardItem::new_string("clipboard sentinel".into()));
            view.update(app, |v, cx| {
                assert!(!v.copy_selected_markdown(old_handle, old_gen, &old_approval, cx));
                assert!(v.selected_export_dialog.as_ref().unwrap().source.is_none());
            });
            assert_eq!(
                app.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                Some("clipboard sentinel")
            );
            // Existing Markdown is literal text only; JSON includes approved
            // file metadata, so review the file-only row in that format.
            reveal_destination_control(w, app, "selected-export-json");
            w.click("selected-export-json", app);
            w.render_frame(app);
            w.click("selected-export-review-source", app);
            w.render_frame(app);
            let d = view.read(app).selected_export_dialog.as_ref().unwrap();
            let source = d.source.as_ref().unwrap();
            assert_eq!(source.summary().message_ids(), &[ids[3]]);
            assert!(source.body().contains("exact-single-file.txt"));
            assert!(
                !source.body().contains(human)
                    && !source.body().contains(unrelated)
                    && source.body() != body
            );
            view.update(app, |v, cx| v.close_selected_export(w, cx));
        })
        .unwrap();
        cx.run_until_parked();
        // Change an unselected candidate after the menu captured its label;
        // the old label must not approve the new private content.
        open(cx);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                v.data.conversations.get_mut(&account_id).unwrap().messages[0]
                    .text
                    .push_str(" CHANGED AFTER PAINT");
                cx.notify();
            });
            w.render_frame(app);
        })
        .unwrap();
        choose(cx, "selected-export-message", 0);
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            assert!(view.read(app).selected_export_dialog.is_none());
            assert!(!w.has_active_dialog(app));
            view.update(app, |v, cx| {
                v.toggle_direct_search(account_id, w, cx);
                v.direct_search_query
                    .update(cx, |i, cx| i.set_value(anchor, w, cx));
                v.direct_search_changed(cx);
            });
            w.render_frame(app);
            w.click("direct-search-filter", app);
        })
        .unwrap();
        cx.run_until_parked();
        open(cx);
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            let d = view.read(app).selected_export_dialog.as_ref().unwrap();
            assert!(!d.range_allowed());
            assert_eq!(
                d.chosen(),
                Some(ExportSelection::Messages { ids: vec![ids[2]] })
            );
            assert!(w.try_find("selected-export-message").is_none());
            view.update(app, |v, cx| v.close_selected_export(w, cx));
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(fs::read(&workspace).unwrap(), baseline);
    }

    fn exercise_system_destination(cx: &mut gpui_kit::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().join("workspace.json");
        let store = Store::new(workspace.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut account = Account::new(
            "Chooser fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some("fixture-chooser-profile".into());
        account.remote_room = Some("fixture-chooser-room".into());
        let account_id = account.id;
        data.add_account(account).unwrap();
        let row = Message::new(
            Role::Assistant,
            "Exact local selected body Ω".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        let row_id = row.id;
        data.append(account_id, row).unwrap();
        store.save(&data).unwrap();
        let baseline = fs::read(&workspace).unwrap();
        let path = dir.path().join("selected-東京 Ω.html");
        let edited = dir.path().join("edited.html");
        let stale = dir.path().join("stale.html");
        let markdown = dir.path().join("selected-Ω.md");
        let existing = dir.path().join("existing.html");
        fs::write(&existing, "keep exact bytes").unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
        cx.update(gpui_kit::init);
        let opening = cx.update(move |cx| {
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
        let share = SharedString::from(format!("direct-share-message-{row_id}"));
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click(SharedString::from(format!("account-{account_id}")), cx);
            w.click(share.clone(), cx);
        })
        .unwrap();
        cx.run_until_parked();
        let review = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                w.click("selected-export-review-source", cx);
                assert!(
                    view.read(cx)
                        .selected_export_dialog
                        .as_ref()
                        .unwrap()
                        .source
                        .is_some()
                );
            })
            .unwrap();
            cx.run_until_parked();
        };
        let choose = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                reveal_destination_control(w, cx, "selected-export-choose-destination");
                assert!(w.find("selected-export-choose-destination").visible());
                w.click("selected-export-choose-destination", cx);
                assert!(
                    view.read(cx)
                        .selected_export_dialog
                        .as_ref()
                        .unwrap()
                        .chooser
                        .is_some()
                );
                assert_eq!(w.find("selected-export-save").disabled(), Some(true));
            })
            .unwrap();
            assert!(cx.did_prompt_for_new_path());
        };
        let answer = |cx: &mut gpui_kit::TestAppContext, path: Option<PathBuf>| {
            cx.simulate_new_path_selection(|_| path);
            cx.run_until_parked();
        };
        review(cx);
        // Cancel does not set a destination, create a file or discard source.
        choose(cx);
        answer(cx, None);
        cx.update(|app| {
            let d = view.read(app).selected_export_dialog.as_ref().unwrap();
            assert!(
                d.chooser.is_none()
                    && d.source.is_some()
                    && d.destination.is_none()
                    && d.path_value.is_empty()
            );
            assert_eq!(
                d.chooser_status,
                Some("Save chooser cancelled. Nothing saved.")
            );
        });
        // Simulate the platform's unavailable completion seam (test platform
        // can produce cancellation but not a platform error).
        choose(cx);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                let pending = v
                    .selected_export_dialog
                    .as_ref()
                    .unwrap()
                    .chooser
                    .clone()
                    .unwrap();
                v.finish_selected_destination(&pending, Err(()), w, cx);
                let d = v.selected_export_dialog.as_ref().unwrap();
                assert!(d.chooser.is_none() && d.path_value.is_empty());
                assert!(d.chooser_status.unwrap().contains("FileChooser support"));
            });
        })
        .unwrap();
        answer(cx, Some(stale.clone()));
        cx.update(|app| {
            assert!(
                view.read(app)
                    .selected_export_dialog
                    .as_ref()
                    .unwrap()
                    .path_value
                    .is_empty()
            )
        });
        // An edit retires this exact chooser; old result cannot replace it.
        choose(cx);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                let input = v.selected_export_dialog.as_ref().unwrap().path.clone();
                input.update(cx, |i, cx| i.set_value(edited.to_str().unwrap(), w, cx));
            });
        })
        .unwrap();
        cx.run_until_parked();
        answer(cx, Some(stale.clone()));
        cx.update(|app| {
            assert_eq!(
                view.read(app)
                    .selected_export_dialog
                    .as_ref()
                    .unwrap()
                    .path_value,
                edited.to_str().unwrap()
            )
        });
        // Format switch also invalidates source/chooser even if path same.
        choose(cx);
        cx.update_window(window, |_, w, app| {
            reveal_destination_control(w, app, "selected-export-markdown");
            w.click("selected-export-markdown", app);
        })
        .unwrap();
        cx.run_until_parked();
        answer(cx, Some(stale.clone()));
        cx.update(|app| {
            let d = view.read(app).selected_export_dialog.as_ref().unwrap();
            assert_eq!(d.format, Format::Markdown);
            assert_eq!(d.path_value, edited.to_str().unwrap());
            assert!(d.chooser.is_none() && d.source.is_none());
        });
        review(cx);
        choose(cx);
        answer(cx, Some(markdown.clone()));
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            let d = view.read(app).selected_export_dialog.as_ref().unwrap();
            assert_eq!(d.path_value, markdown.to_str().unwrap());
            assert!(d.destination.is_none());
            assert_eq!(w.find("selected-export-save").disabled(), Some(true));
            reveal_destination_control(w, app, "selected-export-copy-markdown");
            w.click("selected-export-copy-markdown", app);
            assert!(
                view.read(app)
                    .selected_export_dialog
                    .as_ref()
                    .unwrap()
                    .copy_requested
            );
        })
        .unwrap();
        assert!(!markdown.exists());
        // A close/reopen ABA must not let the old result touch the new dialog.
        choose(cx);
        cx.update_window(window, |_, w, app| {
            w.click("selected-export-cancel", app);
            w.render_frame(app);
            w.click(share.clone(), app);
        })
        .unwrap();
        cx.run_until_parked();
        review(cx);
        answer(cx, Some(stale.clone()));
        cx.update(|app| {
            let d = view.read(app).selected_export_dialog.as_ref().unwrap();
            assert_eq!(d.format, Format::Html);
            assert!(d.path_value.is_empty() && d.destination.is_none());
        });
        choose(cx);
        answer(cx, Some(existing.clone()));
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click("selected-export-review-destination", app);
            let d = view.read(app).selected_export_dialog.as_ref().unwrap();
            assert!(d.error.is_some() && d.destination.is_none());
            assert_eq!(w.find("selected-export-save").disabled(), Some(true));
        })
        .unwrap();
        assert_eq!(fs::read_to_string(&existing).unwrap(), "keep exact bytes");
        choose(cx);
        answer(cx, Some(path.clone()));
        let expected = cx
            .update_window(window, |_, w, app| {
                w.render_frame(app);
                let d = view.read(app).selected_export_dialog.as_ref().unwrap();
                assert_eq!(d.path_value, path.to_str().unwrap());
                assert!(d.chooser.is_none() && d.destination.is_none());
                assert_eq!(w.find("selected-export-save").disabled(), Some(true));
                let expected = d.source.as_ref().unwrap().body().to_owned();
                w.click("selected-export-review-destination", app);
                assert!(!path.exists());
                assert_eq!(
                    view.read(app)
                        .selected_export_dialog
                        .as_ref()
                        .unwrap()
                        .destination
                        .as_ref()
                        .unwrap()
                        .summary()
                        .destination(),
                    path.as_path()
                );
                w.click("selected-export-save", app);
                expected
            })
            .unwrap();
        cx.run_until_parked();
        assert_eq!(fs::read_to_string(&path).unwrap(), expected);
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(!edited.exists() && !stale.exists() && !markdown.exists());
        assert_eq!(fs::read(&workspace).unwrap(), baseline);
    }
    fn exercise() {
        let dir = tempfile::tempdir().unwrap();
        let state_path = dir.path().join("workspace.json");
        let store = Store::new(state_path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut account = Account::new(
            "Selected fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some("fixture-selected-profile".into());
        account.remote_room = Some("fixture-selected-room".into());
        let id = account.id;
        data.add_account(account).unwrap();
        let mut ids = Vec::new();
        for (role, text, delivery) in [
            (Role::User, "PRIVATE preceding prompt", Delivery::Accepted),
            (
                Role::Assistant,
                "Exact selected <script>Ω</script>\n**literal**",
                Delivery::Accepted,
            ),
            (Role::User, "Explicit range middle", Delivery::Accepted),
            (Role::Assistant, "Exact range end", Delivery::Accepted),
            (Role::Assistant, "Unresolved gap", Delivery::Unknown),
            (Role::Assistant, "Later unselected", Delivery::Accepted),
        ] {
            let row = Message::new(role, text.into(), None, delivery).unwrap();
            ids.push(row.id);
            data.append(id, row).unwrap();
        }
        store.save(&data).unwrap();
        let baseline = fs::read(&state_path).unwrap();
        let single = dir.path().join("single.html");
        let stale = dir.path().join("stale.html");
        let range = dir.path().join("range.md");
        let rejected = dir.path().join("rejected.md");
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
        let mut cx = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        cx.update(|cx| {
            gpui_kit::component::Theme::change(gpui_kit::component::ThemeMode::Light, None, cx)
        });
        let opening = cx.update(move |cx| {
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
        let share = SharedString::from(format!("direct-share-message-{}", ids[1]));
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click(SharedString::from(format!("account-{id}")), cx);
            let button = w.find(share.clone());
            assert!(button.visible());
            assert_eq!(button.label(), Some("Share selected message locally"));
            w.click(share.clone(), cx);
        })
        .unwrap();
        cx.run_until_parked();
        let expected_single = cx
            .update_window(window, |_, w, cx| {
                w.render_frame(cx);
                assert!(w.find("selected-export-dialog-body").visible());
                assert_eq!(w.find("selected-export-save").disabled(), Some(true));
                assert!(w.try_find("selected-export-copy-markdown").is_none());
                cx.write_to_clipboard(ClipboardItem::new_string("copy sentinel".into()));
                w.click("selected-export-review-source", cx);
                let d = view.read(cx).selected_export_dialog.as_ref().unwrap();
                let source = d.source.as_ref().unwrap();
                assert_eq!(source.summary().message_ids(), &[ids[1]]);
                assert_eq!(source.summary().format(), Format::Html);
                assert!(w.try_find("selected-export-copy-markdown").is_none());
                assert_eq!(d.preview.read(cx).value().as_ref(), source.body());
                assert!(source.body().contains("&lt;script&gt;Ω&lt;/script&gt;"));
                assert!(
                    !source.body().contains("PRIVATE preceding prompt")
                        && !source.body().contains("Exact range end")
                );
                let exact = source.body().to_owned();
                let (handle, generation, approval) = (
                    d.handle,
                    d.generation,
                    source.summary().approval_sha256().to_owned(),
                );
                view.update(cx, |v, cx| {
                    assert!(!v.copy_selected_markdown(handle, generation, &approval, cx));
                    let path = v.selected_export_dialog.as_ref().unwrap().path.clone();
                    path.update(cx, |i, cx| i.set_value(stale.to_str().unwrap(), w, cx));
                });
                assert_eq!(
                    cx.read_from_clipboard()
                        .and_then(|item| item.text())
                        .as_deref(),
                    Some("copy sentinel")
                );
                exact
            })
            .unwrap();
        cx.run_until_parked();
        let stale_callback = cx
            .update_window(window, |_, w, cx| {
                w.render_frame(cx);
                w.click("selected-export-review-destination", cx);
                assert_ne!(w.find("selected-export-save").disabled(), Some(true));
                let d = view.read(cx).selected_export_dialog.as_ref().unwrap();
                let pin = (d.handle, d.generation);
                view.update(cx, |v, cx| {
                    let path = v.selected_export_dialog.as_ref().unwrap().path.clone();
                    path.update(cx, |i, cx| i.set_value(single.to_str().unwrap(), w, cx));
                });
                pin
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(w.find("selected-export-save").disabled(), Some(true));
            view.update(cx, |v, cx| {
                v.save_selected_export(stale_callback.0, stale_callback.1, w, cx)
            });
            assert!(!single.exists() && !stale.exists());
            w.click("selected-export-review-destination", cx);
            w.click("selected-export-save", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(fs::read_to_string(&single).unwrap(), expected_single);
        assert_eq!(
            fs::metadata(&single).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(!stale.exists());
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert!(view.read(cx).selected_export_dialog.is_none());
            w.click(share.clone(), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click("selected-export-range", cx);
            w.click("selected-export-markdown", cx);
            assert_eq!(
                view.read(cx).selected_export_dialog.as_ref().unwrap().mode,
                Mode::Range
            );
        })
        .unwrap();

        // Actual stock searchable Select pointer selection. The unresolved
        // message has no endpoint, but a range through its gap must reject.
        let choose_last = |cx: &mut gpui_kit::HeadlessAppContext, row: usize, expected: Id| {
            cx.update_window(window, |_, w, cx| w.click("selected-export-last", cx))
                .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                w.click(
                    SharedString::from(format!("list-item-{}", IndexPath::new(row))),
                    cx,
                );
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                assert_eq!(
                    view.read(cx)
                        .selected_export_dialog
                        .as_ref()
                        .unwrap()
                        .last
                        .read(cx)
                        .selected_value(),
                    Some(&expected)
                );
            })
            .unwrap();
        };
        choose_last(&mut cx, 4, ids[5]);
        cx.update_window(window, |_, w, cx| {
            w.click("selected-export-review-source", cx);
            let d = view.read(cx).selected_export_dialog.as_ref().unwrap();
            assert!(d.source.is_none() && d.error.is_some());
            assert_eq!(w.find("selected-export-save").disabled(), Some(true));
            assert!(w.try_find("selected-export-copy-markdown").is_none());
            assert_eq!(
                cx.read_from_clipboard()
                    .and_then(|item| item.text())
                    .as_deref(),
                Some("copy sentinel")
            );
        })
        .unwrap();
        choose_last(&mut cx, 3, ids[3]);
        let expected_range = cx
            .update_window(window, |_, w, cx| {
                w.click("selected-export-review-source", cx);
                let d = view.read(cx).selected_export_dialog.as_ref().unwrap();
                let source = d.source.as_ref().unwrap();
                assert_eq!(source.summary().message_ids(), &ids[1..=3]);
                assert_eq!(source.summary().format(), Format::Markdown);
                assert_eq!(d.preview.read(cx).value().as_ref(), source.body());
                assert!(
                    source.body().contains("Explicit range middle")
                        && source.body().contains("Exact range end")
                );
                assert!(
                    !source.body().contains("PRIVATE preceding prompt")
                        && !source.body().contains("Unresolved gap")
                );
                source.body().to_owned()
            })
            .unwrap();
        cx.run_until_parked();
        let copy_pin = cx
            .update_window(window, |_, w, cx| {
                w.render_frame(cx);
                let d = view.read(cx).selected_export_dialog.as_ref().unwrap();
                let source = d.source.as_ref().unwrap();
                let pin = (
                    d.handle,
                    d.generation,
                    source.summary().approval_sha256().to_owned(),
                );
                assert!(d.path_value.is_empty() && d.destination.is_none());
                assert!(w.find("selected-export-copy-markdown").visible());
                view.update(cx, |v, cx| {
                    assert!(!v.copy_selected_markdown(pin.0, pin.1, "wrong digest", cx))
                });
                assert_eq!(
                    cx.read_from_clipboard()
                        .and_then(|item| item.text())
                        .as_deref(),
                    Some("copy sentinel")
                );
                w.click("selected-export-copy-markdown", cx);
                assert_eq!(
                    cx.read_from_clipboard()
                        .and_then(|item| item.text())
                        .as_deref(),
                    Some(expected_range.as_str())
                );
                assert!(!range.exists());
                assert!(
                    view.read(cx)
                        .selected_export_dialog
                        .as_ref()
                        .unwrap()
                        .copy_requested
                );
                view.update(cx, |v, cx| {
                    let path = v.selected_export_dialog.as_ref().unwrap().path.clone();
                    path.update(cx, |i, cx| i.set_value(range.to_str().unwrap(), w, cx));
                });
                pin
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            cx.write_to_clipboard(ClipboardItem::new_string("stale copy sentinel".into()));
            view.update(cx, |v, cx| {
                assert!(!v.copy_selected_markdown(copy_pin.0, copy_pin.1, &copy_pin.2, cx))
            });
            assert_eq!(
                cx.read_from_clipboard()
                    .and_then(|item| item.text())
                    .as_deref(),
                Some("stale copy sentinel")
            );
            assert!(!range.exists());
            w.click("selected-export-review-destination", cx);
            w.click("selected-export-save", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(fs::read_to_string(&range).unwrap(), expected_range);
        assert_eq!(
            fs::metadata(&range).unwrap().permissions().mode() & 0o777,
            0o600
        );

        // A same-UUID mutation immediately before the stale callback cannot
        // save, even before the retained dialog's next invalidation frame.
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click(share.clone(), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.click("selected-export-markdown", cx);
            w.click("selected-export-review-source", cx);
            view.update(cx, |v, cx| {
                let path = v.selected_export_dialog.as_ref().unwrap().path.clone();
                path.update(cx, |i, cx| i.set_value(rejected.to_str().unwrap(), w, cx));
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click("selected-export-review-destination", cx);
            let d = view.read(cx).selected_export_dialog.as_ref().unwrap();
            let (handle, generation) = (d.handle, d.generation);
            let approval = d
                .source
                .as_ref()
                .unwrap()
                .summary()
                .approval_sha256()
                .to_owned();
            view.update(cx, |v, cx| {
                let original = v.data.clone();
                v.data.conversations.get_mut(&id).unwrap().messages[1].text =
                    "Changed exact UUID".into();
                assert!(!v.copy_selected_markdown(handle, generation, &approval, cx));
                assert_eq!(
                    cx.read_from_clipboard()
                        .and_then(|item| item.text())
                        .as_deref(),
                    Some("stale copy sentinel")
                );
                v.save_selected_export(handle, generation, w, cx);
                assert!(!rejected.exists());
                v.invalidate_selected_export(w, cx);
                assert!(v.selected_export_dialog.is_none());
                v.data = original;
                cx.notify();
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click(share.clone(), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            let d = view.read(cx).selected_export_dialog.as_ref().unwrap();
            let (handle, generation) = (d.handle, d.generation);
            view.update(cx, |v, cx| {
                v.navigate(Selection::Workspace, w, cx);
                v.save_selected_export(handle, generation, w, cx);
                assert!(v.selected_export_dialog.is_none());
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click(SharedString::from(format!("account-{id}")), cx);
            w.click("direct-search-toggle", cx);
            view.update(cx, |v, cx| {
                v.direct_search_query
                    .update(cx, |input, cx| input.set_value("Exact selected", w, cx))
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click("direct-search-filter", cx);
            w.click(share.clone(), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            let d = view.read(cx).selected_export_dialog.as_ref().unwrap();
            assert!(!d.range_allowed());
            let (handle, generation) = (d.handle, d.generation);
            view.update(cx, |v, cx| {
                v.selected_export_mode(handle, generation, Mode::Range, w, cx);
                assert_eq!(
                    v.selected_export_dialog.as_ref().unwrap().mode,
                    Mode::Single
                );
                v.direct_search_query
                    .update(cx, |input, cx| input.set_value("different", w, cx));
                v.invalidate_selected_export(w, cx);
                assert!(v.selected_export_dialog.is_none());
            });
        })
        .unwrap();
        assert!(!rejected.exists());
        assert_eq!(fs::read(&state_path).unwrap(), baseline);
    }

    #[::core::prelude::v1::test]
    fn native_selected_export_json_review_save_and_scope_at_both_sizes() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            std::thread::Builder::new()
                .stack_size(64 * 1024 * 1024)
                .spawn(move || {
                    let dispatcher = gpui_kit::TestDispatcher::new(0);
                    let mut cx =
                        gpui_kit::TestAppContext::build(dispatcher, Some("selected-export-json"));
                    exercise_json_destination(&mut cx, width, height);
                    cx.run_until_parked();
                    cx.quit();
                    cx.run_until_parked();
                })
                .unwrap()
                .join()
                .unwrap();
        }
    }

    fn exercise_json_destination(cx: &mut gpui_kit::TestAppContext, width: f32, height: f32) {
        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().join("workspace.json");
        let store = Store::new(workspace.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut account = Account::new(
            "JSON fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some("fixture-private-profile".into());
        account.remote_room = Some("fixture-private-room".into());
        let account_id = account.id;
        data.add_account(account).unwrap();
        let selected = r#"Exact selected JSON Ω
<literal> "quoted""#;
        let middle = "Explicit range middle 🐈";
        let end = "Exact range end";
        let mut ids = Vec::new();
        for (role, text, delivery) in [
            (Role::User, "PRIVATE preceding prompt", Delivery::Accepted),
            (Role::Assistant, selected, Delivery::Accepted),
            (Role::User, middle, Delivery::Accepted),
            (Role::Assistant, end, Delivery::Accepted),
            (Role::Assistant, "Unresolved gap", Delivery::Unknown),
            (Role::Assistant, "Later unselected", Delivery::Accepted),
        ] {
            let row = Message::new(role, text.into(), None, delivery).unwrap();
            ids.push(row.id);
            data.append(account_id, row).unwrap();
        }
        store.save(&data).unwrap();
        let baseline = fs::read(&workspace).unwrap();
        let single_path = dir.path().join("selected 東京 Ω.json");
        let range_path = dir.path().join("range 🐈.json");
        let wrong = dir.path().join("wrong.md");
        let stale = dir.path().join("stale chooser.json");
        let retired = dir.path().join("retired destination.json");
        let existing = dir.path().join("existing.json");
        fs::write(&existing, "preserve existing bytes").unwrap();

        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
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
        let share = SharedString::from(format!("direct-share-message-{}", ids[1]));
        let open = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                w.click(share.clone(), app);
            })
            .unwrap();
            cx.run_until_parked();
        };
        let format = |cx: &mut gpui_kit::TestAppContext, tab: &'static str| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                reveal_destination_control(w, app, tab);
                w.click(tab, app);
                w.render_frame(app);
            })
            .unwrap();
            cx.run_until_parked();
        };
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click(SharedString::from(format!("account-{account_id}")), app);
            app.write_to_clipboard(ClipboardItem::new_string("unchanged clipboard".into()));
        })
        .unwrap();
        open(cx);
        let review =
            |cx: &mut gpui_kit::TestAppContext, expected_ids: &[Id], text: &[&str]| -> String {
                let body = cx
                    .update_window(window, |_, w, app| {
                        w.render_frame(app);
                        assert_eq!(
                            view.read(app)
                                .selected_export_dialog
                                .as_ref()
                                .unwrap()
                                .format,
                            Format::Json
                        );
                        assert_eq!(w.find("selected-export-save").disabled(), Some(true));
                        reveal_destination_control(w, app, "selected-export-json");
                        assert!(w.find("selected-export-json").visible());
                        w.click("selected-export-review-source", app);
                        w.render_frame(app);
                        let d = view.read(app).selected_export_dialog.as_ref().unwrap();
                        let source = d.source.as_ref().unwrap();
                        assert_eq!(source.summary().message_ids(), expected_ids);
                        assert_eq!(source.summary().format(), Format::Json);
                        assert_eq!(d.preview.read(app).value().as_ref(), source.body());
                        assert!(w.try_find("selected-export-copy-markdown").is_none());
                        assert!(source.body().ends_with('\n'));
                        let value: serde_json::Value = serde_json::from_str(source.body()).unwrap();
                        assert_eq!(value["schemaVersion"], 2);
                        assert_eq!(value["kind"], "bot");
                        assert_eq!(
                            value
                                .as_object()
                                .unwrap()
                                .keys()
                                .map(String::as_str)
                                .collect::<BTreeSet<_>>(),
                            BTreeSet::from([
                                "schemaVersion",
                                "kind",
                                "title",
                                "exportedAt",
                                "platform",
                                "participants",
                                "messages"
                            ])
                        );
                        assert_eq!(
                            value["platform"],
                            serde_json::json!({"id":"dot", "name":"Dot"})
                        );
                        assert_eq!(
                            value["participants"],
                            serde_json::json!([
                                {"name":"Me","role":"user"},
                                {"name":"JSON fixture","role":"bot","platform":"Dot"}
                            ])
                        );
                        let messages = value["messages"].as_array().unwrap();
                        assert_eq!(messages.len(), text.len());
                        for (m, expected) in messages.iter().zip(text) {
                            assert_eq!(m["text"], *expected);
                            assert!(m.as_object().unwrap().keys().all(|k| {
                                ["sender", "role", "timestamp", "text", "delivery"]
                                    .contains(&k.as_str())
                            }));
                            assert!(m.get("id").is_none());
                        }
                        assert!(!source.body().contains("PRIVATE preceding prompt"));
                        assert!(!source.body().contains("fixture-private-profile"));
                        assert!(!source.body().contains("fixture-private-room"));
                        assert!(!source.body().contains(&account_id.to_string()));
                        assert!(
                            ids.iter()
                                .all(|id| !source.body().contains(&id.to_string()))
                        );
                        assert!(!source.body().contains("Unresolved gap"));
                        assert!(!source.body().contains("Later unselected"));
                        let pin = (
                            d.handle,
                            d.generation,
                            source.summary().approval_sha256().to_owned(),
                        );
                        let exact = source.body().to_owned();
                        view.update(app, |v, cx| {
                            assert!(!v.copy_selected_markdown(pin.0, pin.1, &pin.2, cx));
                        });
                        exact
                    })
                    .unwrap();
                cx.run_until_parked();
                assert_eq!(
                    cx.read_from_clipboard()
                        .and_then(|item| item.text())
                        .as_deref(),
                    Some("unchanged clipboard")
                );
                body
            };
        let choose = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                reveal_destination_control(w, app, "selected-export-choose-destination");
                w.click("selected-export-choose-destination", app);
                assert!(
                    view.read(app)
                        .selected_export_dialog
                        .as_ref()
                        .unwrap()
                        .chooser
                        .is_some()
                );
                assert_eq!(w.find("selected-export-save").disabled(), Some(true));
            })
            .unwrap();
            assert!(cx.did_prompt_for_new_path());
        };
        let answer = |cx: &mut gpui_kit::TestAppContext, path: Option<PathBuf>| {
            cx.simulate_new_path_selection(|_| path);
            cx.run_until_parked();
        };

        format(cx, "selected-export-json");
        let _first_review = review(cx, &ids[1..=1], &[selected]);
        choose(cx);
        answer(cx, None);
        cx.update(|app| {
            let d = view.read(app).selected_export_dialog.as_ref().unwrap();
            assert!(d.source.is_some() && d.destination.is_none() && d.path_value.is_empty());
        });
        choose(cx);
        answer(cx, Some(wrong.clone()));
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click("selected-export-review-destination", app);
            let d = view.read(app).selected_export_dialog.as_ref().unwrap();
            assert!(d.error.is_some() && d.destination.is_none());
            assert_eq!(w.find("selected-export-save").disabled(), Some(true));
        })
        .unwrap();
        assert!(!wrong.exists());

        // Switching away from JSON retires its exact asynchronous chooser.
        choose(cx);
        format(cx, "selected-export-markdown");
        answer(cx, Some(stale.clone()));
        cx.update(|app| {
            let d = view.read(app).selected_export_dialog.as_ref().unwrap();
            assert_eq!(d.format, Format::Markdown);
            assert_eq!(d.path_value, wrong.to_str().unwrap());
            assert!(d.source.is_none() && d.destination.is_none() && d.chooser.is_none());
        });
        assert!(!stale.exists());
        format(cx, "selected-export-json");
        let single = review(cx, &ids[1..=1], &[selected]);
        choose(cx);
        answer(cx, Some(single_path.clone()));
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            assert_eq!(w.find("selected-export-save").disabled(), Some(true));
            w.click("selected-export-review-destination", app);
            assert!(!single_path.exists());
            w.click("selected-export-save", app);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(fs::read_to_string(&single_path).unwrap(), single);
        assert_eq!(
            fs::metadata(&single_path).unwrap().permissions().mode() & 0o777,
            0o600
        );

        // Explicit inclusive range; the normal selector and gap eligibility
        // are unchanged by choosing JSON.
        open(cx);
        format(cx, "selected-export-json");
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click("selected-export-range", app);
            w.render_frame(app);
            reveal_destination_control(w, app, "selected-export-last");
            w.click("selected-export-last", app);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click(
                SharedString::from(format!("list-item-{}", IndexPath::new(3))),
                app,
            );
        })
        .unwrap();
        cx.run_until_parked();
        cx.update(|app| {
            let d = view.read(app).selected_export_dialog.as_ref().unwrap();
            assert_eq!(d.mode, Mode::Range);
            assert_eq!(d.last.read(app).selected_value(), Some(&ids[3]));
        });
        let range = review(cx, &ids[1..=3], &[selected, middle, end]);
        choose(cx);
        answer(cx, Some(existing.clone()));
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click("selected-export-review-destination", app);
            let d = view.read(app).selected_export_dialog.as_ref().unwrap();
            assert!(d.error.is_some() && d.destination.is_none());
            assert_eq!(w.find("selected-export-save").disabled(), Some(true));
        })
        .unwrap();
        assert_eq!(
            fs::read_to_string(&existing).unwrap(),
            "preserve existing bytes"
        );
        choose(cx);
        answer(cx, Some(retired.clone()));
        let stale_callback = cx
            .update_window(window, |_, w, app| {
                w.render_frame(app);
                w.click("selected-export-review-destination", app);
                let d = view.read(app).selected_export_dialog.as_ref().unwrap();
                assert!(d.destination.is_some());
                let pin = (d.handle, d.generation);
                view.update(app, |v, cx| {
                    let input = v.selected_export_dialog.as_ref().unwrap().path.clone();
                    input.update(cx, |i, cx| i.set_value(range_path.to_str().unwrap(), w, cx));
                });
                pin
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            view.update(app, |v, cx| {
                v.save_selected_export(stale_callback.0, stale_callback.1, w, cx)
            });
            assert!(!range_path.exists() && !retired.exists());
            assert_eq!(w.find("selected-export-save").disabled(), Some(true));
            w.click("selected-export-review-destination", app);
            w.click("selected-export-save", app);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(fs::read_to_string(&range_path).unwrap(), range);
        assert_eq!(
            fs::metadata(&range_path).unwrap().permissions().mode() & 0o777,
            0o600
        );

        // Same exact selected source becoming stale closes the JSON review.
        open(cx);
        format(cx, "selected-export-json");
        let _ = review(cx, &ids[1..=1], &[selected]);
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            view.update(app, |v, cx| {
                let row = v
                    .data
                    .conversations
                    .get_mut(&account_id)
                    .unwrap()
                    .messages
                    .iter_mut()
                    .find(|m| m.id == ids[1])
                    .unwrap();
                row.text.push_str(" changed");
                v.invalidate_selected_export(w, cx);
                assert!(v.selected_export_dialog.is_none());
                v.data
                    .conversations
                    .get_mut(&account_id)
                    .unwrap()
                    .messages
                    .iter_mut()
                    .find(|m| m.id == ids[1])
                    .unwrap()
                    .text = selected.into();
                cx.notify();
            });
        })
        .unwrap();
        assert!(!wrong.exists() && !stale.exists() && !retired.exists());
        assert_eq!(fs::read(&workspace).unwrap(), baseline);
    }

    #[::core::prelude::v1::test]
    fn native_selected_export_verified_reference_pair_at_both_sizes() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            std::thread::Builder::new()
                .stack_size(64 * 1024 * 1024)
                .spawn(move || {
                    let dispatcher = gpui_kit::TestDispatcher::new(0);
                    let mut cx = gpui_kit::TestAppContext::build(
                        dispatcher,
                        Some("selected-export-verified-reference-pair"),
                    );
                    exercise_reference_pair(&mut cx, width, height);
                    cx.run_until_parked();
                    cx.quit();
                    cx.run_until_parked();
                })
                .unwrap()
                .join()
                .unwrap();
        }
    }

    fn exercise_reference_pair(cx: &mut gpui_kit::TestAppContext, width: f32, height: f32) {
        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().join("workspace.json");
        let store = Store::new(workspace.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut account = Account::new(
            "Reference pair fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some("fixture-profile".into());
        account.remote_room = Some("fixture-room".into());
        let account_id = account.id;
        data.add_account(account.clone()).unwrap();
        let user_text = "EXACT REFERENCED USER Ω";
        let assistant_text = "Exact referencing Assistant result";
        let sentinel_text = "PRIVATE ADJACENT SENTINEL";
        let mut append_observed =
            |remote: &str, member: &str, text: &str, reference: Option<&str>| {
                let mut wire = serde_json::json!({
                    "id":remote,
                    "room_id":account.remote_room,
                    "account_user_id":member,
                    "text":text,
                    "created_at":"2026-01-01T00:00:03.000000001Z",
                });
                if let Some(target) = reference {
                    wire["reply_to"] = serde_json::json!({"message_id":target});
                }
                let row =
                    conclave::dot::verified_message_for_desktop_fixture(&account, &wire).unwrap();
                data.append(account_id, row).unwrap()
            };
        let user = append_observed("target-user", "fixture-human", user_text, None);
        let sentinel = append_observed("intervening-user", "fixture-human", sentinel_text, None);
        let assistant = append_observed(
            "source-assistant",
            "fixture-dot-member",
            assistant_text,
            Some("target-user"),
        );
        data.append(
            account_id,
            Message::new(
                Role::User,
                "Legacy adjacent prompt".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
        let legacy = data
            .append(
                account_id,
                Message::new(
                    Role::Assistant,
                    "Legacy assistant reply".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        assert_eq!(
            conclave::dot_reply::direct_user_reference(&data, account_id, assistant),
            Some(user)
        );
        assert_eq!(
            conclave::dot_reply::direct_user_reference(&data, account_id, legacy),
            None
        );
        data.validate().unwrap();
        store.save(&data).unwrap();
        let baseline = fs::read(&workspace).unwrap();
        let stale_chooser = dir.path().join("stale pair chooser.md");
        let stale_mode = dir.path().join("stale pair mode.html");
        let retired = dir.path().join("retired pair.json");
        let output = dir.path().join("Referenced Ω.json");

        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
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
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click(SharedString::from(format!("account-{account_id}")), app);
        })
        .unwrap();
        let open = |cx: &mut gpui_kit::TestAppContext, id: Id| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                let share = SharedString::from(format!("direct-share-message-{id}"));
                // At the compact size the exact assistant may be above
                // the initial tail or below the current reading anchor.
                // Reveal the actual button through the stock transcript
                // scroll region; never bypass its clicked source pin.
                let mut visible = false;
                for _ in 0..20 {
                    let button = w.find(share.clone());
                    let b = button.bounds();
                    let pane = w.find("messages").bounds();
                    if button.visible() && b.top() >= pane.top() && b.bottom() <= pane.bottom() {
                        visible = true;
                        break;
                    }
                    let dy = if b.top() < pane.top() { 120. } else { -120. };
                    w.scroll("messages", ScrollDelta::Pixels(point(px(0.), px(dy))), app);
                    w.render_frame(app);
                }
                assert!(
                    visible,
                    "Unable to reveal exact share action at {width}x{height} for {}",
                    if id == assistant {
                        "verified reply"
                    } else {
                        "legacy reply"
                    }
                );
                w.click(share, app);
            })
            .unwrap();
            cx.run_until_parked();
        };
        let click = |cx: &mut gpui_kit::TestAppContext, id: &'static str| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                reveal_destination_control(w, app, id);
                w.click(id, app);
                w.render_frame(app);
            })
            .unwrap();
            cx.run_until_parked();
        };
        let pair = |cx: &mut gpui_kit::TestAppContext| {
            click(cx, "selected-export-referenced-pair");
            cx.update(|app| {
                let d = view.read(app).selected_export_dialog.as_ref().unwrap();
                assert_eq!(d.mode, Mode::ReferencedPair);
                assert!(d.source.is_none() && d.destination.is_none());
                assert!(d.preview.read(app).value().is_empty());
                assert_eq!(
                    d.chosen(),
                    Some(ExportSelection::Messages {
                        ids: vec![user, assistant]
                    })
                );
            });
        };
        let review =
            |cx: &mut gpui_kit::TestAppContext, format: Format, expected_ids: &[Id]| -> String {
                let exact = cx
                    .update_window(window, |_, w, app| {
                        w.render_frame(app);
                        w.click("selected-export-review-source", app);
                        w.render_frame(app);
                        let d = view.read(app).selected_export_dialog.as_ref().unwrap();
                        let source = d.source.as_ref().unwrap();
                        assert_eq!(source.summary().message_ids(), expected_ids);
                        assert_eq!(source.summary().format(), format);
                        assert_eq!(d.preview.read(app).value().as_ref(), source.body());
                        assert!(source.body().contains(assistant_text));
                        assert_eq!(
                            source.body().contains(user_text),
                            expected_ids.contains(&user)
                        );
                        assert!(!source.body().contains(sentinel_text));
                        assert!(!source.body().contains("Legacy adjacent prompt"));
                        if format == Format::Json {
                            let value: serde_json::Value =
                                serde_json::from_str(source.body()).unwrap();
                            let messages = value["messages"].as_array().unwrap();
                            assert_eq!(messages.len(), 2);
                            assert_eq!(messages[0]["text"], user_text);
                            assert_eq!(messages[1]["text"], assistant_text);
                        }
                        source.body().to_owned()
                    })
                    .unwrap();
                cx.run_until_parked();
                exact
            };
        let choose = |cx: &mut gpui_kit::TestAppContext| {
            click(cx, "selected-export-choose-destination");
            assert!(cx.did_prompt_for_new_path());
        };
        let answer = |cx: &mut gpui_kit::TestAppContext, path: Option<PathBuf>| {
            cx.simulate_new_path_selection(|_| path);
            cx.run_until_parked();
        };
        let mutate_sentinel = |cx: &mut gpui_kit::TestAppContext, remote: &str| {
            cx.update(|app| {
                view.update(app, |v, _| {
                    v.data
                        .conversations
                        .get_mut(&account_id)
                        .unwrap()
                        .messages
                        .iter_mut()
                        .find(|m| m.id == sentinel)
                        .unwrap()
                        .remote_id = Some(remote.into());
                })
            });
        };

        open(cx, assistant);
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            assert!(w.find("selected-export-referenced-pair").visible());
            let d = view.read(app).selected_export_dialog.as_ref().unwrap();
            assert_eq!(d.mode, Mode::Single);
            assert_eq!(d.referenced_user, Some(user));
            assert!(d.preview.read(app).value().is_empty());
            assert!(d.source.is_none());
        })
        .unwrap();
        let choose_single = |cx: &mut gpui_kit::TestAppContext, index: usize, expected: Id| {
            click(cx, "selected-export-message");
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                w.click(
                    SharedString::from(format!("list-item-{}", IndexPath::new(index))),
                    app,
                );
            })
            .unwrap();
            cx.run_until_parked();
            cx.update(|app| {
                let d = view.read(app).selected_export_dialog.as_ref().unwrap();
                assert_eq!(d.single_choice, Some(expected));
            });
        };
        choose_single(cx, 1, sentinel);
        cx.update_window(window, |_, w, app| {
            let d = view.read(app).selected_export_dialog.as_ref().unwrap();
            assert!(d.pair_choice().is_none());
            let (handle, generation) = (d.handle, d.generation);
            view.update(app, |v, cx| {
                v.selected_export_mode(handle, generation, Mode::ReferencedPair, w, cx);
                assert_eq!(
                    v.selected_export_dialog.as_ref().unwrap().mode,
                    Mode::Single
                );
            });
        })
        .unwrap();
        choose_single(cx, 2, assistant);
        let _single = review(cx, Format::Html, &[assistant]);
        pair(cx);
        let _html_pair = review(cx, Format::Html, &[user, assistant]);
        choose(cx);
        click(cx, "selected-export-single");
        answer(cx, Some(stale_mode.clone()));
        cx.update(|app| {
            let d = view.read(app).selected_export_dialog.as_ref().unwrap();
            assert_eq!(d.mode, Mode::Single);
            assert!(
                d.chooser.is_none()
                    && d.source.is_none()
                    && d.destination.is_none()
                    && d.path_value.is_empty()
            );
        });
        assert!(!stale_mode.exists());

        pair(cx);
        click(cx, "selected-export-markdown");
        let markdown = review(cx, Format::Markdown, &[user, assistant]);
        click(cx, "selected-export-copy-markdown");
        assert_eq!(
            cx.read_from_clipboard().and_then(|c| c.text()).as_deref(),
            Some(markdown.as_str())
        );
        choose(cx);
        // This ambiguity changes only a third row. The ordinary explicit
        // two-ID review is still byte-for-byte current, but the relationship
        // authorizing the opt-in pair no longer resolves.
        cx.update_window(window, |_, _, app| {
            app.write_to_clipboard(ClipboardItem::new_string("pair copy sentinel".into()));
        })
        .unwrap();
        mutate_sentinel(cx, "target-user");
        cx.update(|app| {
            let v = view.read(app);
            let d = v.selected_export_dialog.as_ref().unwrap();
            let source = d.source.as_ref().unwrap();
            assert!(source.matches_current(&v.data));
            assert_eq!(
                conclave::dot_reply::direct_user_reference(&v.data, account_id, assistant),
                None
            );
            let pin = (
                d.handle,
                d.generation,
                source.summary().approval_sha256().to_owned(),
            );
            view.update(app, |v, cx| {
                assert!(!v.copy_selected_markdown(pin.0, pin.1, &pin.2, cx));
            });
        });
        answer(cx, Some(stale_chooser.clone()));
        cx.update(|app| {
            if let Some(d) = view.read(app).selected_export_dialog.as_ref() {
                assert!(d.path_value.is_empty() && d.destination.is_none());
            }
        });
        assert!(!stale_chooser.exists());
        assert_eq!(
            cx.read_from_clipboard().and_then(|c| c.text()).as_deref(),
            Some("pair copy sentinel")
        );
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| v.invalidate_selected_export(w, cx));
            assert!(view.read(app).selected_export_dialog.is_none());
        })
        .unwrap();
        mutate_sentinel(cx, "intervening-user");
        cx.run_until_parked();

        open(cx, assistant);
        pair(cx);
        click(cx, "selected-export-json");
        let _json_stale = review(cx, Format::Json, &[user, assistant]);
        choose(cx);
        answer(cx, Some(retired.clone()));
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click("selected-export-review-destination", app);
            let d = view.read(app).selected_export_dialog.as_ref().unwrap();
            assert!(d.destination.is_some());
            let pin = (d.handle, d.generation);
            view.update(app, |v, cx| {
                v.data
                    .conversations
                    .get_mut(&account_id)
                    .unwrap()
                    .messages
                    .iter_mut()
                    .find(|m| m.id == sentinel)
                    .unwrap()
                    .remote_id = Some("target-user".into());
                let d = v.selected_export_dialog.as_ref().unwrap();
                assert!(d.source.as_ref().unwrap().matches_current(&v.data));
                v.save_selected_export(pin.0, pin.1, w, cx);
                assert!(!retired.exists());
                v.invalidate_selected_export(w, cx);
                assert!(v.selected_export_dialog.is_none());
                v.data
                    .conversations
                    .get_mut(&account_id)
                    .unwrap()
                    .messages
                    .iter_mut()
                    .find(|m| m.id == sentinel)
                    .unwrap()
                    .remote_id = Some("intervening-user".into());
            });
        })
        .unwrap();
        cx.run_until_parked();
        open(cx, assistant);
        pair(cx);
        click(cx, "selected-export-json");
        let json = review(cx, Format::Json, &[user, assistant]);
        choose(cx);
        answer(cx, Some(output.clone()));
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            assert_eq!(w.find("selected-export-save").disabled(), Some(true));
            w.click("selected-export-review-destination", app);
            assert!(!output.exists());
            w.click("selected-export-save", app);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(fs::read_to_string(&output).unwrap(), json);
        assert_eq!(
            fs::metadata(&output).unwrap().permissions().mode() & 0o777,
            0o600
        );

        // A changed referenced row revision is stale even when the immediate
        // edge still resolves to the same exact user ID.
        open(cx, assistant);
        pair(cx);
        let _ = review(cx, Format::Html, &[user, assistant]);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                v.data
                    .conversations
                    .get_mut(&account_id)
                    .unwrap()
                    .messages
                    .iter_mut()
                    .find(|m| m.id == user)
                    .unwrap()
                    .text
                    .push_str(" edited");
                assert_eq!(
                    conclave::dot_reply::direct_user_reference(&v.data, account_id, assistant),
                    Some(user)
                );
                v.invalidate_selected_export(w, cx);
                assert!(v.selected_export_dialog.is_none());
                v.data
                    .conversations
                    .get_mut(&account_id)
                    .unwrap()
                    .messages
                    .iter_mut()
                    .find(|m| m.id == user)
                    .unwrap()
                    .text = user_text.into();
            });
        })
        .unwrap();
        cx.run_until_parked();

        // Legacy adjacency is not a verified pair; no new choice is shown.
        open(cx, legacy);
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            let d = view.read(app).selected_export_dialog.as_ref().unwrap();
            assert_eq!(d.mode, Mode::Single);
            assert!(d.referenced_user.is_none());
            assert!(w.try_find("selected-export-referenced-pair").is_none());
            w.click("selected-export-cancel", app);
        })
        .unwrap();
        cx.run_until_parked();
        // In Matches-only, opening the exact observed assistant cannot
        // expose a hidden earlier user candidate, even when the relation exists.
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click("direct-search-toggle", app);
            view.update(app, |v, cx| {
                v.direct_search_query
                    .update(cx, |input, cx| input.set_value(assistant_text, w, cx))
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click("direct-search-filter", app);
            w.render_frame(app);
        })
        .unwrap();
        open(cx, assistant);
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            let d = view.read(app).selected_export_dialog.as_ref().unwrap();
            assert!(!d.range_allowed() && d.referenced_user.is_none());
            assert!(w.try_find("selected-export-referenced-pair").is_none());
            let pin = (d.handle, d.generation);
            view.update(app, |v, cx| {
                v.selected_export_mode(pin.0, pin.1, Mode::ReferencedPair, w, cx);
                assert_eq!(
                    v.selected_export_dialog.as_ref().unwrap().mode,
                    Mode::Single
                );
            });
            w.click("selected-export-cancel", app);
        })
        .unwrap();
        assert!(!retired.exists() && !stale_chooser.exists() && !stale_mode.exists());
        assert_eq!(fs::read(&workspace).unwrap(), baseline);
    }
}

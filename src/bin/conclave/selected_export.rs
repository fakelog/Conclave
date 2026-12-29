//! BotArk's message Share entry, with explicit local-only selected/range
//! review. No automatic preceding prompt, no remote sharing or HTML engine.
use super::{
    direct_copy::{self, DirectCopyPin},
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

pub(super) struct SelectedExportDialog {
    handle: DialogId,
    generation: Id,
    pin: DirectCopyPin,
    filter: Option<FilterPin>,
    mode: Mode,
    format: Format,
    first: Entity<BoundaryState>,
    last: Entity<BoundaryState>,
    boundaries: (Option<Id>, Option<Id>),
    revisions: BTreeMap<Id, [u8; 32]>,
    path: Entity<InputState>,
    path_value: String,
    preview: Entity<TextareaState>,
    source: Option<SelectedExportReview>,
    copy_requested: bool,
    destination: Option<DestinationReview>,
    error: Option<String>,
}
impl SelectedExportDialog {
    fn range_allowed(&self) -> bool {
        !self.filter.as_ref().is_some_and(|f| f.matches_only)
    }
    fn chosen(&self) -> Option<ExportSelection> {
        match self.mode {
            Mode::Single => Some(ExportSelection::Messages {
                ids: vec![self.pin.message_id()],
            }),
            Mode::Range if self.range_allowed() => Some(ExportSelection::Range {
                first: self.boundaries.0?,
                last: self.boundaries.1?,
            }),
            Mode::Range => None,
        }
    }
    fn controls_match(&self, cx: &App) -> bool {
        self.boundaries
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
    fn selected_export_scope_ok(&self, d: &SelectedExportDialog, cx: &App) -> bool {
        if self.resolve_current_direct_row(&d.pin, cx).is_none()
            || self.selected_export_filter(cx) != d.filter
        {
            return false;
        }
        if d.mode == Mode::Range {
            // Boundary menu labels were prepared from exact current local
            // rows. A changed endpoint cannot reuse its old presented label.
            let Some(ExportSelection::Range { first, last }) = d.chosen() else {
                return false;
            };
            for id in [first, last] {
                let mut rows = self
                    .data
                    .messages(d.pin.account_id())
                    .iter()
                    .filter(|m| m.id == id);
                let Some(row) = rows.next() else {
                    return false;
                };
                if rows.next().is_some()
                    || direct_copy::revision(row).as_ref() != d.revisions.get(&id)
                {
                    return false;
                }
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
        if self.selected_export_dialog.is_some()
            || self.mixed_attachment_active()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.resolve_current_direct_row(pin, cx).is_none()
        {
            return;
        }
        let filter = self.selected_export_filter(cx);
        let range_allowed = !filter.as_ref().is_some_and(|f| f.matches_only);
        let id = pin.account_id();
        let origin = pin.message_id();
        let Ok(account) = self.data.account(id) else {
            return;
        };
        let Ok(eligible) = direct_export::eligible_rows(&self.data, id) else {
            return;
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
                return;
            };
            let Some(ordinal) = ordinal.get(&row.id) else {
                return;
            };
            revisions.insert(row.id, revision);
            choices.push(BoundaryChoice {
                id: row.id,
                label: boundary_label(row, account, *ordinal),
            });
        }
        let Some(initial) = choices.iter().position(|row| row.id == origin) else {
            self.status = "This message is not eligible for selected export.".into();
            cx.notify();
            return;
        };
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
            first,
            last,
            boundaries: (Some(origin), Some(origin)),
            revisions,
            path,
            path_value: String::new(),
            preview,
            source: None,
            copy_requested: false,
            destination: None,
            error: None,
        });
        cx.notify();
    }
    fn selected_export_bounds_changed(
        &mut self,
        entity: EntityId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = self
            .selected_export_dialog
            .as_mut()
            .filter(|d| d.first.entity_id() == entity || d.last.entity_id() == entity)
        else {
            return;
        };
        let now = (
            d.first.read(cx).selected_value().copied(),
            d.last.read(cx).selected_value().copied(),
        );
        if now != d.boundaries {
            d.boundaries = now;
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
            .ok_or(Error::Invalid("choose both range boundaries"))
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
        if !d.source_matches_controls(cx) {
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
        if !d.destination_matches_controls(cx) {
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
        panel.child(h_flex().gap_2().items_center()
            .child(gpui_kit::component::avatar::Avatar::new().name(name.to_owned()).small())
            .child(v_flex().gap_1().min_w_0().child(div().font_weight(FontWeight::SEMIBOLD).child(name.to_owned()))
                .child(div().text_xs().text_color(muted).child("ChatGPT Dot · selected local messages"))))
            .child(div().text_xs().text_color(muted).child("Nothing is uploaded or shared remotely. Only the explicitly selected message or complete inclusive range is exported. Use the chat header for an entire transcript."))
            .child(TabBar::new("selected-export-scope").segmented().small()
                .selected_index(usize::from(d.mode==Mode::Range))
                .child(Tab::new().aria_label("Single message").child(div().id("selected-export-single").child("Single message").test_support()))
                .child(Tab::new().aria_label("Message range").disabled(!d.range_allowed()).child(div().id("selected-export-range").child("Message range").test_support()))
                .on_click(cx.listener(move|v,index:&usize,w,cx|match *index{
                    0=>v.selected_export_mode(handle,generation,Mode::Single,w,cx),
                    1=>v.selected_export_mode(handle,generation,Mode::Range,w,cx),
                    _=>{}
                })))
            .when(!d.range_allowed(),|p|p.child(div().text_xs().text_color(muted).child("Range selection is unavailable in Matches only. Close this review and show all messages to choose boundaries.")))
            .when(d.mode==Mode::Range,|p|p.child(Form::new().columns(2)
                .child(Field::new().label("From message").required(true).child(Select::new(&d.first).id("selected-export-first").accessibility_label("From message").w_full()))
                .child(Field::new().label("Through message").required(true).child(Select::new(&d.last).id("selected-export-last").accessibility_label("Through message").w_full()))))
            .child(TabBar::new("selected-export-format").segmented().small()
                .selected_index(usize::from(d.format==Format::Markdown))
                .child(Tab::new().aria_label("HTML").child(div().id("selected-export-html").child("HTML").test_support()))
                .child(Tab::new().aria_label("Markdown").child(div().id("selected-export-markdown").child("Markdown").test_support()))
                .on_click(cx.listener(move|v,index:&usize,w,cx|match *index{
                    0=>v.selected_export_format(handle,generation,Format::Html,w,cx),
                    1=>v.selected_export_format(handle,generation,Format::Markdown,w,cx),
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
            .child(Form::new().child(Field::new().label(if d.format==Format::Html{"Destination (new absolute .html path)"}else{"Destination (new absolute .md path)"}).required(true)
                .child(div().id("selected-export-path").test_support().child(Input::new(&d.path).aria_label("New absolute output path")))))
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
                    .disabled(!source || destination || d.path_value.is_empty())
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.review_selected_destination(handle, generation, cx)
                    })),
            )
            .child(
                Button::new("selected-export-save")
                    .primary()
                    .label("Save reviewed")
                    .disabled(!destination)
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
}

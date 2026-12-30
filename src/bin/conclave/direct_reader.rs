//! Local inline article reader. Same exact direct assistant row as Copy,
//! no document path, HTML engine, remote resource, file write or provider.
use super::direct_copy::DirectCopyPin;
use super::*;
use conclave::markdown_source::{WebLink, resolve_web_link, web_links};
#[cfg(all(target_os = "linux", feature = "portal-open"))]
#[path = "reader_link_open.rs"]
pub(super) mod reader_link_open;
use gpui_kit::component::{
    ActiveTheme as _, WindowExt as _,
    dialog::DialogId,
    tab::{Tab, TabBar},
};

const READER_WIDTH_FRACTION: f32 = 0.46;
const READER_MIN_REMS: f32 = 17.;
const READER_MAX_REMS: f32 = 40.;
// Under this nominal panel width, the title and all three tabs plus
// actions no longer fit reliably in a single row across system fonts.
// Keep the close control on the title row and wrap the unchanged tools.
const READER_WIDE_HEADER_REMS: f32 = 25.;

fn reader_header_wrap(viewport: Pixels, rem: Pixels, sidebar: Pixels, details: Pixels) -> bool {
    let main_lane = (viewport - sidebar - details).max(px(0.));
    let reader =
        (main_lane * READER_WIDTH_FRACTION).clamp(rem * READER_MIN_REMS, rem * READER_MAX_REMS);
    reader < rem * READER_WIDE_HEADER_REMS
}

gpui_kit::actions!(conclave_reader, [CloseDirectReader]);
pub(super) fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new(
        "escape",
        CloseDirectReader,
        Some("ConclaveDirectReader"),
    )]);
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum ReaderMode {
    Layout,
    Source,
    Links,
}
impl ReaderMode {
    fn index(self) -> usize {
        match self {
            Self::Layout => 0,
            Self::Source => 1,
            Self::Links => 2,
        }
    }
    /// Link list scroll is independent of the existing Layout/Source body.
    /// Changing between the original body modes retains their prior reset
    /// behaviour; leaving Links for the same body preserves its offset.
    fn change(
        &mut self,
        next: Self,
        last_body: &mut Self,
        body_scroll: &ScrollHandle,
        links_scroll: &ScrollHandle,
        generation: &mut Id,
    ) -> bool {
        if *self == next {
            return false;
        }
        if next == Self::Links {
            links_scroll.set_offset(point(px(0.), px(0.)));
        } else if *last_body != next {
            body_scroll.set_offset(point(px(0.), px(0.)));
            *last_body = next;
        }
        *self = next;
        *generation = Id::new_v4();
        true
    }
}
pub(super) struct DirectReader {
    id: Id,
    pin: DirectCopyPin,
    mode: ReaderMode,
    focus: FocusHandle,
    return_focus: Option<FocusHandle>,
    scroll: ScrollHandle,
    last_body_mode: ReaderMode,
    links_scroll: ScrollHandle,
    links_generation: Id,
    links: Vec<WebLink>,
    #[cfg(all(target_os = "linux", feature = "portal-open"))]
    open_allowed: Vec<bool>,
    #[cfg(all(target_os = "linux", feature = "portal-open"))]
    open_origins: Vec<String>,
    #[cfg(all(target_os = "linux", feature = "portal-open"))]
    open_generation: Id,
    #[cfg(all(target_os = "linux", feature = "portal-open"))]
    open_search: Option<(Id, bool, SharedString)>,
    #[cfg(all(target_os = "linux", feature = "portal-open"))]
    opening_link: Option<reader_link_open::LinkOpenDialog>,
    expanded: Option<ExpandedReader>,
    exporting: Option<ReaderExportOwnership>,
    export_generation: Id,
}

#[derive(Clone, Copy)]
pub(super) struct ReaderExportOrigin {
    reader: Id,
    expanded: Option<DialogId>,
    navigation: Id,
    generation: Id,
}

#[derive(Clone)]
struct ReaderLinkAction {
    origin: ReaderExportOrigin,
    generation: Id,
    slot: usize,
    candidate: WebLink,
}

struct ReaderExportOwnership {
    handle: DialogId,
    navigation: Id,
}

struct ExpandedReader {
    handle: DialogId,
    navigation: Id,
    mode: ReaderMode,
    dialog_focus: FocusHandle,
    scroll: ScrollHandle,
    last_body_mode: ReaderMode,
    links_scroll: ScrollHandle,
    links_generation: Id,
}
pub(super) fn title(text: &str) -> String {
    text.lines()
        .find_map(|line| {
            let line = line.trim_start();
            let hashes = line.bytes().take_while(|b| *b == b'#').count();
            if !(1..=6).contains(&hashes)
                || !line
                    .as_bytes()
                    .get(hashes)
                    .is_some_and(u8::is_ascii_whitespace)
            {
                return None;
            }
            let text = line[hashes..]
                .trim()
                .chars()
                .filter(|c| !c.is_control() && !matches!(c, '*' | '\x60'))
                .take(160)
                .collect::<String>();
            (!text.is_empty()).then_some(text)
        })
        .unwrap_or_else(|| "Article / Markdown".into())
}
impl View {
    /// This is actual details presentation; the saved/user-selected inspector
    /// preference is not changed by opening or closing the compact reader.
    pub(super) fn details_visible(&self) -> bool {
        self.inspector && !(self.direct_reader_compact && self.direct_reader.is_some())
    }
    fn compact_reader_allowed(&self, cx: &App) -> bool {
        // Never hide a live, unsubmitted masked credential or memory edit.
        // Resizing to compact closes the reader rather than discarding these.
        self.secret.read(cx).value().is_empty()
            && !self.other_profile_runtime_in_flight
            && self.dot_memory_source_review.is_none()
            && self.dot_memory_draft_origin.is_none()
            && self.dot_memory_save_review.is_none()
            && self.dot_memory_source_path.read(cx).value().is_empty()
            && self.dot_memory_edit_text.read(cx).value().is_empty()
            && self.dot_memory_draft_path.read(cx).value().is_empty()
    }
    pub(super) fn open_direct_reader(
        &mut self,
        pin: &DirectCopyPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if w.has_active_dialog(cx) || w.has_active_sheet(cx) || w.has_active_prompt() {
            return false;
        }
        let Some(message) = self.resolve_current_direct_row(pin, cx) else {
            return false;
        };
        let links = web_links(&message.text);
        #[cfg(all(target_os = "linux", feature = "portal-open"))]
        let open_allowed = links
            .iter()
            .map(|candidate| {
                conclave::portal_web_link::external_candidate(&self.data, &message.text, candidate)
            })
            .collect();
        let compact = w.viewport_size().width < px(1200.);
        if compact && self.inspector && !self.compact_reader_allowed(cx) {
            self.status = "Finish the current details draft before opening the reader.".into();
            cx.notify();
            return false;
        }
        let return_focus = self
            .direct_reader
            .as_ref()
            .and_then(|r| r.return_focus.clone())
            .or_else(|| w.focused(cx));
        let id = Id::new_v4();
        let focus = cx.focus_handle();
        self.invalidate_profile_switch_route();
        self.direct_reader_compact = compact;
        self.direct_reader = Some(DirectReader {
            id,
            pin: pin.clone(),
            mode: ReaderMode::Layout,
            focus: focus.clone(),
            return_focus,
            scroll: ScrollHandle::new(),
            last_body_mode: ReaderMode::Layout,
            links_scroll: ScrollHandle::new(),
            links_generation: Id::new_v4(),
            links,
            #[cfg(all(target_os = "linux", feature = "portal-open"))]
            open_allowed,
            #[cfg(all(target_os = "linux", feature = "portal-open"))]
            open_origins: self.reader_open_origins(),
            #[cfg(all(target_os = "linux", feature = "portal-open"))]
            open_generation: Id::new_v4(),
            #[cfg(all(target_os = "linux", feature = "portal-open"))]
            open_search: self.reader_open_search(pin.account_id(), cx),
            #[cfg(all(target_os = "linux", feature = "portal-open"))]
            opening_link: None,
            expanded: None,
            exporting: None,
            export_generation: Id::new_v4(),
        });
        let weak = cx.weak_entity();
        w.defer(cx, move |w, cx| {
            if weak.upgrade().is_some_and(|e| {
                e.read(cx)
                    .direct_reader
                    .as_ref()
                    .is_some_and(|r| r.id == id)
            }) && !w.has_active_dialog(cx)
                && !w.has_active_sheet(cx)
            {
                focus.focus(w, cx);
            }
        });
        cx.notify();
        true
    }
    pub(super) fn invalidate_direct_reader(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        #[cfg(all(target_os = "linux", feature = "portal-open"))]
        self.invalidate_reader_link_open(w, cx);
        #[cfg(all(target_os = "linux", feature = "portal-open"))]
        let owned_link = self.owns_reader_link_dialog();
        #[cfg(not(all(target_os = "linux", feature = "portal-open")))]
        let owned_link = false;
        let owned_export = self.direct_reader.as_ref().is_some_and(|r| {
            r.exporting.as_ref().is_some_and(|export| {
                export.navigation == self.profile_switch_route_generation
                    && self.selected_export_matches_reader(export.handle, &r.pin)
            })
        });
        if self.direct_reader.as_ref().is_some_and(|r| {
            self.resolve_current_direct_row(&r.pin, cx).is_none()
                || (self.direct_reader_compact
                    && self.inspector
                    && !self.compact_reader_allowed(cx))
                || (r.expanded.is_none() && w.has_active_dialog(cx) && !owned_export && !owned_link)
                || w.has_active_sheet(cx)
                || r.expanded.as_ref().is_some_and(|expanded| {
                    self.profile_switch_route_generation != expanded.navigation
                        || self.workbench_page != WorkbenchPage::Chat
                        || w.has_active_prompt()
                        || !w.has_active_dialog(cx)
                })
        }) {
            self.discard_direct_reader(w, cx);
        } else if !owned_export && let Some(reader) = self.direct_reader.as_mut() {
            reader.exporting = None;
        }
    }
    pub(super) fn discard_direct_reader(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(reader) = self.direct_reader.take() {
            #[cfg(all(target_os = "linux", feature = "portal-open"))]
            if let Some(link) = reader.opening_link {
                link.cancel();
                w.close_dialog_by_id(link.handle, cx);
            }
            if let Some(expanded) = reader.expanded {
                w.close_dialog_by_id(expanded.handle, cx);
            }
        }
    }
    pub(super) fn close_current_direct_reader(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.direct_reader.as_ref().map(|r| r.id) {
            self.close_direct_reader(id, w, cx);
        }
    }
    fn close_direct_reader(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if self.direct_reader.as_ref().is_none_or(|r| r.id != id) {
            return;
        }
        let Some(reader) = self.direct_reader.take() else {
            return;
        };
        #[cfg(all(target_os = "linux", feature = "portal-open"))]
        if let Some(link) = reader.opening_link {
            link.cancel();
            w.close_dialog_by_id(link.handle, cx);
        }
        if let Some(expanded) = reader.expanded {
            w.close_dialog_by_id(expanded.handle, cx);
        }
        if reader.focus.contains_focused(w, cx) {
            let fallback = self.shortcut_focus.clone();
            let prior = reader.return_focus;
            w.defer(cx, move |w, cx| {
                if !w.has_active_dialog(cx) && !w.has_active_sheet(cx) {
                    prior
                        .filter(|focus| focus.is_rendered(w))
                        .unwrap_or(fallback)
                        .focus(w, cx);
                }
            });
        }
        cx.notify();
    }
    fn set_direct_reader_mode(
        &mut self,
        id: Id,
        mode: ReaderMode,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if w.has_active_dialog(cx) || w.has_active_sheet(cx) || w.has_active_prompt() {
            return;
        }
        if self.direct_reader.as_ref().is_none_or(|r| {
            r.id != id
                || r.expanded.is_some()
                || r.exporting.is_some()
                || self.resolve_current_direct_row(&r.pin, cx).is_none()
        }) {
            return;
        }
        if let Some(reader) = self.direct_reader.as_mut()
            && reader.mode.change(
                mode,
                &mut reader.last_body_mode,
                &reader.scroll,
                &reader.links_scroll,
                &mut reader.links_generation,
            )
        {
            cx.notify();
        }
    }
    fn copy_direct_reader(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(pin) = self
            .direct_reader
            .as_ref()
            .filter(|r| r.id == id)
            .map(|r| r.pin.clone())
        {
            self.copy_direct_message(&pin, w, cx);
        }
    }
    /// Only the exact reader that painted the action may start a new
    /// selected export. This is not approval to export, copy, or save yet.
    pub(super) fn reader_export_source_current(
        &self,
        origin: ReaderExportOrigin,
        pin: &DirectCopyPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(reader) = self.direct_reader.as_ref().filter(|r| {
            r.id == origin.reader
                && r.pin == *pin
                && r.exporting.is_none()
                && r.export_generation == origin.generation
        }) else {
            return false;
        };
        if self.profile_switch_route_generation != origin.navigation
            || self.workbench_page != WorkbenchPage::Chat
            || w.has_active_prompt()
            || w.has_active_sheet(cx)
            || self.resolve_current_direct_row(pin, cx).is_none()
        {
            return false;
        }
        match origin.expanded {
            Some(handle) => self.expanded_reader_action_ok(origin.reader, handle, w, cx),
            None => {
                reader.expanded.is_none()
                    && !w.has_active_dialog(cx)
                    && reader.focus.contains_focused(w, cx)
            }
        }
    }
    /// The selected-export entry calls this only after all candidate IDs,
    /// revisions and labels were prepared successfully. Retire *only* the
    /// exact owned expanded modal; its side reader remains in place.
    pub(super) fn retire_reader_for_export(
        &mut self,
        origin: ReaderExportOrigin,
        pin: &DirectCopyPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.reader_export_source_current(origin, pin, w, cx) {
            return false;
        }
        if let Some(reader) = self.direct_reader.as_mut() {
            reader.export_generation = Id::new_v4();
            if origin.expanded.is_some() {
                reader.expanded = None;
            }
        }
        if let Some(handle) = origin.expanded {
            w.close_dialog_by_id(handle, cx);
        }
        true
    }
    fn open_reader_export(
        &mut self,
        origin: ReaderExportOrigin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(pin) = self
            .direct_reader
            .as_ref()
            .filter(|r| r.id == origin.reader)
            .map(|r| r.pin.clone())
        else {
            return false;
        };
        if !self.reader_export_source_current(origin, &pin, w, cx) {
            return false;
        }
        let Some(handle) = self.open_selected_export_from_reader(&pin, origin, w, cx) else {
            return false;
        };
        if let Some(reader) = self
            .direct_reader
            .as_mut()
            .filter(|r| r.id == origin.reader && r.pin == pin)
        {
            reader.exporting = Some(ReaderExportOwnership {
                handle,
                navigation: origin.navigation,
            });
        }
        cx.notify();
        true
    }
    fn expanded_reader_current(&self, id: Id, handle: DialogId, cx: &App) -> bool {
        self.direct_reader.as_ref().is_some_and(|reader| {
            reader.id == id
                && reader.expanded.as_ref().is_some_and(|expanded| {
                    expanded.handle == handle
                        && expanded.navigation == self.profile_switch_route_generation
                })
                && self.workbench_page == WorkbenchPage::Chat
                && self.resolve_current_direct_row(&reader.pin, cx).is_some()
        })
    }
    fn open_expanded_reader(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || w.has_active_prompt()
            || self.workbench_page != WorkbenchPage::Chat
        {
            return false;
        }
        let Some((mode, last_body_mode)) = self
            .direct_reader
            .as_ref()
            .filter(|r| {
                r.id == id
                    && r.expanded.is_none()
                    && self.resolve_current_direct_row(&r.pin, cx).is_some()
            })
            .map(|r| (r.mode, r.last_body_mode))
        else {
            return false;
        };
        let weak = cx.weak_entity();
        let cell = std::rc::Rc::new(std::cell::Cell::new(None));
        let dialog_id = cell.clone();
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let Some(handle) = dialog_id.get() else {
                return dialog;
            };
            let height = (window.viewport_size().height - window.rem_size() * 11.).max(px(120.));
            let body = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    if !v.expanded_reader_current(id, handle, cx) {
                        return div().into_any_element();
                    }
                    v.expanded_reader_body(id, handle, height, cx)
                })
            });
            let close = weak.clone();
            dialog
                .title("Message reader")
                .width((window.viewport_size().width - window.rem_size() * 4.).max(px(280.)))
                .max_w(window.rem_size() * 68.)
                .overlay_closable(false)
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _, app| {
                    let _ = close.update(app, |v, cx| {
                        if let Some(reader) = v.direct_reader.as_mut().filter(|r| {
                            r.id == id && r.expanded.as_ref().is_some_and(|e| e.handle == handle)
                        }) {
                            #[cfg(all(target_os = "linux", feature = "portal-open"))]
                            if let Some(link) = reader.opening_link.as_ref() {
                                link.cancel();
                            }
                            reader.expanded = None;
                            reader.export_generation = Id::new_v4();
                            cx.notify();
                        }
                    });
                })
        });
        cell.set(Some(handle));
        // GPUI Kit synchronously focuses this new dialog's container on
        // open and safely advances its own initial focus only when still
        // topmost. Never issue an application-deferred focus request.
        let Some(dialog_focus) = w.focused(cx) else {
            w.close_dialog_by_id(handle, cx);
            return false;
        };
        let reader = self
            .direct_reader
            .as_mut()
            .expect("exact reader validated before opening");
        reader.export_generation = Id::new_v4();
        reader.expanded = Some(ExpandedReader {
            handle,
            navigation: self.profile_switch_route_generation,
            mode,
            dialog_focus,
            scroll: ScrollHandle::new(),
            last_body_mode,
            links_scroll: ScrollHandle::new(),
            links_generation: Id::new_v4(),
        });
        cx.notify();
        true
    }
    fn expanded_reader_action_ok(
        &self,
        id: Id,
        handle: DialogId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.expanded_reader_current(id, handle, cx)
            && w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
            && !w.has_active_prompt()
            && self
                .direct_reader
                .as_ref()
                .and_then(|reader| reader.expanded.as_ref())
                .is_some_and(|e| e.dialog_focus.contains_focused(w, cx))
    }
    fn set_expanded_reader_mode(
        &mut self,
        id: Id,
        handle: DialogId,
        mode: ReaderMode,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.expanded_reader_action_ok(id, handle, w, cx) {
            return;
        }
        if let Some(expanded) = self
            .direct_reader
            .as_mut()
            .and_then(|r| r.expanded.as_mut())
            && expanded.mode.change(
                mode,
                &mut expanded.last_body_mode,
                &expanded.scroll,
                &expanded.links_scroll,
                &mut expanded.links_generation,
            )
        {
            cx.notify();
        }
    }
    fn copy_expanded_reader(
        &mut self,
        id: Id,
        handle: DialogId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.expanded_reader_action_ok(id, handle, w, cx) {
            return false;
        }
        let Some(text) = self
            .direct_reader
            .as_ref()
            .and_then(|r| self.resolve_current_direct_row(&r.pin, cx))
            .map(|m| m.text.clone())
        else {
            return false;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.status = "Message copied locally".into();
        cx.notify();
        true
    }
    /// The link is only a locally copied literal. Require the exact reader,
    /// visible full message, navigation, owned focus, mode generation and
    /// candidate slot/spelling to still be current synchronously.
    fn copy_reader_link(
        &mut self,
        action: &ReaderLinkAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(reader) = self.direct_reader.as_ref().filter(|reader| {
            reader.id == action.origin.reader
                && reader.links.get(action.slot) == Some(&action.candidate)
        }) else {
            return false;
        };
        let mode_current = match action.origin.expanded {
            Some(handle) => reader.expanded.as_ref().is_some_and(|expanded| {
                expanded.handle == handle
                    && expanded.mode == ReaderMode::Links
                    && expanded.links_generation == action.generation
            }),
            None => {
                reader.mode == ReaderMode::Links && reader.links_generation == action.generation
            }
        };
        if !mode_current || !self.reader_export_source_current(action.origin, &reader.pin, w, cx) {
            return false;
        }
        let Some(text) = self
            .resolve_current_direct_row(&reader.pin, cx)
            .and_then(|message| resolve_web_link(&message.text, &action.candidate))
            .map(str::to_owned)
        else {
            return false;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.status = "Web link copied locally; not opened.".into();
        cx.notify();
        true
    }
    fn reader_links_body(
        &self,
        reader: &DirectReader,
        origin: ReaderExportOrigin,
        generation: Id,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let prefix = if origin.expanded.is_some() {
            "expanded-reader"
        } else {
            "direct-reader"
        };
        let mut body = v_flex()
            .id(SharedString::from(format!("{prefix}-links-body")))
            .min_w_0()
            .gap_2()
            .child(div().text_xs().text_color(cx.theme().muted_foreground)
                .child(if cfg!(all(target_os="linux",feature="portal-open")) {
                    "Up to 16 plain web links. Copy the literal URL. Eligible links require review before opening."
                }else{"Up to 16 plain web links. Copy the literal URL; nothing is opened or fetched."}));
        if reader.links.is_empty() {
            body = body.child(
                div()
                    .text_sm()
                    .child("No eligible plain web links in this message."),
            );
        }
        for (slot, candidate) in reader.links.iter().enumerate() {
            let action = ReaderLinkAction {
                origin,
                generation,
                slot,
                candidate: candidate.clone(),
            };
            let destination = candidate.destination().to_owned();
            #[cfg(all(target_os = "linux", feature = "portal-open"))]
            let open = self.reader_link_open_action(reader, action.clone(), cx);
            let row = h_flex()
                .min_w_0()
                .gap_2()
                .items_start()
                .flex_shrink_0()
                .child(
                    div()
                        .id(SharedString::from(format!("{prefix}-link-{slot}")))
                        .flex_1()
                        .min_w_0()
                        .overflow_x_scroll()
                        .font_family("monospace")
                        .text_sm()
                        .whitespace_nowrap()
                        .child(destination.clone().test_text(destination))
                        .test_support(),
                )
                .child(
                    Button::new(SharedString::from(format!("{prefix}-link-copy-{slot}")))
                        .small()
                        .ghost()
                        .compact()
                        .icon(gpui_kit::assets::IconName::Copy)
                        .label("Copy")
                        .accessibility_label(format!("Copy web link {}", slot + 1))
                        .tooltip("Copy only this literal web link; not opened")
                        .on_click(cx.listener(move |v, _, w, cx| {
                            v.copy_reader_link(&action, w, cx);
                        })),
                );
            #[cfg(all(target_os = "linux", feature = "portal-open"))]
            let row = row.when_some(open, |r, action| {
                r.child(
                    Button::new(SharedString::from(format!("{prefix}-link-open-{slot}")))
                        .small()
                        .ghost()
                        .compact()
                        .label("Open…")
                        .accessibility_label(format!("Review opening web link {}", slot + 1))
                        .tooltip("Review before asking the system to open this literal URL")
                        .on_click(cx.listener(move |v, _, w, cx| {
                            v.open_reader_link(&action, w, cx);
                        })),
                )
            });
            body = body.child(row);
        }
        body.test_support().into_any_element()
    }
    fn expanded_reader_body(
        &self,
        id: Id,
        handle: DialogId,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(reader) = self.direct_reader.as_ref() else {
            return div().into_any_element();
        };
        let Some(expanded) = reader.expanded.as_ref() else {
            return div().into_any_element();
        };
        let Some(message) = self.resolve_current_direct_row(&reader.pin, cx) else {
            return div().into_any_element();
        };
        let mode = expanded.mode;
        let export_origin = ReaderExportOrigin {
            reader: id,
            expanded: Some(handle),
            navigation: expanded.navigation,
            generation: reader.export_generation,
        };
        let tokens = cx.theme().color_tokens();
        let body = match mode {
            ReaderMode::Layout => div()
                .id("expanded-reader-layout-body")
                .min_w_0()
                .child(conclave_markdown::render(
                    &message.text,
                    tokens,
                    tokens.foreground,
                ))
                .test_support()
                .into_any_element(),
            ReaderMode::Source => div()
                .id("expanded-reader-source-body")
                .min_w_0()
                .font_family("monospace")
                .text_sm()
                .whitespace_normal()
                .child(message.text.clone().test_text(message.text.clone()))
                .test_support()
                .into_any_element(),
            ReaderMode::Links => {
                self.reader_links_body(reader, export_origin, expanded.links_generation, cx)
            }
        };
        v_flex()
            .id("expanded-reader")
            .h(height)
            .min_h_0()
            .min_w_0()
            .gap_2()
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .flex_shrink_0()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title(&message.text)),
                    )
                    .child(
                        TabBar::new("expanded-reader-mode")
                            .segmented()
                            .small()
                            .last_empty_space(div())
                            .selected_index(mode.index())
                            .child(
                                Tab::new().aria_label("Layout").child(
                                    div()
                                        .id("expanded-reader-layout")
                                        .child("Layout")
                                        .test_support(),
                                ),
                            )
                            .child(
                                Tab::new().aria_label("Source").child(
                                    div()
                                        .id("expanded-reader-source")
                                        .child("Source")
                                        .test_support(),
                                ),
                            )
                            .child(
                                Tab::new().aria_label("Links").child(
                                    div()
                                        .id("expanded-reader-links")
                                        .child("Links")
                                        .test_support(),
                                ),
                            )
                            .on_click(cx.listener(move |v, index: &usize, w, cx| match index {
                                0 => v.set_expanded_reader_mode(
                                    id,
                                    handle,
                                    ReaderMode::Layout,
                                    w,
                                    cx,
                                ),
                                1 => v.set_expanded_reader_mode(
                                    id,
                                    handle,
                                    ReaderMode::Source,
                                    w,
                                    cx,
                                ),
                                2 => {
                                    v.set_expanded_reader_mode(id, handle, ReaderMode::Links, w, cx)
                                }
                                _ => {}
                            })),
                    )
                    .child(
                        Button::new("expanded-reader-copy")
                            .small()
                            .ghost()
                            .icon(gpui_kit::assets::IconName::Copy)
                            .tooltip("Copy exact message")
                            .accessibility_label("Copy exact message")
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.copy_expanded_reader(id, handle, w, cx);
                            })),
                    )
                    .child(
                        Button::new("expanded-reader-export")
                            .small()
                            .ghost()
                            .icon(gpui_kit::assets::IconName::Download)
                            .label("Export…")
                            .tooltip("Review local export of this message")
                            .accessibility_label("Export message")
                            .on_click(cx.listener(move |v, _, w, cx| {
                                v.open_reader_export(export_origin, w, cx);
                            })),
                    ),
            )
            .child(
                div()
                    .id("expanded-reader-scroll")
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .overflow_y_scroll()
                    .track_scroll(if mode == ReaderMode::Links {
                        &expanded.links_scroll
                    } else {
                        &expanded.scroll
                    })
                    .p_2()
                    .child(body)
                    .test_support(),
            )
            .test_support()
            .into_any_element()
    }
    pub(super) fn direct_reader_panel(
        &self,
        reader: &DirectReader,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let id = reader.id;
        let wrapped_header = reader_header_wrap(
            window.viewport_size().width,
            window.rem_size(),
            sidebar_lane_width(self.sidebar_collapsed),
            if self.details_visible() {
                details_lane_width(self.direct_reader_compact)
            } else {
                px(0.)
            },
        );
        let export_origin = ReaderExportOrigin {
            reader: id,
            expanded: None,
            navigation: self.profile_switch_route_generation,
            generation: reader.export_generation,
        };
        let message = self.resolve_current_direct_row(&reader.pin, cx);
        let name = message.map_or_else(|| "Article / Markdown".into(), |m| title(&m.text));
        let source = message.map(|m| m.text.as_str());
        let mode = reader.mode;
        let tokens = cx.theme().color_tokens();
        let body = source.map(|text| match mode {
            ReaderMode::Layout => div()
                .id("direct-reader-layout-body")
                .min_w_0()
                .child(conclave_markdown::render(text, tokens, tokens.foreground))
                .test_support()
                .into_any_element(),
            ReaderMode::Source => div()
                .id("direct-reader-source-body")
                .min_w_0()
                .font_family("monospace")
                .text_sm()
                .whitespace_normal()
                .child(text.to_owned().test_text(text.to_owned()))
                .test_support()
                .into_any_element(),
            ReaderMode::Links => {
                self.reader_links_body(reader, export_origin, reader.links_generation, cx)
            }
        });
        let title_bar = v_flex()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(name),
            )
            .child(
                div()
                    .text_xs()
                    .truncate()
                    .text_color(cx.theme().muted_foreground)
                    .child("Article / Markdown"),
            );
        let tools = h_flex()
            .flex_shrink_0()
            .gap_1()
            .items_center()
            .child(
                TabBar::new("direct-reader-mode")
                    .segmented()
                    .small()
                    .last_empty_space(div())
                    .selected_index(mode.index())
                    .child(
                        Tab::new().aria_label("Layout").child(
                            div()
                                .id("direct-reader-layout")
                                .child("Layout")
                                .test_support(),
                        ),
                    )
                    .child(
                        Tab::new().aria_label("Source").child(
                            div()
                                .id("direct-reader-source")
                                .child("Source")
                                .test_support(),
                        ),
                    )
                    .child(
                        Tab::new().aria_label("Links").child(
                            div()
                                .id("direct-reader-links")
                                .child("Links")
                                .test_support(),
                        ),
                    )
                    .on_click(cx.listener(move |v, index: &usize, w, cx| match *index {
                        0 => v.set_direct_reader_mode(id, ReaderMode::Layout, w, cx),
                        1 => v.set_direct_reader_mode(id, ReaderMode::Source, w, cx),
                        2 => v.set_direct_reader_mode(id, ReaderMode::Links, w, cx),
                        _ => {}
                    })),
            )
            .child(
                Button::new("direct-reader-copy")
                    .small()
                    .ghost()
                    .icon(gpui_kit::assets::IconName::Copy)
                    .tooltip("Copy exact message")
                    .accessibility_label("Copy exact message")
                    .disabled(message.is_none())
                    .on_click(cx.listener(move |v, _, w, cx| v.copy_direct_reader(id, w, cx))),
            )
            .child(
                Button::new("direct-reader-export")
                    .small()
                    .ghost()
                    .icon(gpui_kit::assets::IconName::Download)
                    .tooltip("Export message…")
                    .accessibility_label("Export message")
                    .disabled(
                        message.is_none()
                            || reader.expanded.is_some()
                            || reader.exporting.is_some(),
                    )
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.open_reader_export(export_origin, w, cx);
                    })),
            )
            .child(
                Button::new("direct-reader-expand")
                    .small()
                    .ghost()
                    .compact()
                    .label("Expand")
                    .tooltip("Open in a larger dialog")
                    .accessibility_label("Expand message reader")
                    .disabled(message.is_none() || reader.expanded.is_some())
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.open_expanded_reader(id, w, cx);
                    })),
            );
        let close = Button::new("direct-reader-close")
            .small()
            .ghost()
            .compact()
            .label("×")
            .tooltip("Close reader")
            .accessibility_label("Close reader")
            .on_click(cx.listener(move |v, _, w, cx| {
                if !w.has_active_dialog(cx) && !w.has_active_sheet(cx) {
                    v.close_direct_reader(id, w, cx)
                }
            }));
        let header = if wrapped_header {
            v_flex()
                .id("direct-reader-header")
                .w_full()
                .min_w_0()
                .flex_shrink_0()
                .gap_1()
                .px_2()
                .py_1()
                .border_b_1()
                .border_color(cx.theme().border)
                .child(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .min_h(rems(2.5))
                        .items_center()
                        .gap_2()
                        .child(title_bar)
                        .child(close.flex_shrink_0()),
                )
                .child(tools.w_full().min_w_0().flex_wrap())
                .test_support()
        } else {
            h_flex()
                .id("direct-reader-header")
                .min_h(rems(3.25))
                .flex_shrink_0()
                .items_center()
                .gap_2()
                .px_2()
                .border_b_1()
                .border_color(cx.theme().border)
                .child(title_bar)
                .child(tools.child(close))
                .test_support()
        };
        v_flex()
            .id("direct-reader-panel")
            .role(gpui_kit::Role::Pane)
            .aria_label("Message reader")
            .track_focus(&reader.focus)
            .key_context("ConclaveDirectReader")
            .on_action(cx.listener(move |v, _: &CloseDirectReader, w, cx| {
                if !w.has_active_dialog(cx) && !w.has_active_sheet(cx) {
                    v.close_direct_reader(id, w, cx)
                }
            }))
            .w(relative(READER_WIDTH_FRACTION))
            .min_w(rems(READER_MIN_REMS))
            .max_w(rems(READER_MAX_REMS))
            .h_full()
            .min_h_0()
            .flex_shrink_0()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .border_l_1()
            .border_color(cx.theme().border)
            .child(header)
            .child(
                div()
                    .id("direct-reader-scroll")
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .overflow_y_scroll()
                    .track_scroll(if mode == ReaderMode::Links {
                        &reader.links_scroll
                    } else {
                        &reader.scroll
                    })
                    .p_3()
                    .when_some(body, |p, body| p.child(body))
                    .test_support(),
            )
            .test_support()
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
pub(super) fn assert_reader_header_geometry(window: &Window) {
    use gpui_kit::test::TestWindowExt;
    let panel = window.find("direct-reader-panel").bounds();
    let header = window.find("direct-reader-header").bounds();
    let viewport = Bounds {
        origin: point(px(0.), px(0.)),
        size: window.viewport_size(),
    };
    for id in [
        "direct-reader-layout",
        "direct-reader-source",
        "direct-reader-links",
        "direct-reader-copy",
        "direct-reader-export",
        "direct-reader-expand",
        "direct-reader-close",
    ] {
        let element = window.find(id);
        let bounds = element.bounds();
        assert!(element.visible(), "{id} not visible");
        assert!(bounds.size.width > px(0.) && bounds.size.height > px(0.));
        for outer in [header, panel, viewport] {
            assert!(
                bounds.left() >= outer.left()
                    && bounds.right() <= outer.right()
                    && bounds.top() >= outer.top()
                    && bounds.bottom() <= outer.bottom(),
                "reader control {id} escapes actual bounds: {bounds:?} not contained in {outer:?}"
            );
        }
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::{
        base::test_support::texts,
        component::{Theme, ThemeMode},
        test::TestWindowExt,
    };
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn reader_header_uses_actual_shell_lanes_and_rem_scale() {
        let rem = px(16.);
        assert!(!reader_header_wrap(
            px(1440.),
            rem,
            sidebar_lane_width(false),
            details_lane_width(false)
        ));
        assert!(reader_header_wrap(
            px(1200.),
            rem,
            sidebar_lane_width(false),
            details_lane_width(false)
        ));
        assert!(reader_header_wrap(
            px(1024.),
            rem,
            sidebar_lane_width(false),
            px(0.)
        ));
        assert!(reader_header_wrap(
            px(960.),
            rem,
            sidebar_lane_width(false),
            px(0.)
        ));
        assert!(!reader_header_wrap(
            px(1024.),
            rem,
            sidebar_lane_width(true),
            px(0.)
        ));
        assert!(!reader_header_wrap(
            px(1320.),
            rem,
            sidebar_lane_width(true),
            details_lane_width(false)
        ));
        assert!(reader_header_wrap(
            px(1320.),
            rem,
            sidebar_lane_width(false),
            details_lane_width(false)
        ));
        assert!(reader_header_wrap(
            px(1440.),
            px(18.),
            sidebar_lane_width(false),
            details_lane_width(false)
        ));
    }

    #[::core::prelude::v1::test]
    fn native_reader_header_reflow_with_inspector_rail_and_resize() {
        std::thread::Builder::new()
            .name("reader-header-reflow".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise_header_reflow)
            .unwrap()
            .join()
            .unwrap();
    }
    fn exercise_header_reflow() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut data = Snapshot::default();
        let mut account = Account::new(
            "Reader reflow fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some("reflow-profile".into());
        account.remote_room = Some("reflow-room".into());
        let aid = account.id;
        data.add_account(account).unwrap();
        let row = data
            .append(
                aid,
                Message::new(
                    Role::Assistant,
                    "# Local report\n\n[Reference](https://example.invalid/local)".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        store.save(&data).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
        let mut app = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        app.update(gpui_kit::init);
        app.update(|cx| {
            Theme::change(ThemeMode::Light, None, cx);
            bind_navigation_keys(cx);
        });
        let opening = app.update(move |cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(px(1200.), px(768.)),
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
        app.run_until_parked();
        let handle = app.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        app.update_window(handle, |_, w, cx| {
            w.set_view_retention(false);
            w.render_frame(cx);
            w.click(SharedString::from(format!("account-{aid}")), cx);
            w.render_frame(cx);
            assert!(w.find("workbench-container").visible());
            w.click(SharedString::from(format!("direct-read-message-{row}")), cx);
        })
        .unwrap();
        app.run_until_parked();
        let reader = app
            .update_window(handle, |_, w, cx| {
                w.render_frame(cx);
                assert!(w.find("workbench-container").visible());
                assert_reader_header_geometry(w);
                assert!(
                    w.find("direct-reader-close").bounds().bottom()
                        <= w.find("direct-reader-layout").bounds().top()
                );
                let id = view.read(cx).direct_reader.as_ref().unwrap().id;
                w.click("sidebar-collapse", cx);
                w.render_frame(cx);
                assert!(w.find("sidebar-collapsed-rail").visible());
                assert_reader_header_geometry(w);
                // The headless platform records bounds; deliver the public
                // bounds-changed callback just as a compositor would.
                w.resize(size(px(1320.), px(768.)));
                w.bounds_changed(cx);
                w.render_frame(cx);
                id
            })
            .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(w.viewport_size(), size(px(1320.), px(768.)));
            assert!(w.find("workbench-container").visible());
            assert!(w.find("sidebar-collapsed-rail").visible());
            assert_eq!(view.read(cx).direct_reader.as_ref().unwrap().id, reader);
            assert_reader_header_geometry(w);
            // Rail plus the wider viewport restores the original single line.
            let close = w.find("direct-reader-close").bounds();
            let tab = w.find("direct-reader-layout").bounds();
            assert!(close.center().y >= tab.top() && close.center().y <= tab.bottom());
            w.click("sidebar-expand", cx);
            w.render_frame(cx);
            assert_reader_header_geometry(w);
            assert!(
                w.find("direct-reader-close").bounds().bottom()
                    <= w.find("direct-reader-layout").bounds().top()
            );
            w.resize(size(px(960.), px(768.)));
            w.bounds_changed(cx);
            w.render_frame(cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(w.viewport_size(), size(px(960.), px(768.)));
            assert!(w.try_find("workbench-container").is_none());
            assert_eq!(view.read(cx).direct_reader.as_ref().unwrap().id, reader);
            assert_reader_header_geometry(w);
            w.click("direct-reader-close", cx);
            w.render_frame(cx);
            assert!(view.read(cx).direct_reader.is_none());
            assert!(w.try_find("direct-reader-panel").is_none());
            assert!(w.find("workbench-container").visible());
            assert!(view.read(cx).inspector);
        })
        .unwrap();
    }

    #[::core::prelude::v1::test]
    fn native_direct_reader_sibling_layout_exact_scope_short_and_retained() {
        for (width, height, retained) in [(1440., 900., false), (1024., 768., true)] {
            std::thread::Builder::new()
                .name(format!("direct-reader-{width}"))
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise(width, height, retained))
                .unwrap()
                .join()
                .unwrap();
        }
    }
    fn link_action_fixture(view: &View, expanded: bool, slot: usize) -> ReaderLinkAction {
        let reader = view.direct_reader.as_ref().unwrap();
        let (handle, generation) = if expanded {
            let modal = reader.expanded.as_ref().unwrap();
            (Some(modal.handle), modal.links_generation)
        } else {
            (None, reader.links_generation)
        };
        ReaderLinkAction {
            origin: ReaderExportOrigin {
                reader: reader.id,
                expanded: handle,
                navigation: view.profile_switch_route_generation,
                generation: reader.export_generation,
            },
            generation,
            slot,
            candidate: reader.links[slot].clone(),
        }
    }
    fn exercise(width: f32, height: f32, retained: bool) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut state = Snapshot::default();
        let mut a = Account::new(
            "Reader fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        a.remote_profile = Some("reader-profile".into());
        a.remote_room = Some("reader-room".into());
        let account = a.id;
        state.add_account(a).unwrap();
        let user = state
            .append(
                account,
                Message::new(Role::User, "User-only row".into(), None, Delivery::Accepted).unwrap(),
            )
            .unwrap();
        let text = format!(
            "# Exact reader report\n\n**Literal content** [not fetched](https://example.invalid/no-request)\n\n[other label](https://example.invalid/another) [signed](https://example.invalid/download?signature=synthetic)\n\n{}",
            "Local line with text and @mention.\n".repeat(90)
        );
        let message = state
            .append(
                account,
                Message::new(Role::Assistant, text.clone(), None, Delivery::Accepted).unwrap(),
            )
            .unwrap();
        let other = state
            .append(
                account,
                Message::new(
                    Role::Assistant,
                    "Unknown row".into(),
                    None,
                    Delivery::Unknown,
                )
                .unwrap(),
            )
            .unwrap();
        if retained {
            for i in 0..=virtual_direct::VIRTUAL_THRESHOLD {
                state
                    .append(
                        account,
                        Message::new(
                            Role::Assistant,
                            format!("Earlier {i}"),
                            None,
                            Delivery::Accepted,
                        )
                        .unwrap(),
                    )
                    .unwrap();
            }
        }
        store.save(&state).unwrap();
        let before = std::fs::read(&path).unwrap();
        let cell = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = cell.clone();
        let mut cx = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        cx.update(|cx| {
            Theme::change(ThemeMode::Light, None, cx);
            bind_navigation_keys(cx);
        });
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
                    let v = cx.new(move |cx| View::new(store, state, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        cx.run_until_parked();
        let handle = cx.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        let read = SharedString::from(format!("direct-read-message-{message}"));
        let pin = cx
            .update_window(handle, |_, w, cx| {
                w.set_view_retention(false);
                w.render_frame(cx);
                w.click(SharedString::from(format!("account-{account}")), cx);
                w.render_frame(cx);
                assert_eq!(view.read(cx).virtual_direct.is_some(), retained);
                view.update(cx, |v, cx| {
                    v.toggle_direct_search(account, w, cx);
                    v.direct_search_query
                        .update(cx, |input, cx| input.set_value("User-only row", w, cx));
                    v.direct_search_changed(cx);
                });
                w.render_frame(cx);
                view.update(cx, |v, cx| v.toggle_direct_search(account, w, cx));
                w.render_frame(cx);
                assert!(w.find("workbench-container").visible());
                for id in [user, other] {
                    assert!(
                        w.try_find(SharedString::from(format!("direct-read-message-{id}")))
                            .is_none()
                    );
                }
                let pin = view.update(cx, |v, cx| {
                    v.direct_copy_action(account, cx)
                        .unwrap()
                        .pin(
                            v.data
                                .messages(account)
                                .iter()
                                .find(|m| m.id == message)
                                .unwrap(),
                        )
                        .unwrap()
                });
                // The retained timeline follows the tail; if the long row has
                // expanded beyond it, actual scroll reaches the footer.
                for _ in 0..12 {
                    if w.try_find(read.clone()).is_some_and(|row| row.visible()) {
                        break;
                    }
                    w.scroll(
                        "messages",
                        ScrollDelta::Pixels(point(px(0.), px(-400.))),
                        cx,
                    );
                }
                assert!(w.find(read.clone()).visible());
                assert_eq!(w.find(read.clone()).label(), Some("Read in side panel"));
                w.click(read.clone(), cx);
                pin
            })
            .unwrap();
        cx.run_until_parked();
        let reader_id = cx
            .update_window(handle, |_, w, cx| {
                w.render_frame(cx);
                assert!(w.find("direct-reader-panel").visible());
                assert!(w.find("direct-reader-layout-body").visible());
                assert!(w.find("direct-reader-close").visible());
                assert_reader_header_geometry(w);
                let reader = w.find("direct-reader-panel").bounds();
                let chat = w.find("conversation-main-chat").bounds();
                assert!(chat.origin.x + chat.size.width <= reader.origin.x + px(1.));
                assert!(chat.size.width > px(220.));
                assert!(w.find("conversation-composer").visible());
                assert!(view.read(cx).inspector);
                if width >= 1200. {
                    let details = w.find("workbench-container").bounds();
                    assert!(reader.origin.x + reader.size.width <= details.origin.x + px(1.));
                } else {
                    assert!(w.try_find("workbench-container").is_none());
                }
                w.scroll(
                    "direct-reader-scroll",
                    ScrollDelta::Pixels(point(px(0.), px(-550.))),
                    cx,
                );
                assert!(
                    view.read(cx)
                        .direct_reader
                        .as_ref()
                        .unwrap()
                        .scroll
                        .offset()
                        .y
                        < px(0.)
                );
                w.click("direct-reader-source", cx);
                w.render_frame(cx);
                assert!(w.find("direct-reader-source-body").visible());
                assert!(texts(w).iter().any(|t| t.text() == text.as_str()));
                let id = view.read(cx).direct_reader.as_ref().unwrap().id;
                assert_eq!(
                    view.read(cx)
                        .direct_reader
                        .as_ref()
                        .unwrap()
                        .scroll
                        .offset()
                        .y,
                    px(0.)
                );
                w.click("direct-reader-copy", cx);
                assert_eq!(
                    cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                    Some(text.as_str())
                );
                w.scroll(
                    "direct-reader-scroll",
                    ScrollDelta::Pixels(point(px(0.), px(-240.))),
                    cx,
                );
                let body_offset = view
                    .read(cx)
                    .direct_reader
                    .as_ref()
                    .unwrap()
                    .scroll
                    .offset();
                assert!(body_offset.y < px(0.));
                w.click("direct-reader-links", cx);
                w.render_frame(cx);
                assert!(w.find("direct-reader-links-body").visible());
                assert!(w.find("direct-reader-link-copy-0").visible());
                assert!(w.find("direct-reader-link-copy-1").visible());
                assert!(w.try_find("direct-reader-link-copy-2").is_none());
                assert_eq!(view.read(cx).direct_reader.as_ref().unwrap().links.len(), 2);
                assert!(
                    texts(w)
                        .iter()
                        .any(|node| node.text() == "https://example.invalid/no-request")
                );
                assert!(
                    texts(w)
                        .iter()
                        .any(|node| node.text() == "https://example.invalid/another")
                );
                let stale = link_action_fixture(view.read(cx), false, 0);
                cx.write_to_clipboard(ClipboardItem::new_string("side-link-sentinel".into()));
                w.click("direct-reader-link-copy-0", cx);
                assert_eq!(
                    cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                    Some("https://example.invalid/no-request")
                );
                w.click("direct-reader-source", cx);
                w.render_frame(cx);
                assert_eq!(
                    view.read(cx)
                        .direct_reader
                        .as_ref()
                        .unwrap()
                        .scroll
                        .offset(),
                    body_offset
                );
                cx.write_to_clipboard(ClipboardItem::new_string("mode-sentinel".into()));
                view.update(cx, |v, cx| assert!(!v.copy_reader_link(&stale, w, cx)));
                w.click("direct-reader-links", cx);
                w.render_frame(cx);
                view.update(cx, |v, cx| assert!(!v.copy_reader_link(&stale, w, cx)));
                assert_eq!(
                    cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                    Some("mode-sentinel")
                );
                w.click("direct-reader-link-copy-1", cx);
                assert_eq!(
                    cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                    Some("https://example.invalid/another")
                );
                w.click("direct-reader-source", cx);
                w.render_frame(cx);
                assert_eq!(
                    view.read(cx)
                        .direct_reader
                        .as_ref()
                        .unwrap()
                        .scroll
                        .offset(),
                    body_offset
                );
                id
            })
            .unwrap();
        cx.run_until_parked();
        let (side_offset, modal_handle, covering, cover_focus) = cx
            .update_window(handle, |_, w, cx| {
                w.render_frame(cx);
                assert!(w.find("direct-reader-expand").visible());
                w.scroll(
                    "direct-reader-scroll",
                    ScrollDelta::Pixels(point(px(0.), px(-240.))),
                    cx,
                );
                w.render_frame(cx);
                let offset = view
                    .read(cx)
                    .direct_reader
                    .as_ref()
                    .unwrap()
                    .scroll
                    .offset();
                assert!(offset.y < px(0.));
                view.update(cx, |v, cx| {
                    v.composer
                        .update(cx, |input, cx| input.set_value("Draft stays local", w, cx))
                });
                w.render_frame(cx);
                w.click("direct-reader-expand", cx);
                let expanded = view
                    .read(cx)
                    .direct_reader
                    .as_ref()
                    .unwrap()
                    .expanded
                    .as_ref()
                    .unwrap();
                let modal_handle = expanded.handle;
                // Another dialog can be opened before the reader's first
                // paint. Its stock focus container must keep ownership.
                let covering = w.open_dialog(cx, |dialog, _, _| {
                    dialog
                        .title("Cover fixture")
                        .child(div().child("Covering dialog"))
                });
                let cover_focus = w.focused(cx).unwrap();
                (offset, modal_handle, covering, cover_focus)
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(cover_focus.contains_focused(w, cx));
            cx.write_to_clipboard(ClipboardItem::new_string("covered-sentinel".into()));
            view.update(cx, |v, cx| {
                assert!(!v.copy_expanded_reader(reader_id, modal_handle, w, cx));
                let origin = ReaderExportOrigin {
                    reader: reader_id,
                    expanded: Some(modal_handle),
                    navigation: v.profile_switch_route_generation,
                    generation: v.direct_reader.as_ref().unwrap().export_generation,
                };
                assert!(!v.open_reader_export(origin, w, cx));
                assert!(v.selected_export_dialog.is_none());
                assert!(v.direct_reader.as_ref().unwrap().expanded.is_some());
            });
            assert_eq!(
                cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                Some("covered-sentinel")
            );
            w.close_dialog_by_id(covering, cx);
            w.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(
                view.read(cx)
                    .direct_reader
                    .as_ref()
                    .unwrap()
                    .expanded
                    .as_ref()
                    .unwrap()
                    .dialog_focus
                    .contains_focused(w, cx)
            );
            let modal = w.find("expanded-reader").bounds();
            let side = w.find("direct-reader-panel").bounds();
            assert!(modal.size.width > side.size.width + px(80.));
            assert!(w.find("expanded-reader-source-body").visible());
            assert!(texts(w).iter().any(|t| t.text() == text.as_str()));
            assert!(
                view.read(cx)
                    .direct_reader
                    .as_ref()
                    .unwrap()
                    .expanded
                    .as_ref()
                    .unwrap()
                    .mode
                    == ReaderMode::Source
            );
            w.click("expanded-reader-layout", cx);
            w.render_frame(cx);
            assert!(w.find("expanded-reader-layout-body").visible());
            w.scroll(
                "expanded-reader-scroll",
                ScrollDelta::Pixels(point(px(0.), px(-320.))),
                cx,
            );
            w.render_frame(cx);
            assert!(
                view.read(cx)
                    .direct_reader
                    .as_ref()
                    .unwrap()
                    .expanded
                    .as_ref()
                    .unwrap()
                    .scroll
                    .offset()
                    .y
                    < px(0.)
            );
            cx.write_to_clipboard(ClipboardItem::new_string("sentinel".into()));
            w.click("expanded-reader-copy", cx);
            assert_eq!(
                cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                Some(text.as_str())
            );
            let expanded_offset = view
                .read(cx)
                .direct_reader
                .as_ref()
                .unwrap()
                .expanded
                .as_ref()
                .unwrap()
                .scroll
                .offset();
            w.click("expanded-reader-links", cx);
            w.render_frame(cx);
            assert!(w.find("expanded-reader-links-body").visible());
            assert!(w.find("expanded-reader-link-copy-1").visible());
            let stale = link_action_fixture(view.read(cx), true, 1);
            let cover = w.open_dialog(cx, |dialog, _, _| {
                dialog
                    .title("Link cover fixture")
                    .child(div().child("Covered"))
            });
            w.render_frame(cx);
            cx.write_to_clipboard(ClipboardItem::new_string("link-cover-sentinel".into()));
            view.update(cx, |v, cx| assert!(!v.copy_reader_link(&stale, w, cx)));
            assert_eq!(
                cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                Some("link-cover-sentinel")
            );
            w.close_dialog_by_id(cover, cx);
            w.render_frame(cx);
            w.click("expanded-reader-link-copy-1", cx);
            assert_eq!(
                cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                Some("https://example.invalid/another")
            );
            w.click("expanded-reader-layout", cx);
            w.render_frame(cx);
            assert_eq!(
                view.read(cx)
                    .direct_reader
                    .as_ref()
                    .unwrap()
                    .expanded
                    .as_ref()
                    .unwrap()
                    .scroll
                    .offset(),
                expanded_offset
            );
            w.click("expanded-reader-links", cx);
            w.render_frame(cx);
            cx.write_to_clipboard(ClipboardItem::new_string("expanded-mode-sentinel".into()));
            view.update(cx, |v, cx| assert!(!v.copy_reader_link(&stale, w, cx)));
            assert_eq!(
                cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                Some("expanded-mode-sentinel")
            );
            w.click("expanded-reader-layout", cx);
            w.render_frame(cx);
            assert_eq!(
                view.read(cx)
                    .direct_reader
                    .as_ref()
                    .unwrap()
                    .expanded
                    .as_ref()
                    .unwrap()
                    .scroll
                    .offset(),
                expanded_offset
            );
            assert_eq!(
                view.read(cx).composer.read(cx).value().as_str(),
                "Draft stays local"
            );
            // Escape dismisses only the modal, retaining underlying reader.
            w.press("escape", cx);
            w.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
        let side_origin = cx
            .update_window(handle, |_, w, cx| {
                w.render_frame(cx);
                assert!(w.try_find("expanded-reader").is_none());
                assert!(w.find("direct-reader-source-body").visible());
                let r = view.read(cx).direct_reader.as_ref().unwrap();
                assert!(r.expanded.is_none() && r.mode == ReaderMode::Source);
                assert_eq!(r.scroll.offset(), side_offset);
                assert_eq!(
                    view.read(cx).composer.read(cx).value().as_str(),
                    "Draft stays local"
                );
                cx.write_to_clipboard(ClipboardItem::new_string("sentinel-after-close".into()));
                view.update(cx, |v, cx| {
                    assert!(!v.copy_expanded_reader(reader_id, modal_handle, w, cx));
                    let old_origin = ReaderExportOrigin {
                        reader: reader_id,
                        expanded: Some(modal_handle),
                        navigation: v.profile_switch_route_generation,
                        generation: v.direct_reader.as_ref().unwrap().export_generation,
                    };
                    assert!(!v.open_reader_export(old_origin, w, cx));
                });
                assert_eq!(
                    cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                    Some("sentinel-after-close")
                );
                assert!(w.find("direct-reader-export").visible());
                let side_origin = ReaderExportOrigin {
                    reader: reader_id,
                    expanded: None,
                    navigation: view.read(cx).profile_switch_route_generation,
                    generation: view
                        .read(cx)
                        .direct_reader
                        .as_ref()
                        .unwrap()
                        .export_generation,
                };
                w.click("direct-reader-export", cx);
                side_origin
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let r = view.read(cx).direct_reader.as_ref().unwrap();
            assert_eq!(r.id, reader_id);
            let own = r.exporting.as_ref().unwrap().handle;
            assert!(view.read(cx).reader_export_fresh_fixture(own, &pin, cx));
            assert!(w.find("selected-export-dialog-body").visible());
            assert_eq!(w.find("selected-export-save").disabled(), Some(true));
            assert_eq!(r.scroll.offset(), side_offset);
            assert!(r.mode == ReaderMode::Source);
            assert_eq!(
                view.read(cx).composer.read(cx).value().as_str(),
                "Draft stays local"
            );
            assert_eq!(
                cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                Some("sentinel-after-close")
            );
            w.press("escape", cx);
            w.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let r = view.read(cx).direct_reader.as_ref().unwrap();
            assert!(r.exporting.is_none());
            assert_eq!(r.scroll.offset(), side_offset);
            assert!(w.find("direct-reader-source-body").visible());
            view.update(cx, |v, cx| {
                assert_ne!(
                    v.direct_reader.as_ref().unwrap().export_generation,
                    side_origin.generation
                );
                assert!(!v.open_reader_export(side_origin, w, cx));
                assert!(v.selected_export_dialog.is_none());
            });
            w.click("direct-reader-expand", cx);
        })
        .unwrap();
        cx.run_until_parked();
        let replaced = cx
            .update_window(handle, |_, w, cx| {
                w.render_frame(cx);
                let r = view.read(cx).direct_reader.as_ref().unwrap();
                let expanded = r.expanded.as_ref().unwrap();
                let origin = ReaderExportOrigin {
                    reader: reader_id,
                    expanded: Some(expanded.handle),
                    navigation: expanded.navigation,
                    generation: r.export_generation,
                };
                // An ambiguous unrelated candidate makes exact candidate
                // preparation fail. The existing expanded reader must remain.
                view.update(cx, |v, cx| {
                    v.data.conversations.get_mut(&account).unwrap().messages[0].id = other;
                    assert!(!v.open_reader_export(origin, w, cx));
                    assert!(v.selected_export_dialog.is_none());
                    assert_eq!(
                        v.direct_reader
                            .as_ref()
                            .unwrap()
                            .expanded
                            .as_ref()
                            .unwrap()
                            .handle,
                        origin.expanded.unwrap()
                    );
                    v.data.conversations.get_mut(&account).unwrap().messages[0].id = user;
                    cx.notify();
                });
                w.render_frame(cx);
                assert!(w.find("expanded-reader-export").visible());
                w.click("expanded-reader-export", cx);
                origin
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let r = view.read(cx).direct_reader.as_ref().unwrap();
            assert!(r.expanded.is_none());
            let own = r.exporting.as_ref().unwrap().handle;
            assert!(view.read(cx).reader_export_fresh_fixture(own, &pin, cx));
            assert!(w.try_find("expanded-reader").is_none());
            assert_eq!(r.scroll.offset(), side_offset);
            assert!(r.mode == ReaderMode::Source);
            assert_eq!(
                view.read(cx).composer.read(cx).value().as_str(),
                "Draft stays local"
            );
            view.update(cx, |v, cx| assert!(!v.open_reader_export(replaced, w, cx)));
            w.press("escape", cx);
            w.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let r = view.read(cx).direct_reader.as_ref().unwrap();
            assert!(r.exporting.is_none() && r.expanded.is_none());
            assert_eq!(r.scroll.offset(), side_offset);
            assert_eq!(
                view.read(cx).composer.read(cx).value().as_str(),
                "Draft stays local"
            );
            view.update(cx, |v, cx| {
                v.composer
                    .update(cx, |input, cx| input.set_value("", w, cx))
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            assert_reader_header_geometry(w);
            w.click("direct-reader-close", cx);
            w.render_frame(cx);
            assert!(
                w.try_find("direct-reader-panel").is_none()
                    && w.find("workbench-container").visible()
            );
            assert!(view.read(cx).inspector);
            view.update(cx, |v, cx| assert!(v.open_direct_reader(&pin, w, cx)));
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.press("escape", cx);
            w.render_frame(cx);
            assert!(view.read(cx).direct_reader.is_none());
            assert!(w.find("workbench-container").visible());
            view.update(cx, |v, cx| {
                assert!(v.open_direct_reader(&pin, w, cx));
                assert_ne!(v.direct_reader.as_ref().unwrap().id, reader_id);
                v.close_direct_reader(reader_id, w, cx);
                assert!(v.direct_reader.is_some());
                let current_id = v.direct_reader.as_ref().unwrap().id;
                v.set_direct_reader_mode(current_id, ReaderMode::Links, w, cx);
                let old_route_link = link_action_fixture(v, false, 0);
                // Navigate away and back without changing the source row. A
                // fresh reader cannot reuse a link action from the old route.
                v.navigate(Selection::Workspace, w, cx);
                assert!(v.direct_reader.is_none());
                v.navigate(Selection::Account(account), w, cx);
                let same_row = v
                    .direct_copy_action(account, cx)
                    .unwrap()
                    .pin(
                        v.data
                            .messages(account)
                            .iter()
                            .find(|m| m.id == message)
                            .unwrap(),
                    )
                    .unwrap();
                assert!(v.open_direct_reader(&same_row, w, cx));
                let current_id = v.direct_reader.as_ref().unwrap().id;
                v.set_direct_reader_mode(current_id, ReaderMode::Links, w, cx);
                cx.write_to_clipboard(ClipboardItem::new_string("route-sentinel".into()));
                assert!(!v.copy_reader_link(&old_route_link, w, cx));
                assert_eq!(
                    cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                    Some("route-sentinel")
                );
                assert!(v.open_expanded_reader(current_id, w, cx));
                let modal = v
                    .direct_reader
                    .as_ref()
                    .unwrap()
                    .expanded
                    .as_ref()
                    .unwrap()
                    .handle;
                v.set_expanded_reader_mode(current_id, modal, ReaderMode::Links, w, cx);
                let stale_link = link_action_fixture(v, true, 0);
                // Same UUID content mutation invalidates both reader surfaces
                // before the next paint and rejects the old modal and Read callbacks.
                v.data
                    .conversations
                    .get_mut(&account)
                    .unwrap()
                    .messages
                    .iter_mut()
                    .find(|m| m.id == message)
                    .unwrap()
                    .text = "Changed exact row".into();
                assert!(!v.copy_expanded_reader(current_id, modal, w, cx));
                cx.write_to_clipboard(ClipboardItem::new_string("mutation-sentinel".into()));
                assert!(!v.copy_reader_link(&stale_link, w, cx));
                assert_eq!(
                    cx.read_from_clipboard().and_then(|i| i.text()).as_deref(),
                    Some("mutation-sentinel")
                );
                cx.notify();
            });
            w.render_frame(cx);
            assert!(view.read(cx).direct_reader.is_none());
            assert!(w.try_find("direct-reader-panel").is_none());
            assert!(!w.has_active_dialog(cx));
            view.update(cx, |v, cx| {
                assert!(!v.open_direct_reader(&pin, w, cx));
                let fresh = v
                    .direct_copy_action(account, cx)
                    .unwrap()
                    .pin(
                        v.data
                            .messages(account)
                            .iter()
                            .find(|m| m.id == message)
                            .unwrap(),
                    )
                    .unwrap();
                assert!(v.open_direct_reader(&fresh, w, cx));
                assert!(v.direct_reader.as_ref().unwrap().links.is_empty());
                v.navigate(Selection::Workspace, w, cx);
                assert!(v.direct_reader.is_none());
                v.navigate(Selection::Account(account), w, cx);
                assert!(!v.open_direct_reader(&fresh, w, cx));
                assert!(v.direct_reader.is_none());
            });
            assert!(view.read(cx).credentials.is_empty() && view.read(cx).busy.is_empty());
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(std::fs::read(path).unwrap(), before);
    }
}

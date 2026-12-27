//! Read-only local Markdown document dialog. It owns no path-reading or
//! transport authority, only an exact pin into the already-saved preview.
use super::*;
use conclave::download_preview::SavedPreview;
use gpui_kit::component::{
    ActiveTheme as _, WindowExt as _,
    dialog::DialogId,
    tab::{Tab, TabBar},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Rendered,
    Source,
}

#[derive(Clone)]
struct Pin {
    target: Account,
    pane: DotPane,
    snapshot_id: Id,
    source_sha256: String,
}

pub(super) struct SavedDocumentDialog {
    handle: DialogId,
    pin: Pin,
    mode: Mode,
}

impl View {
    fn saved_document_text(
        &self,
        pin: &Pin,
    ) -> Option<&conclave::download_preview::SavedTextPreview> {
        if self.selection != Selection::Account(pin.target.id)
            || self.group_management
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || !self.inspector
            || self.vault_busy
            || self.dot_pane != pin.pane
            || !matches!(pin.pane, DotPane::Media | DotPane::Library)
            || self.data.require_direct_owner(pin.target.id).is_err()
            || self.data.account(pin.target.id).ok() != Some(&pin.target)
        {
            return None;
        }
        let saved = self.dot_saved_preview.as_ref()?;
        if saved.snapshot_id != pin.snapshot_id
            || saved.target != pin.target
            || saved.snapshot.sha256() != pin.source_sha256
        {
            return None;
        }
        match &saved.snapshot {
            SavedPreview::Text(text) if text.mime_type() == "text/markdown" => Some(text),
            _ => None,
        }
    }
    /// Called only after explicit click on the exact saved-preview row.
    pub(super) fn open_saved_document(
        &mut self,
        id: Id,
        snapshot_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.saved_document.is_some()
            || self.rename_dialog.is_some()
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
        {
            return;
        }
        let Some(saved) = self
            .dot_saved_preview
            .as_ref()
            .filter(|saved| saved.snapshot_id == snapshot_id && saved.target.id == id)
        else {
            return;
        };
        let pin = Pin {
            target: saved.target.clone(),
            pane: self.dot_pane,
            snapshot_id,
            source_sha256: saved.snapshot.sha256().to_owned(),
        };
        if self.saved_document_text(&pin).is_none() {
            return;
        }
        let weak = cx.weak_entity();
        let opening_id = std::rc::Rc::new(std::cell::Cell::new(None));
        let dialog_id = opening_id.clone();
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let body = weak.upgrade().map(|entity| {
                entity.update(app, |view, cx| {
                    let current = dialog_id.get().and_then(|handle| {
                        view.saved_document
                            .as_ref()
                            .filter(|open| open.handle == handle)
                    });
                    match current.and_then(|open| {
                        view.saved_document_text(&open.pin).map(|text| (open, text))
                    }) {
                        Some((open, text)) => view
                            .saved_document_body(open, text, window.viewport_size().height, cx)
                            .into_any_element(),
                        None => div()
                            .child("The saved document is no longer available.")
                            .into_any_element(),
                    }
                })
            });
            let footer = weak.upgrade().map(|entity| {
                entity.update(app, |_, cx| {
                    let id = dialog_id.get();
                    Button::new("dot-saved-document-close")
                        .label("Close")
                        .on_click(cx.listener(move |this, _, w, cx| {
                            if let Some(id) = id {
                                this.close_saved_document(id, w, cx);
                            }
                        }))
                        .into_any_element()
                })
            });
            let close_id = dialog_id.clone();
            let weak_close = weak.clone();
            dialog
                .title("Saved Markdown document")
                .width((window.viewport_size().width - px(48.)).clamp(px(300.), px(780.)))
                .overlay_closable(false)
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .footer(footer.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _, app| {
                    if let Some(entity) = weak_close.upgrade() {
                        entity.update(app, |view, cx| {
                            if view
                                .saved_document
                                .as_ref()
                                .is_some_and(|open| Some(open.handle) == close_id.get())
                            {
                                view.saved_document = None;
                                cx.notify();
                            }
                        });
                    }
                })
        });
        opening_id.set(Some(handle));
        self.saved_document = Some(SavedDocumentDialog {
            handle,
            pin,
            mode: Mode::Rendered,
        });
        cx.notify();
    }
    fn close_saved_document(&mut self, handle: DialogId, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .saved_document
            .as_ref()
            .is_some_and(|open| open.handle == handle)
        {
            self.saved_document = None;
            w.close_dialog_by_id(handle, cx);
            cx.notify();
        }
    }
    /// On identity, ownership, pane or snapshot changes, the stale modal body
    /// fails closed immediately; defer closing its specific handle until the
    /// root's current render has completed.
    pub(super) fn invalidate_saved_document(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .saved_document
            .as_ref()
            .is_some_and(|open| self.saved_document_text(&open.pin).is_none())
            && let Some(open) = self.saved_document.take()
        {
            let handle = open.handle;
            w.defer(cx, move |w, cx| {
                w.close_dialog_by_id(handle, cx);
            });
        }
    }
    fn saved_document_body(
        &self,
        open: &SavedDocumentDialog,
        text: &conclave::download_preview::SavedTextPreview,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let filename = text
            .path()
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Markdown document".into());
        let handle = open.handle;
        let mode = open.mode;
        v_flex().id("dot-saved-document").min_w_0().gap_3()
            .child(div().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(filename))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("{} · {} saved bytes · SHA-256 {}",text.mime_type(),text.text().len(),text.sha256())))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Read-only exact saved snapshot. No disk reread, remote resources, or link execution. Complex Markdown falls back to literal text."))
            .child(TabBar::new("dot-saved-document-tabs").segmented().small().w_full()
                .selected_index(usize::from(mode==Mode::Source))
                .children([("Rendered","dot-saved-document-rendered"),("Source","dot-saved-document-source")].into_iter().map(|(label,id)|
                    Tab::new().flex_1().aria_label(label).child(div().id(id).child(label).test_support())
                ))
                .on_click(cx.listener(move|this,index:&usize,_,cx|{
                    let valid=this.saved_document.as_ref().is_some_and(|open|open.handle==handle&&this.saved_document_text(&open.pin).is_some());
                    if valid&&let Some(open)=this.saved_document.as_mut(){
                        let next=match index{0=>Mode::Rendered,1=>Mode::Source,_=>return};
                        if open.mode!=next{open.mode=next;cx.notify();}
                    }
                })))
            .child(div().id("dot-saved-document-scroll").max_h(height*0.48).min_h_0().min_w_0().overflow_y_scroll()
                .child(if mode==Mode::Rendered{
                    div().id("dot-saved-document-rendered-body").w_full().min_w_0().child(conclave_markdown::render(text.text(),self.dark)).test_support().into_any_element()
                }else{
                    div().id("dot-saved-document-source-body").w_full().min_w_0().text_sm().font_family("monospace")
                        .child(text.text().to_owned().test_text(text.text().to_owned())).test_support().into_any_element()
                }).test_support())
            .test_support()
    }
}

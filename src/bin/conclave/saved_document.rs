//! Read-only local Markdown and normalized image dialog. It owns no path-reading or
//! transport authority, only an exact pin into the already-saved preview.
use super::*;
use conclave::download_preview::SavedPreview;
use gpui_kit::component::{
    ActiveTheme as _, Selectable as _, WindowExt as _,
    dialog::DialogId,
    tab::{Tab, TabBar},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Rendered,
    Source,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ImageZoom {
    Fit,
    Percent(u16),
}
impl ImageZoom {
    const MIN: u16 = 50;
    const MAX: u16 = 300;
    const STEP: u16 = 25;
    fn decrease(self) -> Self {
        match self {
            Self::Fit => Self::Fit,
            Self::Percent(value) => Self::Percent(value.saturating_sub(Self::STEP).max(Self::MIN)),
        }
    }
    fn increase(self) -> Self {
        match self {
            // Fit never upscales; 125% always visibly increases its size.
            Self::Fit => Self::Percent(125),
            Self::Percent(value) => Self::Percent(value.saturating_add(Self::STEP).min(Self::MAX)),
        }
    }
    fn display_dimensions(self, dimensions: (u32, u32)) -> (Pixels, Pixels) {
        let scale = match self {
            Self::Fit => 1.,
            Self::Percent(percent) => f32::from(percent) / 100.,
        };
        (
            px(dimensions.0 as f32 * scale),
            px(dimensions.1 as f32 * scale),
        )
    }
}
struct SavedImageView {
    image: Arc<Image>,
    zoom: ImageZoom,
    scroll: ScrollHandle,
}
enum SavedView {
    Markdown(Mode),
    Image(SavedImageView),
}
#[derive(Clone, Copy)]
enum ZoomAction {
    Fit,
    Actual,
    Decrease,
    Increase,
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
    view: SavedView,
}

impl View {
    fn pinned_saved_preview(&self, pin: &Pin) -> Option<&SavedPreview> {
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
            SavedPreview::Text(text) if text.mime_type() == "text/markdown" => {
                Some(&saved.snapshot)
            }
            SavedPreview::Image(_) => Some(&saved.snapshot),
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
            || self.clear_account_dialog.is_some()
            || self.install_account_dialog.is_some()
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
        let (view, title) = match self.pinned_saved_preview(&pin) {
            Some(SavedPreview::Text(_)) => (
                SavedView::Markdown(Mode::Rendered),
                "Saved Markdown document",
            ),
            Some(SavedPreview::Image(image)) => (
                SavedView::Image(SavedImageView {
                    image: Arc::new(Image::from_bytes(ImageFormat::Png, image.png().to_vec())),
                    zoom: ImageZoom::Fit,
                    scroll: ScrollHandle::new(),
                }),
                "Saved image",
            ),
            None => return,
        };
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
                        view.pinned_saved_preview(&open.pin)
                            .map(|preview| (open, preview))
                    }) {
                        Some((open, SavedPreview::Text(text))) => match &open.view {
                            SavedView::Markdown(mode) => view
                                .saved_document_body(
                                    open.handle,
                                    *mode,
                                    text,
                                    window.viewport_size().height,
                                    cx,
                                )
                                .into_any_element(),
                            _ => div()
                                .child("The saved document is no longer available.")
                                .into_any_element(),
                        },
                        Some((open, SavedPreview::Image(image))) => match &open.view {
                            SavedView::Image(image_view) => view
                                .saved_image_body(
                                    open.handle,
                                    image_view,
                                    image,
                                    window.viewport_size().height,
                                    cx,
                                )
                                .into_any_element(),
                            _ => div()
                                .child("The saved image is no longer available.")
                                .into_any_element(),
                        },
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
                .title(title)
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
        self.saved_document = Some(SavedDocumentDialog { handle, pin, view });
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
            .is_some_and(|open| self.pinned_saved_preview(&open.pin).is_none())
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
        handle: DialogId,
        mode: Mode,
        text: &conclave::download_preview::SavedTextPreview,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let filename = text
            .path()
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Markdown document".into());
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
                    let valid=this.saved_document.as_ref().is_some_and(|open|open.handle==handle&&matches!(this.pinned_saved_preview(&open.pin),Some(SavedPreview::Text(_))));
                    if valid&&let Some(open)=this.saved_document.as_mut(){
                        let next=match index{0=>Mode::Rendered,1=>Mode::Source,_=>return};
                        if let SavedView::Markdown(mode)=&mut open.view && *mode!=next {*mode=next;cx.notify();}
                    }
                })))
            .child(div().id("dot-saved-document-scroll").max_h(height*0.48).min_h_0().min_w_0().overflow_y_scroll()
                .child(if mode==Mode::Rendered{
                    div().id("dot-saved-document-rendered-body").w_full().min_w_0().child(conclave_markdown::render(text.text(),cx.theme().color_tokens(),cx.theme().color_tokens().foreground)).test_support().into_any_element()
                }else{
                    div().id("dot-saved-document-source-body").w_full().min_w_0().text_sm().font_family("monospace")
                        .child(text.text().to_owned().test_text(text.text().to_owned())).test_support().into_any_element()
                }).test_support())
            .test_support()
    }
    fn change_saved_image_zoom(
        &mut self,
        handle: DialogId,
        action: ZoomAction,
        cx: &mut Context<Self>,
    ) {
        let valid = self.saved_document.as_ref().is_some_and(|open| {
            open.handle == handle
                && matches!(
                    self.pinned_saved_preview(&open.pin),
                    Some(SavedPreview::Image(_))
                )
        });
        if !valid {
            return;
        }
        if let Some(open) = self.saved_document.as_mut()
            && let SavedView::Image(view) = &mut open.view
        {
            let next = match action {
                ZoomAction::Fit => ImageZoom::Fit,
                ZoomAction::Actual => ImageZoom::Percent(100),
                ZoomAction::Decrease => view.zoom.decrease(),
                ZoomAction::Increase => view.zoom.increase(),
            };
            if next != view.zoom {
                view.zoom = next;
                // Reset to a reachable origin rather than retain a scroll
                // offset from a differently sized image.
                view.scroll.set_offset(point(px(0.), px(0.)));
                cx.notify();
            }
        }
    }
    fn saved_image_body(
        &self,
        handle: DialogId,
        view: &SavedImageView,
        snapshot: &conclave::download_preview::SavedImagePreview,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        use gpui_kit::assets::IconName;
        let zoom = view.zoom;
        let (natural_width, natural_height) = snapshot.dimensions();
        let (width, image_height) = zoom.display_dimensions((natural_width, natural_height));
        let filename = snapshot
            .path()
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Image".into());
        let label = match zoom {
            ImageZoom::Fit => "Fit".to_owned(),
            ImageZoom::Percent(value) => format!("{value}%"),
        };
        let pixels = if zoom == ImageZoom::Fit {
            div()
                .id("dot-saved-image-fit-frame")
                .w_full()
                .h(height * 0.48)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    img(view.image.clone())
                        .w(width)
                        .h(image_height)
                        .max_w_full()
                        .max_h_full()
                        .object_fit(ObjectFit::Contain),
                )
                .test_support()
                .into_any_element()
        } else {
            // This content-sized direct child gives both scrollbar axes the
            // actual scaled image bounds. No raster resizing or file read.
            div()
                .id("dot-saved-image-pixels")
                .flex_shrink_0()
                .w(width)
                .h(image_height)
                .child(
                    img(view.image.clone())
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                )
                .test_support()
                .into_any_element()
        };
        v_flex().id("dot-saved-image-document").min_w_0().gap_3()
            .child(div().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(filename))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("{} · {}×{} normalized pixels · {} original bytes",snapshot.mime_type(),natural_width,natural_height,snapshot.source_bytes())))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("Source SHA-256: {}",snapshot.sha256())))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("Preview PNG SHA-256: {}",snapshot.preview_sha256())))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Read-only normalized saved image. No disk reread or resource fetch. Fit does not upscale; 100% maps a normalized pixel to one logical pixel."))
            .child(h_flex().gap_2().items_center()
                .child(Button::new("dot-saved-image-fit").small().label("Fit").selected(zoom==ImageZoom::Fit).aria_selected(zoom==ImageZoom::Fit).tooltip("Fit entire image")
                    .on_click(cx.listener(move|this,_,_,cx|this.change_saved_image_zoom(handle,ZoomAction::Fit,cx))))
                .child(Button::new("dot-saved-image-actual").small().label("100%").selected(zoom==ImageZoom::Percent(100)).aria_selected(zoom==ImageZoom::Percent(100)).tooltip("Actual size")
                    .on_click(cx.listener(move|this,_,_,cx|this.change_saved_image_zoom(handle,ZoomAction::Actual,cx))))
                .child(div().flex_1())
                .child(Button::new("dot-saved-image-out").small().ghost().icon(IconName::Minus).tooltip("Zoom out").accessibility_label("Zoom out")
                    .disabled(matches!(zoom,ImageZoom::Fit|ImageZoom::Percent(ImageZoom::MIN)))
                    .on_click(cx.listener(move|this,_,_,cx|this.change_saved_image_zoom(handle,ZoomAction::Decrease,cx))))
                .child(div().id("dot-saved-image-zoom").text_sm().child(label.clone().test_text(label)).test_support())
                .child(Button::new("dot-saved-image-in").small().ghost().icon(IconName::Plus).tooltip("Zoom in").accessibility_label("Zoom in")
                    .disabled(zoom==ImageZoom::Percent(ImageZoom::MAX))
                    .on_click(cx.listener(move|this,_,_,cx|this.change_saved_image_zoom(handle,ZoomAction::Increase,cx)))))
            .child(div().id("dot-saved-image-scroll").w_full().h(height*0.48).min_w_0().min_h_0().overflow_scroll().track_scroll(&view.scroll).child(pixels).test_support())
            .test_support()
    }
}

#[cfg(test)]
impl SavedDocumentDialog {
    pub(super) fn normalized_image_bytes(&self) -> Option<&[u8]> {
        match &self.view {
            SavedView::Image(view) => Some(view.image.bytes()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod zoom_tests {
    use super::ImageZoom;
    use gpui_kit::px;
    #[test]
    fn bounded_zoom_matches_actual_dimensions() {
        let mut zoom = ImageZoom::Fit;
        for _ in 0..100 {
            zoom = zoom.increase();
        }
        assert!(zoom == ImageZoom::Percent(ImageZoom::MAX));
        assert_eq!(
            zoom.display_dimensions((4096, 1024)),
            (px(12288.), px(3072.))
        );
        for _ in 0..100 {
            zoom = zoom.decrease();
        }
        assert!(zoom == ImageZoom::Percent(ImageZoom::MIN));
        assert_eq!(zoom.display_dimensions((1200, 800)), (px(600.), px(400.)));
        assert_eq!(
            ImageZoom::Fit.display_dimensions((1200, 800)),
            (px(1200.), px(800.))
        );
    }
}

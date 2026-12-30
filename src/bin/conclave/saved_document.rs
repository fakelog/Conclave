//! Read-only local Markdown and normalized image dialog. It owns no path-reading or
//! transport authority, only an exact pin into the already-saved preview.
use super::*;
use conclave::download_preview::SavedPreview;
#[cfg(target_os = "linux")]
#[path = "saved_audio.rs"]
mod saved_audio;
#[cfg(target_os = "linux")]
pub(super) use saved_audio::AudioWorkerLease;
#[cfg(target_os = "linux")]
use saved_audio::SavedAudioView;

use gpui_kit::component::{
    ActiveTheme as _, Selectable as _, WindowExt as _,
    dialog::DialogId,
    tab::{Tab, TabBar},
};

gpui_kit::actions!(
    saved_image_zoom,
    [SavedImageZoomIn, SavedImageZoomOut, SavedImageZoomActual]
);

pub(super) fn bind_keys(cx: &mut App) {
    const SCOPE: Option<&str> = Some("ConclaveSavedImage");
    cx.bind_keys([
        KeyBinding::new("=", SavedImageZoomIn, SCOPE),
        KeyBinding::new("+", SavedImageZoomIn, SCOPE),
        KeyBinding::new("shift-=", SavedImageZoomIn, SCOPE),
        KeyBinding::new("shift-+", SavedImageZoomIn, SCOPE),
        KeyBinding::new("-", SavedImageZoomOut, SCOPE),
        KeyBinding::new("0", SavedImageZoomActual, SCOPE),
    ]);
}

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
/// Copy may export only an already-painted, normalized PNG from an exact
/// viewer. The weak image witness never keeps pixels alive after close.
pub(crate) struct PictureClipboardPin {
    source_sha256: String,
    preview_sha256: String,
    image: std::sync::Weak<Image>,
}
impl PictureClipboardPin {
    pub(crate) fn new(
        snapshot: &conclave::download_preview::SavedImagePreview,
        image: &Arc<Image>,
    ) -> Self {
        Self {
            source_sha256: snapshot.sha256().to_owned(),
            preview_sha256: snapshot.preview_sha256().to_owned(),
            image: Arc::downgrade(image),
        }
    }
    pub(crate) fn clipboard(
        &self,
        snapshot: &conclave::download_preview::SavedImagePreview,
        image: &Arc<Image>,
    ) -> Option<ClipboardItem> {
        let painted = self.image.upgrade()?;
        if !Arc::ptr_eq(&painted, image)
            || snapshot.sha256() != self.source_sha256
            || snapshot.preview_sha256() != self.preview_sha256
            || image.format() != ImageFormat::Png
            || snapshot.png().is_empty()
            || snapshot.png().len() > conclave::attachment::MAX_OUTPUT
            || image.bytes() != snapshot.png()
        {
            return None;
        }
        Some(ClipboardItem::new_image(image))
    }
}
/// Independent owning picture affordance, not a change to existing text or zoom.
pub(crate) struct PictureCopyOwner {
    nonce: Id,
    navigation: Id,
    settings: Id,
    management: Id,
    focus: FocusHandle,
}
impl PictureCopyOwner {
    pub(crate) fn capture(view: &View, focus: FocusHandle) -> Self {
        Self {
            nonce: Id::new_v4(),
            navigation: view.profile_switch_route_generation,
            settings: view.app_settings_scope_generation,
            management: view.account_fact_scope_generation,
            focus,
        }
    }
    pub(crate) fn nonce(&self) -> Id {
        self.nonce
    }
    pub(crate) fn current(&self, view: &View, nonce: Id, w: &mut Window, cx: &mut App) -> bool {
        self.nonce == nonce
            && self.navigation == view.profile_switch_route_generation
            && self.settings == view.app_settings_scope_generation
            && self.management == view.account_fact_scope_generation
            && w.is_window_active()
            && w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
            && !w.has_active_prompt()
            && self.focus.contains_focused(w, cx)
    }
}
pub(crate) struct SavedPictureAction {
    handle: DialogId,
    snapshot: Id,
    owner: Id,
    picture: PictureClipboardPin,
}
struct SavedImageView {
    image: Arc<Image>,
    zoom: ImageZoom,
    scroll: ScrollHandle,
}
/// One worker may exist (including cancel/kill/reap or raster encoding)
/// per View. This lease deliberately outlives the selected dialog: clearing
/// or dropping PdfPending cancels the worker, it does not admit a new worker.
#[cfg(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64"))]
#[derive(Default)]
pub(super) struct PdfWorkerLease(Option<Id>);
#[cfg(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64"))]
impl PdfWorkerLease {
    fn active(&self) -> bool {
        self.0.is_some()
    }
    fn reserve(&mut self, nonce: Id) -> bool {
        if self.active() {
            return false;
        }
        self.0 = Some(nonce);
        true
    }
    fn finish(&mut self, nonce: Id) -> bool {
        if self.0 != Some(nonce) {
            return false;
        }
        self.0 = None;
        true
    }
}

#[cfg(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64"))]
struct PdfPending {
    nonce: Id,
    cancel: Arc<AtomicBool>,
}
#[cfg(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64"))]
impl Drop for PdfPending {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
#[cfg(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64"))]
struct PdfRaster {
    image: Arc<Image>,
    dimensions: (u32, u32),
    warnings: u16,
}
#[cfg(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64"))]
struct SavedPdfView {
    page: u16,
    page_count: Option<u16>,
    pending: Option<PdfPending>,
    raster: Option<PdfRaster>,
    zoom: ImageZoom,
    scroll: ScrollHandle,
    status: String,
}
#[cfg(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64"))]
impl SavedPdfView {
    fn new() -> Self {
        Self {
            page: 0,
            page_count: None,
            pending: None,
            raster: None,
            zoom: ImageZoom::Fit,
            scroll: ScrollHandle::new(),
            status: "Render the selected page when ready. The document has not been parsed.".into(),
        }
    }
    fn accepts_completion(&self, nonce: Id, page: u16) -> bool {
        self.page == page
            && self.pending.as_ref().is_some_and(|pending| {
                pending.nonce == nonce && !pending.cancel.load(Ordering::Acquire)
            })
    }
    fn select_page(&mut self, page: u16) {
        self.pending = None;
        self.page = page;
        self.raster = None;
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.status = "Render the selected page when ready.".into();
    }
}
enum SavedView {
    Markdown(Mode),
    LiteralText,
    Image(SavedImageView),
    #[cfg(target_os = "linux")]
    Audio(Box<SavedAudioView>),
    #[cfg(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64"))]
    Pdf(SavedPdfView),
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
    copy_requested: bool,
    picture_owner: Option<PictureCopyOwner>,
}

impl View {
    /// Draining decoder/playback/PDF leases survive a closed viewer.
    pub(super) fn saved_document_worker_active(&self) -> bool {
        #[cfg(target_os = "linux")]
        if self.audio_worker_lease.active() {
            return true;
        }
        #[cfg(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64"))]
        if self.pdf_worker_lease.active() {
            return true;
        }
        false
    }
    fn pinned_saved_preview(&self, pin: &Pin) -> Option<&SavedPreview> {
        if self.selection != Selection::Account(pin.target.id)
            || self.group_management
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || !self.details_visible()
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
            || saved
                .transient
                .as_ref()
                .is_some_and(|scope| !self.remote_preview_current(scope))
        {
            return None;
        }
        match &saved.snapshot {
            SavedPreview::Text(_) => Some(&saved.snapshot),
            SavedPreview::Image(_) => Some(&saved.snapshot),
            #[cfg(target_os = "linux")]
            SavedPreview::Audio(audio)
                if audio.matches_current(
                    &self.data,
                    &self.credentials,
                    match pin.pane {
                        DotPane::Media => conclave::download_preview::SavedMediaPane::Media,
                        DotPane::Library => conclave::download_preview::SavedMediaPane::Library,
                        _ => return None,
                    },
                ) =>
            {
                Some(&saved.snapshot)
            }
            #[cfg(target_os = "linux")]
            SavedPreview::Audio(_) => None,
            #[cfg(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64"))]
            SavedPreview::Pdf(pdf)
                if pdf.matches_current(
                    &self.data,
                    &self.credentials,
                    match pin.pane {
                        DotPane::Media => conclave::download_preview::SavedPdfPane::Media,
                        DotPane::Library => conclave::download_preview::SavedPdfPane::Library,
                        _ => return None,
                    },
                ) =>
            {
                Some(&saved.snapshot)
            }
            #[cfg(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64"))]
            SavedPreview::Pdf(_) => None,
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
        let transient = saved.transient.is_some();
        let literal_only = saved
            .transient
            .as_ref()
            .is_some_and(|pin| pin.literal_text_only());
        let pin = Pin {
            target: saved.target.clone(),
            pane: self.dot_pane,
            snapshot_id,
            source_sha256: saved.snapshot.sha256().to_owned(),
        };
        let (view, title) = match self.pinned_saved_preview(&pin) {
            Some(SavedPreview::Text(text))
                if !literal_only && text.mime_type() == "text/markdown" =>
            {
                (
                    SavedView::Markdown(Mode::Rendered),
                    "Saved Markdown document",
                )
            }
            Some(SavedPreview::Text(_)) => (SavedView::LiteralText, "Saved text document"),
            #[cfg(target_os = "linux")]
            Some(SavedPreview::Audio(_)) => (
                SavedView::Audio(Box::new(SavedAudioView::new())),
                "Saved WAV",
            ),
            Some(SavedPreview::Image(image)) => (
                SavedView::Image(SavedImageView {
                    image: Arc::new(Image::from_bytes(ImageFormat::Png, image.png().to_vec())),
                    zoom: ImageZoom::Fit,
                    scroll: ScrollHandle::new(),
                }),
                "Saved image",
            ),
            #[cfg(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64"))]
            Some(SavedPreview::Pdf(_)) => (SavedView::Pdf(SavedPdfView::new()), "Saved PDF"),
            None => return,
        };
        let weak = cx.weak_entity();
        let opening_id = std::rc::Rc::new(std::cell::Cell::new(None));
        let dialog_id = opening_id.clone();
        let prior_focus = w.focused(cx);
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
                            SavedView::Markdown(mode)
                                if !literal_only && text.mime_type() == "text/markdown" =>
                            {
                                view.saved_document_body(
                                    open.handle,
                                    *mode,
                                    text,
                                    window.viewport_size().height,
                                    cx,
                                )
                                .into_any_element()
                            }
                            SavedView::LiteralText
                                if literal_only || text.mime_type() != "text/markdown" =>
                            {
                                view.saved_literal_text_body(
                                    text,
                                    window.viewport_size().height,
                                    cx,
                                )
                                .into_any_element()
                            }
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
                        #[cfg(all(
                            feature = "pdf-preview",
                            target_os = "linux",
                            target_arch = "x86_64"
                        ))]
                        Some((open, SavedPreview::Pdf(pdf))) => match &open.view {
                            SavedView::Pdf(pdf_view) => view
                                .saved_pdf_body(
                                    open.handle,
                                    pdf_view,
                                    pdf,
                                    window.viewport_size().height,
                                    cx,
                                )
                                .into_any_element(),
                            _ => div()
                                .child("The saved PDF is no longer available.")
                                .into_any_element(),
                        },
                        #[cfg(target_os = "linux")]
                        Some((open, SavedPreview::Audio(audio))) => match &open.view {
                            SavedView::Audio(audio_view) => view
                                .saved_audio_body(
                                    open.handle,
                                    audio_view,
                                    audio,
                                    window.viewport_size().height,
                                    cx,
                                )
                                .into_any_element(),
                            _ => div()
                                .child("The saved WAV is no longer available.")
                                .into_any_element(),
                        },
                        None => div()
                            .child("The saved document is no longer available.")
                            .into_any_element(),
                    }
                })
            });
            let footer = weak.upgrade().map(|entity| {
                entity.update(app, |view, cx| {
                    let id = dialog_id.get();
                    let copy_target = view
                        .saved_document
                        .as_ref()
                        .filter(|open| Some(open.handle) == id)
                        .and_then(|open| match view.pinned_saved_preview(&open.pin) {
                            Some(SavedPreview::Text(text)) if !text.text().is_empty() => Some((
                                open.handle,
                                open.pin.snapshot_id,
                                open.pin.source_sha256.clone(),
                                open.copy_requested,
                            )),
                            _ => None,
                        });
                    let image_handle = view
                        .saved_document
                        .as_ref()
                        .filter(|open| {
                            Some(open.handle) == id && matches!(&open.view, SavedView::Image(_))
                        })
                        .filter(|open| {
                            matches!(
                                view.pinned_saved_preview(&open.pin),
                                Some(SavedPreview::Image(_))
                            )
                        })
                        .map(|open| open.handle);
                    let picture = view.saved_document.as_ref().filter(|open|Some(open.handle)==id)
                        .and_then(|open|view.saved_picture_action(open));
                    h_flex()
                        .gap_2()
                        .items_center()
                        .when_some(image_handle, |frame, handle| {
                            view.saved_image_key_scope(frame, handle, cx)
                        })
                        .when_some(copy_target, |footer, (handle, snapshot, sha, requested)| {
                            footer.child(
                                Button::new("dot-saved-document-copy")
                                    .label(if requested {
                                        "Copy requested"
                                    } else {
                                        "Copy exact source"
                                    })
                                    .tooltip("Copy the exact source text, not rendered formatting")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.copy_saved_source(handle, snapshot, &sha, cx)
                                    })),
                            )
                        })
                        .when_some(picture, |footer,(pin,requested)| footer.child(
                            Button::new("dot-saved-image-copy-picture")
                                .label(if requested {"Copy requested"} else {"Copy picture"})
                                .tooltip("Copy the normalized image as PNG; no original file or path")
                                .on_click(cx.listener(move|this,_,w,cx|{this.copy_saved_picture(&pin,w,cx);})),
                        ))
                        .child(
                            Button::new("dot-saved-document-close")
                                .label("Close")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    if let Some(id) = id {
                                        this.close_saved_document(id, w, cx);
                                    }
                                })),
                        )
                        .into_any_element()
                })
            });
            let close_id = dialog_id.clone();
            let weak_close = weak.clone();
            dialog
                .title(if transient {
                    "In-memory file preview (not saved)"
                } else {
                    title
                })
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
                                if let Some(open) = view.saved_document.take() {
                                    view.drop_transient_preview(open.pin.snapshot_id);
                                }
                                cx.notify();
                            }
                        });
                    }
                })
        });
        opening_id.set(Some(handle));
        let picture_owner = if matches!(&view, SavedView::Image(_)) {
            w.focused(cx)
                .filter(|focus| prior_focus.as_ref() != Some(focus))
                .map(|focus| PictureCopyOwner::capture(self, focus))
        } else {
            None
        };
        self.saved_document = Some(SavedDocumentDialog {
            handle,
            pin,
            view,
            copy_requested: false,
            picture_owner,
        });
        cx.notify();
    }
    fn saved_picture_action(
        &self,
        open: &SavedDocumentDialog,
    ) -> Option<(SavedPictureAction, bool)> {
        let owner = open.picture_owner.as_ref()?;
        let SavedView::Image(view) = &open.view else {
            return None;
        };
        let SavedPreview::Image(snapshot) = self.pinned_saved_preview(&open.pin)? else {
            return None;
        };
        Some((
            SavedPictureAction {
                handle: open.handle,
                snapshot: open.pin.snapshot_id,
                owner: owner.nonce(),
                picture: PictureClipboardPin::new(snapshot, &view.image),
            },
            open.copy_requested,
        ))
    }
    fn copy_saved_picture(
        &mut self,
        pin: &SavedPictureAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(open) = self
            .saved_document
            .as_ref()
            .filter(|open| open.handle == pin.handle && open.pin.snapshot_id == pin.snapshot)
        else {
            return false;
        };
        if !open
            .picture_owner
            .as_ref()
            .is_some_and(|owner| owner.current(self, pin.owner, w, cx))
        {
            return false;
        }
        let SavedView::Image(view) = &open.view else {
            return false;
        };
        let Some(SavedPreview::Image(snapshot)) = self.pinned_saved_preview(&open.pin) else {
            return false;
        };
        let Some(item) = pin.picture.clipboard(snapshot, &view.image) else {
            return false;
        };
        cx.write_to_clipboard(item);
        if let Some(open) = self.saved_document.as_mut() {
            open.copy_requested = true;
        }
        cx.notify();
        true
    }
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    pub(super) fn saved_picture_test_action(&self) -> Option<SavedPictureAction> {
        self.saved_picture_action(self.saved_document.as_ref()?)
            .map(|(pin, _)| pin)
    }
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    pub(super) fn copy_saved_picture_for_test(
        &mut self,
        pin: &SavedPictureAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.copy_saved_picture(pin, w, cx)
    }
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    pub(super) fn replace_saved_picture_arc_for_test(&mut self) -> Option<Arc<Image>> {
        let SavedView::Image(view) = &mut self.saved_document.as_mut()?.view else {
            return None;
        };
        let replacement = Arc::new(Image::from_bytes(
            ImageFormat::Png,
            view.image.bytes().to_vec(),
        ));
        Some(std::mem::replace(&mut view.image, replacement))
    }
    /// Explicit action on the exact currently painted document. Never read
    /// the clipboard or saved path; copy the immutable allowlisted source.
    fn copy_saved_source(
        &mut self,
        handle: DialogId,
        snapshot_id: Id,
        source_sha256: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = self.saved_document.as_ref().filter(|open| {
            open.handle == handle
                && open.pin.snapshot_id == snapshot_id
                && open.pin.source_sha256 == source_sha256
        }) else {
            return;
        };
        let Some(SavedPreview::Text(text)) = self.pinned_saved_preview(&open.pin) else {
            return;
        };
        if text.text().is_empty() {
            return;
        }
        let source = text.text().to_owned();
        // GPUI's write API has no delivery receipt. This is a local copy
        // request only; never claim remote confirmation or send a message.
        cx.write_to_clipboard(ClipboardItem::new_string(source));
        if let Some(open) = self.saved_document.as_mut() {
            open.copy_requested = true;
        }
        cx.notify();
    }
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    pub(super) fn copy_saved_source_for_test(
        &mut self,
        handle: DialogId,
        snapshot_id: Id,
        source_sha256: &str,
        cx: &mut Context<Self>,
    ) {
        self.copy_saved_source(handle, snapshot_id, source_sha256, cx);
    }
    fn close_saved_document(&mut self, handle: DialogId, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .saved_document
            .as_ref()
            .is_some_and(|open| open.handle == handle)
        {
            if let Some(open) = self.saved_document.take() {
                self.drop_transient_preview(open.pin.snapshot_id);
            }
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
    fn transient_preview_title(&self, fallback: &str) -> String {
        self.dot_saved_preview
            .as_ref()
            .and_then(|saved| saved.transient.as_ref())
            .map_or_else(|| fallback.to_owned(), |pin| pin.title().to_owned())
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
            .and_then(std::path::Path::file_name)
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.transient_preview_title("Markdown document"));
        v_flex().id("dot-saved-document").min_w_0().gap_3()
            .child(div().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(filename))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("{} · {} source bytes · SHA-256 {}",text.mime_type(),text.text().len(),text.sha256())))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Read-only exact source snapshot. No disk reread, remote resources, or link execution. Complex Markdown falls back to literal text."))
            .child(TabBar::new("dot-saved-document-tabs").segmented().small().w_full()
                .selected_index(usize::from(mode==Mode::Source))
                .children([("Rendered","dot-saved-document-rendered"),("Source","dot-saved-document-source")].into_iter().map(|(label,id)|
                    Tab::new().flex_1().aria_label(label).child(div().id(id).child(label).test_support())
                ))
                .on_click(cx.listener(move|this,index:&usize,_,cx|{
                    let valid=this.saved_document.as_ref().is_some_and(|open|open.handle==handle&&matches!(this.pinned_saved_preview(&open.pin),Some(SavedPreview::Text(t)) if t.mime_type()=="text/markdown"));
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
    /// Plain text, CSV and JSON are always displayed literally. No parser,
    /// link activation, external resource lookup, or path reading.
    fn saved_literal_text_body(
        &self,
        text: &conclave::download_preview::SavedTextPreview,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let filename = text
            .path()
            .and_then(std::path::Path::file_name)
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.transient_preview_title("Text document"));
        v_flex().id("dot-saved-literal-document").min_w_0().gap_3()
            .child(div().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(filename))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("{} · {} source bytes · SHA-256 {}",text.mime_type(),text.text().len(),text.sha256())))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Read-only literal source text. No parsing, links, disk reread or remote resources."))
            .child(div().id("dot-saved-literal-scroll").max_h(height*0.58).min_h_0().min_w_0().overflow_y_scroll()
                .child(div().id("dot-saved-literal-body").w_full().min_w_0().text_sm().font_family("monospace")
                    .child(text.text().to_owned().test_text(text.text().to_owned())).test_support()).test_support())
            .test_support()
    }
    // The scope exists only inside the currently pinned image dialog's
    // body/footer. No global shortcuts or PDF/text/compose handlers.
    fn saved_image_key_scope(&self, frame: Div, handle: DialogId, cx: &Context<Self>) -> Div {
        frame
            .key_context("ConclaveSavedImage")
            .on_action(cx.listener(move |this, _: &SavedImageZoomIn, _, cx| {
                this.change_saved_image_zoom(handle, ZoomAction::Increase, cx)
            }))
            .on_action(cx.listener(move |this, _: &SavedImageZoomOut, _, cx| {
                this.change_saved_image_zoom(handle, ZoomAction::Decrease, cx)
            }))
            .on_action(cx.listener(move |this, _: &SavedImageZoomActual, _, cx| {
                this.change_saved_image_zoom(handle, ZoomAction::Actual, cx)
            }))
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
            .and_then(std::path::Path::file_name)
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.transient_preview_title("Image"));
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
        self.saved_image_key_scope(v_flex(), handle, cx).id("dot-saved-image-document").min_w_0().gap_3()
            .child(div().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(filename))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("{} · {}×{} normalized pixels · {} original bytes",snapshot.mime_type(),natural_width,natural_height,snapshot.source_bytes())))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("Source SHA-256: {}",snapshot.sha256())))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("Preview PNG SHA-256: {}",snapshot.preview_sha256())))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Read-only normalized image. No disk reread or resource fetch. Fit does not upscale; 100% maps a normalized pixel to one logical pixel."))
            .child(h_flex().gap_2().items_center()
                .child(Button::new("dot-saved-image-fit").small().label("Fit").selected(zoom==ImageZoom::Fit).aria_selected(zoom==ImageZoom::Fit).tooltip("Fit entire image")
                    .on_click(cx.listener(move|this,_,_,cx|this.change_saved_image_zoom(handle,ZoomAction::Fit,cx))))
                .child(Button::new("dot-saved-image-actual").small().label("100%").selected(zoom==ImageZoom::Percent(100)).aria_selected(zoom==ImageZoom::Percent(100)).tooltip("Actual size (0)")
                    .on_click(cx.listener(move|this,_,_,cx|this.change_saved_image_zoom(handle,ZoomAction::Actual,cx))))
                .child(div().flex_1())
                .child(Button::new("dot-saved-image-out").small().ghost().icon(IconName::Minus).tooltip("Zoom out (-)").accessibility_label("Zoom out")
                    .disabled(matches!(zoom,ImageZoom::Fit|ImageZoom::Percent(ImageZoom::MIN)))
                    .on_click(cx.listener(move|this,_,_,cx|this.change_saved_image_zoom(handle,ZoomAction::Decrease,cx))))
                .child(div().id("dot-saved-image-zoom").text_sm().child(label.clone().test_text(label)).test_support())
                .child(Button::new("dot-saved-image-in").small().ghost().icon(IconName::Plus).tooltip("Zoom in (+ or =)").accessibility_label("Zoom in")
                    .disabled(zoom==ImageZoom::Percent(ImageZoom::MAX))
                    .on_click(cx.listener(move|this,_,_,cx|this.change_saved_image_zoom(handle,ZoomAction::Increase,cx)))))
            .child(div().id("dot-saved-image-scroll").w_full().h(height*0.48).min_w_0().min_h_0().overflow_scroll().track_scroll(&view.scroll).child(pixels).test_support())
            .test_support()
    }
}

#[cfg(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64"))]
impl View {
    fn pdf_document_current(&self, handle: DialogId) -> bool {
        self.saved_document.as_ref().is_some_and(|open| {
            open.handle == handle
                && matches!(
                    self.pinned_saved_preview(&open.pin),
                    Some(SavedPreview::Pdf(_))
                )
        })
    }

    fn render_saved_pdf_page(&mut self, handle: DialogId, cx: &mut Context<Self>) {
        use conclave::download_preview::SavedPdfPane;
        use conclave::pdf_worker::RenderRequest;
        if self.pdf_worker_lease.active() {
            return;
        }
        let Some(open) = self
            .saved_document
            .as_ref()
            .filter(|open| open.handle == handle)
        else {
            return;
        };
        let SavedView::Pdf(view) = &open.view else {
            return;
        };
        if view.pending.is_some() || view.page_count.is_some_and(|count| view.page >= count) {
            return;
        }
        let Some(SavedPreview::Pdf(pdf)) = self.pinned_saved_preview(&open.pin) else {
            return;
        };
        let pane = match open.pin.pane {
            DotPane::Media => SavedPdfPane::Media,
            DotPane::Library => SavedPdfPane::Library,
            _ => return,
        };
        let Ok(bytes) = pdf.worker_bytes(&self.data, &self.credentials, pane) else {
            return;
        };
        let page = view.page;
        let Ok(request) = RenderRequest::new(page, 2048, 2048) else {
            return;
        };
        let snapshot_id = open.pin.snapshot_id;
        let source_sha = open.pin.source_sha256.clone();
        let nonce = Id::new_v4();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let Some(open) = self.saved_document.as_mut() else {
            return;
        };
        let SavedView::Pdf(view) = &mut open.view else {
            return;
        };
        // All current route/page checks succeeded. Reserve before the
        // worker can spawn; only its completed callback may release this.
        if !self.pdf_worker_lease.reserve(nonce) {
            return;
        }
        view.pending = Some(PdfPending { nonce, cancel });
        view.raster = None;
        view.status = "Rendering selected page in an isolated local worker…".into();
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let rendered =
                conclave::pdf_worker::render_saved_pdf(bytes.as_slice(), request, &worker_cancel)?;
            if worker_cancel.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            let (width, height) = rendered.dimensions();
            let dimensions = (u32::from(width), u32::from(height));
            if rendered.page_index() != page
                || rendered.page_count() == 0
                || rendered.page_count() > conclave::pdf_worker::MAX_PDF_PAGES
                || page >= rendered.page_count()
                || width == 0
                || height == 0
                || width > 2048
                || height > 2048
                || rendered.rgba().len() != usize::from(width) * usize::from(height) * 4
            {
                return Err(Error::Protocol);
            }
            // The worker returns bounded raw pixels, not compressed data or
            // original resources. Encode our own inert local PNG off the UI.
            let image =
                image::RgbaImage::from_raw(dimensions.0, dimensions.1, rendered.rgba().to_vec())
                    .ok_or(Error::Protocol)?;
            let mut png = std::io::Cursor::new(Vec::new());
            image
                .write_to(&mut png, image::ImageFormat::Png)
                .map_err(|_| Error::Local)?;
            if worker_cancel.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            Ok::<_, Error>((
                rendered.page_count(),
                dimensions,
                rendered.warnings(),
                png.into_inner(),
            ))
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                // The background task has returned, including the child's
                // kill/reap path and parent pixel encoding. Even a stale or
                // already-closed dialog releases only its own exact lease.
                if !this.pdf_worker_lease.finish(nonce) {
                    return;
                }
                cx.notify();
                if !this.pdf_document_current(handle) {
                    return;
                }
                let Some(open) = this.saved_document.as_mut().filter(|open| {
                    open.pin.snapshot_id == snapshot_id && open.pin.source_sha256 == source_sha
                }) else {
                    return;
                };
                let SavedView::Pdf(view) = &mut open.view else {
                    return;
                };
                if !view.accepts_completion(nonce, page) {
                    return;
                }
                view.pending = None;
                match result {
                    Ok((count, dimensions, warnings, png))
                        if view.page_count.is_none_or(|known| known == count) =>
                    {
                        view.page_count = Some(count);
                        view.raster = Some(PdfRaster {
                            image: Arc::new(Image::from_bytes(ImageFormat::Png, png)),
                            dimensions,
                            warnings,
                        });
                        view.status = "Selected page rendered locally.".into();
                    }
                    Ok(_) => view.status = "PDF preview inconsistent; no page displayed.".into(),
                    Err(_) => {
                        view.status =
                            "PDF page could not be rendered safely. No page displayed.".into()
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn cancel_saved_pdf_page(&mut self, handle: DialogId, cx: &mut Context<Self>) {
        if !self.pdf_document_current(handle) {
            return;
        }
        if let Some(open) = self.saved_document.as_mut()
            && let SavedView::Pdf(view) = &mut open.view
            && view.pending.take().is_some()
        {
            view.status = "Page render cancelled. No page displayed.".into();
            cx.notify();
        }
    }

    fn select_saved_pdf_page(&mut self, handle: DialogId, next: bool, cx: &mut Context<Self>) {
        if !self.pdf_document_current(handle) {
            return;
        }
        if let Some(open) = self.saved_document.as_mut()
            && let SavedView::Pdf(view) = &mut open.view
        {
            let page = if next {
                view.page
                    .checked_add(1)
                    .filter(|page| view.page_count.is_some_and(|count| *page < count))
            } else {
                view.page.checked_sub(1)
            };
            if let Some(page) = page {
                view.select_page(page);
                cx.notify();
            }
        }
    }

    fn change_saved_pdf_zoom(
        &mut self,
        handle: DialogId,
        action: ZoomAction,
        cx: &mut Context<Self>,
    ) {
        if !self.pdf_document_current(handle) {
            return;
        }
        if let Some(open) = self.saved_document.as_mut()
            && let SavedView::Pdf(view) = &mut open.view
            && view.raster.is_some()
        {
            view.zoom = match action {
                ZoomAction::Fit => ImageZoom::Fit,
                ZoomAction::Actual => ImageZoom::Percent(100),
                ZoomAction::Decrease => view.zoom.decrease(),
                ZoomAction::Increase => view.zoom.increase(),
            };
            view.scroll.set_offset(point(px(0.), px(0.)));
            cx.notify();
        }
    }

    fn saved_pdf_body(
        &self,
        handle: DialogId,
        view: &SavedPdfView,
        source: &conclave::download_preview::SavedPdfSource,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let filename = source
            .path()
            .and_then(std::path::Path::file_name)
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.transient_preview_title("PDF"));
        let page_label = match view.page_count {
            Some(count) => format!("Page {} of {count}", view.page + 1),
            None => format!("Page {} · count unknown", view.page + 1),
        };
        let zoom = view.zoom;
        let has_raster = view.raster.is_some();
        let zoom_label = match zoom {
            ImageZoom::Fit => "Fit".into(),
            ImageZoom::Percent(n) => format!("{n}%"),
        };
        let pending = view.pending.is_some();
        let draining = self.pdf_worker_lease.active() && !pending;
        v_flex().id("dot-saved-pdf-document").min_w_0().gap_3()
            .child(div().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(filename))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("{} source bytes · SHA-256 {}",source.source_bytes(),source.sha256())))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Read-only source bytes. No links, scripts, external resources or disk reread."))
            .child(h_flex().gap_2().items_center()
                .child(Button::new("dot-saved-pdf-prev").small().label("Previous").disabled(view.page==0)
                    .on_click(cx.listener(move|this,_,_,cx|this.select_saved_pdf_page(handle,false,cx))))
                .child(div().id("dot-saved-pdf-page").text_sm().child(page_label.clone().test_text(page_label)).test_support())
                .child(Button::new("dot-saved-pdf-next").small().label("Next").disabled(view.page_count.is_none_or(|count|view.page+1>=count))
                    .on_click(cx.listener(move|this,_,_,cx|this.select_saved_pdf_page(handle,true,cx)))))
            .child(h_flex().gap_2().items_center()
                .child(Button::new("dot-saved-pdf-render").small().primary().label(if pending{"Rendering…"}else if draining{"Stopping previous render…"}else{"Render page"}).disabled(pending||draining)
                    .on_click(cx.listener(move|this,_,_,cx|this.render_saved_pdf_page(handle,cx))))
                .child(Button::new("dot-saved-pdf-cancel").small().label("Cancel").disabled(!pending)
                    .on_click(cx.listener(move|this,_,_,cx|this.cancel_saved_pdf_page(handle,cx)))))
            .child(div().id("dot-saved-pdf-status").text_sm().child(view.status.clone().test_text(view.status.clone())).test_support())
            .when_some(view.raster.as_ref(), |panel,raster| {
                let (width,image_height)=zoom.display_dimensions(raster.dimensions);
                let pixels = if zoom==ImageZoom::Fit {
                    div().w_full().h(height*0.46).flex().items_center().justify_center()
                        .child(img(raster.image.clone()).w(width).h(image_height).max_w_full().max_h_full().object_fit(ObjectFit::Contain))
                        .into_any_element()
                } else {
                    div().flex_shrink_0().w(width).h(image_height)
                        .child(img(raster.image.clone()).size_full().object_fit(ObjectFit::Contain)).into_any_element()
                };
                panel.child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("{}×{} raster pixels · {} renderer warnings",raster.dimensions.0,raster.dimensions.1,raster.warnings)))
                    .child(h_flex().gap_2().items_center()
                        .child(Button::new("dot-saved-pdf-fit").small().label("Fit").selected(zoom==ImageZoom::Fit).aria_selected(zoom==ImageZoom::Fit).disabled(!has_raster)
                            .on_click(cx.listener(move|this,_,_,cx|this.change_saved_pdf_zoom(handle,ZoomAction::Fit,cx))))
                        .child(Button::new("dot-saved-pdf-actual").small().label("100%").selected(zoom==ImageZoom::Percent(100)).aria_selected(zoom==ImageZoom::Percent(100))
                            .on_click(cx.listener(move|this,_,_,cx|this.change_saved_pdf_zoom(handle,ZoomAction::Actual,cx))))
                        .child(div().flex_1())
                        .child(Button::new("dot-saved-pdf-out").small().label("−").accessibility_label("Zoom out").disabled(matches!(zoom,ImageZoom::Fit|ImageZoom::Percent(ImageZoom::MIN)))
                            .on_click(cx.listener(move|this,_,_,cx|this.change_saved_pdf_zoom(handle,ZoomAction::Decrease,cx))))
                        .child(div().id("dot-saved-pdf-zoom").text_sm().child(zoom_label.clone().test_text(zoom_label)).test_support())
                        .child(Button::new("dot-saved-pdf-in").small().label("+").accessibility_label("Zoom in").disabled(zoom==ImageZoom::Percent(ImageZoom::MAX))
                            .on_click(cx.listener(move|this,_,_,cx|this.change_saved_pdf_zoom(handle,ZoomAction::Increase,cx)))))
                    .child(div().id("dot-saved-pdf-raster").w_full().h(height*0.46).min_w_0().min_h_0().overflow_scroll().track_scroll(&view.scroll).child(pixels).test_support())
            })
            .test_support()
    }
}

#[cfg(test)]
impl SavedDocumentDialog {
    #[cfg(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64"))]
    pub(super) fn pdf_test_state(&self) -> Option<(bool, bool, Option<u16>)> {
        match &self.view {
            SavedView::Pdf(view) => Some((
                view.pending.is_some(),
                view.raster.is_some(),
                view.page_count,
            )),
            _ => None,
        }
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    pub(super) fn install_inert_audio_fixture_probe(&mut self) -> Option<Id> {
        match &mut self.view {
            SavedView::Audio(view) => Some(view.install_inert_fixture_probe()),
            _ => None,
        }
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    pub(super) fn copy_test_pin(&self) -> (DialogId, Id, String) {
        (
            self.handle,
            self.pin.snapshot_id,
            self.pin.source_sha256.clone(),
        )
    }
    pub(super) fn normalized_image_bytes(&self) -> Option<&[u8]> {
        match &self.view {
            SavedView::Image(view) => Some(view.image.bytes()),
            _ => None,
        }
    }
}

#[cfg(all(
    test,
    feature = "pdf-preview",
    target_os = "linux",
    target_arch = "x86_64"
))]
mod pdf_lifecycle_tests {
    use super::{PdfPending, PdfWorkerLease, SavedPdfView};
    use conclave::Id;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    #[test]
    fn saved_pdf_lease_waits_for_background_return_even_after_dialog_drop() {
        let mut lease = PdfWorkerLease::default();
        let first = Id::new_v4();
        let second = Id::new_v4();
        assert!(lease.reserve(first));
        let flag = Arc::new(AtomicBool::new(false));
        let mut dialog = SavedPdfView::new();
        dialog.pending = Some(PdfPending {
            nonce: first,
            cancel: flag.clone(),
        });
        // Next page/Cancel/close destroy the dialog request, not the
        // process lease. No new worker while cancellation is draining.
        dialog.select_page(1);
        assert!(flag.load(Ordering::Acquire));
        drop(dialog);
        assert!(lease.active());
        assert!(!lease.reserve(second));
        assert!(!lease.finish(second));
        assert!(lease.active());
        assert!(lease.finish(first));
        assert!(!lease.active());
        assert!(lease.reserve(second));
        // A late or duplicate completion cannot clear the newer lease.
        assert!(!lease.finish(first));
        assert!(lease.active());
        assert!(lease.finish(second));
        assert!(!lease.active());
    }

    #[test]
    fn saved_pdf_request_nonce_page_and_drop_cancel_never_accept_stale_raster() {
        let mut view = SavedPdfView::new();
        assert!(view.page_count.is_none() && view.raster.is_none() && view.pending.is_none());
        let nonce = Id::new_v4();
        let flag = Arc::new(AtomicBool::new(false));
        view.pending = Some(PdfPending {
            nonce,
            cancel: flag.clone(),
        });
        assert!(view.accepts_completion(nonce, 0));
        assert!(!view.accepts_completion(Id::new_v4(), 0));
        assert!(!view.accepts_completion(nonce, 1));
        // Selecting another already reviewed page never implicitly parses it.
        view.page_count = Some(2);
        view.select_page(1);
        assert!(flag.load(Ordering::Acquire));
        assert!(view.pending.is_none() && view.raster.is_none());
        assert!(!view.accepts_completion(nonce, 0));
        let next = Id::new_v4();
        let next_flag = Arc::new(AtomicBool::new(false));
        view.pending = Some(PdfPending {
            nonce: next,
            cancel: next_flag.clone(),
        });
        assert!(view.accepts_completion(next, 1));
        view.pending = None; // explicit Cancel
        assert!(next_flag.load(Ordering::Acquire));
        assert!(!view.accepts_completion(next, 1));
        let closing_flag = Arc::new(AtomicBool::new(false));
        view.pending = Some(PdfPending {
            nonce: Id::new_v4(),
            cancel: closing_flag.clone(),
        });
        drop(view); // actual dialog close/replacement takes ownership away
        assert!(closing_flag.load(Ordering::Acquire));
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

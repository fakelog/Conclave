//! Bounded, ephemeral plaintext/image/PDF snapshot of a saved or explicitly previewed Dot file.
//! Never reopens the path (and therefore cannot follow a later symlink or
//! replacement), renders HTML, accesses a URL or executes the content. Images
//! are MIME-checked, decoded and re-encoded as bounded local PNG previews.
use crate::{attachment::PreparedImage, dot::DownloadReceipt};
use std::path::{Component, Path, PathBuf};

pub const MAX_PREVIEW_BYTES: usize = 64 * 1024;
const MAX_PREVIEW_LINES: usize = 1024;
const MAX_LINE_BYTES: usize = 4096;

/// A display-only snapshot, not an upload approval or a file-reading capability.
pub enum SavedPreview {
    Text(SavedTextPreview),
    Image(SavedImagePreview),
    #[cfg(target_os = "linux")]
    Audio(Box<SavedAudioSource>),
    #[cfg(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64"))]
    Pdf(Box<SavedPdfSource>),
}
impl SavedPreview {
    pub(crate) fn after_save(path: &Path, receipt: &DownloadReceipt, bytes: &[u8]) -> Option<Self> {
        if let Some(text) = SavedTextPreview::after_save(path, receipt, bytes) {
            Some(Self::Text(text))
        } else {
            SavedImagePreview::after_save(path, receipt, bytes).map(Self::Image)
        }
    }
    /// Only the exact authenticated full-body preview path calls this. No
    /// destination path is created or invented; sanitization is shared.
    pub(crate) fn transient(
        scope: SavedMediaScope,
        receipt: &DownloadReceipt,
        bytes: &[u8],
    ) -> Option<Self> {
        if let Some(preview) = transient_text_image(receipt.into(), bytes) {
            return Some(preview);
        }
        #[cfg(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64"))]
        if let Some(pdf) = SavedPdfSource::from_bytes(scope, None, receipt, bytes) {
            return Some(Self::Pdf(Box::new(pdf)));
        }
        #[cfg(not(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64")))]
        let _ = scope;
        None
    }
    pub fn is_audio(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            matches!(self, Self::Audio(_))
        }
        #[cfg(not(target_os = "linux"))]
        {
            false
        }
    }
    pub fn is_pdf(&self) -> bool {
        #[cfg(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64"))]
        {
            matches!(self, Self::Pdf(_))
        }
        #[cfg(not(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64")))]
        {
            false
        }
    }
    pub fn path(&self) -> Option<&Path> {
        match self {
            Self::Text(p) => p.path(),
            Self::Image(p) => p.path(),
            #[cfg(target_os = "linux")]
            Self::Audio(p) => Some(p.candidate().path()),
            #[cfg(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64"))]
            Self::Pdf(p) => p.path(),
        }
    }
    pub fn sha256(&self) -> &str {
        match self {
            Self::Text(p) => p.sha256(),
            Self::Image(p) => p.sha256(),
            #[cfg(target_os = "linux")]
            Self::Audio(p) => p.candidate().sha256(),
            #[cfg(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64"))]
            Self::Pdf(p) => p.sha256(),
        }
    }
}
/// Identity-neutral body evidence. Callers must first establish the exact
/// authenticated source; the sanitizer never fabricates a file identity.
#[derive(Clone, Copy)]
pub(crate) struct PreviewBody<'a> {
    pub bytes: usize,
    pub sha256: &'a str,
    pub mime_type: Option<&'a str>,
    pub transport_mime_type: Option<&'a str>,
}
impl<'a> From<&'a DownloadReceipt> for PreviewBody<'a> {
    fn from(receipt: &'a DownloadReceipt) -> Self {
        Self {
            bytes: receipt.bytes,
            sha256: &receipt.sha256,
            mime_type: receipt.mime_type.as_deref(),
            transport_mime_type: receipt.transport_mime_type.as_deref(),
        }
    }
}
/// Same inert text/image sanitizer used for ordinary direct previews and
/// typed history results. No PDF/audio, path, or network capability.
pub(crate) fn transient_text_image(body: PreviewBody<'_>, bytes: &[u8]) -> Option<SavedPreview> {
    if let Some(text) = SavedTextPreview::from_body(None, body, bytes) {
        return Some(SavedPreview::Text(text));
    }
    SavedImagePreview::from_body(None, body, bytes).map(SavedPreview::Image)
}

fn exact_saved_source(path: &Path, receipt: &DownloadReceipt, bytes: &[u8], limit: usize) -> bool {
    valid_saved_path(path) && exact_source_bytes(receipt, bytes, limit)
}
fn valid_saved_path(path: &Path) -> bool {
    path.is_absolute()
        && path.file_name().is_some()
        && !path.components().any(|c| matches!(c, Component::ParentDir))
}
fn exact_source_bytes(receipt: &DownloadReceipt, bytes: &[u8], limit: usize) -> bool {
    exact_body_bytes(receipt.into(), bytes, limit)
}
fn exact_body_bytes(receipt: PreviewBody<'_>, bytes: &[u8], limit: usize) -> bool {
    if bytes.len() > limit || bytes.len() != receipt.bytes {
        return false;
    }
    let sha256: String = ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    sha256 == receipt.sha256
}
/// Immutable PCM candidate derived only after an exact successful save. It
/// exposes no playback or remote capability. A future player must separately
/// pin the selected account/receipt/dialog and obtain an explicit Play action.
pub struct SavedAudioCandidate {
    path: PathBuf,
    source_sha256: String,
    source_bytes: usize,
    mime_type: String,
    rate: u32,
    channels: u16,
    frames: usize,
    pcm_sha256: String,
    pcm: zeroize::Zeroizing<Vec<u8>>,
}
impl SavedAudioCandidate {
    pub(crate) fn after_save(path: &Path, receipt: &DownloadReceipt, bytes: &[u8]) -> Option<Self> {
        let mime = receipt.mime_type.as_deref()?;
        // First stage requires an explicit transport WAV MIME. No filename
        // guessing or generic storage/room MIME fallback is added here.
        if !matches!(mime, "audio/wav" | "audio/x-wav")
            || receipt.transport_mime_type.as_deref() != Some(mime)
            || !exact_saved_source(path, receipt, bytes, crate::audio_pcm::MAX_WAV_BYTES)
        {
            return None;
        }
        let parsed = crate::audio_pcm::parse_pcm16(bytes).ok()?;
        let pcm_sha256 = ring::digest::digest(&ring::digest::SHA256, parsed.pcm_le())
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        Some(Self {
            path: path.to_path_buf(),
            source_sha256: receipt.sha256.clone(),
            source_bytes: receipt.bytes,
            mime_type: mime.to_owned(),
            rate: parsed.rate(),
            channels: parsed.channels(),
            frames: parsed.frames(),
            pcm_sha256,
            pcm: zeroize::Zeroizing::new(parsed.pcm_le().to_vec()),
        })
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn sha256(&self) -> &str {
        &self.source_sha256
    }
    pub fn source_bytes(&self) -> usize {
        self.source_bytes
    }
    pub fn mime_type(&self) -> &str {
        &self.mime_type
    }
    pub fn rate(&self) -> u32 {
        self.rate
    }
    pub fn channels(&self) -> u16 {
        self.channels
    }
    pub fn frames(&self) -> usize {
        self.frames
    }
    pub fn duration_ms(&self) -> u64 {
        (self.frames as u64 * 1000).div_ceil(u64::from(self.rate))
    }
    pub fn pcm_sha256(&self) -> &str {
        &self.pcm_sha256
    }
    /// Exactly the validated interleaved signed PCM16-LE samples, excluding
    /// the RIFF container and all opaque extra chunks.
    pub fn pcm_le(&self) -> &[u8] {
        &self.pcm
    }
}

/// Inert PDF candidate only. There is deliberately no PDF parser, render,
/// link/action support, file reread or automatic worker invocation here.
pub const MAX_PDF_SOURCE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SavedMediaPane {
    Media,
    Library,
}
/// Backwards-compatible PDF API name; both exact saved-media types use the
/// same account/credential/receipt/pane guard.
pub type SavedPdfPane = SavedMediaPane;

/// Origin captured before download from its exact observed target. Not a
/// reusable network authorization or a persisted setting.
pub struct SavedMediaScope {
    account: crate::Account,
    generation: crate::Id,
    lifecycle_revision: Option<crate::Id>,
    credential_sha: ring::digest::Digest,
    message: Option<String>,
    library_node: Option<String>,
    file: String,
    pane: SavedMediaPane,
}
pub type SavedPdfScope = SavedMediaScope;
impl SavedMediaScope {
    pub(crate) fn capture(
        state: &crate::Snapshot,
        credentials: &crate::Credentials,
        account: &crate::Account,
        message: Option<String>,
        library_node: Option<String>,
        file: String,
    ) -> crate::Result<Self> {
        let pane = match (&message, &library_node) {
            (Some(message), None) if crate::dot::valid_id(message) => SavedMediaPane::Media,
            (None, Some(node)) if crate::dot::valid_id(node) => SavedMediaPane::Library,
            _ => return Err(crate::Error::Conflict),
        };
        if account.provider != crate::Provider::Dot || !crate::dot::valid_id(&file) {
            return Err(crate::Error::Conflict);
        }
        state.active_account_for(account, crate::active_route::RouteUse::Direct)?;
        let secret = credentials
            .get(account.id)
            .ok_or(crate::Error::MissingCredential)?;
        let scope = Self {
            account: account.clone(),
            generation: credentials
                .generation(account.id)
                .ok_or(crate::Error::MissingCredential)?,
            lifecycle_revision: state.account_lifecycle_revision(account.id)?,
            credential_sha: ring::digest::digest(&ring::digest::SHA256, secret.as_bytes()),
            message,
            library_node,
            file,
            pane,
        };
        scope.check_current(state, credentials, pane)?;
        Ok(scope)
    }
    pub(crate) fn matches_download(
        &self,
        account: &crate::Account,
        credential_sha: &ring::digest::Digest,
        receipt: &DownloadReceipt,
    ) -> bool {
        self.matches_request(
            account,
            credential_sha,
            receipt.message_id.as_deref(),
            receipt.library_node_id.as_deref(),
            &receipt.file_id,
        )
    }
    pub(crate) fn matches_request(
        &self,
        account: &crate::Account,
        credential_sha: &ring::digest::Digest,
        message: Option<&str>,
        node: Option<&str>,
        file: &str,
    ) -> bool {
        &self.account == account
            && self.credential_sha.as_ref() == credential_sha.as_ref()
            && self.message.as_deref() == message
            && self.library_node.as_deref() == node
            && self.file == file
    }
    fn check_current(
        &self,
        state: &crate::Snapshot,
        credentials: &crate::Credentials,
        pane: SavedMediaPane,
    ) -> crate::Result<()> {
        state.active_account_for(&self.account, crate::active_route::RouteUse::Direct)?;
        if pane != self.pane
            || credentials.generation(self.account.id) != Some(self.generation)
            || state.account_lifecycle_revision(self.account.id)? != self.lifecycle_revision
        {
            return Err(crate::Error::Conflict);
        }
        if let Some(message) = &self.message {
            state.dot_download_target(self.account.id, message, &self.file)?;
        }
        Ok(())
    }
}

/// Scoped immutable PCM from one successful explicit save. No probe or
/// playback capability is invoked by construction or by rendering metadata.
#[cfg(target_os = "linux")]
pub struct SavedAudioSource {
    scope: SavedMediaScope,
    candidate: std::sync::Arc<SavedAudioCandidate>,
}
#[cfg(target_os = "linux")]
impl SavedAudioSource {
    pub(crate) fn after_save(
        scope: SavedMediaScope,
        path: &Path,
        receipt: &DownloadReceipt,
        bytes: &[u8],
    ) -> Option<Self> {
        Some(Self {
            scope,
            candidate: std::sync::Arc::new(SavedAudioCandidate::after_save(path, receipt, bytes)?),
        })
    }
    pub fn candidate(&self) -> &SavedAudioCandidate {
        &self.candidate
    }
    pub fn matches_current(
        &self,
        state: &crate::Snapshot,
        credentials: &crate::Credentials,
        pane: SavedMediaPane,
    ) -> bool {
        self.scope.check_current(state, credentials, pane).is_ok()
    }
    /// Explicit review obtains exactly this immutable candidate after a
    /// fresh local scope check. Any later play/callback rechecks the pin.
    pub fn review_candidate(
        &self,
        state: &crate::Snapshot,
        credentials: &crate::Credentials,
        pane: SavedMediaPane,
    ) -> crate::Result<std::sync::Arc<SavedAudioCandidate>> {
        self.scope.check_current(state, credentials, pane)?;
        Ok(self.candidate.clone())
    }
}

/// Produced from an exact successful save or an explicit authenticated Preview.
/// Its immutable bounded bytes remain zeroizing and can only be copied into a
/// worker input after rechecking the current scope. No PDF has been parsed.
pub struct SavedPdfSource {
    scope: SavedPdfScope,
    path: Option<PathBuf>,
    sha256: String,
    bytes: std::sync::Arc<zeroize::Zeroizing<Vec<u8>>>,
}
impl SavedPdfSource {
    pub(crate) fn after_save(
        scope: SavedPdfScope,
        path: &Path,
        receipt: &DownloadReceipt,
        bytes: &[u8],
    ) -> Option<Self> {
        if !valid_saved_path(path) {
            return None;
        }
        Self::from_bytes(scope, Some(path), receipt, bytes)
    }
    fn from_bytes(
        scope: SavedPdfScope,
        path: Option<&Path>,
        receipt: &DownloadReceipt,
        bytes: &[u8],
    ) -> Option<Self> {
        if receipt.mime_type.as_deref() != Some("application/pdf")
            || !exact_source_bytes(receipt, bytes, MAX_PDF_SOURCE_BYTES)
            || !bytes.starts_with(b"%PDF-")
        {
            return None;
        }
        Some(Self {
            scope,
            path: path.map(Path::to_path_buf),
            sha256: receipt.sha256.clone(),
            bytes: std::sync::Arc::new(zeroize::Zeroizing::new(bytes.to_vec())),
        })
    }
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }
    pub fn sha256(&self) -> &str {
        &self.sha256
    }
    pub fn source_bytes(&self) -> usize {
        self.bytes.len()
    }
    pub fn matches_current(
        &self,
        state: &crate::Snapshot,
        credentials: &crate::Credentials,
        pane: SavedPdfPane,
    ) -> bool {
        self.scope.check_current(state, credentials, pane).is_ok()
    }
    /// Call only for an explicit viewer/page action and check again at callback.
    /// No file path, URL, credential or source identity goes into the worker.
    pub fn worker_bytes(
        &self,
        state: &crate::Snapshot,
        credentials: &crate::Credentials,
        pane: SavedPdfPane,
    ) -> crate::Result<std::sync::Arc<zeroize::Zeroizing<Vec<u8>>>> {
        self.scope.check_current(state, credentials, pane)?;
        Ok(self.bytes.clone())
    }
}

/// Closed BMP preview profile: BITMAPFILEHEADER + 40-byte
/// BITMAPINFOHEADER, uncompressed 24-bit BGR, no palette or extra streams.
/// Parse the fixed layout ourselves rather than enable broad image codecs
/// or change the existing PNG/JPEG upload sanitizer.
fn normalized_bmp24(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    use crate::attachment::{MAX_DIMENSION, MAX_INPUT, MAX_OUTPUT, MAX_PIXELS};
    use image::ImageEncoder as _;
    const HEADER: usize = 54;
    if bytes.len() < HEADER || bytes.len() as u64 > MAX_INPUT || &bytes[..2] != b"BM" {
        return None;
    }
    let le16 = |at: usize| -> Option<u16> {
        Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
    };
    let le32 = |at: usize| -> Option<u32> {
        Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
    };
    let signed = |at: usize| -> Option<i32> {
        Some(i32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
    };
    if usize::try_from(le32(2)?).ok()? != bytes.len()
        || le32(6)? != 0
        || le32(10)? != HEADER as u32
        || le32(14)? != 40
        || le16(26)? != 1
        || le16(28)? != 24
        || le32(30)? != 0
        || le32(46)? != 0
        || le32(50)? != 0
    {
        return None;
    }
    let width = u32::try_from(signed(18)?).ok()?;
    let signed_height = signed(22)?;
    let height = u32::try_from(signed_height.checked_abs()?).ok()?;
    if width == 0
        || height == 0
        || width > MAX_DIMENSION
        || height > MAX_DIMENSION
        || u64::from(width) * u64::from(height) > MAX_PIXELS
    {
        return None;
    }
    let w = usize::try_from(width).ok()?;
    let h = usize::try_from(height).ok()?;
    let row_bytes = w.checked_mul(3)?;
    let stride = row_bytes.checked_add(3)? & !3;
    let raster = stride.checked_mul(h)?;
    // BI_RGB permits a zero biSizeImage. If present it must agree exactly.
    let image_size = usize::try_from(le32(34)?).ok()?;
    if (image_size != 0 && image_size != raster) || HEADER.checked_add(raster)? != bytes.len() {
        return None;
    }
    let mut rgba = zeroize::Zeroizing::new(Vec::<u8>::new());
    rgba.try_reserve_exact(w.checked_mul(h)?.checked_mul(4)?)
        .ok()?;
    for y in 0..h {
        let source_y = if signed_height < 0 { y } else { h - 1 - y };
        let start = HEADER.checked_add(source_y.checked_mul(stride)?)?;
        let row = bytes.get(start..start.checked_add(row_bytes)?)?;
        let (pixels, remainder) = row.as_chunks::<3>();
        if !remainder.is_empty() {
            return None;
        }
        for bgr in pixels {
            rgba.extend_from_slice(&[bgr[2], bgr[1], bgr[0], 255]);
        }
        // Source padding and resolution metadata are never rendered.
    }
    // Bound the encoded output during writes, not just after completion.
    struct BoundedPng(Vec<u8>);
    impl std::io::Write for BoundedPng {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            if self
                .0
                .len()
                .checked_add(buf.len())
                .is_none_or(|len| len > MAX_OUTPUT)
            {
                return Err(std::io::Error::other("PNG preview limit"));
            }
            self.0.extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut png = BoundedPng(Vec::new());
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(&rgba, width, height, image::ExtendedColorType::Rgba8)
        .ok()?;
    Some((width, height, png.0))
}

/// Source digest is of the exact successfully saved bytes. Display bytes are
/// separately normalized PNG with source metadata removed, and never expose
/// the original path as a decoder input or a reusable upload object.
pub struct SavedImagePreview {
    path: Option<PathBuf>,
    sha256: String,
    source_bytes: usize,
    mime_type: String,
    width: u32,
    height: u32,
    png_sha256: String,
    png: zeroize::Zeroizing<Vec<u8>>,
}
impl SavedImagePreview {
    pub(crate) fn after_save(path: &Path, receipt: &DownloadReceipt, bytes: &[u8]) -> Option<Self> {
        if !valid_saved_path(path) {
            return None;
        }
        Self::from_bytes(Some(path), receipt, bytes)
    }
    fn from_bytes(path: Option<&Path>, receipt: &DownloadReceipt, bytes: &[u8]) -> Option<Self> {
        Self::from_body(path, receipt.into(), bytes)
    }
    fn from_body(path: Option<&Path>, receipt: PreviewBody<'_>, bytes: &[u8]) -> Option<Self> {
        let mime = receipt.mime_type?;
        if mime == "image/bmp" {
            if receipt.transport_mime_type != Some(mime)
                || !exact_body_bytes(receipt, bytes, crate::attachment::MAX_INPUT as usize)
            {
                return None;
            }
            let (width, height, png) = normalized_bmp24(bytes)?;
            let png_sha256 = ring::digest::digest(&ring::digest::SHA256, &png)
                .as_ref()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            return Some(Self {
                path: path.map(Path::to_path_buf),
                sha256: receipt.sha256.to_owned(),
                source_bytes: receipt.bytes,
                mime_type: mime.into(),
                width,
                height,
                png_sha256,
                png: zeroize::Zeroizing::new(png),
            });
        }
        let expected = match mime {
            "image/png" => image::ImageFormat::Png,
            "image/jpeg" => image::ImageFormat::Jpeg,
            _ => return None,
        };
        if !exact_body_bytes(receipt, bytes, crate::attachment::MAX_INPUT as usize)
            || image::guess_format(bytes).ok() != Some(expected)
        {
            return None;
        }
        let normalized = PreparedImage::decode(bytes).ok()?;
        let meta = normalized.receipt();
        Some(Self {
            path: path.map(Path::to_path_buf),
            sha256: receipt.sha256.to_owned(),
            source_bytes: receipt.bytes,
            mime_type: mime.into(),
            width: meta.width,
            height: meta.height,
            png_sha256: meta.sha256.clone(),
            png: zeroize::Zeroizing::new(normalized.png().to_vec()),
        })
    }
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }
    pub fn sha256(&self) -> &str {
        &self.sha256
    }
    pub fn source_bytes(&self) -> usize {
        self.source_bytes
    }
    pub fn mime_type(&self) -> &str {
        &self.mime_type
    }
    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }
    pub fn preview_sha256(&self) -> &str {
        &self.png_sha256
    }
    /// Only normalized, bounded PNG for local renderer. No original raw bytes.
    pub fn png(&self) -> &[u8] {
        &self.png
    }
}

pub struct SavedTextPreview {
    path: Option<PathBuf>,
    text: zeroize::Zeroizing<String>,
    sha256: String,
    mime_type: String,
}
impl SavedTextPreview {
    // Only the successful Downloaded save path calls this. It takes the same
    // immutable bytes and provider receipt that save_new actually wrote.
    pub(crate) fn after_save(path: &Path, receipt: &DownloadReceipt, bytes: &[u8]) -> Option<Self> {
        if !valid_saved_path(path) {
            return None;
        }
        Self::from_bytes(Some(path), receipt, bytes)
    }
    fn from_bytes(path: Option<&Path>, receipt: &DownloadReceipt, bytes: &[u8]) -> Option<Self> {
        Self::from_body(path, receipt.into(), bytes)
    }
    fn from_body(path: Option<&Path>, receipt: PreviewBody<'_>, bytes: &[u8]) -> Option<Self> {
        let mime = receipt.mime_type?;
        if !matches!(
            mime,
            "text/plain" | "text/markdown" | "text/csv" | "application/json"
        ) || !exact_body_bytes(receipt, bytes, MAX_PREVIEW_BYTES)
        {
            return None;
        }
        let text = std::str::from_utf8(bytes).ok()?;
        if text.chars().any(|c| {
            (c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
                || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        }) || text.lines().take(MAX_PREVIEW_LINES + 1).count() > MAX_PREVIEW_LINES
            || text.lines().any(|line| line.len() > MAX_LINE_BYTES)
        {
            return None;
        }
        Some(Self {
            path: path.map(Path::to_path_buf),
            text: zeroize::Zeroizing::new(text.to_owned()),
            sha256: receipt.sha256.to_owned(),
            mime_type: mime.to_owned(),
        })
    }
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    /// Receipt's allowlisted display MIME: exact transport type or verified
    /// room metadata fallback. Never inferred from a filename or markup.
    pub fn mime_type(&self) -> &str {
        &self.mime_type
    }
    pub fn sha256(&self) -> &str {
        &self.sha256
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn receipt(mime: &str, bytes: &[u8]) -> DownloadReceipt {
        DownloadReceipt {
            message_id: Some("fixture-message".into()),
            library_node_id: None,
            file_id: "fixture-file".into(),
            bytes: bytes.len(),
            sha256: ring::digest::digest(&ring::digest::SHA256, bytes)
                .as_ref()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect(),
            mime_type: Some(mime.into()),
            transport_mime_type: Some(mime.into()),
            room_declared_mime_type: None,
        }
    }
    fn fixture_image(format: image::ImageFormat) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(3, 2, image::Rgb([37, 98, 122]))
            .write_to(&mut out, format)
            .unwrap();
        out.into_inner()
    }
    fn bmp_fixture(top_down: bool) -> Vec<u8> {
        // 2x2 BGR, row stride 8 (2 bytes padding). Different upper/lower
        // colors establish correct orientation, alpha and row padding.
        let mut out = vec![0; 54];
        out[..2].copy_from_slice(b"BM");
        out[2..6].copy_from_slice(&70u32.to_le_bytes());
        out[10..14].copy_from_slice(&54u32.to_le_bytes());
        out[14..18].copy_from_slice(&40u32.to_le_bytes());
        out[18..22].copy_from_slice(&2i32.to_le_bytes());
        out[22..26].copy_from_slice(&(if top_down { -2i32 } else { 2i32 }).to_le_bytes());
        out[26..28].copy_from_slice(&1u16.to_le_bytes());
        out[28..30].copy_from_slice(&24u16.to_le_bytes());
        out[34..38].copy_from_slice(&16u32.to_le_bytes());
        let top = [0, 0, 255, 0, 255, 0, 0xaa, 0xbb];
        let bottom = [255, 0, 0, 255, 255, 255, 0xcc, 0xdd];
        for row in if top_down {
            [top, bottom]
        } else {
            [bottom, top]
        } {
            out.extend_from_slice(&row);
        }
        out
    }
    #[test]
    fn saved_bmp24_top_down_bottom_up_normalized_immutable_and_exact_mime() {
        let dir = tempfile::tempdir().unwrap();
        for top_down in [true, false] {
            let mut bytes = bmp_fixture(top_down);
            if top_down {
                bytes[34..38].fill(0);
            } // valid BI_RGB omitted size
            let path = dir
                .path()
                .join(if top_down { "top.bmp" } else { "bottom.bmp" });
            std::fs::write(&path, &bytes).unwrap();
            let receipt = receipt("image/bmp", &bytes);
            let Some(SavedPreview::Image(preview)) =
                SavedPreview::after_save(&path, &receipt, &bytes)
            else {
                panic!("exact BMP24 missing")
            };
            assert_eq!(preview.dimensions(), (2, 2));
            assert_eq!(preview.sha256(), receipt.sha256);
            assert_eq!(preview.mime_type(), "image/bmp");
            assert_eq!(preview.source_bytes(), 70);
            let decoded = image::load_from_memory(preview.png()).unwrap().to_rgba8();
            assert_eq!(*decoded.get_pixel(0, 0), image::Rgba([255, 0, 0, 255]));
            assert_eq!(*decoded.get_pixel(1, 0), image::Rgba([0, 255, 0, 255]));
            assert_eq!(*decoded.get_pixel(0, 1), image::Rgba([0, 0, 255, 255]));
            assert_eq!(*decoded.get_pixel(1, 1), image::Rgba([255, 255, 255, 255]));
            std::fs::write(&path, b"replacement").unwrap();
            assert_eq!(
                image::load_from_memory(preview.png()).unwrap().to_rgba8(),
                decoded
            );
            let mut wrong = receipt;
            wrong.transport_mime_type = Some("application/octet-stream".into());
            assert!(SavedPreview::after_save(&path, &wrong, &bytes).is_none());
            wrong.transport_mime_type = Some("image/bmp".into());
            wrong.sha256 = "0".repeat(64);
            assert!(SavedPreview::after_save(&path, &wrong, &bytes).is_none());
            // General PNG/JPEG upload path remains unchanged.
            assert!(PreparedImage::decode(&bytes).is_err());
        }
    }
    #[test]
    fn saved_bmp24_closed_profile_rejects_malformed_headers_and_sizes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.bmp");
        let bytes = bmp_fixture(false);
        for (offset, value) in [
            (2, 69u32),
            (6, 1),
            (10, 55),
            (14, 108),
            (18, 0),
            (18, u32::MAX),
            (18, 4097),
            (22, 0),
            (22, i32::MIN as u32),
            (22, 4097),
            (30, 1),
            (30, 3),
            (34, 15),
            (34, 17),
            (46, 1),
            (50, 1),
        ] {
            let mut bad = bytes.clone();
            bad[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            assert!(
                SavedPreview::after_save(&path, &receipt("image/bmp", &bad), &bad).is_none(),
                "offset {offset} value {value}"
            );
        }
        for (offset, value) in [(26, 2u16), (28, 8), (28, 16), (28, 32)] {
            let mut bad = bytes.clone();
            bad[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
            assert!(SavedPreview::after_save(&path, &receipt("image/bmp", &bad), &bad).is_none());
        }
        for n in [0, 1, 13, 14, 53, 54, 69] {
            let truncated = &bytes[..n];
            assert!(
                SavedPreview::after_save(&path, &receipt("image/bmp", truncated), truncated)
                    .is_none()
            );
        }
        let mut trailing = bytes.clone();
        trailing.push(0);
        trailing[2..6].copy_from_slice(&71u32.to_le_bytes());
        assert!(
            SavedPreview::after_save(&path, &receipt("image/bmp", &trailing), &trailing).is_none()
        );
        let mut wrong = bytes.clone();
        wrong[0] = b'X';
        assert!(SavedPreview::after_save(&path, &receipt("image/bmp", &wrong), &wrong).is_none());
        let oversized = vec![0; crate::attachment::MAX_INPUT as usize + 1];
        assert!(
            SavedPreview::after_save(&path, &receipt("image/bmp", &oversized), &oversized)
                .is_none()
        );
        assert!(SavedPreview::after_save(&path, &receipt("image/jpeg", &bytes), &bytes).is_none());
    }

    #[test]
    fn image_snapshot_mime_digest_and_immutable_normalized_pixels() {
        let t = tempfile::tempdir().unwrap();
        for (format, mime) in [
            (image::ImageFormat::Png, "image/png"),
            (image::ImageFormat::Jpeg, "image/jpeg"),
        ] {
            let bytes = fixture_image(format);
            let path = t.path().join("downloaded-image");
            std::fs::write(&path, &bytes).unwrap();
            let receipt = receipt(mime, &bytes);
            let Some(SavedPreview::Image(preview)) =
                SavedPreview::after_save(&path, &receipt, &bytes)
            else {
                panic!("safe image snapshot missing");
            };
            assert_eq!(preview.path(), Some(path.as_path()));
            assert_eq!(preview.sha256(), receipt.sha256);
            assert_eq!(preview.source_bytes(), bytes.len());
            assert_eq!(preview.mime_type(), mime);
            assert_eq!(preview.dimensions(), (3, 2));
            assert_eq!(
                image::guess_format(preview.png()).unwrap(),
                image::ImageFormat::Png
            );
            let expected = PreparedImage::decode(&bytes).unwrap();
            assert_eq!(preview.preview_sha256(), expected.receipt().sha256);
            assert_eq!(preview.png(), expected.png());
            std::fs::write(&path, b"replacement").unwrap();
            assert_eq!(preview.png(), expected.png());
            assert!(SavedImagePreview::after_save(&path, &receipt, b"replacement").is_none());
            assert!(
                SavedImagePreview::after_save(Path::new("relative.png"), &receipt, &bytes)
                    .is_none()
            );
        }
    }
    #[test]
    fn image_preview_rejects_mismatched_mime_invalid_digest_and_bounded_input() {
        let t = tempfile::tempdir().unwrap();
        let path = t.path().join("download");
        let png = fixture_image(image::ImageFormat::Png);
        for mime in [
            "image/jpeg",
            "image/svg+xml",
            "image/gif",
            "application/octet-stream",
            "text/plain",
        ] {
            assert!(SavedImagePreview::after_save(&path, &receipt(mime, &png), &png).is_none());
        }
        let mut wrong = receipt("image/png", &png);
        wrong.sha256 = "0".repeat(64);
        assert!(SavedImagePreview::after_save(&path, &wrong, &png).is_none());
        let corrupt = &png[..16];
        assert!(
            SavedImagePreview::after_save(&path, &receipt("image/png", corrupt), corrupt).is_none()
        );
        let oversized = vec![0; crate::attachment::MAX_INPUT as usize + 1];
        assert!(
            SavedImagePreview::after_save(&path, &receipt("image/png", &oversized), &oversized)
                .is_none()
        );
    }
    #[test]
    fn bound_exact_saved_bytes_and_path_not_later_replacement() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("local.txt");
        let bytes = "Привет <script>inert</script>".as_bytes();
        std::fs::write(&path, bytes).unwrap();
        let receipt = receipt("text/plain", bytes);
        let preview = SavedTextPreview::after_save(&path, &receipt, bytes).unwrap();
        assert_eq!(preview.path(), Some(path.as_path()));
        assert_eq!(preview.sha256(), receipt.sha256);
        std::fs::write(&path, "different local file").unwrap();
        assert_eq!(preview.text().as_bytes(), bytes);
        assert!(SavedTextPreview::after_save(&path, &receipt, b"different local file").is_none());
        assert!(SavedTextPreview::after_save(Path::new("relative.txt"), &receipt, bytes).is_none());
        assert!(SavedTextPreview::after_save(&temp.path().join("../x"), &receipt, bytes).is_none());
    }
    #[test]
    fn text_snapshot_preserves_only_receipt_mime_not_filename_guess() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = b"# Safe document

![inert](https://example.invalid/image.png)";
        let path = dir.path().join("document.bin");
        std::fs::write(&path, bytes).unwrap();
        let markdown =
            SavedTextPreview::after_save(&path, &receipt("text/markdown", bytes), bytes).unwrap();
        assert_eq!(markdown.mime_type(), "text/markdown");
        assert_eq!(markdown.text().as_bytes(), bytes);
        let path = dir.path().join("plain.md");
        std::fs::write(&path, bytes).unwrap();
        let plain =
            SavedTextPreview::after_save(&path, &receipt("text/plain", bytes), bytes).unwrap();
        assert_eq!(plain.mime_type(), "text/plain");
        assert_eq!(plain.text(), markdown.text());
    }
    #[test]
    fn refuses_html_binary_controls_and_preview_complexity() {
        let t = tempfile::tempdir().unwrap();
        let path = t.path().join("local.txt");
        let bytes = b"<script>x</script>";
        assert!(SavedTextPreview::after_save(&path, &receipt("text/html", bytes), bytes).is_none());
        for bytes in [b"\0".as_slice(), b"\x1b", b"\xff", "\u{202e}".as_bytes()] {
            assert!(
                SavedTextPreview::after_save(&path, &receipt("text/plain", bytes), bytes).is_none()
            );
        }
        for text in [
            "x".repeat(MAX_PREVIEW_BYTES + 1),
            "x".repeat(MAX_LINE_BYTES + 1),
            "x\n".repeat(MAX_PREVIEW_LINES + 1),
        ] {
            assert!(
                SavedTextPreview::after_save(
                    &path,
                    &receipt("text/plain", text.as_bytes()),
                    text.as_bytes()
                )
                .is_none()
            );
        }
    }
}

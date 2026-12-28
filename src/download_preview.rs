//! Bounded, ephemeral plaintext or PNG/JPEG snapshot of a successfully saved Dot file.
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
    pub fn path(&self) -> &Path {
        match self {
            Self::Text(p) => p.path(),
            Self::Image(p) => p.path(),
            #[cfg(target_os = "linux")]
            Self::Audio(p) => p.candidate().path(),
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
fn exact_saved_source(path: &Path, receipt: &DownloadReceipt, bytes: &[u8], limit: usize) -> bool {
    if !path.is_absolute()
        || path.file_name().is_none()
        || path.components().any(|c| matches!(c, Component::ParentDir))
        || bytes.len() > limit
        || bytes.len() != receipt.bytes
    {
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
        let secret = credentials
            .get(account.id)
            .ok_or(crate::Error::MissingCredential)?;
        let scope = Self {
            account: account.clone(),
            generation: credentials
                .generation(account.id)
                .ok_or(crate::Error::MissingCredential)?,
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
        &self.account == account
            && self.credential_sha.as_ref() == credential_sha.as_ref()
            && self.message == receipt.message_id
            && self.library_node == receipt.library_node_id
            && self.file == receipt.file_id
    }
    fn check_current(
        &self,
        state: &crate::Snapshot,
        credentials: &crate::Credentials,
        pane: SavedMediaPane,
    ) -> crate::Result<()> {
        state.active_account_for(&self.account, crate::active_route::RouteUse::Direct)?;
        if pane != self.pane || credentials.generation(self.account.id) != Some(self.generation) {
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

/// Only produced after an exclusive, successful save of the exact source.
/// Its immutable bounded bytes remain zeroizing and can only be copied into a
/// worker input after rechecking the current scope. No PDF has been parsed.
pub struct SavedPdfSource {
    scope: SavedPdfScope,
    path: PathBuf,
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
        if receipt.mime_type.as_deref() != Some("application/pdf")
            || !exact_saved_source(path, receipt, bytes, MAX_PDF_SOURCE_BYTES)
            || !bytes.starts_with(b"%PDF-")
        {
            return None;
        }
        Some(Self {
            scope,
            path: path.to_path_buf(),
            sha256: receipt.sha256.clone(),
            bytes: std::sync::Arc::new(zeroize::Zeroizing::new(bytes.to_vec())),
        })
    }
    pub fn path(&self) -> &Path {
        &self.path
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

/// Source digest is of the exact successfully saved bytes. Display bytes are
/// separately normalized PNG with source metadata removed, and never expose
/// the original path as a decoder input or a reusable upload object.
pub struct SavedImagePreview {
    path: PathBuf,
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
        let mime = receipt.mime_type.as_deref()?;
        let expected = match mime {
            "image/png" => image::ImageFormat::Png,
            "image/jpeg" => image::ImageFormat::Jpeg,
            _ => return None,
        };
        if !exact_saved_source(path, receipt, bytes, crate::attachment::MAX_INPUT as usize)
            || image::guess_format(bytes).ok() != Some(expected)
        {
            return None;
        }
        let normalized = PreparedImage::decode(bytes).ok()?;
        let meta = normalized.receipt();
        Some(Self {
            path: path.to_path_buf(),
            sha256: receipt.sha256.clone(),
            source_bytes: receipt.bytes,
            mime_type: mime.into(),
            width: meta.width,
            height: meta.height,
            png_sha256: meta.sha256.clone(),
            png: zeroize::Zeroizing::new(normalized.png().to_vec()),
        })
    }
    pub fn path(&self) -> &Path {
        &self.path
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
    path: PathBuf,
    text: zeroize::Zeroizing<String>,
    sha256: String,
    mime_type: String,
}
impl SavedTextPreview {
    // Only the successful Downloaded save path calls this. It takes the same
    // immutable bytes and provider receipt that save_new actually wrote.
    pub(crate) fn after_save(path: &Path, receipt: &DownloadReceipt, bytes: &[u8]) -> Option<Self> {
        let mime = receipt.mime_type.as_deref()?;
        if !matches!(
            mime,
            "text/plain" | "text/markdown" | "text/csv" | "application/json"
        ) || !exact_saved_source(path, receipt, bytes, MAX_PREVIEW_BYTES)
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
            path: path.to_path_buf(),
            text: zeroize::Zeroizing::new(text.to_owned()),
            sha256: receipt.sha256.clone(),
            mime_type: mime.to_owned(),
        })
    }
    pub fn path(&self) -> &Path {
        &self.path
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
            assert_eq!(preview.path(), path);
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
        assert_eq!(preview.path(), path);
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

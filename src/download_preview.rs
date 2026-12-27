//! A bounded, ephemeral plaintext snapshot of a successfully saved Dot file.
//! Never reopens the path (and therefore cannot follow a later symlink or
//! replacement), renders HTML, accesses a URL or executes the content.
use crate::dot::DownloadReceipt;
use std::path::{Component, Path, PathBuf};

pub const MAX_PREVIEW_BYTES: usize = 64 * 1024;
const MAX_PREVIEW_LINES: usize = 1024;
const MAX_LINE_BYTES: usize = 4096;

pub struct SavedTextPreview {
    path: PathBuf,
    text: zeroize::Zeroizing<String>,
    sha256: String,
}
impl SavedTextPreview {
    // Only the successful Downloaded save path calls this. It takes the same
    // immutable bytes and provider receipt that save_new actually wrote.
    pub(crate) fn after_save(path: &Path, receipt: &DownloadReceipt, bytes: &[u8]) -> Option<Self> {
        if !path.is_absolute()
            || path.file_name().is_none()
            || path.components().any(|c| matches!(c, Component::ParentDir))
            || bytes.len() > MAX_PREVIEW_BYTES
            || bytes.len() != receipt.bytes
            || !matches!(
                receipt.mime_type.as_deref(),
                Some("text/plain" | "text/markdown" | "text/csv" | "application/json")
            )
        {
            return None;
        }
        let sha256: String = ring::digest::digest(&ring::digest::SHA256, bytes)
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if sha256 != receipt.sha256 {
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
            sha256,
        })
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn text(&self) -> &str {
        &self.text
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
        }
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

//! Explicit local image preparation. Decode only bounded PNG/JPEG, then
//! re-encode RGBA as PNG to remove source metadata and path information.
//! Original bytes are never sent. Prepared bytes are ephemeral.
use crate::{Account, Error, Message, Provider, Result, Role, workspace::Scope};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use image::{ImageFormat, ImageReader, Limits};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    io::{Cursor, Read},
    path::Path,
};

pub const MAX_INPUT: u64 = 8 * 1024 * 1024;
pub const MAX_OUTPUT: usize = 4 * 1024 * 1024;
pub const MAX_DIMENSION: u32 = 4096;
pub const MAX_PIXELS: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageReceipt {
    pub sha256: String,
    pub width: u32,
    pub height: u32,
    pub bytes: usize,
}
impl ImageReceipt {
    pub fn validate(&self) -> Result<()> {
        if self.sha256.len() != 64
            || !self
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
            || !valid_dimensions(self.width, self.height)
            || self.bytes == 0
            || self.bytes > MAX_OUTPUT
        {
            return Err(Error::Invalid("image metadata"));
        }
        Ok(())
    }
}
pub struct PreparedImage {
    receipt: ImageReceipt,
    png: Vec<u8>,
}
/// A content-specific approval cannot be constructed without matching the hash.
pub struct ApprovedImage<'a> {
    image: &'a PreparedImage,
}
impl ApprovedImage<'_> {
    pub fn receipt(&self) -> &ImageReceipt {
        self.image.receipt()
    }
    pub(crate) fn png(&self) -> &[u8] {
        self.image.png()
    }
    pub(crate) fn body(&self, a: &Account, history: &[&Message]) -> Result<Value> {
        self.image.body(a, history, &self.image.receipt.sha256)
    }
}
fn valid_dimensions(w: u32, h: u32) -> bool {
    w > 0
        && h > 0
        && w <= MAX_DIMENSION
        && h <= MAX_DIMENSION
        && u64::from(w) * u64::from(h) <= MAX_PIXELS
}
pub fn supported(p: Provider) -> bool {
    matches!(
        p,
        Provider::OpenAiCompatible | Provider::GeminiApi | Provider::Dot
    )
}
/// Single user-selected local image, pinned path/inode and bounded bytes.
pub(crate) fn read_picker_image_bytes(
    path: &Path,
    chosen: &Path,
    approved: bool,
) -> Result<zeroize::Zeroizing<Vec<u8>>> {
    if !approved
        || path != chosen
        || !path.is_absolute()
        || path.components().any(|c| {
            matches!(
                c,
                std::path::Component::ParentDir | std::path::Component::CurDir
            )
        })
    {
        return Err(Error::Conflict);
    }
    let file = crate::workspace::read_pinned(path)?;
    let mut bytes = zeroize::Zeroizing::new(Vec::new());
    file.take(MAX_INPUT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Local)?;
    Ok(bytes)
}

/// Bounded PNG/JPEG decode shared by reviewed message images and local
/// avatar photos. No source metadata or path enters decoded pixels.
pub(crate) fn decode_bounded_rgba(bytes: &[u8]) -> Result<image::RgbaImage> {
    if bytes.is_empty() || bytes.len() as u64 > MAX_INPUT {
        return Err(Error::Limit);
    }
    let format = image::guess_format(bytes).map_err(|_| Error::Invalid("image format"))?;
    if !matches!(format, ImageFormat::Png | ImageFormat::Jpeg) {
        return Err(Error::Invalid("only PNG/JPEG accepted"));
    }
    let (width, height) = ImageReader::with_format(Cursor::new(bytes), format)
        .into_dimensions()
        .map_err(|_| Error::Invalid("image header"))?;
    if !valid_dimensions(width, height) {
        return Err(Error::Limit);
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|_| Error::Invalid("image decoding"))?
        .into_rgba8();
    if image.dimensions() != (width, height) {
        return Err(Error::Conflict);
    }
    Ok(image)
}
impl PreparedImage {
    pub fn open(scope: &Scope, path: &Path, approved: bool) -> Result<Self> {
        Self::decode(&scope.read_bytes(path, approved, MAX_INPUT)?)
    }
    /// Exact file capability from the native chooser, not a directory
    /// grant. The selected path must match verbatim and open as a pinned
    /// regular file, with no symlink traversal or fallback.
    pub fn open_picker_selection(path: &Path, chosen: &Path, approved: bool) -> Result<Self> {
        Self::decode(&read_picker_image_bytes(path, chosen, approved)?)
    }
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let image = decode_bounded_rgba(bytes)?;
        let (width, height) = image.dimensions();
        let mut output = Cursor::new(Vec::new());
        image
            .write_to(&mut output, ImageFormat::Png)
            .map_err(|_| Error::Local)?;
        let png = output.into_inner();
        if png.len() > MAX_OUTPUT {
            return Err(Error::Limit);
        }
        let hash = ring::digest::digest(&ring::digest::SHA256, &png)
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let receipt = ImageReceipt {
            sha256: hash,
            width,
            height,
            bytes: png.len(),
        };
        receipt.validate()?;
        Ok(Self { receipt, png })
    }
    pub fn receipt(&self) -> &ImageReceipt {
        &self.receipt
    }
    pub fn png(&self) -> &[u8] {
        &self.png
    }
    pub fn confirm(&self, digest: &str) -> Result<()> {
        if digest != self.receipt.sha256 {
            return Err(Error::Conflict);
        }
        Ok(())
    }
    pub fn approve(&self, digest: &str) -> Result<ApprovedImage<'_>> {
        self.confirm(digest)?;
        Ok(ApprovedImage { image: self })
    }
    /// Encodes one image into the last user turn only. Earlier turns are text
    /// context and never contain old image bytes or arbitrary URL references.
    pub fn body(&self, a: &Account, history: &[&Message], approved_sha: &str) -> Result<Value> {
        self.confirm(approved_sha)?;
        if !supported(a.provider) {
            return Err(Error::Unsupported);
        }
        let last = history
            .last()
            .filter(|m| m.role == Role::User)
            .ok_or(Error::Invalid(
                "image must be attached to latest user prompt",
            ))?;
        let encoded = STANDARD.encode(&self.png);
        match a.provider {
            Provider::OpenAiCompatible => {
                let mut body = crate::generation::openai_body(a, history, false)?;
                let messages = body["messages"].as_array_mut().ok_or(Error::Protocol)?;
                let turn = messages.last_mut().ok_or(Error::Protocol)?;
                turn["content"] = json!([{"type":"text","text":last.text},{"type":"image_url","image_url":{"url":format!("data:image/png;base64,{encoded}")}}]);
                Ok(body)
            }
            Provider::GeminiApi => {
                let mut body = crate::generation::gemini_body(a, history)?;
                let turns = body["contents"].as_array_mut().ok_or(Error::Protocol)?;
                let turn = turns.last_mut().ok_or(Error::Protocol)?;
                turn["parts"] = json!([{"text":last.text},{"inlineData":{"mimeType":"image/png","data":encoded}}]);
                Ok(body)
            }
            _ => Err(Error::Unsupported),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::Delivery;
    fn fixture(format: ImageFormat) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image::RgbImage::from_pixel(2, 3, image::Rgb([90, 20, 10]))
            .write_to(&mut out, format)
            .unwrap();
        out.into_inner()
    }
    #[test]
    fn picker_image_exact_path_png_jpeg_no_symlink_or_raw_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let png = dir.path().join("chosen.png");
        let jpg = dir.path().join("chosen.jpg");
        let wrong = dir.path().join("not-image.png");
        std::fs::write(&png, fixture(ImageFormat::Png)).unwrap();
        std::fs::write(&jpg, fixture(ImageFormat::Jpeg)).unwrap();
        std::fs::write(&wrong, b"plain text").unwrap();
        assert!(PreparedImage::open_picker_selection(&png, &jpg, true).is_err());
        assert!(PreparedImage::open_picker_selection(&png, &png, false).is_err());
        assert!(PreparedImage::open_picker_selection(&wrong, &wrong, true).is_err());
        for path in [&png, &jpg] {
            let image = PreparedImage::open_picker_selection(path, path, true).unwrap();
            let expected = PreparedImage::decode(&std::fs::read(path).unwrap()).unwrap();
            assert_eq!(image.receipt(), expected.receipt());
            assert_eq!(image.png(), expected.png());
            assert_eq!(image::guess_format(image.png()).unwrap(), ImageFormat::Png);
        }
        #[cfg(target_os = "linux")]
        {
            let link = dir.path().join("symlink.png");
            std::os::unix::fs::symlink(&png, &link).unwrap();
            assert!(PreparedImage::open_picker_selection(&link, &link, true).is_err());
        }
    }
    #[test]
    fn scoped_decode_and_exact_body() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("picture.jpeg");
        std::fs::write(&file, fixture(ImageFormat::Jpeg)).unwrap();
        let scope = Scope::new(&[d.path().to_path_buf()]).unwrap();
        assert!(PreparedImage::open(&scope, &file, false).is_err());
        let image = PreparedImage::open(&scope, &file, true).unwrap();
        assert_eq!((image.receipt.width, image.receipt.height), (2, 3));
        assert_eq!(image::guess_format(image.png()).unwrap(), ImageFormat::Png);
        let msg = Message::new(Role::User, "look".into(), None, Delivery::Sending).unwrap();
        for provider in [Provider::GeminiApi, Provider::OpenAiCompatible] {
            let a = Account::new("fixture", provider, provider.default_url(), "test").unwrap();
            assert!(image.body(&a, &[&msg], "wrong").is_err());
            let body = image.body(&a, &[&msg], &image.receipt.sha256).unwrap();
            let raw = if provider == Provider::GeminiApi {
                body["contents"][0]["parts"][1]["inlineData"]["data"]
                    .as_str()
                    .unwrap()
            } else {
                body["messages"][0]["content"][1]["image_url"]["url"]
                    .as_str()
                    .unwrap()
                    .strip_prefix("data:image/png;base64,")
                    .unwrap()
            };
            assert_eq!(STANDARD.decode(raw).unwrap(), image.png());
            assert!(!body.to_string().contains("picture.jpeg"));
        }
        assert!(PreparedImage::decode(b"not an image").is_err());
        assert!(PreparedImage::decode(&fixture(ImageFormat::Png)[..16]).is_err());
    }
}

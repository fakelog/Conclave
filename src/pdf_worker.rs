//! Explicit read-only local PDF raster worker. The parent never parses PDF;
//! only the disposable, kernel-restricted child receives the immutable bytes.
use crate::{Error, Result};
use hayro::{
    RenderCache, RenderSettings,
    hayro_interpret::{InterpreterSettings, RenderContent, util::TransformExt},
    hayro_syntax::Pdf,
    kurbo::Affine,
    vello_cpu::{Pixmap, RasterizerSettings, RenderContext, Resources, TargetInit},
};
use std::{
    io::{Read, Write},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU16, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

pub const MAX_PDF_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_PDF_PAGES: u16 = 100;
const MAX_AXIS: u16 = 4096;
const MAX_PIXELS: usize = 8 * 1024 * 1024;
const REQUEST_MAGIC: &[u8; 5] = b"CPDF\x01";
const RESPONSE_MAGIC: &[u8; 5] = b"CPDR\x01";
const REQUEST_HEADER: usize = 15;
const RESPONSE_HEADER: usize = 15;
const MAX_RESPONSE: usize = RESPONSE_HEADER + MAX_PIXELS * 4;
const DEADLINE: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderRequest {
    page: u16,
    max_width: u16,
    max_height: u16,
}
impl RenderRequest {
    /// Zero-based page index and explicitly bounded output raster dimensions.
    pub fn new(page: u16, max_width: u16, max_height: u16) -> Result<Self> {
        if page >= MAX_PDF_PAGES || !valid_dimensions(max_width, max_height) {
            return Err(Error::Limit);
        }
        Ok(Self {
            page,
            max_width,
            max_height,
        })
    }
}
fn valid_dimensions(width: u16, height: u16) -> bool {
    width != 0
        && height != 0
        && width <= MAX_AXIS
        && height <= MAX_AXIS
        && usize::from(width) * usize::from(height) <= MAX_PIXELS
}

pub struct RenderedPdfPage {
    page: u16,
    page_count: u16,
    width: u16,
    height: u16,
    warnings: u16,
    rgba: Vec<u8>,
}
impl RenderedPdfPage {
    pub fn page_index(&self) -> u16 {
        self.page
    }
    pub fn page_count(&self) -> u16 {
        self.page_count
    }
    pub fn dimensions(&self) -> (u16, u16) {
        (self.width, self.height)
    }
    pub fn warnings(&self) -> u16 {
        self.warnings
    }
    /// Opaque RGBA8, validated against dimensions and bounded length.
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }
}

fn check_source(bytes: &[u8]) -> Result<()> {
    if bytes.is_empty() || bytes.len() > MAX_PDF_BYTES {
        return Err(Error::Limit);
    }
    // A conservative preview envelope, not PDF validity or a strict parser.
    let end = bytes
        .iter()
        .rposition(|b| !matches!(b, b' ' | b'\t' | b'\r' | b'\n' | 0x0c));
    if !bytes.starts_with(b"%PDF-") || !end.is_some_and(|i| bytes[..=i].ends_with(b"%%EOF")) {
        return Err(Error::Protocol);
    }
    Ok(())
}
fn u16_at(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}
fn request_header(request: RenderRequest, len: usize) -> [u8; REQUEST_HEADER] {
    let mut header = [0; REQUEST_HEADER];
    header[..5].copy_from_slice(REQUEST_MAGIC);
    header[5..9].copy_from_slice(&(len as u32).to_le_bytes());
    header[9..11].copy_from_slice(&request.page.to_le_bytes());
    header[11..13].copy_from_slice(&request.max_width.to_le_bytes());
    header[13..15].copy_from_slice(&request.max_height.to_le_bytes());
    header
}
fn parse_response(mut bytes: Vec<u8>, request: RenderRequest) -> Result<RenderedPdfPage> {
    if bytes.len() < RESPONSE_HEADER || &bytes[..5] != RESPONSE_MAGIC {
        return Err(Error::Protocol);
    }
    let page = u16_at(&bytes, 5);
    let page_count = u16_at(&bytes, 7);
    let width = u16_at(&bytes, 9);
    let height = u16_at(&bytes, 11);
    let warnings = u16_at(&bytes, 13);
    if page != request.page
        || page_count == 0
        || page_count > MAX_PDF_PAGES
        || page >= page_count
        || !valid_dimensions(width, height)
        || width > request.max_width
        || height > request.max_height
        || bytes.len() != RESPONSE_HEADER + usize::from(width) * usize::from(height) * 4
    {
        return Err(Error::Protocol);
    }
    let rgba = bytes.split_off(RESPONSE_HEADER);
    if rgba.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 255) {
        return Err(Error::Protocol);
    }
    Ok(RenderedPdfPage {
        page,
        page_count,
        width,
        height,
        warnings,
        rgba,
    })
}

struct ReapChild {
    child: Child,
    reaped: bool,
}
impl Drop for ReapChild {
    fn drop(&mut self) {
        if !self.reaped {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
fn nonblocking(fd: &impl std::os::fd::AsFd) -> Result<()> {
    use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
    let flags = fcntl_getfl(fd).map_err(|_| Error::Local)?;
    fcntl_setfl(fd, flags | OFlags::NONBLOCK).map_err(|_| Error::Local)
}

/// Launch this exact executable's early, sandboxed worker entry. No source
/// path, account, credentials, URL or command string is passed. One raster
/// response is accepted only after exact framing and successful child exit.
pub fn render_saved_pdf(
    bytes: &[u8],
    request: RenderRequest,
    cancel: &AtomicBool,
) -> Result<RenderedPdfPage> {
    check_source(bytes)?;
    if cancel.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    let deadline = Instant::now() + DEADLINE;
    // Linux procfs resolves this to the *running inode*, including an
    // extracted/mounted AppImage. Never re-open a replaceable executable path.
    let child = Command::new("/proc/self/exe")
        .arg("--internal-pdf-worker")
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| Error::Local)?;
    supervise_child(child, bytes, request, cancel, deadline)
}

fn supervise_child(
    child: Child,
    bytes: &[u8],
    request: RenderRequest,
    cancel: &AtomicBool,
    deadline: Instant,
) -> Result<RenderedPdfPage> {
    let mut guard = ReapChild {
        child,
        reaped: false,
    };
    let mut input = Some(guard.child.stdin.take().ok_or(Error::Local)?);
    let mut output = guard.child.stdout.take().ok_or(Error::Local)?;
    nonblocking(input.as_ref().ok_or(Error::Local)?)?;
    nonblocking(&output)?;
    let header = request_header(request, bytes.len());
    let mut sent = 0;
    let mut received = Vec::new();
    let mut eof = false;
    let mut exit = None;
    let mut chunk = [0u8; 64 * 1024];
    loop {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        if Instant::now() >= deadline {
            return Err(Error::Limit);
        }
        let mut progressed = false;
        if let Some(pipe) = input.as_mut() {
            let pending = if sent < header.len() {
                &header[sent..]
            } else {
                &bytes[sent - header.len()..]
            };
            match pipe.write(pending) {
                Ok(0) => return Err(Error::Protocol),
                Ok(n) => {
                    sent += n;
                    progressed = true;
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted
                    ) => {}
                Err(_) => return Err(Error::Protocol),
            }
            if sent == header.len() + bytes.len() {
                input.take();
            }
        }
        if !eof {
            match output.read(&mut chunk) {
                Ok(0) => eof = true,
                Ok(n) => {
                    if received.len() + n > MAX_RESPONSE {
                        return Err(Error::Limit);
                    }
                    received.extend_from_slice(&chunk[..n]);
                    progressed = true;
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted
                    ) => {}
                Err(_) => return Err(Error::Protocol),
            }
        }
        if exit.is_none() {
            exit = guard.child.try_wait().map_err(|_| Error::Local)?;
            guard.reaped = exit.is_some();
        }
        if let Some(status) = exit {
            if !status.success() || input.is_some() {
                return Err(Error::Protocol);
            }
            if eof {
                return parse_response(received, request);
            }
        }
        if !progressed {
            thread::sleep(Duration::from_millis(2));
        }
    }
}

fn worker(input: &mut impl Read, output: &mut impl Write) -> Result<()> {
    let mut header = [0; REQUEST_HEADER];
    input.read_exact(&mut header).map_err(|_| Error::Protocol)?;
    if &header[..5] != REQUEST_MAGIC {
        return Err(Error::Protocol);
    }
    let len = u32::from_le_bytes(header[5..9].try_into().map_err(|_| Error::Protocol)?) as usize;
    if len == 0 || len > MAX_PDF_BYTES {
        return Err(Error::Limit);
    }
    let request = RenderRequest::new(u16_at(&header, 9), u16_at(&header, 11), u16_at(&header, 13))?;
    let mut bytes = vec![0; len];
    input.read_exact(&mut bytes).map_err(|_| Error::Protocol)?;
    if input.read(&mut [0]).map_err(|_| Error::Protocol)? != 0 {
        return Err(Error::Protocol);
    }
    check_source(&bytes)?;
    // Eager xref/page tree parsing is already inside the process limits.
    let pdf = Pdf::new(bytes).map_err(|_| Error::Protocol)?;
    let page_count = u16::try_from(pdf.pages().len()).map_err(|_| Error::Limit)?;
    if page_count == 0 || page_count > MAX_PDF_PAGES {
        return Err(Error::Limit);
    }
    let page = pdf
        .pages()
        .get(usize::from(request.page))
        .ok_or(Error::Protocol)?;
    for rect in [
        page.media_box(),
        page.crop_box(),
        page.intersected_crop_box(),
    ] {
        if [rect.x0, rect.y0, rect.x1, rect.y1]
            .iter()
            .any(|n| !n.is_finite() || n.abs() > 1_000_000.0)
            || rect.width() <= 0.
            || rect.height() <= 0.
        {
            return Err(Error::Protocol);
        }
    }
    let (width, height) = page.render_dimensions();
    let (width, height) = (f64::from(width), f64::from(height));
    if !width.is_finite() || !height.is_finite() || width <= 0. || height <= 0. {
        return Err(Error::Protocol);
    }
    let scale = (f64::from(request.max_width) / width).min(f64::from(request.max_height) / height);
    let (raster_width, raster_height) = ((width * scale).floor(), (height * scale).floor());
    if !(1.0..=f64::from(request.max_width)).contains(&raster_width)
        || !(1.0..=f64::from(request.max_height)).contains(&raster_height)
    {
        return Err(Error::Limit);
    }
    let (raster_width, raster_height) = (raster_width as u16, raster_height as u16);
    if !valid_dimensions(raster_width, raster_height) {
        return Err(Error::Limit);
    }
    let warnings = Arc::new(AtomicU16::new(0));
    let sink = warnings.clone();
    let settings = InterpreterSettings {
        render_content: RenderContent::PAGE,
        warning_sink: Arc::new(move |_| {
            let _ = sink.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                Some(n.saturating_add(1))
            });
        }),
        ..Default::default()
    };
    // The raster bounds precede Vello allocations; internal decompression,
    // fonts and paths remain protected by hard worker memory/CPU limits.
    let mut ctx = RenderContext::new_with(
        raster_width,
        raster_height,
        hayro::vello_cpu::RenderSettings {
            num_threads: 0,
            ..Default::default()
        },
    );
    let transform = Affine::scale(scale) * page.initial_transform(true).to_kurbo();
    hayro::render_into(
        page,
        &RenderCache::new(),
        &settings,
        &RenderSettings::default(),
        &mut ctx,
        transform,
    );
    ctx.flush();
    if ctx.width() != raster_width || ctx.height() != raster_height {
        return Err(Error::Protocol);
    }
    let mut pixmap = Pixmap::new(raster_width, raster_height);
    ctx.render_with(
        &mut pixmap,
        &mut Resources::default(),
        RasterizerSettings {
            target_init: TargetInit::Clear(hayro::vello_cpu::color::palette::css::WHITE),
            ..Default::default()
        },
    );
    let mut header = [0; RESPONSE_HEADER];
    header[..5].copy_from_slice(RESPONSE_MAGIC);
    for (index, value) in [
        request.page,
        page_count,
        raster_width,
        raster_height,
        warnings.load(Ordering::Relaxed),
    ]
    .into_iter()
    .enumerate()
    {
        header[5 + index * 2..7 + index * 2].copy_from_slice(&value.to_le_bytes());
    }
    output.write_all(&header).map_err(|_| Error::Local)?;
    output
        .write_all(pixmap.data_as_u8_slice())
        .map_err(|_| Error::Local)?;
    output.flush().map_err(|_| Error::Local)
}

/// Call before GUI/store initialization. Internal worker mode can only
/// render data from bounded stdin to stdout after a successful kernel gate.
pub fn internal_worker_entry() -> Option<u8> {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--internal-pdf-worker")) {
        return None;
    }
    if args.next().is_some() || std::env::vars_os().next().is_some() {
        return Some(2);
    }
    // Initialize Rust stdio before restricting syscalls; no untrusted data
    // is read until after the actual sandbox gate.
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    if conclave_pdf_sandbox::enter().is_err() {
        return Some(2);
    }
    Some(if worker(&mut input, &mut output).is_ok() {
        0
    } else {
        2
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supervisor_deadline_and_inflight_cancel_kill_and_reap() {
        for cancel_inflight in [false, true] {
            // Synthetic sleeper tests the very same bounded pipe supervisor;
            // the production API has no caller-supplied executable path.
            let child = Command::new("/bin/sleep")
                .arg("60")
                .env_clear()
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let pid = child.id();
            let cancel = Arc::new(AtomicBool::new(false));
            let signal = cancel.clone();
            let trigger = cancel_inflight.then(|| {
                thread::spawn(move || {
                    thread::sleep(Duration::from_millis(20));
                    signal.store(true, Ordering::Release);
                })
            });
            let result = supervise_child(
                child,
                b"fixture",
                RenderRequest::new(0, 20, 20).unwrap(),
                &cancel,
                Instant::now() + Duration::from_millis(150),
            );
            if let Some(trigger) = trigger {
                trigger.join().unwrap();
            }
            if cancel_inflight {
                assert!(matches!(result, Err(Error::Cancelled)));
            } else {
                assert!(matches!(result, Err(Error::Limit)));
            }
            assert!(
                !std::path::Path::new(&format!("/proc/{pid}")).exists(),
                "worker not reaped"
            );
        }
    }

    #[test]
    fn raster_response_requires_exact_dimensions_identity_and_opaque_pixels() {
        let request = RenderRequest::new(0, 1, 1).unwrap();
        let mut response = RESPONSE_MAGIC.to_vec();
        for field in [0u16, 1, 1, 1, 0] {
            response.extend_from_slice(&field.to_le_bytes());
        }
        response.extend_from_slice(&[1, 2, 3, 255]);
        assert!(parse_response(response.clone(), request).is_ok());
        let mut bad = response.clone();
        bad[5] = 1;
        assert!(parse_response(bad, request).is_err());
        let mut bad = response.clone();
        bad[9] = 2;
        assert!(parse_response(bad, request).is_err());
        let mut bad = response.clone();
        bad.push(0);
        assert!(parse_response(bad, request).is_err());
        let mut bad = response.clone();
        bad.pop();
        assert!(parse_response(bad, request).is_err());
        let mut bad = response;
        *bad.last_mut().unwrap() = 0;
        assert!(parse_response(bad, request).is_err());
    }
}

//! Explicit parent supervisor for the optional, separate Linux audio helper.
//! No PipeWire linkage, file reopen of saved media, account data or automatic
//! device selection. Only the fixed packaged sibling may receive reviewed PCM.
//! The package owner/current UID is trusted, including an extracted AppDir.
use crate::{audio_pcm, download_preview::SavedAudioCandidate};
use rustix::{
    fs::{Mode, OFlags, fcntl_getfl, fcntl_setfl, open},
    process::geteuid,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs::{self, File, Metadata},
    io::{self, Read, Write},
    os::{
        fd::{AsFd, AsRawFd},
        unix::{
            ffi::OsStrExt,
            fs::{FileTypeExt, MetadataExt},
        },
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
const HELPER: &str = "conclave-audio-helper";
const CONFIG_DIR: &str = "conclave-audio-config";
const CONFIG_NAME: &str = "conclave-audio.conf";
const CONFIG: &[u8] = include_bytes!("../crates/audio-helper/assets/conclave-audio.conf");
const MAX_HEADER: usize = 4096;
const MAX_PROBE: usize = 64 * 1024;
const MAX_PLAY: usize = 4096;
const MAX_STDERR: usize = 16 * 1024;
const PROBE_DEADLINE: Duration = Duration::from_secs(6);
const PLAY_OVERHEAD: Duration = Duration::from_secs(12);
static ACTIVE: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AudioFailure {
    #[error("Local audio playback is unavailable")]
    Unavailable,
    #[error("Local audio operation cancelled")]
    Cancelled,
    #[error("Local audio operation timed out")]
    TimedOut,
    #[error("Local audio helper returned an invalid result")]
    Protocol,
    #[error("Another local audio operation is active")]
    Busy,
}
type Result<T> = std::result::Result<T, AudioFailure>;
fn unavailable<T>(_: T) -> AudioFailure {
    AudioFailure::Unavailable
}
fn cancelled(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        Err(AudioFailure::Cancelled)
    } else {
        Ok(())
    }
}
struct Lease;
impl Lease {
    fn acquire() -> Result<Self> {
        ACTIVE
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| Self)
            .map_err(|_| AudioFailure::Busy)
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        ACTIVE.store(false, Ordering::Release);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Identity {
    dev: u64,
    ino: u64,
    uid: u32,
    mode: u32,
    size: u64,
    mtime: i64,
    mtime_ns: i64,
    ctime: i64,
    ctime_ns: i64,
}
impl Identity {
    fn of(m: &Metadata) -> Self {
        Self {
            dev: m.dev(),
            ino: m.ino(),
            uid: m.uid(),
            mode: m.mode(),
            size: m.size(),
            mtime: m.mtime(),
            mtime_ns: m.mtime_nsec(),
            ctime: m.ctime(),
            ctime_ns: m.ctime_nsec(),
        }
    }
    fn same_inode(&self, other: &Self) -> bool {
        self.dev == other.dev
            && self.ino == other.ino
            && self.uid == other.uid
            && self.mode == other.mode
    }
}
fn owner(m: &Metadata) -> bool {
    m.uid() == 0 || m.uid() == geteuid().as_raw()
}
fn exact_dir(path: &Path) -> Result<Metadata> {
    if !path.is_absolute() || fs::canonicalize(path).map_err(unavailable)? != path {
        return Err(AudioFailure::Unavailable);
    }
    let m = fs::symlink_metadata(path).map_err(unavailable)?;
    if !m.is_dir() {
        return Err(AudioFailure::Unavailable);
    }
    Ok(m)
}
fn package_dir(path: &Path) -> Result<Identity> {
    let m = exact_dir(path)?;
    if !owner(&m) || m.mode() & 0o022 != 0 {
        return Err(AudioFailure::Unavailable);
    }
    Ok(Identity::of(&m))
}
fn open_executable(path: &Path) -> Result<(File, Identity)> {
    let before = fs::symlink_metadata(path).map_err(unavailable)?;
    if !before.is_file()
        || !owner(&before)
        || before.mode() & 0o7022 != 0
        || before.mode() & 0o111 == 0
    {
        return Err(AudioFailure::Unavailable);
    }
    let fd = open(
        path,
        OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(unavailable)?;
    let file = File::from(fd);
    let m = file.metadata().map_err(unavailable)?;
    let pin = Identity::of(&before);
    if !m.is_file() || Identity::of(&m) != pin {
        return Err(AudioFailure::Unavailable);
    }
    Ok((file, pin))
}
fn exact_config(dir: &Path) -> Result<(Identity, Identity)> {
    let dir_pin = package_dir(dir)?;
    let mut entries = fs::read_dir(dir).map_err(unavailable)?;
    let entry = entries
        .next()
        .ok_or(AudioFailure::Unavailable)?
        .map_err(unavailable)?;
    if entry.file_name() != CONFIG_NAME || entries.next().is_some() {
        return Err(AudioFailure::Unavailable);
    }
    let path = dir.join(CONFIG_NAME);
    let before = fs::symlink_metadata(&path).map_err(unavailable)?;
    if !before.is_file()
        || !owner(&before)
        || before.mode() & 0o022 != 0
        || before.len() != CONFIG.len() as u64
    {
        return Err(AudioFailure::Unavailable);
    }
    let fd = open(
        &path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
        Mode::empty(),
    )
    .map_err(unavailable)?;
    let mut file = File::from(fd);
    let pin = Identity::of(&before);
    if Identity::of(&file.metadata().map_err(unavailable)?) != pin {
        return Err(AudioFailure::Unavailable);
    }
    let mut bytes = Vec::new();
    (&mut file)
        .take((CONFIG.len() + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(unavailable)?;
    if bytes != CONFIG
        || Identity::of(&file.metadata().map_err(unavailable)?) != pin
        || package_dir(dir)? != dir_pin
    {
        return Err(AudioFailure::Unavailable);
    }
    Ok((dir_pin, pin))
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct EnvironmentPin {
    helper_path: PathBuf,
    helper: Identity,
    config_dir: PathBuf,
    config_directory: Identity,
    config: Identity,
    runtime: PathBuf,
    runtime_dir: Identity,
    socket: Identity,
}
impl EnvironmentPin {
    fn matches(&self, other: &Self) -> bool {
        // The session directory itself can legitimately gain unrelated files;
        // require its exact inode/owner/mode and the actual socket's identity.
        self.helper_path == other.helper_path
            && self.helper == other.helper
            && self.config_dir == other.config_dir
            && self.config_directory == other.config_directory
            && self.config == other.config
            && self.runtime == other.runtime
            && self.runtime_dir.same_inode(&other.runtime_dir)
            && self.socket.same_inode(&other.socket)
    }
}
struct Environment {
    pin: EnvironmentPin,
    executable: File,
}
impl Environment {
    fn discover() -> Result<Self> {
        let exe = std::env::current_exe()
            .map_err(unavailable)?
            .canonicalize()
            .map_err(unavailable)?;
        let parent = exe.parent().ok_or(AudioFailure::Unavailable)?;
        package_dir(parent)?;
        let helper_path = parent.join(HELPER);
        let (executable, helper) = open_executable(&helper_path)?;
        let config_dir = parent.join(CONFIG_DIR);
        let (config_directory, config) = exact_config(&config_dir)?;
        let runtime = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .ok_or(AudioFailure::Unavailable)?;
        if runtime.as_os_str().as_bytes().len() > 95
            || runtime.components().any(|c| {
                matches!(
                    c,
                    std::path::Component::ParentDir | std::path::Component::CurDir
                )
            })
        {
            return Err(AudioFailure::Unavailable);
        }
        let m = exact_dir(&runtime)?;
        if m.uid() != geteuid().as_raw() || m.mode() & 0o777 != 0o700 {
            return Err(AudioFailure::Unavailable);
        }
        let runtime_dir = Identity::of(&m);
        let m = fs::symlink_metadata(runtime.join("pipewire-0")).map_err(unavailable)?;
        if !m.file_type().is_socket() || m.uid() != geteuid().as_raw() {
            return Err(AudioFailure::Unavailable);
        }
        let socket = Identity::of(&m);
        Ok(Self {
            pin: EnvironmentPin {
                helper_path,
                helper,
                config_dir,
                config_directory,
                config,
                runtime,
                runtime_dir,
                socket,
            },
            executable,
        })
    }
    fn spawn(&self, arg: &str) -> Result<Child> {
        // Linux resolves this to the opened inode when execve occurs, before
        // CLOEXEC closes the descriptor. This pins the inode across renames,
        // not its bytes against in-place writes by the trusted package owner.
        let mut cmd = pinned_command(&self.executable);
        cmd.arg(arg)
            .env_clear()
            .current_dir("/")
            .env("XDG_RUNTIME_DIR", &self.pin.runtime)
            .env("PIPEWIRE_CONFIG_DIR", &self.pin.config_dir)
            .env("PIPEWIRE_CONFIG_NAME", CONFIG_NAME)
            .env("LANG", "C")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        cmd.spawn().map_err(unavailable)
    }
}
fn pinned_command(file: &File) -> Command {
    Command::new(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PeerPin {
    uid: u32,
    pid: i32,
    socket_dev: u64,
    socket_ino: u64,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SinkPin {
    peer: PeerPin,
    cookie: u32,
    node: u32,
    serial: u64,
    name: String,
    label: String,
    device: Option<u32>,
    device_serial: Option<u64>,
}
/// Display-only values from explicitly probed local sink; private route pin.
pub struct AudioOutput {
    pin: SinkPin,
}
impl AudioOutput {
    pub fn label(&self) -> &str {
        &self.pin.label
    }
    pub fn name(&self) -> &str {
        &self.pin.name
    }
    pub fn serial(&self) -> u64 {
        self.pin.serial
    }
}
/// Ephemeral output roster, tied to exact fixed package and local socket.
pub struct AudioProbe {
    environment: EnvironmentPin,
    outputs: Vec<AudioOutput>,
    #[cfg(feature = "desktop-smoke")]
    inert_fixture: bool,
}
impl AudioProbe {
    pub fn outputs(&self) -> &[AudioOutput] {
        &self.outputs
    }
    /// No implicit default: the caller supplies the selected roster index.
    /// The review retains the immutable source and exact observed output.
    pub fn review(
        &self,
        index: usize,
        candidate: Arc<SavedAudioCandidate>,
    ) -> Result<AudioPlayReview> {
        let target = self
            .outputs
            .get(index)
            .ok_or(AudioFailure::Unavailable)?
            .pin
            .clone();
        validate_candidate(&candidate)?;
        Ok(AudioPlayReview {
            environment: self.environment.clone(),
            target,
            candidate,
            #[cfg(feature = "desktop-smoke")]
            inert_fixture: self.inert_fixture,
        })
    }
}
/// Test-only inert roster with no environment discovery or real target.
#[cfg(feature = "desktop-smoke")]
#[doc(hidden)]
pub fn inert_audio_probe_for_desktop_fixture() -> AudioProbe {
    let identity = Identity {
        dev: 0,
        ino: 0,
        uid: u32::MAX,
        mode: 0,
        size: 0,
        mtime: 0,
        mtime_ns: 0,
        ctime: 0,
        ctime_ns: 0,
    };
    let environment = EnvironmentPin {
        helper_path: PathBuf::new(),
        helper: identity.clone(),
        config_dir: PathBuf::new(),
        config_directory: identity.clone(),
        config: identity.clone(),
        runtime: PathBuf::new(),
        runtime_dir: identity.clone(),
        socket: identity,
    };
    let outputs = (1..=2)
        .map(|serial| AudioOutput {
            pin: SinkPin {
                peer: PeerPin {
                    uid: u32::MAX,
                    pid: 0,
                    socket_dev: 0,
                    socket_ino: 0,
                },
                cookie: 0,
                node: serial as u32,
                serial,
                name: format!("alsa_output.inert-fixture-{serial}"),
                label: format!("Synthetic output {serial}"),
                device: Some(serial as u32),
                device_serial: Some(serial),
            },
        })
        .collect();
    AudioProbe {
        environment,
        outputs,
        inert_fixture: true,
    }
}
fn bounded_text(s: &str) -> bool {
    !s.is_empty() && s.len() <= 256 && !s.chars().any(|c| c.is_control()
        || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
}
fn parse_probe(bytes: &[u8], env: &EnvironmentPin) -> Result<Vec<AudioOutput>> {
    if bytes.len() > MAX_PROBE {
        return Err(AudioFailure::Protocol);
    }
    let pins: Vec<SinkPin> = serde_json::from_slice(bytes).map_err(|_| AudioFailure::Protocol)?;
    if pins.len() > 32 {
        return Err(AudioFailure::Protocol);
    }
    let mut nodes = BTreeSet::new();
    let mut serials = BTreeSet::new();
    let mut names = BTreeSet::new();
    let common = pins.first().map(|p| (&p.peer, p.cookie));
    for p in &pins {
        if Some((&p.peer, p.cookie)) != common
            || p.peer.uid != env.socket.uid
            || p.peer.pid <= 0
            || p.peer.socket_dev != env.socket.dev
            || p.peer.socket_ino != env.socket.ino
            || p.node == u32::MAX
            || p.serial == 0
            || !p.device.is_some_and(|id| id != u32::MAX)
            || !p.device_serial.is_some_and(|id| id != 0)
            || !p.name.starts_with("alsa_output.")
            || !bounded_text(&p.name)
            || !bounded_text(&p.label)
            || !nodes.insert(p.node)
            || !serials.insert(p.serial)
            || !names.insert(p.name.as_str())
        {
            return Err(AudioFailure::Protocol);
        }
    }
    Ok(pins.into_iter().map(|pin| AudioOutput { pin }).collect())
}
pub fn probe(cancel: &AtomicBool) -> Result<AudioProbe> {
    cancelled(cancel)?;
    let _lease = Lease::acquire()?;
    let deadline = Instant::now() + PROBE_DEADLINE;
    let env = Environment::discover()?;
    cancelled(cancel)?;
    let out = supervise(
        env.spawn("--probe-v1")?,
        &[],
        &[],
        MAX_PROBE,
        cancel,
        deadline,
    )?;
    let outputs = parse_probe(&out, &env.pin)?;
    if !env.pin.matches(&Environment::discover()?.pin) {
        return Err(AudioFailure::Unavailable);
    }
    cancelled(cancel)?;
    Ok(AudioProbe {
        environment: env.pin,
        outputs,
        #[cfg(feature = "desktop-smoke")]
        inert_fixture: false,
    })
}

/// Inert exact selected source/target review. This is not a remote capability.
pub struct AudioPlayReview {
    environment: EnvironmentPin,
    target: SinkPin,
    candidate: Arc<SavedAudioCandidate>,
    #[cfg(feature = "desktop-smoke")]
    inert_fixture: bool,
}
impl AudioPlayReview {
    pub fn candidate(&self) -> &SavedAudioCandidate {
        &self.candidate
    }
    pub fn output_label(&self) -> &str {
        &self.target.label
    }
    pub fn output_name(&self) -> &str {
        &self.target.name
    }
    pub fn output_serial(&self) -> u64 {
        self.target.serial
    }
}
#[derive(Serialize)]
struct PlayHeader<'a> {
    target: &'a SinkPin,
    rate: u32,
    channels: u16,
    frames: usize,
    pcm_sha256: &'a str,
}
fn validate_candidate(c: &SavedAudioCandidate) -> Result<()> {
    if !matches!(c.channels(), 1 | 2)
        || !(audio_pcm::MIN_SAMPLE_RATE..=audio_pcm::MAX_SAMPLE_RATE).contains(&c.rate())
        || !(1..=c.rate() as usize * audio_pcm::MAX_SECONDS as usize).contains(&c.frames())
        || c.pcm_le().len() != c.frames() * usize::from(c.channels()) * 2
        || c.pcm_le().len() > audio_pcm::MAX_PCM_BYTES
    {
        return Err(AudioFailure::Protocol);
    }
    let sha = ring::digest::digest(&ring::digest::SHA256, c.pcm_le())
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    if sha != c.pcm_sha256() {
        return Err(AudioFailure::Protocol);
    }
    Ok(())
}
fn play_header(review: &AudioPlayReview) -> Result<Vec<u8>> {
    validate_candidate(&review.candidate)?;
    let c = &review.candidate;
    let mut bytes = serde_json::to_vec(&PlayHeader {
        target: &review.target,
        rate: c.rate(),
        channels: c.channels(),
        frames: c.frames(),
        pcm_sha256: c.pcm_sha256(),
    })
    .map_err(|_| AudioFailure::Protocol)?;
    bytes.push(b'\n');
    if bytes.len() > MAX_HEADER {
        return Err(AudioFailure::Protocol);
    }
    Ok(bytes)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlayResponse {
    frames_submitted: usize,
    drained: bool,
}
/// Evidence only of submission and local daemon drain, not audible output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioDrained {
    pub frames_submitted: usize,
}
fn parse_play(bytes: &[u8], frames: usize) -> Result<AudioDrained> {
    if bytes.len() > MAX_PLAY {
        return Err(AudioFailure::Protocol);
    }
    let response: PlayResponse =
        serde_json::from_slice(bytes).map_err(|_| AudioFailure::Protocol)?;
    if !response.drained || response.frames_submitted != frames {
        return Err(AudioFailure::Protocol);
    }
    Ok(AudioDrained {
        frames_submitted: frames,
    })
}
/// Only an explicit caller-confirmed exact review can start the helper.
/// The helper independently rechecks the same peer, route and PCM digest.
pub fn play(review: AudioPlayReview, cancel: &AtomicBool) -> Result<AudioDrained> {
    // Synthetic UI witness proves explicit admission and review consumption,
    // not playback. Refuse BEFORE any lease/environment/socket/helper call.
    #[cfg(feature = "desktop-smoke")]
    if review.inert_fixture {
        return Err(AudioFailure::Unavailable);
    }
    cancelled(cancel)?;
    let _lease = Lease::acquire()?;
    let deadline =
        Instant::now() + Duration::from_millis(review.candidate.duration_ms()) + PLAY_OVERHEAD;
    let env = Environment::discover()?;
    if !review.environment.matches(&env.pin) {
        return Err(AudioFailure::Unavailable);
    }
    let header = play_header(&review)?;
    cancelled(cancel)?;
    let out = supervise(
        env.spawn("--play-v1")?,
        &header,
        review.candidate.pcm_le(),
        MAX_PLAY,
        cancel,
        deadline,
    )?;
    cancelled(cancel)?;
    parse_play(&out, review.candidate.frames())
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
fn nonblocking(fd: &impl AsFd) -> Result<()> {
    let flags = fcntl_getfl(fd).map_err(unavailable)?;
    fcntl_setfl(fd, flags | OFlags::NONBLOCK).map_err(unavailable)
}
fn would_block(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
    )
}
/// One bounded loop, no reader/writer helper thread stranded on cancellation.
fn supervise(
    child: Child,
    header: &[u8],
    pcm: &[u8],
    stdout_limit: usize,
    cancel: &AtomicBool,
    deadline: Instant,
) -> Result<Vec<u8>> {
    let mut guard = ReapChild {
        child,
        reaped: false,
    };
    let mut input = Some(guard.child.stdin.take().ok_or(AudioFailure::Unavailable)?);
    let mut output = guard.child.stdout.take().ok_or(AudioFailure::Unavailable)?;
    let mut errors = guard.child.stderr.take().ok_or(AudioFailure::Unavailable)?;
    nonblocking(input.as_ref().ok_or(AudioFailure::Unavailable)?)?;
    nonblocking(&output)?;
    nonblocking(&errors)?;
    let total = header
        .len()
        .checked_add(pcm.len())
        .ok_or(AudioFailure::Protocol)?;
    let mut sent = 0;
    let mut received = Vec::new();
    let mut discarded = 0;
    let mut stdout_eof = false;
    let mut stderr_eof = false;
    let mut exit = None;
    let mut chunk = [0u8; 8192];
    loop {
        cancelled(cancel)?;
        if Instant::now() >= deadline {
            return Err(AudioFailure::TimedOut);
        }
        let mut progressed = false;
        if sent == total {
            input.take();
        }
        if let Some(pipe) = input.as_mut() {
            let pending = if sent < header.len() {
                &header[sent..]
            } else {
                &pcm[sent - header.len()..]
            };
            match pipe.write(&pending[..pending.len().min(64 * 1024)]) {
                Ok(0) => return Err(AudioFailure::Protocol),
                Ok(n) => {
                    sent += n;
                    progressed = true;
                }
                Err(e) if would_block(&e) => {}
                Err(_) => return Err(AudioFailure::Unavailable),
            }
            if sent == total {
                input.take();
            }
        }
        if !stdout_eof {
            match output.read(&mut chunk) {
                Ok(0) => stdout_eof = true,
                Ok(n) => {
                    if received.len() + n > stdout_limit {
                        return Err(AudioFailure::Protocol);
                    }
                    received.extend_from_slice(&chunk[..n]);
                    progressed = true;
                }
                Err(e) if would_block(&e) => {}
                Err(_) => return Err(AudioFailure::Unavailable),
            }
        }
        if !stderr_eof {
            match errors.read(&mut chunk) {
                Ok(0) => stderr_eof = true,
                Ok(n) => {
                    discarded += n;
                    if discarded > MAX_STDERR {
                        return Err(AudioFailure::Protocol);
                    }
                    progressed = true;
                }
                Err(e) if would_block(&e) => {}
                Err(_) => return Err(AudioFailure::Unavailable),
            }
        }
        if exit.is_none() {
            exit = guard.child.try_wait().map_err(unavailable)?;
            guard.reaped = exit.is_some();
        }
        if let Some(status) = exit {
            if !status.success() || input.is_some() {
                return Err(AudioFailure::Unavailable);
            }
            if stdout_eof && stderr_eof {
                cancelled(cancel)?;
                return Ok(received);
            }
        }
        if !progressed {
            thread::sleep(Duration::from_millis(2));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dot::DownloadReceipt;
    use std::os::unix::fs::{PermissionsExt, symlink};

    fn identity() -> Identity {
        Identity {
            dev: 1,
            ino: 2,
            uid: 1000,
            mode: 0o700,
            size: 0,
            mtime: 0,
            mtime_ns: 0,
            ctime: 0,
            ctime_ns: 0,
        }
    }
    fn env_pin() -> EnvironmentPin {
        EnvironmentPin {
            helper_path: "/fixture/conclave-audio-helper".into(),
            helper: identity(),
            config_dir: "/fixture/conclave-audio-config".into(),
            config_directory: identity(),
            config: identity(),
            runtime: "/fixture/runtime".into(),
            runtime_dir: identity(),
            socket: identity(),
        }
    }
    fn sink() -> SinkPin {
        SinkPin {
            peer: PeerPin {
                uid: 1000,
                pid: 42,
                socket_dev: 1,
                socket_ino: 2,
            },
            cookie: 37,
            node: 3,
            serial: 4,
            name: "alsa_output.fixture".into(),
            label: "Test output".into(),
            device: Some(5),
            device_serial: Some(6),
        }
    }
    #[test]
    fn strict_probe_identity_and_response() {
        let env = env_pin();
        let valid = serde_json::to_vec(&vec![sink()]).unwrap();
        assert_eq!(
            parse_probe(&valid, &env).unwrap()[0].name(),
            "alsa_output.fixture"
        );
        assert!(parse_probe(b"[]", &env).unwrap().is_empty());
        assert!(parse_probe(&serde_json::to_vec(&vec![sink(), sink()]).unwrap(), &env).is_err());
        let mut foreign = sink();
        foreign.peer.socket_ino = 99;
        assert!(parse_probe(&serde_json::to_vec(&vec![foreign]).unwrap(), &env).is_err());
        let mut wrong = sink();
        wrong.name = "conclave-fixture-null".into();
        assert!(parse_probe(&serde_json::to_vec(&vec![wrong]).unwrap(), &env).is_err());
        let mut value = serde_json::to_value(vec![sink()]).unwrap();
        value[0]["extra"] = true.into();
        assert!(parse_probe(&serde_json::to_vec(&value).unwrap(), &env).is_err());
        assert!(parse_probe(&[b' '; MAX_PROBE + 1], &env).is_err());
        assert_eq!(
            parse_play(br#"{"frames_submitted":1,"drained":true}"#, 1).unwrap(),
            AudioDrained {
                frames_submitted: 1
            }
        );
        for bytes in [
            br#"{"frames_submitted":1,"drained":false}"#.as_slice(),
            br#"{"frames_submitted":2,"drained":true}"#,
            br#"{"frames_submitted":1,"drained":true,"audible":true}"#,
            br#"{"frames_submitted":1,"drained":true} {}"#,
        ] {
            assert!(parse_play(bytes, 1).is_err());
        }
    }
    fn candidate(path: &Path) -> Arc<SavedAudioCandidate> {
        // RIFF single zero sample only; no audio output has been generated.
        let wav=b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data\x02\0\0\0\0\0";
        fs::write(path, wav).unwrap();
        let sha = ring::digest::digest(&ring::digest::SHA256, wav)
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        let receipt = DownloadReceipt {
            message_id: Some("msg".into()),
            library_node_id: None,
            file_id: "file".into(),
            bytes: wav.len(),
            sha256: sha,
            mime_type: Some("audio/wav".into()),
            transport_mime_type: Some("audio/wav".into()),
            room_declared_mime_type: None,
        };
        Arc::new(SavedAudioCandidate::after_save(path, &receipt, wav).unwrap())
    }
    #[test]
    fn explicit_review_immutable_source_and_exact_header() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("saved.wav");
        let c = candidate(&path);
        let probe = AudioProbe {
            #[cfg(feature = "desktop-smoke")]
            inert_fixture: true,
            environment: env_pin(),
            outputs: vec![AudioOutput { pin: sink() }],
        };
        assert!(probe.review(1, c.clone()).is_err());
        let review = probe.review(0, c).unwrap();
        fs::write(&path, b"replacement").unwrap();
        assert_eq!(review.candidate().pcm_le(), &[0, 0]);
        let header = play_header(&review).unwrap();
        assert_eq!(header.last(), Some(&b'\n'));
        let value: serde_json::Value = serde_json::from_slice(&header).unwrap();
        assert_eq!(value["target"]["serial"], 4);
        assert_eq!(value["frames"], 1);
        assert_eq!(
            value["pcm_sha256"],
            "96a296d224f285c67bee93c30f8a309157f0daa35dc5b87e410b78630a09cfc7"
        );
        assert!(!String::from_utf8_lossy(&header).contains("saved.wav"));
        assert!(!String::from_utf8_lossy(&header).contains("msg"));
        let mut stale = review.environment.clone();
        stale.socket.ino += 1;
        assert!(!review.environment.matches(&stale));
    }
    #[test]
    fn exact_config_rejects_extra_symlink_or_modified_bytes() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join(CONFIG_DIR);
        fs::create_dir(&dir).unwrap();
        let conf = dir.join(CONFIG_NAME);
        fs::write(&conf, CONFIG).unwrap();
        assert!(exact_config(&dir).is_ok());
        let extra = dir.join("unexpected");
        fs::write(&extra, b"x").unwrap();
        assert!(exact_config(&dir).is_err());
        fs::remove_file(extra).unwrap();
        fs::write(&conf, b"altered").unwrap();
        assert!(exact_config(&dir).is_err());
        fs::remove_file(&conf).unwrap();
        let other = d.path().join("other");
        fs::write(&other, CONFIG).unwrap();
        symlink(other, &conf).unwrap();
        assert!(exact_config(&dir).is_err());
    }
    fn fake_command(file: &File, args: &[&str]) -> Child {
        pinned_command(file)
            .args(args)
            .env_clear()
            .current_dir("/")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    }
    fn fixture_elf(dir: &Path) -> PathBuf {
        // Ubuntu 26.04's default rust-coreutils can dispatch by executable
        // name, and its matching-path patch rejects /proc/self/fd/<n>.
        // A dedicated standalone ELF keeps the FD-pin test independent of
        // multicall system utilities, without weakening production execution.
        // The already installed repository-pinned rustc compiles a local,
        // dependency-free, inert fixture; no shell, downloads or provider.
        let source = dir.join("fixture.rs");
        let elf = dir.join("fixed-fixture");
        fs::write(
            &source,
            r#"use std::io::{self, Write};
fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("echo") => { io::copy(&mut io::stdin().lock(), &mut io::stdout().lock()).unwrap(); }
        Some("flood") => { io::stdout().lock().write_all(&[b'x'; 4096]).unwrap(); }
        Some("sleep") => std::thread::sleep(std::time::Duration::from_secs(10)),
        Some("exit") => std::process::exit(1),
        _ => std::process::exit(2),
    }
}"#,
        )
        .unwrap();
        let output = Command::new("rustc")
            .args(["--edition=2024", "--crate-name", "audio_supervisor_fixture"])
            .arg(&source)
            .arg("-o")
            .arg(&elf)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "fixture rustc: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        fs::set_permissions(&elf, fs::Permissions::from_mode(0o700)).unwrap();
        elf
    }
    #[test]
    fn pinned_elf_survives_path_replacement_and_exact_pipes() {
        let d = tempfile::tempdir().unwrap();
        let path = fixture_elf(d.path());
        let (file, pin) = open_executable(&path).unwrap();
        let replaced = d.path().join("replaced");
        fs::rename(&path, &replaced).unwrap();
        // Replacement cannot be started instead of the pinned standalone ELF.
        fs::write(&path, b"not the original ELF").unwrap();
        assert_ne!(Identity::of(&fs::metadata(&path).unwrap()), pin);
        let child = fake_command(&file, &["echo"]);
        let cancel = AtomicBool::new(false);
        let actual = supervise(
            child,
            b"header\n",
            &[0, 0],
            64,
            &cancel,
            Instant::now() + Duration::from_secs(2),
        )
        .unwrap();
        assert_eq!(actual, b"header\n\0\0");
    }
    #[test]
    fn supervisor_flood_timeout_cancel_and_exit_are_closed() {
        let cancel = AtomicBool::new(false);
        let d = tempfile::tempdir().unwrap();
        let fixture = fixture_elf(d.path());
        let (file, _) = open_executable(&fixture).unwrap();
        let child = fake_command(&file, &["flood"]);
        assert_eq!(
            supervise(
                child,
                &[],
                &[],
                64,
                &cancel,
                Instant::now() + Duration::from_secs(2)
            ),
            Err(AudioFailure::Protocol)
        );
        let child = fake_command(&file, &["sleep"]);
        let pid = rustix::process::Pid::from_raw(child.id() as i32).unwrap();
        assert_eq!(
            supervise(
                child,
                &[],
                &[],
                64,
                &cancel,
                Instant::now() + Duration::from_millis(30)
            ),
            Err(AudioFailure::TimedOut)
        );
        assert!(matches!(
            rustix::process::waitpid(Some(pid), rustix::process::WaitOptions::NOHANG),
            Err(rustix::io::Errno::CHILD)
        ));
        let child = fake_command(&file, &["sleep"]);
        let pid = rustix::process::Pid::from_raw(child.id() as i32).unwrap();
        cancel.store(true, Ordering::Release);
        assert_eq!(
            supervise(
                child,
                &[],
                &[],
                64,
                &cancel,
                Instant::now() + Duration::from_secs(2)
            ),
            Err(AudioFailure::Cancelled)
        );
        assert!(matches!(
            rustix::process::waitpid(Some(pid), rustix::process::WaitOptions::NOHANG),
            Err(rustix::io::Errno::CHILD)
        ));
        cancel.store(false, Ordering::Release);
        let child = fake_command(&file, &["exit"]);
        assert_eq!(
            supervise(
                child,
                &[],
                &[],
                64,
                &cancel,
                Instant::now() + Duration::from_secs(2)
            ),
            Err(AudioFailure::Unavailable)
        );
    }
}

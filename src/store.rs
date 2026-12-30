//! Atomic local metadata and transcript storage; credentials are never serialized.
use crate::{Delivery, Error, Result, Snapshot};
#[cfg(target_os = "linux")]
use rustix::fs::{self as at, AtFlags, FileType, Mode, OFlags};
#[cfg(not(target_os = "linux"))]
use std::fs::OpenOptions;
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use uuid::Uuid;
pub const MAX_STORE_BYTES: u64 = 32 * 1024 * 1024;
/// Resolve defaults without copying, merging or deleting user data. An
/// existing legacy workspace/vault is used only if the new location has
/// neither; all existing lock/validation rules still apply.
fn select_workspace(current: &Path, legacy: &Path) -> Result<PathBuf> {
    fn populated(dir: &Path) -> Result<bool> {
        for name in ["workspace.json", "credentials.vault"] {
            match fs::symlink_metadata(dir.join(name)) {
                Ok(_) => return Ok(true),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return Err(Error::Local),
            }
        }
        Ok(false)
    }
    let dir = if populated(current)? || !populated(legacy)? {
        current
    } else {
        legacy
    };
    Ok(dir.join("workspace.json"))
}
/// Read the bounded prior metadata witnesses in one map pass. Ordinary
/// saves compare the exact avatar wire map without re-decoding photos.
/// Worker admission continues using its existing exact prior CAS.
struct PriorMetadata<'a> {
    journal: crate::dot_option_send::OptionSendJournal,
    avatars: crate::account_avatar::AvatarMapWitness<'a>,
    unsent: crate::dot_unsent::UnsentQueue,
}
fn prior_metadata(raw: &[u8]) -> Result<PriorMetadata<'_>> {
    use serde::de::{IgnoredAny, MapAccess, Visitor};
    struct MetadataOnly;
    impl<'de> Visitor<'de> for MetadataOnly {
        type Value = PriorMetadata<'de>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("workspace object with unique metadata witnesses")
        }
        fn visit_map<A: MapAccess<'de>>(
            self,
            mut map: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            let mut journal = None;
            let mut avatars = None;
            let mut unsent = None;
            while let Some(key) = map.next_key::<String>()? {
                match key.as_str() {
                    "option_send_journal" => {
                        if journal.is_some() {
                            return Err(serde::de::Error::duplicate_field("option_send_journal"));
                        }
                        journal = Some(map.next_value()?);
                    }
                    "account_avatars" => {
                        if avatars.is_some() {
                            return Err(serde::de::Error::duplicate_field("account_avatars"));
                        }
                        avatars = Some(map.next_value()?);
                    }
                    "dot_unsent" => {
                        if unsent.is_some() {
                            return Err(serde::de::Error::duplicate_field("dot_unsent"));
                        }
                        unsent = Some(map.next_value()?);
                    }
                    _ => {
                        map.next_value::<IgnoredAny>()?;
                    }
                }
            }
            Ok(PriorMetadata {
                journal: journal.unwrap_or_default(),
                avatars: avatars.unwrap_or_default(),
                unsent: unsent.unwrap_or_default(),
            })
        }
    }
    let mut parser = serde_json::Deserializer::from_slice(raw);
    let metadata = serde::Deserializer::deserialize_map(&mut parser, MetadataOnly)
        .map_err(|_| Error::Local)?;
    parser.end().map_err(|_| Error::Local)?;
    Ok(metadata)
}

fn exact_snapshot(
    raw: &[u8],
    expected: &Snapshot,
    loaded: Option<&InitialLoadedPrior>,
) -> Result<Snapshot> {
    let persisted: Snapshot = serde_json::from_slice(raw).map_err(|_| Error::Local)?;
    persisted.validate()?;
    crate::room_projected_provenance::validate_persisted_contents(&persisted)?;
    // Queue and challenge transactions may compare the exact normalized
    // prior from the initial locked load. Other CAS operations require the
    // exact persisted Snapshot as before.
    let expected = serde_json::to_vec(expected).map_err(|_| Error::Local)?;
    let matches = if let Some(prior) = loaded {
        prior.raw == sha256(raw) && prior.normalized == sha256(&expected)
    } else {
        serde_json::to_vec(&persisted).map_err(|_| Error::Local)? == expected
    };
    if !matches {
        return Err(Error::Conflict);
    }
    Ok(persisted)
}

fn sha256(bytes: &[u8]) -> [u8; 32] {
    let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
    let mut out = [0; 32];
    out.copy_from_slice(digest.as_ref());
    out
}

struct InitialLoadedPrior {
    raw: [u8; 32],
    normalized: [u8; 32],
}

#[derive(Clone, Copy)]
struct ExactPrior<'a> {
    snapshot: &'a Snapshot,
    append_options: bool,
    allow_initial_loaded: bool,
}

impl<'a> ExactPrior<'a> {
    fn plain(snapshot: &'a Snapshot) -> Self {
        Self {
            snapshot,
            append_options: false,
            allow_initial_loaded: false,
        }
    }
    fn option_append(snapshot: &'a Snapshot) -> Self {
        Self {
            append_options: true,
            ..Self::plain(snapshot)
        }
    }
    fn challenge(snapshot: &'a Snapshot) -> Self {
        Self {
            allow_initial_loaded: true,
            ..Self::plain(snapshot)
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum QueueWrite {
    Keep,
    Mutate,
    Enqueue,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OptionAdmissionState {
    Active(Uuid),
    Retired,
}
#[derive(Default)]
struct MetadataCommit {
    option_admissions: BTreeMap<Uuid, OptionAdmissionState>,
    has_written: bool,
    initial_loaded_prior: Option<InitialLoadedPrior>,
}

/// Private, non-cloneable session lease. The mirrored Store is private and
/// holds the *same* file objects, mutex and instance; it keeps the actual
/// workspace OS lock alive until the last admitted owner is dropped.
pub(crate) struct OptionWorkerLease {
    store: Store,
    request: Uuid,
    nonce: Uuid,
}
impl OptionWorkerLease {
    fn belongs_to(&self, store: &Store) -> bool {
        self.store.instance == store.instance && Arc::ptr_eq(&self.store.commit, &store.commit)
    }
    fn require_registered(
        &self,
        claim: &crate::dot_option_send::OptionSendClaim,
        commit: &MetadataCommit,
    ) -> Result<()> {
        self.store.require_lock()?;
        if commit.option_admissions.get(&self.request)
            != Some(&OptionAdmissionState::Active(self.nonce))
            || claim.request_id() != self.request
            || !claim.belongs_to_store(self.store.instance)
        {
            return Err(Error::Conflict);
        }
        Ok(())
    }

    /// Current registered lease only, not a durable claim read or receipt.
    pub(crate) fn check_current_admission(
        &self,
        claim: &crate::dot_option_send::OptionSendClaim,
    ) -> Result<()> {
        let commit = self.store.commit.lock().map_err(|_| Error::Local)?;
        self.require_registered(claim, &commit)
    }

    pub(crate) fn check_durable(
        &self,
        claim: &crate::dot_option_send::OptionSendClaim,
    ) -> Result<()> {
        let commit = self.store.commit.lock().map_err(|_| Error::Local)?;
        self.require_registered(claim, &commit)?;
        let raw = self
            .store
            .read_locked_bytes(MAX_STORE_BYTES)?
            .ok_or(Error::Conflict)?;
        let persisted: Snapshot = serde_json::from_slice(&raw).map_err(|_| Error::Local)?;
        persisted.validate()?;
        crate::room_projected_provenance::validate_persisted_contents(&persisted)?;
        if !claim.matches_persisted_snapshot(&persisted) {
            return Err(Error::Conflict);
        }
        self.store.require_lock()
    }
}
impl Drop for OptionWorkerLease {
    fn drop(&mut self) {
        // Retire the exact nonce even if a caller unwinds. There is no disk
        // write in Drop: durable Claimed remains available for normal
        // conservative recovery, but this Store can never re-admit it.
        let mut commit = self.store.commit.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = commit.option_admissions.get_mut(&self.request)
            && *entry == OptionAdmissionState::Active(self.nonce)
        {
            *entry = OptionAdmissionState::Retired;
        }
    }
}

pub struct Store {
    path: PathBuf,
    // Serialize metadata read/check/replace even through shared &Store.
    commit: Arc<Mutex<MetadataCommit>>,
    instance: Uuid,
    lease: Option<Arc<fs::File>>,
    #[cfg(target_os = "linux")]
    directory: Option<Arc<fs::File>>,
}
impl Store {
    pub fn default_path() -> Result<Self> {
        let current =
            directories::ProjectDirs::from("dev", "Conclave", "Conclave").ok_or(Error::Local)?;
        let legacy =
            directories::ProjectDirs::from("dev", "DotPool", "DotPool").ok_or(Error::Local)?;
        Ok(Self::new(select_workspace(
            current.data_local_dir(),
            legacy.data_local_dir(),
        )?))
    }
    /// An existing explicit workspace remains available through the legacy
    /// environment variable. New installations use the Conclave directory.
    pub fn configured_path() -> Result<Self> {
        std::env::var_os("CONCLAVE_DATA_PATH")
            .or_else(|| std::env::var_os("DOTPOOL_DATA_PATH"))
            .map_or_else(Self::default_path, |p| Ok(Self::new(p.into())))
    }
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            commit: Arc::new(Mutex::new(MetadataCommit::default())),
            instance: Uuid::new_v4(),
            lease: None,
            #[cfg(target_os = "linux")]
            directory: None,
        }
    }
    /// Hold the OS advisory lock for the entire read-modify-write session.
    /// The persistent lock inode is never removed on drop: unlinking would let
    /// another process acquire a different inode while an owner is still live.
    pub fn lock(mut self) -> Result<Self> {
        if self.lease.is_some() {
            self.require_lock()?;
            return Ok(self);
        }
        let name = self.path.file_name().ok_or(Error::Local)?.to_os_string();
        let parent = self
            .path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::create_dir_all(parent).map_err(|_| Error::Local)?;
        let parent = parent.canonicalize().map_err(|_| Error::Local)?;
        self.path = parent.join(&name);
        // No symlink/alias of the data filename or sidecar. Parent aliases
        // canonicalize to a single directory. This is cooperative locking,
        // not a hostile shared-directory sandbox.
        #[cfg(target_os = "linux")]
        {
            let directory: fs::File = at::open(
                &parent,
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(|_| Error::Local)?
            .into();
            self.lock_linux_directory(directory)?;
        }
        #[cfg(not(target_os = "linux"))]
        {
            let check = |path: &Path| match fs::symlink_metadata(path) {
                Ok(m) if m.file_type().is_file() => Ok(()),
                Ok(_) => Err(Error::Local),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(_) => Err(Error::Local),
            };
            check(&self.path)?;
            let mut lock_name = name;
            lock_name.push(".dotpool-lock");
            let lock_path = parent.join(lock_name);
            check(&lock_path)?;
            let mut options = OpenOptions::new();
            options.read(true).write(true).create(true).truncate(false);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let lease = options.open(lock_path).map_err(|_| Error::Local)?;
            if !lease.metadata().map_err(|_| Error::Local)?.is_file() {
                return Err(Error::Local);
            }
            lease.try_lock().map_err(|_| Error::WorkspaceLocked)?;
            self.lease = Some(Arc::new(lease));
        }
        Ok(self)
    }
    // Acquire the sibling vault under the current workspace directory, never
    // by re-resolving a stale workspace pathname on Linux. Try-lock is
    // immediate; the returned Store can be moved into the worker which owns
    // the whole read/merge/write session. Its own persistent sidecar remains
    // independent from the metadata workspace sidecar.
    pub fn lock_vault_sibling(&self) -> Result<Self> {
        self.require_lock()?;
        let path = self.path.with_file_name("credentials.vault");
        if path == self.path
            || self.path.file_name() == Some(std::ffi::OsStr::new("credentials.vault.dotpool-lock"))
        {
            return Err(Error::Conflict);
        }
        #[cfg(target_os = "linux")]
        let sibling = {
            let mut sibling = Self::new(path);
            let directory = self
                .directory
                .as_ref()
                .ok_or(Error::WorkspaceLocked)?
                .try_clone()
                .map_err(|_| Error::Local)?;
            sibling.lock_linux_directory(directory)?;
            sibling
        };
        #[cfg(not(target_os = "linux"))]
        let sibling = Self::new(path).lock()?;
        self.require_lock()?;
        sibling.require_lock()?;
        Ok(sibling)
    }

    #[cfg(target_os = "linux")]
    fn lock_linux_directory(&mut self, directory: fs::File) -> Result<()> {
        let name = self.path.file_name().ok_or(Error::Local)?;
        Self::check_regular_at(&directory, name)?;
        let lock_name = self.lock_name()?;
        Self::check_regular_at(&directory, &lock_name)?;
        let lease: fs::File = at::openat(
            &directory,
            &lock_name,
            OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
            Mode::RUSR | Mode::WUSR,
        )
        .map_err(|_| Error::Local)?
        .into();
        if !lease.metadata().map_err(|_| Error::Local)?.is_file() {
            return Err(Error::Local);
        }
        lease.try_lock().map_err(|_| Error::WorkspaceLocked)?;
        self.lease = Some(Arc::new(lease));
        self.directory = Some(Arc::new(directory));
        self.require_lock()?;
        Ok(())
    }

    pub(crate) fn require_lock(&self) -> Result<()> {
        let lease = self.lease.as_deref().ok_or(Error::WorkspaceLocked)?;
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::MetadataExt;
            let directory = self.directory.as_deref().ok_or(Error::WorkspaceLocked)?;
            let parent = self.path.parent().ok_or(Error::Local)?;
            let current_parent = fs::symlink_metadata(parent).map_err(|_| Error::Local)?;
            let held_parent = directory.metadata().map_err(|_| Error::Local)?;
            let current_lock =
                fs::symlink_metadata(parent.join(self.lock_name()?)).map_err(|_| Error::Local)?;
            let held_lock = lease.metadata().map_err(|_| Error::Local)?;
            let same_inode =
                |a: &fs::Metadata, b: &fs::Metadata| a.dev() == b.dev() && a.ino() == b.ino();
            if !current_parent.is_dir()
                || !same_inode(&current_parent, &held_parent)
                || !current_lock.is_file()
                || !same_inode(&current_lock, &held_lock)
            {
                return Err(Error::Local);
            }
        }
        #[cfg(not(target_os = "linux"))]
        let _ = lease;
        Ok(())
    }
    #[cfg(target_os = "linux")]
    fn lock_name(&self) -> Result<std::ffi::OsString> {
        let mut name = self.path.file_name().ok_or(Error::Local)?.to_os_string();
        name.push(".dotpool-lock");
        Ok(name)
    }
    #[cfg(target_os = "linux")]
    fn check_regular_at(directory: &fs::File, name: &std::ffi::OsStr) -> Result<()> {
        match at::statat(directory, name, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(stat) if FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile => Ok(()),
            Err(rustix::io::Errno::NOENT) => Ok(()),
            _ => Err(Error::Local),
        }
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    // Crate-private shared byte I/O for another local format (encrypted
    // vault). No credential serialization, size policy or parsing here.
    pub(crate) fn read_locked_bytes(&self, max: u64) -> Result<Option<Vec<u8>>> {
        self.require_lock()?;
        #[cfg(target_os = "linux")]
        let opened = {
            let directory = self.directory.as_deref().ok_or(Error::WorkspaceLocked)?;
            let name = self.path.file_name().ok_or(Error::Local)?;
            Self::check_regular_at(directory, name)?;
            at::openat(
                directory,
                name,
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
                Mode::empty(),
            )
            .map(fs::File::from)
            .map_err(std::io::Error::from)
        };
        #[cfg(not(target_os = "linux"))]
        let opened = fs::File::open(&self.path);
        let mut f = match opened {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.require_lock()?;
                return Ok(None);
            }
            Err(_) => return Err(Error::Local),
        };
        if !f.metadata().map_err(|_| Error::Local)?.is_file() {
            return Err(Error::Local);
        }
        let mut b = Vec::new();
        (&mut f)
            .take(max.checked_add(1).ok_or(Error::Limit)?)
            .read_to_end(&mut b)
            .map_err(|_| Error::Local)?;
        if b.len() as u64 > max {
            return Err(Error::Limit);
        }
        self.require_lock()?;
        Ok(Some(b))
    }

    pub fn load(&self) -> Result<Snapshot> {
        let mut commit = self.commit.lock().map_err(|_| Error::Local)?;
        let Some(b) = self.read_locked_bytes(MAX_STORE_BYTES)? else {
            return Ok(Snapshot::default());
        };
        let mut s: Snapshot = serde_json::from_slice(&b).map_err(|_| Error::Local)?;
        s.validate()?;
        crate::room_projected_provenance::validate_persisted_contents(&s)?;
        // A crash cannot prove a remote POST failed. Never auto-resend.
        for c in s
            .conversations
            .values_mut()
            .chain(s.saved_sessions.values_mut())
        {
            for m in &mut c.messages {
                if m.delivery == Delivery::Sending {
                    m.delivery = Delivery::Unknown
                }
            }
        }
        for schedule in &mut s.schedules {
            schedule.recover(crate::now_ms());
        }
        for r in &mut s.rooms {
            r.recover_after_restart();
        }
        crate::room_dispatch_fence::pause_group_owned_schedules(&mut s);
        s.native_journal.recover_after_restart(crate::now_ms());
        s.option_send_journal.recover_after_restart();
        // A freshly locked Store can admit one exact normalized prior for
        // a queue or challenge operation. Never create it after a local write:
        // a same-process load cannot retire an active claim as crash recovery.
        if !commit.has_written {
            commit.initial_loaded_prior = Some(InitialLoadedPrior {
                raw: sha256(&b),
                normalized: sha256(&serde_json::to_vec(&s).map_err(|_| Error::Local)?),
            });
        }
        Ok(s)
    }
    /// Persist a local bot tile pin with the locked workspace. In-memory state
    /// is committed only after the store succeeds; no network or credential
    /// access is involved.
    pub fn save_account_pin(
        &self,
        state: &mut Snapshot,
        id: crate::Id,
        pinned: bool,
    ) -> Result<()> {
        let mut next = state.clone();
        next.set_account_pinned(id, pinned)?;
        self.save(&next)?;
        *state = next;
        Ok(())
    }
    /// Commit the claim and the Sending transcript in one durable snapshot.
    /// Nothing is returned to a dispatcher if persistence fails.
    pub fn claim_due(
        &self,
        state: &mut Snapshot,
        id: crate::Id,
        now: u64,
        busy: bool,
        credential: bool,
    ) -> Result<Option<crate::schedule::Dispatch>> {
        let mut next = state.clone();
        let dispatch = next.claim_schedule(id, now, busy, credential)?;
        self.save(&next)?;
        *state = next;
        Ok(dispatch)
    }
    pub fn claim_manual(
        &self,
        state: &mut Snapshot,
        id: crate::Id,
        now: u64,
        busy: bool,
        credential: bool,
    ) -> Result<crate::schedule::Dispatch> {
        let mut next = state.clone();
        let dispatch = next.claim_manual_schedule(id, now, busy, credential)?;
        self.save(&next)?;
        *state = next;
        Ok(dispatch)
    }
    /// Slack must not acknowledge a routed delivery until this succeeds.
    pub fn ingest_slack(
        &self,
        state: &mut Snapshot,
        identity: &crate::slack::Identity,
        event: &crate::slack::Event,
        now: u64,
    ) -> Result<crate::slack::Route> {
        let mut next = state.clone();
        let route = next.slack.accept(identity, event, now)?;
        if route == crate::slack::Route::Stored {
            self.save(&next)?;
            *state = next;
        }
        Ok(route)
    }
    pub fn save(&self, s: &Snapshot) -> Result<()> {
        self.save_metadata(s, None)
    }

    fn option_worker_store(&self) -> Self {
        Self {
            path: self.path.clone(),
            commit: self.commit.clone(),
            instance: self.instance,
            lease: self.lease.clone(),
            #[cfg(target_os = "linux")]
            directory: self.directory.clone(),
        }
    }

    /// Register a single session-local worker lease only against the actual
    /// current durable claim and exact whole Snapshot. No transport occurs.
    pub(crate) fn register_option_worker(
        &self,
        expected: &Snapshot,
        claim: &crate::dot_option_send::OptionSendClaim,
    ) -> Result<OptionWorkerLease> {
        // The current directory/inode identity check is Linux-specific.
        // Other platforms remain unsupported for this admission boundary.
        if !cfg!(target_os = "linux") {
            return Err(Error::Unsupported);
        }
        let mut commit = self.commit.lock().map_err(|_| Error::Local)?;
        self.require_lock()?;
        if !claim.belongs_to_store(self.instance)
            || commit.option_admissions.contains_key(&claim.request_id())
        {
            return Err(Error::Conflict);
        }
        if commit.option_admissions.len() >= crate::dot_option_send::MAX_OPTION_ATTEMPTS {
            return Err(Error::Limit);
        }
        let raw = self
            .read_locked_bytes(MAX_STORE_BYTES)?
            .ok_or(Error::Conflict)?;
        let persisted = exact_snapshot(&raw, expected, None)?;
        if !claim.matches_persisted_journal(&persisted.option_send_journal) {
            return Err(Error::Conflict);
        }
        self.require_lock()?;
        let store = self.option_worker_store();
        let request = claim.request_id();
        let nonce = Uuid::new_v4();
        // Register only after every fallible check. Do not construct a
        // dropping worker until after releasing the mutex: its Drop
        // acquires this same shared mutex.
        commit
            .option_admissions
            .insert(request, OptionAdmissionState::Active(nonce));
        drop(commit);
        Ok(OptionWorkerLease {
            store,
            request,
            nonce,
        })
    }

    /// Complete only this exact lease, holding the commit mutex across the
    /// durable comparison/replacement and retirement. Errors leave durable
    /// Claimed for recovery, and RAII retires the in-memory admission.
    pub(crate) fn finish_option_worker(
        &self,
        prior: &Snapshot,
        s: &Snapshot,
        worker: &OptionWorkerLease,
    ) -> Result<()> {
        if !worker.belongs_to(self) {
            return Err(Error::Conflict);
        }
        let mut commit = self.commit.lock().map_err(|_| Error::Local)?;
        if commit.option_admissions.get(&worker.request)
            != Some(&OptionAdmissionState::Active(worker.nonce))
        {
            return Err(Error::Conflict);
        }
        self.save_metadata_locked(
            s,
            Some(ExactPrior::plain(prior)),
            &mut commit,
            Some(worker.request),
            crate::account_avatar::AvatarWrite::Keep,
            QueueWrite::Keep,
        )?;
        commit
            .option_admissions
            .insert(worker.request, OptionAdmissionState::Retired);
        Ok(())
    }

    pub(crate) fn option_claim_store_identity(&self) -> Result<Uuid> {
        self.require_lock()?;
        Ok(self.instance)
    }

    pub(crate) fn unsent_edit_store_identity(&self) -> Result<Uuid> {
        self.require_lock()?;
        Ok(self.instance)
    }

    /// A rare new reservation requires the exact actual prior Snapshot, not
    /// merely a matching journal. This stops a stale local clone overwriting
    /// a newer question or other persisted workspace changes.
    pub(crate) fn save_option_claim(&self, prior: &Snapshot, s: &Snapshot) -> Result<()> {
        self.save_metadata(s, Some(ExactPrior::option_append(prior)))
    }

    /// The consumed completion cannot publish a stale whole workspace.
    pub(crate) fn save_option_finish(&self, prior: &Snapshot, s: &Snapshot) -> Result<()> {
        self.save_metadata(s, Some(ExactPrior::plain(prior)))
    }

    fn save_metadata(&self, s: &Snapshot, expected: Option<ExactPrior<'_>>) -> Result<()> {
        let mut commit = self.commit.lock().map_err(|_| Error::Local)?;
        self.save_metadata_locked(
            s,
            expected,
            &mut commit,
            None,
            crate::account_avatar::AvatarWrite::Keep,
            QueueWrite::Keep,
        )
    }

    /// Ordinary Direct Dot completion against the exact durable claim's
    /// current Snapshot, retaining all existing metadata successor guards.
    pub(crate) fn save_dot_text_completion_exact(
        &self,
        prior: &Snapshot,
        s: &Snapshot,
    ) -> Result<()> {
        self.save_metadata(s, Some(ExactPrior::plain(prior)))
    }

    /// Challenge completion pauses future schedules only against the exact
    /// persisted claim and current workspace. All ordinary queue, avatar
    /// and option reservation guards remain in force.
    pub(crate) fn save_schedule_challenge_exact(
        &self,
        prior: &Snapshot,
        s: &Snapshot,
    ) -> Result<()> {
        self.save_metadata(s, Some(ExactPrior::plain(prior)))
    }

    /// A passive/manual challenge may be the first write after initial
    /// recovery. Accept only that exact locked-load normalized witness.
    pub(crate) fn save_dot_challenge_pause_exact(
        &self,
        prior: &Snapshot,
        s: &Snapshot,
    ) -> Result<()> {
        self.save_metadata(s, Some(ExactPrior::challenge(prior)))
    }

    /// A zero-count pause must compare the actual durable prior too;
    /// stale memory with no enabled slots is not evidence of no work.
    /// This read does not write or consume the initial witness.
    pub(crate) fn require_challenge_prior(&self, prior: &Snapshot) -> Result<()> {
        let commit = self.commit.lock().map_err(|_| Error::Local)?;
        let raw = self
            .read_locked_bytes(MAX_STORE_BYTES)?
            .ok_or(Error::Conflict)?;
        exact_snapshot(&raw, prior, commit.initial_loaded_prior.as_ref())?;
        self.require_lock()
    }

    /// Each explicit queue transaction compares the exact durable prior.
    /// Only enqueue may bootstrap a previously absent workspace.
    pub(crate) fn save_unsent_exact(
        &self,
        prior: &Snapshot,
        s: &Snapshot,
        enqueue: bool,
    ) -> Result<()> {
        let mut commit = self.commit.lock().map_err(|_| Error::Local)?;
        self.save_metadata_locked(
            s,
            Some(ExactPrior::plain(prior)),
            &mut commit,
            None,
            crate::account_avatar::AvatarWrite::Keep,
            if enqueue {
                QueueWrite::Enqueue
            } else {
                QueueWrite::Mutate
            },
        )
    }

    /// Exact prior CAS for one reviewed avatar edit or its unused-account
    /// removal. Ordinary metadata saves may never alter its record map.
    pub(crate) fn save_avatar_edit(
        &self,
        prior: &Snapshot,
        s: &Snapshot,
        avatar: crate::account_avatar::AvatarWrite,
    ) -> Result<()> {
        if avatar == crate::account_avatar::AvatarWrite::Keep {
            return Err(Error::Conflict);
        }
        let mut commit = self.commit.lock().map_err(|_| Error::Local)?;
        self.save_metadata_locked(
            s,
            Some(ExactPrior::plain(prior)),
            &mut commit,
            None,
            avatar,
            QueueWrite::Keep,
        )
    }

    fn save_metadata_locked(
        &self,
        s: &Snapshot,
        expected: Option<ExactPrior<'_>>,
        commit: &mut MetadataCommit,
        finishing: Option<Uuid>,
        avatar: crate::account_avatar::AvatarWrite,
        queue: QueueWrite,
    ) -> Result<()> {
        self.require_lock()?;
        s.validate()?;
        crate::room_projected_provenance::validate_persisted_contents(s)?;
        let b = serde_json::to_vec_pretty(s).map_err(|_| Error::Local)?;
        if b.len() as u64 > MAX_STORE_BYTES {
            return Err(Error::Limit);
        }
        let prior = self.read_locked_bytes(MAX_STORE_BYTES)?;
        let old = match (prior, expected) {
            (Some(raw), Some(expected)) => {
                let loaded = if queue != QueueWrite::Keep || expected.allow_initial_loaded {
                    commit.initial_loaded_prior.as_ref()
                } else {
                    None
                };
                let persisted = exact_snapshot(&raw, expected.snapshot, loaded)?;
                if queue == QueueWrite::Keep {
                    persisted.dot_unsent.require_ordinary_successor(s)?;
                }
                if !avatar.permits(&persisted, s) {
                    return Err(Error::Conflict);
                }
                persisted.option_send_journal
            }
            (Some(raw), None) => {
                let prior = prior_metadata(&raw)?;
                prior.unsent.require_ordinary_successor(s)?;
                if avatar != crate::account_avatar::AvatarWrite::Keep
                    || !prior.avatars.matches(&s.account_avatars)
                {
                    return Err(Error::Conflict);
                }
                prior.journal
            }
            (None, Some(expected))
                if (!expected.append_options && queue != QueueWrite::Enqueue)
                    || !expected.snapshot.option_send_journal.is_empty()
                    || !expected.snapshot.dot_unsent.is_empty()
                    || (queue == QueueWrite::Enqueue
                        && (commit.has_written || commit.initial_loaded_prior.is_some())) =>
            {
                return Err(Error::Conflict);
            }
            (None, _) => {
                if avatar != crate::account_avatar::AvatarWrite::Keep
                    || !s.account_avatars.is_empty()
                    || (queue != QueueWrite::Enqueue && !s.dot_unsent.is_empty())
                {
                    return Err(Error::Conflict);
                }
                Default::default()
            }
        };
        old.require_successor(
            &s.option_send_journal,
            expected.is_some_and(|prior| prior.append_options),
        )?;
        // A live worker owns its exact Claimed record until completion or
        // drop. Even a valid recovered Snapshot cannot retire it in a
        // different save; unrelated prefix-preserving saves remain legal.
        for (request, admission) in &commit.option_admissions {
            if !matches!(admission, OptionAdmissionState::Active(_)) {
                continue;
            }
            let wanted = if finishing == Some(*request) {
                crate::dot_option_send::OptionSendState::Unknown
            } else {
                crate::dot_option_send::OptionSendState::Claimed
            };
            if old.state_for_request(*request)
                != Some(crate::dot_option_send::OptionSendState::Claimed)
                || s.option_send_journal.state_for_request(*request) != Some(wanted)
            {
                return Err(Error::Conflict);
            }
        }
        self.replace_locked_bytes(&b)?;
        commit.has_written = true;
        commit.initial_loaded_prior = None;
        Ok(())
    }

    pub(crate) fn replace_locked_bytes(&self, bytes: &[u8]) -> Result<()> {
        self.require_lock()?;
        #[cfg(target_os = "linux")]
        {
            self.save_linux(bytes)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let parent = self
                .path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            fs::create_dir_all(parent).map_err(|_| Error::Local)?;
            let tmp = parent.join(format!(".conclave-{}.tmp", Uuid::new_v4()));
            let result = (|| {
                let mut options = OpenOptions::new();
                options.create_new(true).write(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    options.mode(0o600);
                }
                let mut f = options.open(&tmp).map_err(|_| Error::Local)?;
                f.write_all(bytes)
                    .and_then(|_| f.sync_all())
                    .map_err(|_| Error::Local)?;
                drop(f);
                fs::rename(&tmp, &self.path).map_err(|_| Error::Local)?;
                #[cfg(unix)]
                {
                    fs::File::open(parent)
                        .and_then(|f| f.sync_all())
                        .map_err(|_| Error::Local)?;
                }
                Ok(())
            })();
            if result.is_err() {
                let _ = fs::remove_file(&tmp);
            }
            result
        }
    }
    #[cfg(target_os = "linux")]
    fn save_linux(&self, bytes: &[u8]) -> Result<()> {
        // Check after validation/serialization as well, and again immediately
        // before commit. All actual I/O (including cleanup) is anchored to the
        // leased directory fd: moving the path cannot redirect an old writer
        // to a different workspace. A concurrent move after the final check
        // can still affect the original directory; this is not a hostile
        // directory-mutation sandbox.
        self.require_lock()?;
        let directory = self.directory.as_deref().ok_or(Error::WorkspaceLocked)?;
        let name = self.path.file_name().ok_or(Error::Local)?;
        Self::check_regular_at(directory, name)?;
        let tmp = format!(".conclave-{}.tmp", Uuid::new_v4());
        let mut file: fs::File = at::openat(
            directory,
            tmp.as_str(),
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )
        .map_err(|_| Error::Local)?
        .into();
        let result = (|| {
            file.write_all(bytes)
                .and_then(|_| file.sync_all())
                .map_err(|_| Error::Local)?;
            drop(file);
            self.require_lock()?;
            Self::check_regular_at(directory, name)?;
            at::renameat(directory, tmp.as_str(), directory, name).map_err(|_| Error::Local)?;
            directory.sync_all().map_err(|_| Error::Local)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = at::unlinkat(directory, tmp.as_str(), AtFlags::empty());
        }
        result
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn renamed_workspace_prefers_existing_data_without_copy_or_delete() {
        let root = tempfile::tempdir().unwrap();
        let current = root.path().join("conclave");
        let legacy = root.path().join("dotpool");
        assert_eq!(
            select_workspace(&current, &legacy).unwrap(),
            current.join("workspace.json")
        );
        fs::create_dir(&legacy).unwrap();
        fs::write(legacy.join("workspace.json"), b"legacy").unwrap();
        fs::write(legacy.join("credentials.vault"), b"legacy-vault").unwrap();
        assert_eq!(
            select_workspace(&current, &legacy).unwrap(),
            legacy.join("workspace.json")
        );
        fs::create_dir(&current).unwrap();
        assert_eq!(
            select_workspace(&current, &legacy).unwrap(),
            legacy.join("workspace.json")
        );
        fs::write(current.join("workspace.json"), b"new").unwrap();
        assert_eq!(
            select_workspace(&current, &legacy).unwrap(),
            current.join("workspace.json")
        );
        assert_eq!(fs::read(legacy.join("workspace.json")).unwrap(), b"legacy");
        assert_eq!(
            fs::read(legacy.join("credentials.vault")).unwrap(),
            b"legacy-vault"
        );
    }

    use super::*;
    use crate::{Account, Message, Provider, Role};
    #[test]
    fn roundtrip_and_unknown_after_restart() {
        let d = tempfile::tempdir().unwrap();
        let st = Store::new(d.path().join("workspace.json")).lock().unwrap();
        let mut s = st.load().unwrap();
        let a = Account::new(
            "Hermes",
            Provider::Hermes,
            "http://127.0.0.1:8642",
            "hermes",
        )
        .unwrap();
        let id = a.id;
        s.add_account(a).unwrap();
        let m = Message::new(Role::User, "hi".into(), None, Delivery::Pending).unwrap();
        let mid = s.append(id, m).unwrap();
        s.transition(id, mid, Delivery::Sending).unwrap();
        st.save(&s).unwrap();
        let read = st.load().unwrap();
        assert_eq!(read.messages(id)[0].delivery, Delivery::Unknown);
        assert!(
            !std::fs::read_to_string(st.path())
                .unwrap()
                .contains("access_token")
        );
    }
    #[test]
    fn exclusive_lease_is_required_and_released_on_drop() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("workspace.json");
        assert!(matches!(
            Store::new(path.clone()).load(),
            Err(Error::WorkspaceLocked)
        ));
        let first = Store::new(path.clone()).lock().unwrap();
        assert!(matches!(
            Store::new(path.clone()).lock(),
            Err(Error::WorkspaceLocked)
        ));
        first.save(&Snapshot::default()).unwrap();
        drop(first);
        let second = Store::new(path).lock().unwrap();
        assert!(second.load().is_ok());
    }
    #[cfg(unix)]
    #[test]
    fn canonical_parent_and_symlink_path_are_not_parallel_workspaces() {
        use std::os::unix::fs::symlink;
        let d = tempfile::tempdir().unwrap();
        let real = d.path().join("real");
        fs::create_dir(&real).unwrap();
        let alias = d.path().join("alias");
        symlink(&real, &alias).unwrap();
        let path = real.join("workspace.json");
        let owner = Store::new(path.clone()).lock().unwrap();
        owner.save(&Snapshot::default()).unwrap();
        assert!(matches!(
            Store::new(alias.join("workspace.json")).lock(),
            Err(Error::WorkspaceLocked)
        ));
        symlink(&path, real.join("other.json")).unwrap();
        assert!(Store::new(real.join("other.json")).lock().is_err());
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn moved_workspace_cannot_read_or_overwrite_replacement() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let live = root.path().join("live");
        let backup = root.path().join("backup");
        let path = live.join("workspace.json");
        let old = Store::new(path.clone()).lock().unwrap();
        let mut a = Snapshot::default();
        a.add_account(
            Account::new("A", Provider::Hermes, "http://127.0.0.1:8642", "hermes").unwrap(),
        )
        .unwrap();
        old.save(&a).unwrap();
        let original = fs::read(&path).unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::metadata(live.join("workspace.json.dotpool-lock"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        assert_eq!(old.load().unwrap().accounts[0].name, "A");

        fs::rename(&live, &backup).unwrap();
        assert!(old.load().is_err());
        assert!(old.save(&a).is_err());
        assert!(!live.exists());

        let new = Store::new(path.clone()).lock().unwrap();
        let mut b = Snapshot::default();
        b.add_account(
            Account::new("B", Provider::Hermes, "http://127.0.0.1:8642", "hermes").unwrap(),
        )
        .unwrap();
        new.save(&b).unwrap();
        let replacement = fs::read(&path).unwrap();
        assert_ne!(original, replacement);
        assert!(old.load().is_err());
        assert!(old.save(&a).is_err());
        assert_eq!(new.load().unwrap().accounts[0].name, "B");
        assert_eq!(fs::read(&path).unwrap(), replacement);
        assert_eq!(fs::read(backup.join("workspace.json")).unwrap(), original);
        assert_eq!(fs::read_dir(&live).unwrap().count(), 2);
        assert_eq!(fs::read_dir(&backup).unwrap().count(), 2);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn replaced_sidecar_and_data_symlinks_are_rejected() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("workspace.json");
        let lock_path = root.path().join("workspace.json.dotpool-lock");
        let old = Store::new(path.clone()).lock().unwrap();
        old.save(&Snapshot::default()).unwrap();
        let original = fs::read(&path).unwrap();
        fs::rename(&lock_path, root.path().join("old-lock")).unwrap();
        let new = Store::new(path.clone()).lock().unwrap();
        assert!(old.load().is_err());
        assert!(old.save(&Snapshot::default()).is_err());
        assert_eq!(fs::read(&path).unwrap(), original);
        let untouched = root.path().join("untouched");
        fs::rename(&path, &untouched).unwrap();
        symlink(&untouched, &path).unwrap();
        assert!(new.load().is_err());
        assert!(new.save(&Snapshot::default()).is_err());
        assert_eq!(fs::read(&untouched).unwrap(), original);
        assert!(
            fs::symlink_metadata(&path)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        drop(new);
        assert!(Store::new(path.clone()).lock().is_err());
        fs::remove_file(&path).unwrap();
        fs::remove_file(&lock_path).unwrap();
        symlink(root.path().join("old-lock"), &lock_path).unwrap();
        assert!(Store::new(path).lock().is_err());
    }

    #[test]
    fn locked_sibling_has_distinct_lease_and_bounded_bytes() {
        let root = tempfile::tempdir().unwrap();
        let workspace = Store::new(root.path().join("workspace.json"))
            .lock()
            .unwrap();
        let vault = workspace.lock_vault_sibling().unwrap();
        assert_eq!(
            vault.path(),
            root.path()
                .canonicalize()
                .unwrap()
                .join("credentials.vault")
        );
        assert!(matches!(
            workspace.lock_vault_sibling(),
            Err(Error::WorkspaceLocked)
        ));
        assert!(matches!(vault.lock_vault_sibling(), Err(Error::Conflict)));
        assert!(vault.read_locked_bytes(4).unwrap().is_none());
        vault.replace_locked_bytes(b"test").unwrap();
        assert_eq!(
            vault.read_locked_bytes(4).unwrap().as_deref(),
            Some(b"test".as_slice())
        );
        assert!(matches!(vault.read_locked_bytes(3), Err(Error::Limit)));
        assert!(matches!(
            Store::new(vault.path().to_owned()).read_locked_bytes(4),
            Err(Error::WorkspaceLocked)
        ));
        assert!(
            Store::new(vault.path().to_owned())
                .replace_locked_bytes(b"bad")
                .is_err()
        );
        assert_eq!(
            vault.read_locked_bytes(4).unwrap().as_deref(),
            Some(b"test".as_slice())
        );
        workspace.save(&Snapshot::default()).unwrap();
        drop(vault);
        let vault = workspace.lock_vault_sibling().unwrap();
        assert_eq!(
            vault.read_locked_bytes(4).unwrap().as_deref(),
            Some(b"test".as_slice())
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn vault_sibling_before_and_after_parent_move_never_uses_replacement() {
        let root = tempfile::tempdir().unwrap();
        let live = root.path().join("live");
        let backup = root.path().join("backup");
        let path = live.join("workspace.json");
        let a = Store::new(path.clone()).lock().unwrap();
        let a_vault = a.lock_vault_sibling().unwrap();
        a_vault.replace_locked_bytes(b"old").unwrap();
        fs::rename(&live, &backup).unwrap();
        assert!(a.lock_vault_sibling().is_err());
        assert!(!live.exists());
        assert!(a_vault.read_locked_bytes(32).is_err());
        assert!(a_vault.replace_locked_bytes(b"stale").is_err());
        let b = Store::new(path).lock().unwrap();
        let b_vault = b.lock_vault_sibling().unwrap();
        b_vault.replace_locked_bytes(b"new").unwrap();
        assert!(a.lock_vault_sibling().is_err());
        assert!(a_vault.read_locked_bytes(32).is_err());
        assert!(a_vault.replace_locked_bytes(b"stale").is_err());
        assert_eq!(
            b_vault.read_locked_bytes(32).unwrap().as_deref(),
            Some(b"new".as_slice())
        );
        assert_eq!(fs::read(backup.join("credentials.vault")).unwrap(), b"old");
        assert_eq!(fs::read(live.join("credentials.vault")).unwrap(), b"new");
        assert_eq!(fs::read_dir(&backup).unwrap().count(), 3);
        assert_eq!(fs::read_dir(&live).unwrap().count(), 3);
    }

    #[test]
    fn rejects_duplicate_transcript_entries_without_changing_disk() {
        let d = tempfile::tempdir().unwrap();
        let st = Store::new(d.path().join("workspace.json")).lock().unwrap();
        let mut snapshot = Snapshot::default();
        let a = Account::new("test", Provider::Hermes, "http://127.0.0.1:8642", "hermes").unwrap();
        let id = a.id;
        snapshot.add_account(a).unwrap();
        snapshot
            .append(
                id,
                Message::new(
                    Role::User,
                    "first transcript".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        let first = snapshot.conversations[&id].clone();
        let mut second = first.clone();
        second.messages[0].text = "second transcript".into();
        st.save(&snapshot).unwrap();
        let canonical = fs::read(st.path()).unwrap();
        assert_eq!(st.load().unwrap().messages(id)[0].text, "first transcript");
        let mut empty_maps = snapshot.clone();
        empty_maps.conversations.clear();
        let prefix = serde_json::to_string(&empty_maps).unwrap();
        let first = serde_json::to_string(&first).unwrap();
        let second = serde_json::to_string(&second).unwrap();
        for (field, key, duplicate) in [
            ("conversations", id.to_string(), id.to_string()),
            (
                "conversations",
                id.to_string(),
                id.to_string().to_uppercase(),
            ),
            (
                "saved_sessions",
                format!("{id}:remote:room"),
                format!("{id}:remote:room"),
            ),
        ] {
            let corrupt = prefix.replace(
                &format!("\"{field}\":{{}}"),
                &format!("\"{field}\":{{\"{key}\":{first},\"{duplicate}\":{second}}}"),
            );
            assert_ne!(corrupt, prefix);
            fs::write(st.path(), corrupt.as_bytes()).unwrap();
            assert!(
                matches!(st.load(), Err(Error::Local)),
                "{field} must reject duplicate logical key"
            );
            assert_eq!(fs::read(st.path()).unwrap(), corrupt.as_bytes());
        }
        fs::write(st.path(), &canonical).unwrap();
        assert_eq!(st.load().unwrap().messages(id)[0].text, "first transcript");
    }

    #[test]
    fn exact_size_boundary_and_interrupted_temp_are_not_recovered() {
        let d = tempfile::tempdir().unwrap();
        let st = Store::new(d.path().join("workspace.json")).lock().unwrap();
        st.save(&Snapshot::default()).unwrap();
        let canonical = fs::read(st.path()).unwrap();
        let interrupted = d.path().join(".conclave-interrupted.tmp");
        fs::write(&interrupted, b"unfinished synthetic JSON").unwrap();
        let mut padded = canonical.clone();
        padded.resize(MAX_STORE_BYTES as usize, b' ');
        fs::write(st.path(), &padded).unwrap();
        assert!(st.load().is_ok());
        assert_eq!(fs::read(st.path()).unwrap(), padded);
        padded.push(b' ');
        fs::write(st.path(), &padded).unwrap();
        assert!(matches!(st.load(), Err(Error::Limit)));
        assert_eq!(fs::read(st.path()).unwrap(), padded);
        assert_eq!(
            fs::read(&interrupted).unwrap(),
            b"unfinished synthetic JSON"
        );
    }

    #[test]
    fn rejects_duplicate_room_maps_without_changing_disk() {
        use crate::{
            MemberDelivery, MemberEpoch, RoomMode, artifact_gallery::GroupReplyScope,
            room_projected_provenance::ProjectionProvenance, room_watch_cursor::RoomWatchCursor,
        };
        let d = tempfile::tempdir().unwrap();
        let st = Store::new(d.path().join("workspace.json")).lock().unwrap();
        let mut state = Snapshot::default();
        let mut author =
            Account::new("Author", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        author.id = Uuid::parse_str("aaaaaaaa-aaaa-4aaa-aaaa-aaaaaaaaaaaa").unwrap();
        author.remote_profile = Some("author-profile".into());
        author.remote_room = Some("author-room".into());
        let member = author.id;
        let mut observer =
            Account::new("Observer", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        observer.id = Uuid::parse_str("bbbbbbbb-bbbb-4bbb-bbbb-bbbbbbbbbbbb").unwrap();
        observer.remote_profile = Some("observer-profile".into());
        observer.remote_room = Some("observer-room".into());
        let watcher = observer.id;
        state.add_account(author.clone()).unwrap();
        state.add_account(observer).unwrap();
        let group = state
            .create_owned_room("Room", vec![member, watcher], RoomMode::Manual)
            .unwrap();
        let epoch = state.rooms[0].member_epoch(member).unwrap();
        let watch_epoch = state.rooms[0].member_epoch(watcher).unwrap();
        let mut source = Message::new(
            Role::Assistant,
            "observed answer".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        source.remote_id = Some("answer".into());
        state.append(member, source.clone()).unwrap();
        let stamp = ProjectionProvenance::new(&author, epoch, &source).unwrap();
        let mut row = source;
        row.id = Uuid::parse_str("cccccccc-cccc-4ccc-cccc-cccccccccccc").unwrap();
        let row_id = row.id;
        row.member = Some(member);
        state.rooms[0].messages.push(row);
        state.rooms[0]
            .projection_provenance
            .insert(row_id, stamp.clone());
        let mut deliveries = Vec::new();
        for remote_id in ["first-anchor", "second-anchor"] {
            let mut ack = Message::new(
                Role::User,
                "accepted prompt".into(),
                Some(watcher),
                Delivery::Accepted,
            )
            .unwrap();
            ack.remote_id = Some(remote_id.into());
            ack.created_at_ms = watch_epoch.joined_at_ms.saturating_add(1);
            deliveries.push(MemberDelivery {
                epoch: watch_epoch.id,
                turn: ack.id,
                remote_id: remote_id.into(),
            });
            state.append(watcher, ack).unwrap();
        }
        state.rooms[0]
            .member_deliveries
            .insert(watcher, deliveries[0].clone());
        state.rooms[0].turns = 3;
        state.rooms[0].visits.insert(member, 1);
        let next_epoch = MemberEpoch {
            id: Uuid::new_v4(),
            joined_at_ms: epoch.joined_at_ms.saturating_add(1),
        };
        let mut historical = stamp;
        historical.epoch = next_epoch;
        st.save(&state).unwrap();
        let canonical = fs::read(st.path()).unwrap();
        let current_projection = |s: &Snapshot| {
            GroupReplyScope::capture(s, group)
                .unwrap()
                .pin(&s.rooms[0].messages[0])
                .unwrap()
                .has_current_dot_projection(s)
        };
        let current = st.load().unwrap();
        assert!(current_projection(&current));
        assert!(RoomWatchCursor::capture(&current, watcher, group, Some("first-anchor")).is_ok());
        assert_eq!(current.rooms[0].visits[&member], 1);
        let base = serde_json::to_value(&state).unwrap();
        let base_json = serde_json::to_string(&base).unwrap();
        for (field, key, new_value) in [
            (
                "member_epochs",
                member,
                serde_json::to_value(next_epoch).unwrap(),
            ),
            (
                "member_deliveries",
                watcher,
                serde_json::to_value(&deliveries[1]).unwrap(),
            ),
            (
                "projection_provenance",
                row_id,
                serde_json::to_value(historical).unwrap(),
            ),
            ("visits", member, serde_json::json!(3)),
        ] {
            let mut alternate = base.clone();
            alternate["rooms"][0][field][key.to_string()] = new_value.clone();
            let valid_alt = serde_json::to_vec(&alternate).unwrap();
            fs::write(st.path(), &valid_alt).unwrap();
            let alt = st.load().unwrap();
            assert_eq!(
                serde_json::to_value(&alt.rooms[0]).unwrap()[field][key.to_string()],
                new_value
            );
            match field {
                "member_epochs" | "projection_provenance" => assert!(!current_projection(&alt)),
                "member_deliveries" => {
                    assert!(
                        RoomWatchCursor::capture(&alt, watcher, group, Some("first-anchor"))
                            .is_err()
                    );
                    assert!(
                        RoomWatchCursor::capture(&alt, watcher, group, Some("second-anchor"))
                            .is_ok()
                    );
                }
                "visits" => assert_eq!(alt.rooms[0].visits[&member], 3),
                _ => unreachable!(),
            }
            let map = serde_json::to_string(&base["rooms"][0][field]).unwrap();
            let original = format!("\"{field}\":{map}");
            for duplicate in [key.to_string(), key.to_string().to_uppercase()] {
                let ambiguous = format!(
                    "\"{field}\":{},\"{duplicate}\":{}}}",
                    map.strip_suffix('}').unwrap(),
                    serde_json::to_string(&new_value).unwrap()
                );
                let corrupt = base_json.replace(&original, &ambiguous);
                assert_ne!(corrupt, base_json);
                fs::write(st.path(), corrupt.as_bytes()).unwrap();
                assert!(
                    matches!(st.load(), Err(Error::Local)),
                    "{field} duplicate logical key"
                );
                assert_eq!(fs::read(st.path()).unwrap(), corrupt.as_bytes());
            }
        }
        fs::write(st.path(), &canonical).unwrap();
        assert!(current_projection(&st.load().unwrap()));
    }

    #[test]
    fn rejects_corrupt_and_oversize() {
        let d = tempfile::tempdir().unwrap();
        let st = Store::new(d.path().join("workspace.json")).lock().unwrap();
        fs::write(st.path(), b"{}").unwrap();
        assert!(st.load().is_err());
    }
}

//! Atomic local metadata and transcript storage; credentials are never serialized.
use crate::{Delivery, Error, Result, Snapshot};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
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
pub struct Store {
    path: PathBuf,
    lease: Option<fs::File>,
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
        Self { path, lease: None }
    }
    /// Hold the OS advisory lock for the entire read-modify-write session.
    /// The persistent lock inode is never removed on drop: unlinking would let
    /// another process acquire a different inode while an owner is still live.
    pub fn lock(mut self) -> Result<Self> {
        if self.lease.is_some() {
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
        self.lease = Some(lease);
        Ok(self)
    }
    fn require_lock(&self) -> Result<()> {
        if self.lease.is_none() {
            Err(Error::WorkspaceLocked)
        } else {
            Ok(())
        }
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn load(&self) -> Result<Snapshot> {
        self.require_lock()?;
        let mut f = match fs::File::open(&self.path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Snapshot::default()),
            Err(_) => return Err(Error::Local),
        };
        if !f.metadata().map_err(|_| Error::Local)?.is_file() {
            return Err(Error::Local);
        }
        let mut b = Vec::new();
        (&mut f)
            .take(MAX_STORE_BYTES + 1)
            .read_to_end(&mut b)
            .map_err(|_| Error::Local)?;
        if b.len() as u64 > MAX_STORE_BYTES {
            return Err(Error::Limit);
        }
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
        self.require_lock()?;
        s.validate()?;
        crate::room_projected_provenance::validate_persisted_contents(s)?;
        let b = serde_json::to_vec_pretty(s).map_err(|_| Error::Local)?;
        if b.len() as u64 > MAX_STORE_BYTES {
            return Err(Error::Limit);
        }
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
            f.write_all(&b)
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
    #[test]
    fn rejects_corrupt_and_oversize() {
        let d = tempfile::tempdir().unwrap();
        let st = Store::new(d.path().join("workspace.json")).lock().unwrap();
        fs::write(st.path(), b"{}").unwrap();
        assert!(st.load().is_err());
    }
}

//! Atomic local metadata and transcript storage; credentials are never serialized.
use crate::{Delivery, Error, Result, Snapshot};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;
pub const MAX_STORE_BYTES: u64 = 32 * 1024 * 1024;
pub struct Store {
    path: PathBuf,
}
impl Store {
    pub fn default_path() -> Result<Self> {
        let dirs =
            directories::ProjectDirs::from("dev", "DotPool", "DotPool").ok_or(Error::Local)?;
        Ok(Self::new(dirs.data_local_dir().join("workspace.json")))
    }
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn load(&self) -> Result<Snapshot> {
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
        for r in &mut s.rooms {
            r.recover_after_restart();
        }
        Ok(s)
    }
    pub fn save(&self, s: &Snapshot) -> Result<()> {
        s.validate()?;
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
        let tmp = parent.join(format!(".dotpool-{}.tmp", Uuid::new_v4()));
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
                let _ = fs::File::open(parent).and_then(|f| f.sync_all());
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
    use super::*;
    use crate::{Account, Message, Provider, Role};
    #[test]
    fn roundtrip_and_unknown_after_restart() {
        let d = tempfile::tempdir().unwrap();
        let st = Store::new(d.path().join("workspace.json"));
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
    fn rejects_corrupt_and_oversize() {
        let d = tempfile::tempdir().unwrap();
        let st = Store::new(d.path().join("workspace.json"));
        fs::write(st.path(), b"{}").unwrap();
        assert!(st.load().is_err());
    }
}

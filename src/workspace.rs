//! Explicit, bounded file context. No recursive reading, shell, or remote execution.
//! Canonical path checks reject symlinks escaping approved roots. Files are never
//! read without a matching caller-supplied approval.
use crate::{Error, Result};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};
pub const MAX_ATTACHMENT: u64 = 1024 * 1024;
#[derive(Debug, Clone)]
pub struct Scope {
    roots: Vec<PathBuf>,
}
impl Scope {
    pub fn new(roots: &[PathBuf]) -> Result<Self> {
        if roots.len() > 64 {
            return Err(Error::Limit);
        }
        let mut out = Vec::new();
        for root in roots {
            let p = fs::canonicalize(root).map_err(|_| Error::Local)?;
            if !p.is_dir() {
                return Err(Error::Invalid("workspace root"));
            }
            out.push(p);
        }
        Ok(Self { roots: out })
    }
    pub fn read_approved(&self, path: &Path, explicit_approval: bool) -> Result<String> {
        if !explicit_approval {
            return Err(Error::Conflict);
        }
        let p = fs::canonicalize(path).map_err(|_| Error::Local)?;
        if !self.roots.iter().any(|root| p.starts_with(root)) {
            return Err(Error::Invalid("file outside approved workspace"));
        }
        // This first scope supports local, user-controlled folders only. No
        // adversarial concurrent directory replacement guarantee is asserted.
        if !fs::symlink_metadata(&p)
            .map_err(|_| Error::Local)?
            .is_file()
        {
            return Err(Error::Invalid("not a regular file"));
        }
        let f = fs::File::open(&p).map_err(|_| Error::Local)?;
        if !f.metadata().map_err(|_| Error::Local)?.is_file() {
            return Err(Error::Invalid("not a regular file"));
        }
        let mut bytes = vec![];
        f.take(MAX_ATTACHMENT + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| Error::Local)?;
        if bytes.len() as u64 > MAX_ATTACHMENT {
            return Err(Error::Limit);
        }
        String::from_utf8(bytes).map_err(|_| Error::Invalid("file is not UTF-8 text"))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn approval_and_scope() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("root");
        fs::create_dir(&root).unwrap();
        let file = root.join("f");
        fs::write(&file, "ok").unwrap();
        let other = d.path().join("outside");
        fs::write(&other, "no").unwrap();
        let s = Scope::new(&[root]).unwrap();
        assert!(s.read_approved(&file, false).is_err());
        assert!(s.read_approved(&other, true).is_err());
        assert_eq!(s.read_approved(&file, true).unwrap(), "ok");
    }
}

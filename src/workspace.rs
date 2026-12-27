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
        let bytes = self.read_bytes(path, explicit_approval, MAX_ATTACHMENT)?;
        String::from_utf8(bytes).map_err(|_| Error::Invalid("file is not UTF-8 text"))
    }
    pub(crate) fn read_bytes(
        &self,
        path: &Path,
        explicit_approval: bool,
        limit: u64,
    ) -> Result<Vec<u8>> {
        if !explicit_approval {
            return Err(Error::Conflict);
        }
        let p = fs::canonicalize(path).map_err(|_| Error::Local)?;
        if !self.roots.iter().any(|root| p.starts_with(root)) {
            return Err(Error::Invalid("file outside approved workspace"));
        }
        let f = read_pinned(&p)?;
        let mut bytes = vec![];
        f.take(limit + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| Error::Local)?;
        if bytes.len() as u64 > limit {
            return Err(Error::Limit);
        }
        Ok(bytes)
    }
}
#[cfg(target_os = "linux")]
pub(crate) fn read_pinned(path: &Path) -> Result<fs::File> {
    use rustix::fs::{Mode, OFlags, open, openat};
    use std::path::Component;
    let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut parent = open("/", flags, Mode::empty()).map_err(|_| Error::Local)?;
    let mut names = path
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s),
            _ => None,
        })
        .peekable();
    while let Some(name) = names.next() {
        if names.peek().is_some() {
            parent = openat(&parent, name, flags, Mode::empty()).map_err(|_| Error::Local)?;
        } else {
            let f = openat(
                &parent,
                name,
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
                Mode::empty(),
            )
            .map_err(|_| Error::Local)?;
            let f = fs::File::from(f);
            if !f.metadata().map_err(|_| Error::Local)?.is_file() {
                return Err(Error::Invalid("not a regular file"));
            }
            return Ok(f);
        }
    }
    Err(Error::Invalid("not a file"))
}
#[cfg(not(target_os = "linux"))]
pub(crate) fn read_pinned(path: &Path) -> Result<fs::File> {
    // User-controlled roots only on this portable profile. Do not claim
    // protection from adversarial concurrent ancestor replacement.
    if !fs::symlink_metadata(path)
        .map_err(|_| Error::Local)?
        .is_file()
    {
        return Err(Error::Invalid("not a regular file"));
    }
    let f = fs::File::open(path).map_err(|_| Error::Local)?;
    if !f.metadata().map_err(|_| Error::Local)?.is_file() {
        return Err(Error::Invalid("not a regular file"));
    }
    Ok(f)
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

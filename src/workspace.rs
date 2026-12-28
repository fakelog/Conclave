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
/// Optional one-based inclusive excerpt of a bounded UTF-8 file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineRange {
    start: usize,
    end: usize,
}
impl LineRange {
    pub fn parse(input: &str) -> Result<Option<Self>> {
        let input = input.trim();
        if input.is_empty() {
            return Ok(None);
        }
        let parse_number = |s: &str| -> Result<usize> {
            let s = s.trim();
            if s.is_empty() || s.len() > 7 || !s.bytes().all(|b| b.is_ascii_digit()) {
                return Err(Error::Invalid("line range format: 1-80"));
            }
            let n = s.parse::<usize>().map_err(|_| Error::Limit)?;
            // At most one line per byte plus the final empty line.
            if n == 0 || n > MAX_ATTACHMENT as usize + 1 {
                return Err(Error::Invalid("line number outside file limit"));
            }
            Ok(n)
        };
        let (start, end) = input
            .split_once('-')
            .ok_or(Error::Invalid("line range format: 1-80"))?;
        let (start, end) = (parse_number(start)?, parse_number(end)?);
        if end < start {
            return Err(Error::Invalid("line range ends before it starts"));
        }
        Ok(Some(Self { start, end }))
    }
    /// Match upstream newline-delimited excerpts, including a trailing
    /// empty line, but reject out-of-file ranges rather than silently clamp.
    pub fn excerpt(self, text: &str) -> Result<String> {
        if text.len() as u64 > MAX_ATTACHMENT {
            return Err(Error::Limit);
        }
        let mut lines = text.split('\n').skip(self.start - 1);
        let mut output = String::new();
        for i in self.start..=self.end {
            let line = lines
                .next()
                .ok_or(Error::Invalid("line range exceeds end of file"))?;
            if i != self.start {
                output.push('\n');
            }
            output.push_str(line);
        }
        Ok(output)
    }
    pub fn label(self) -> String {
        format!("{}-{}", self.start, self.end)
    }
}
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
    fn bounded_exact_inclusive_line_ranges() {
        assert_eq!(LineRange::parse(" ").unwrap(), None);
        let range = LineRange::parse(" 2 - 3 ").unwrap().unwrap();
        assert_eq!(range.label(), "2-3");
        assert_eq!(
            range.excerpt("first\nβeta\n第三\nlast").unwrap(),
            "βeta\n第三"
        );
        assert_eq!(
            LineRange::parse("3-3")
                .unwrap()
                .unwrap()
                .excerpt("a\nb\n")
                .unwrap(),
            ""
        );
        assert!(range.excerpt("a\nb").is_err());
        for invalid in [
            "0-1",
            "2-1",
            "1",
            "1-2-3",
            "+1-2",
            "1.0-2",
            "1-1048578",
            "999999999999-999999999999",
        ] {
            assert!(LineRange::parse(invalid).is_err(), "{invalid}");
        }
    }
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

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
    /// Explicit one-level directory listing (BotArk workspace list, not recursive search).
    /// Enumerates the selected directory only, never opens any child or follows a link.
    pub fn list_directory_approved(&self, path: &Path, explicit_approval: bool) -> Result<String> {
        if !explicit_approval {
            return Err(Error::Conflict);
        }
        if !path.is_absolute()
            || path.as_os_str().len() > 4096
            || path
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err(Error::Invalid(
                "absolute directory without parent traversal required",
            ));
        }
        if !self.roots.iter().any(|root| path.starts_with(root)) {
            return Err(Error::Invalid("directory outside approved workspace"));
        }
        list_pinned_directory(path)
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
fn list_pinned_directory(path: &Path) -> Result<String> {
    use rustix::fs::{Dir, FileType, Mode, OFlags, open, openat};
    use std::path::Component;
    const MAX_ENTRIES: usize = 200;
    const MAX_LIST_BYTES: usize = 96 * 1024;
    // Open each component relative to its pinned parent without resolving
    // symlinks. The final descriptor, not a re-opened string path, is enumerated.
    let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut directory = open("/", flags, Mode::empty()).map_err(|_| Error::Local)?;
    for component in path.components() {
        if let Component::Normal(name) = component {
            directory = openat(&directory, name, flags, Mode::empty()).map_err(|_| Error::Local)?;
        }
    }
    let fd = openat(
        &directory,
        ".",
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
        Mode::empty(),
    )
    .map_err(|_| Error::Local)?;
    let mut entries = Vec::new();
    let mut truncated = false;
    let mut bytes = 0usize;
    for (visited, entry) in Dir::new(fd).map_err(|_| Error::Local)?.enumerate() {
        let entry = entry.map_err(|_| Error::Local)?;
        if visited >= MAX_ENTRIES + 2 {
            truncated = true;
            break;
        }
        let name = entry
            .file_name()
            .to_str()
            .map_err(|_| Error::Invalid("directory contains a non-UTF-8 name"))?;
        if name == "." || name == ".." {
            continue;
        }
        if entries.len() == MAX_ENTRIES {
            truncated = true;
            break;
        }
        // Quote names to keep control characters and embedded newlines from
        // becoming misleading extra rows. Only dirent metadata is inspected.
        let suffix = match entry.file_type() {
            FileType::Directory => "/",
            FileType::RegularFile => "",
            FileType::Symlink => " (symlink; not followed)",
            _ => " (other or unknown type; not opened)",
        };
        let line = format!("{name:?}{suffix}");
        bytes = bytes.checked_add(line.len() + 1).ok_or(Error::Limit)?;
        if bytes > MAX_LIST_BYTES {
            return Err(Error::Limit);
        }
        entries.push(line);
    }
    entries.sort_unstable();
    if truncated {
        entries.push("… (listing truncated at 200 entries)".into());
    }
    if entries.is_empty() {
        return Ok("(empty directory)".into());
    }
    Ok(entries.join("\n"))
}
#[cfg(not(target_os = "linux"))]
fn list_pinned_directory(_: &Path) -> Result<String> {
    // No portable path-reopen fallback that could follow a replacement symlink.
    Err(Error::Unsupported)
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
    #[cfg(target_os = "linux")]
    #[test]
    fn one_level_directory_approval_scope_and_bounds() {
        use std::os::unix::fs::symlink;
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("root");
        let outside = d.path().join("outside");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("hidden-secret"), "never open").unwrap();
        fs::create_dir(root.join("child")).unwrap();
        fs::write(root.join("child/grandchild"), "never read").unwrap();
        fs::write(root.join("z.txt"), "never read").unwrap();
        fs::write(root.join("a\nline.txt"), "never read").unwrap();
        symlink(&outside, root.join("escape")).unwrap();
        symlink(root.join("child"), root.join("internal-link")).unwrap();
        let scope = Scope::new(std::slice::from_ref(&root)).unwrap();
        assert!(scope.list_directory_approved(&root, false).is_err());
        assert!(scope.list_directory_approved(&outside, true).is_err());
        assert!(
            scope
                .list_directory_approved(&root.join("../outside"), true)
                .is_err()
        );
        assert!(
            scope
                .list_directory_approved(&root.join("escape"), true)
                .is_err()
        );
        assert!(
            scope
                .list_directory_approved(&root.join("internal-link"), true)
                .is_err()
        );
        assert!(
            scope
                .list_directory_approved(&root.join("z.txt"), true)
                .is_err()
        );
        let listed = scope.list_directory_approved(&root, true).unwrap();
        assert_eq!(
            listed,
            "\"a\\nline.txt\"\n\"child\"/\n\"escape\" (symlink; not followed)\n\"internal-link\" (symlink; not followed)\n\"z.txt\""
        );
        assert_eq!(
            scope
                .list_directory_approved(&root.join("child"), true)
                .unwrap(),
            "\"grandchild\""
        );
        assert!(
            scope
                .list_directory_approved(&root, true)
                .unwrap()
                .lines()
                .count()
                == 5
        );
        let empty = root.join("empty");
        fs::create_dir(&empty).unwrap();
        assert_eq!(
            scope.list_directory_approved(&empty, true).unwrap(),
            "(empty directory)"
        );
        let wide = root.join("wide");
        fs::create_dir(&wide).unwrap();
        for i in 0..201 {
            fs::write(wide.join(format!("entry-{i:03}")), []).unwrap();
        }
        let listing = scope.list_directory_approved(&wide, true).unwrap();
        assert_eq!(listing.lines().count(), 201);
        assert!(listing.ends_with("… (listing truncated at 200 entries)"));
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

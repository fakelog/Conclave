//! Safe text-only Markdown export. No remote fetch or evaluation.
use crate::{Error, Message, Result, Role};
use std::{collections::BTreeMap, fs::OpenOptions, io::Write, path::Path};
/// Caller-approved new local output, pinned before private observation.
pub struct PinnedOutput {
    path: std::path::PathBuf,
    parent: crate::export_html::OutputParent,
}
impl PinnedOutput {
    /// Relative user paths remain supported for downloads; capture the
    /// current working directory now, never after the remote operation.
    pub fn prepare(path: &Path) -> Result<Self> {
        use std::path::Component;
        if path.as_os_str().is_empty() || path.file_name().is_none() {
            return Err(Error::Invalid("new output filename"));
        }
        let path = if path.is_absolute() {
            path.to_owned()
        } else {
            std::env::current_dir()
                .map_err(|_| Error::Local)?
                .join(path)
        };
        let raw = path.to_str().ok_or(Error::Invalid("UTF-8 output path"))?;
        if raw.len() > 4096
            || raw.chars().any(char::is_control)
            || path.components().any(|c| {
                matches!(
                    c,
                    Component::ParentDir | Component::CurDir | Component::Prefix(_)
                )
            })
        {
            return Err(Error::Invalid("output path"));
        }
        let parent = crate::export_html::output_parent(&path)?;
        crate::export_html::ensure_absent(&parent, &path)?;
        Ok(Self { path, parent })
    }
    pub fn markdown(path: &Path) -> Result<Self> {
        if !path.is_absolute() || path.extension().and_then(|s| s.to_str()) != Some("md") {
            return Err(Error::Invalid("new absolute Markdown output path"));
        }
        Self::prepare(path)
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    /// Reject directory replacement/symlinks before any write. Use the
    /// original pinned descriptor, not the fresh pathname lookup.
    pub(crate) fn write(&self, bytes: &[u8], max: usize) -> Result<()> {
        let current = crate::export_html::output_parent(&self.path)?;
        if current.identity() != self.parent.identity() {
            return Err(Error::Conflict);
        }
        crate::export_html::write_exclusive_bytes(&self.parent, &self.path, bytes, max)
    }
}
pub fn markdown(
    title: &str,
    messages: &[Message],
    names: &BTreeMap<crate::Id, String>,
) -> Result<String> {
    let title = title.replace(['\r', '\n'], " ");
    let mut out = format!("# {title}\n\n");
    for m in messages {
        let sender = match m.role {
            Role::User => "You".to_owned(),
            Role::System => "System".to_owned(),
            Role::Assistant => m
                .member
                .and_then(|id| names.get(&id).cloned())
                .unwrap_or_else(|| "Agent".into()),
        };
        let sender = sender.replace(['\r', '\n'], " ");
        out.push_str(&format!(
            "## {sender} · {:?}{}\n\n{}\n\n",
            m.delivery,
            if m.final_deliverable { " · FINAL" } else { "" },
            m.text
        ));
        if out.len() > 20 * 1024 * 1024 {
            return Err(Error::Limit);
        }
    }
    Ok(out)
}
pub fn write_new(path: &Path, content: &str) -> Result<()> {
    if path.extension().and_then(|s| s.to_str()) != Some("md") || content.len() > 20 * 1024 * 1024 {
        return Err(Error::Invalid("Markdown export"));
    }
    let mut o = OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(path).map_err(|_| Error::Local)?;
    f.write_all(content.as_bytes())
        .and_then(|_| f.sync_all())
        .map_err(|_| Error::Local)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::Delivery;
    #[test]
    fn export_is_readable_never_overwrites() {
        let m = Message::new(
            Role::Assistant,
            "[FINAL] done".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        let s = markdown("Room", &[m], &BTreeMap::new()).unwrap();
        assert!(s.contains("FINAL") && s.contains("done"));
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("result.md");
        write_new(&p, &s).unwrap();
        assert!(write_new(&p, "replacement").is_err());
        assert_eq!(std::fs::read_to_string(p).unwrap(), s);
    }
}

//! Safe text-only Markdown export. No remote fetch or evaluation.
use crate::{Error, Message, Result, Role};
use std::{collections::BTreeMap, fs::OpenOptions, io::Write, path::Path};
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

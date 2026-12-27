//! Explicit local metadata-only export, adapted from BotArk MIT
//! GeneralSettingsSection.handleExportSanitizedConfig. This is not backup or
//! import: only the reviewed display roster and group membership are written.
use crate::{
    Error, Id, Provider, Result, RoomMode, Snapshot,
    export_html::{OutputParent, ensure_absent, output_parent, write_exclusive_bytes},
};
use serde::Serialize;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

pub const MAX_METADATA_BYTES: usize = 1024 * 1024;
#[derive(Serialize)]
struct AccountMetadata<'a> {
    id: Id,
    name: &'a str,
    provider: Provider,
    pinned: bool,
}
#[derive(Serialize)]
struct GroupMetadata<'a> {
    id: Id,
    name: &'a str,
    members: &'a [Id],
    mode: RoomMode,
}
#[derive(Serialize)]
struct Metadata<'a> {
    schema: &'static str,
    version: &'static str,
    sanitized: bool,
    exported_at_ms: u64,
    accounts: Vec<AccountMetadata<'a>>,
    groups: Vec<GroupMetadata<'a>>,
}
#[derive(Clone, PartialEq, Eq)]
pub struct MetadataSummary {
    pub account_count: usize,
    pub group_count: usize,
    pub bytes: usize,
    pub destination: PathBuf,
    pub exported_at_ms: u64,
    pub approval_sha256: String,
}
pub struct MetadataReview {
    summary: MetadataSummary,
    json: String,
}
impl MetadataReview {
    pub fn prepare(state: &Snapshot, destination: &Path) -> Result<Self> {
        Self::prepare_at(state, destination, crate::now_ms())
    }
    pub fn prepare_at(state: &Snapshot, destination: &Path, exported_at_ms: u64) -> Result<Self> {
        validate_destination(destination)?;
        let parent = output_parent(destination)?;
        Self::prepare_pinned(state, destination, exported_at_ms, &parent)
    }
    fn prepare_pinned(
        state: &Snapshot,
        destination: &Path,
        exported_at_ms: u64,
        parent: &OutputParent,
    ) -> Result<Self> {
        ensure_absent(parent, destination)?;
        if state.accounts.len() > 512 || state.rooms.len() > 512 || exported_at_ms == 0 {
            return Err(Error::Limit);
        }
        let mut ids = BTreeSet::new();
        let mut accounts = Vec::with_capacity(state.accounts.len());
        for a in &state.accounts {
            if !valid_name(&a.name) || !ids.insert(a.id) {
                return Err(Error::Conflict);
            }
            state.room_owner(a.id)?;
            accounts.push(AccountMetadata {
                id: a.id,
                name: &a.name,
                provider: a.provider,
                pinned: state.is_account_pinned(a.id),
            });
        }
        let mut group_ids = BTreeSet::new();
        let mut member_ids = BTreeSet::new();
        let mut groups = Vec::with_capacity(state.rooms.len());
        for room in &state.rooms {
            if !valid_name(&room.name)
                || !group_ids.insert(room.id)
                // Releasing the final member archives the group without
                // deleting its history. An empty current roster is valid;
                // never infer former members from history/provenance.
                || (room.members.is_empty()
                    && (room.active.is_some()
                        || !room.queue.is_empty()
                        || !room.visits.is_empty()
                        || !room.member_epochs.is_empty()
                        || !room.member_deliveries.is_empty()))
                || room.members.len() > 512
            {
                return Err(Error::Conflict);
            }
            for id in &room.members {
                if !ids.contains(id) || !member_ids.insert(*id) {
                    return Err(Error::Conflict);
                }
                state.require_group_owner(room.id, *id)?;
            }
            groups.push(GroupMetadata {
                id: room.id,
                name: &room.name,
                members: &room.members,
                mode: room.mode,
            });
        }
        accounts.sort_by_key(|a| a.id);
        groups.sort_by_key(|g| g.id);
        let doc = Metadata {
            schema: "conclave.workspace-metadata.v1",
            version: env!("CARGO_PKG_VERSION"),
            sanitized: true,
            exported_at_ms,
            accounts,
            groups,
        };
        // Counts and name lengths checked before serialization. No other
        // workspace fields are traversed or serialized into this payload.
        let mut json = serde_json::to_string_pretty(&doc).map_err(|_| Error::Local)?;
        json.push('\n');
        if json.len() > MAX_METADATA_BYTES {
            return Err(Error::Limit);
        }
        let approval_sha256 = hash_parts(&[
            b"conclave.workspace-metadata.review.v1",
            destination
                .to_str()
                .ok_or(Error::Invalid("UTF-8 export path"))?
                .as_bytes(),
            &parent.identity(),
            json.as_bytes(),
        ]);
        Ok(Self {
            summary: MetadataSummary {
                account_count: doc.accounts.len(),
                group_count: doc.groups.len(),
                bytes: json.len(),
                destination: destination.to_owned(),
                exported_at_ms,
                approval_sha256,
            },
            json,
        })
    }
    pub fn summary(&self) -> &MetadataSummary {
        &self.summary
    }
    pub fn json(&self) -> &str {
        &self.json
    }
    pub fn save(&self, state: &Snapshot, approved_sha256: &str) -> Result<()> {
        if approved_sha256 != self.summary.approval_sha256 {
            return Err(Error::Conflict);
        }
        let parent = output_parent(&self.summary.destination)?;
        let current = Self::prepare_pinned(
            state,
            &self.summary.destination,
            self.summary.exported_at_ms,
            &parent,
        )?;
        if current.summary != self.summary || current.json != self.json {
            return Err(Error::Conflict);
        }
        write_exclusive_bytes(
            &parent,
            &self.summary.destination,
            self.json.as_bytes(),
            MAX_METADATA_BYTES,
        )
    }
}
fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 100 && !name.chars().any(char::is_control)
}
fn validate_destination(path: &Path) -> Result<()> {
    use std::path::Component;
    let raw = path.to_str().ok_or(Error::Invalid("UTF-8 export path"))?;
    if !path.is_absolute()
        || path.extension().and_then(|e| e.to_str()) != Some("json")
        || raw.len() > 4096
        || raw.chars().any(char::is_control)
        || raw.split('/').any(|p| matches!(p, "." | ".."))
        || path.components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::CurDir | Component::Prefix(_)
            )
        })
    {
        return Err(Error::Invalid("new absolute JSON output path"));
    }
    Ok(())
}
fn hash_parts(parts: &[&[u8]]) -> String {
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    for part in parts {
        hash.update(&(part.len() as u64).to_be_bytes());
        hash.update(part);
    }
    hash.finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crate::{Account, Delivery, Message, Role};
    use serde_json::Value;
    fn fixture() -> (Snapshot, Id, Id) {
        let mut s = Snapshot::default();
        let mut a = Account::new("Alpha", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some("PRIVATE-PROFILE".into());
        a.remote_room = Some("PRIVATE-ROOM".into());
        a.dot_account_id = Some("PRIVATE-WORKSPACE".into());
        let id = a.id;
        s.add_account(a).unwrap();
        let mut b = Account::new(
            "Beta",
            Provider::OpenAiCompatible,
            "https://private.invalid",
            "PRIVATE-MODEL",
        )
        .unwrap();
        b.system_instruction = Some("PRIVATE-INSTRUCTION".into());
        let direct = b.id;
        s.add_account(b).unwrap();
        s.set_account_pinned(direct, true).unwrap();
        s.create_owned_room("Review group", vec![id], RoomMode::Manual)
            .unwrap();
        s.append(
            id,
            Message::new(
                Role::Assistant,
                "PRIVATE-CHAT".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
        (s, id, direct)
    }
    #[test]
    fn final_member_exit_exports_empty_archived_roster_not_former_members_or_history() {
        let (mut state, former, direct) = fixture();
        let group = state.rooms[0].id;
        let epoch = state.rooms[0].member_epoch(former).unwrap();
        state.rooms[0].messages.push(
            Message::new(
                Role::Assistant,
                "PRIVATE-ARCHIVED-GROUP-TEXT".into(),
                Some(former),
                Delivery::Accepted,
            )
            .unwrap(),
        );
        state.remove_owned_member(group, former).unwrap();
        assert!(state.require_direct_owner(former).is_ok());
        assert!(state.require_direct_owner(direct).is_ok());
        assert!(state.rooms[0].members.is_empty());
        assert_eq!(state.rooms[0].messages.len(), 1);
        state.validate().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("archived-roster.json");
        let review = MetadataReview::prepare_at(&state, &path, 123).unwrap();
        let json: Value = serde_json::from_str(review.json()).unwrap();
        assert_eq!(json["accounts"].as_array().unwrap().len(), 2);
        assert_eq!(
            json["groups"],
            serde_json::json!([{
                "id":group, "name":"Review group", "members":[], "mode":"manual"
            }])
        );
        assert!(!review.json().contains("PRIVATE-ARCHIVED-GROUP-TEXT"));
        assert!(!review.json().contains("PRIVATE-CHAT"));
        assert!(!review.json().contains("PRIVATE-PROFILE"));
        review
            .save(&state, &review.summary().approval_sha256)
            .unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), review.json());
        assert_eq!(state.rooms[0].messages[0].member, Some(former));
        // Empty is not a loophole to export a malformed active membership.
        let mut malformed = state;
        malformed.rooms[0].member_epochs.insert(former, epoch);
        assert!(
            MetadataReview::prepare_at(&malformed, &dir.path().join("malformed.json"), 123)
                .is_err()
        );
    }
    #[test]
    fn allowlist_exact_review_and_private_exclusive_file() {
        use std::os::unix::fs::PermissionsExt;
        let (s, id, direct) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("roster.json");
        let review = MetadataReview::prepare_at(&s, &path, 123).unwrap();
        assert!(!path.exists());
        let json: Value = serde_json::from_str(review.json()).unwrap();
        assert_eq!(json["schema"], "conclave.workspace-metadata.v1");
        assert_eq!(json["sanitized"], true);
        assert_eq!(json["accounts"].as_array().unwrap().len(), 2);
        let fields = |v: &Value| {
            v.as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect::<BTreeSet<_>>()
        };
        for a in json["accounts"].as_array().unwrap() {
            assert_eq!(
                fields(a),
                ["id", "name", "provider", "pinned"]
                    .map(str::to_owned)
                    .into_iter()
                    .collect()
            );
        }
        let group = &json["groups"][0];
        assert_eq!(
            fields(group),
            ["id", "name", "members", "mode"]
                .map(str::to_owned)
                .into_iter()
                .collect()
        );
        assert_eq!(group["members"][0], id.to_string());
        assert!(
            json["accounts"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| a["id"] == direct.to_string() && a["pinned"] == true)
        );
        for private in [
            "PRIVATE-",
            "private.invalid",
            "system_instruction",
            "remote_room",
            "conversations",
            "proxy",
            "messages",
        ] {
            assert!(!review.json().contains(private));
        }
        assert!(review.save(&s, "wrong").is_err());
        assert!(!path.exists());
        review.save(&s, &review.summary().approval_sha256).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), review.json());
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(review.save(&s, &review.summary().approval_sha256).is_err());
    }
    #[test]
    fn review_expires_on_roster_or_parent_change_but_ignores_unexported_chat() {
        let (mut s, id, _) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let parent = dir.path().join("parent");
        std::fs::create_dir(&parent).unwrap();
        let path = parent.join("roster.json");
        let review = MetadataReview::prepare_at(&s, &path, 123).unwrap();
        s.accounts.iter_mut().find(|a| a.id == id).unwrap().name = "Renamed".into();
        assert!(review.save(&s, &review.summary().approval_sha256).is_err());
        assert!(!path.exists());
        let review = MetadataReview::prepare_at(&s, &path, 123).unwrap();
        std::fs::rename(&parent, dir.path().join("old-parent")).unwrap();
        std::fs::create_dir(&parent).unwrap();
        assert!(review.save(&s, &review.summary().approval_sha256).is_err());
        assert!(!path.exists());
        let review = MetadataReview::prepare_at(&s, &path, 123).unwrap();
        s.append(
            id,
            Message::new(
                Role::Assistant,
                "new private chat".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
        review.save(&s, &review.summary().approval_sha256).unwrap();
        assert!(
            !std::fs::read_to_string(&path)
                .unwrap()
                .contains("new private chat")
        );
    }
    #[test]
    fn invalid_path_symlink_and_ownership_conflict_fail_closed() {
        use std::os::unix::fs::symlink;
        let (mut s, id, _) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real");
        std::fs::create_dir(&real).unwrap();
        let link = dir.path().join("link");
        symlink(&real, &link).unwrap();
        for path in [
            PathBuf::from("relative.json"),
            dir.path().join("wrong.txt"),
            dir.path().join("./bad.json"),
            link.join("target.json"),
        ] {
            assert!(MetadataReview::prepare(&s, &path).is_err(), "{path:?}");
        }
        let victim = dir.path().join("victim");
        std::fs::write(&victim, "keep").unwrap();
        let target = dir.path().join("target.json");
        symlink(&victim, &target).unwrap();
        assert!(MetadataReview::prepare(&s, &target).is_err());
        assert_eq!(std::fs::read_to_string(victim).unwrap(), "keep");
        s.rooms
            .push(crate::Room::new("Conflict", vec![id], RoomMode::Manual).unwrap());
        assert!(MetadataReview::prepare(&s, &real.join("conflict.json")).is_err());
    }
}

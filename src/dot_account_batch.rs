//! Explicit local batch creation of new Dot accounts from manually pasted
//! raw access-token lines or a JSON array of raw strings / minimal records.
//! Adapted from BotArk's PlatformAccountsSection.tsx batch import, without
//! refresh, remote login, identity inference, partial commits or credential
//! persistence.
use crate::{
    Account, Credentials, Error, Id, Provider, Result, Snapshot, Store,
    dot_account_create::{NewDotAccountReview, NewDotCredentialKind},
};
use serde::{Deserialize, Deserializer, de};
use serde_json::value::RawValue;
use std::{collections::BTreeSet, fmt};
use zeroize::Zeroizing;

pub const MAX_DOT_BATCH_ENTRIES: usize = 16;
pub const MAX_DOT_BATCH_BYTES: usize = 256 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum BatchPrepareError {
    #[error(
        "Paste 2–16 raw access-token lines or a JSON array of 2–16 access-token strings or minimal records."
    )]
    Format,
    #[error("Batch input exceeds 256 KiB.")]
    Limit,
    #[error("Invalid explicitly selected workspace.")]
    Workspace,
    #[error("Entry {entry}: invalid explicitly selected workspace.")]
    EntryWorkspace { entry: usize },
    #[error("Selected {selected} entry workspaces, but the pasted batch has {actual} entries.")]
    EntryCount { selected: usize, actual: usize },
    #[error("Not enough local account capacity for this batch.")]
    Capacity,
    #[error("Entry {entry}: invalid or unsupported credential syntax, or conflicting workspace.")]
    Credential { entry: usize },
    #[error("Entry {entry}: duplicate session credential; no accounts created.")]
    Duplicate { entry: usize },
    #[error("Local account changed; review the batch again.")]
    Conflict,
}

/// The caller selects routes before supplying credentials. Never inspect the
/// credential blob to discover a workspace, even for minimal JSON records.
#[derive(Clone, Copy)]
enum WorkspaceSelection<'a> {
    Shared(&'a str),
    PerEntry(&'a [String]),
}
impl<'a> WorkspaceSelection<'a> {
    fn validate_count(self, count: usize) -> std::result::Result<(), BatchPrepareError> {
        if let Self::PerEntry(rows) = self
            && rows.len() != count
        {
            return Err(BatchPrepareError::EntryCount {
                selected: rows.len(),
                actual: count,
            });
        }
        Ok(())
    }
    fn fresh_account(
        self,
        index: usize,
        names: &mut BTreeSet<String>,
        next_name: &mut usize,
    ) -> std::result::Result<Account, BatchPrepareError> {
        match self {
            Self::Shared(workspace) => fresh_account(names, next_name, workspace),
            Self::PerEntry(rows) => {
                let workspace = rows.get(index).ok_or(BatchPrepareError::Conflict)?;
                fresh_account(names, next_name, workspace).map_err(|error| match error {
                    BatchPrepareError::Workspace => {
                        BatchPrepareError::EntryWorkspace { entry: index + 1 }
                    }
                    other => other,
                })
            }
        }
    }
}

struct ArrayRecords<'a>(Vec<&'a RawValue>);
impl<'de> Deserialize<'de> for ArrayRecords<'de> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct Visitor;
        impl<'de> de::Visitor<'de> for Visitor {
            type Value = ArrayRecords<'de>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("bounded array of credential records")
            }
            fn visit_seq<A: de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> std::result::Result<Self::Value, A::Error> {
                let mut rows = Vec::with_capacity(MAX_DOT_BATCH_ENTRIES);
                while let Some(row) = seq.next_element::<&RawValue>()? {
                    if rows.len() == MAX_DOT_BATCH_ENTRIES {
                        return Err(de::Error::custom("batch entry limit"));
                    }
                    rows.push(row);
                }
                Ok(ArrayRecords(rows))
            }
        }
        deserializer.deserialize_seq(Visitor)
    }
}

/// Non-secret reviewed local account metadata and credential syntax kind.
pub struct BatchAccount {
    account: Account,
    kind: NewDotCredentialKind,
}
impl BatchAccount {
    pub fn account(&self) -> &Account {
        &self.account
    }
    pub fn kind(&self) -> NewDotCredentialKind {
        self.kind
    }
}

/// One-use review. Staged secrets live only in a private zeroizing scratch
/// map; it is never serialized or included in a Debug implementation.
pub struct NewDotBatchReview {
    review_id: Id,
    accounts: Vec<BatchAccount>,
    staged: Credentials,
}
impl NewDotBatchReview {
    pub fn id(&self) -> Id {
        self.review_id
    }
    pub fn accounts(&self) -> &[BatchAccount] {
        &self.accounts
    }

    /// The caller owns the pasted buffer and is responsible for clearing it.
    /// Workspace is explicitly selected for every row; JSON workspace fields
    /// must match exactly, and JWT claims never choose a route.
    pub fn prepare(
        raw: &[u8],
        workspace: &str,
        state: &Snapshot,
        credentials: &Credentials,
    ) -> std::result::Result<Self, BatchPrepareError> {
        Self::prepare_selected(
            raw,
            WorkspaceSelection::Shared(workspace),
            state,
            credentials,
        )
    }

    /// Exact ordered workspaces selected by the user before reading the
    /// batch. Empty means explicitly unset/default. Count must match the
    /// raw nonblank/noncomment lines or the JSON array length exactly.
    pub fn prepare_with_workspaces(
        raw: &[u8],
        workspaces: &[String],
        state: &Snapshot,
        credentials: &Credentials,
    ) -> std::result::Result<Self, BatchPrepareError> {
        validate_count(workspaces.len(), state)?;
        Self::prepare_selected(
            raw,
            WorkspaceSelection::PerEntry(workspaces),
            state,
            credentials,
        )
    }

    fn prepare_selected(
        raw: &[u8],
        selection: WorkspaceSelection<'_>,
        state: &Snapshot,
        credentials: &Credentials,
    ) -> std::result::Result<Self, BatchPrepareError> {
        if raw.len() > MAX_DOT_BATCH_BYTES {
            return Err(BatchPrepareError::Limit);
        }
        let input = std::str::from_utf8(raw)
            .map_err(|_| BatchPrepareError::Format)?
            .trim_matches(|c: char| c.is_ascii_whitespace());
        let mut names: BTreeSet<_> = state
            .accounts
            .iter()
            .map(|a| a.name.to_lowercase())
            .collect();
        let mut next_name = 1usize;
        let mut result = Self {
            review_id: Id::new_v4(),
            accounts: Vec::with_capacity(MAX_DOT_BATCH_ENTRIES),
            staged: Credentials::default(),
        };

        // Only two explicit formats. Never reinterpret malformed JSON as
        // raw tokens, or an object's strings as nested credential records.
        if input.starts_with('[') {
            let records: ArrayRecords<'_> =
                serde_json::from_str(input).map_err(|_| BatchPrepareError::Format)?;
            selection.validate_count(records.0.len())?;
            validate_count(records.0.len(), state)?;
            for (ix, row) in records.0.into_iter().enumerate() {
                let row = row.get();
                let account = selection.fresh_account(ix, &mut names, &mut next_name)?;
                let prepared = if row.starts_with('"') {
                    // Zeroize decoded string immediately; serde parser internals
                    // and caller-owned buffers are not guaranteed erased.
                    let token = Zeroizing::new(
                        serde_json::from_str::<String>(row)
                            .map_err(|_| BatchPrepareError::Credential { entry: ix + 1 })?,
                    );
                    if token
                        .trim_start_matches(|c: char| c.is_ascii_whitespace())
                        .starts_with('{')
                    {
                        return Err(BatchPrepareError::Credential { entry: ix + 1 });
                    }
                    NewDotAccountReview::prepare(&account, token.as_bytes())
                } else if row.starts_with('{') {
                    NewDotAccountReview::prepare(&account, row.as_bytes())
                } else {
                    return Err(BatchPrepareError::Credential { entry: ix + 1 });
                }
                .map_err(|_| BatchPrepareError::Credential { entry: ix + 1 })?;
                result.stage(prepared, credentials, ix + 1)?;
            }
        } else {
            let lines: Vec<_> = input
                .lines()
                .map(|line| line.trim_matches(|c: char| c.is_ascii_whitespace()))
                .filter(|line| !line.is_empty() && !line.starts_with('#'))
                .take(MAX_DOT_BATCH_ENTRIES + 1)
                .collect();
            // The bounded collection is only a sentinel when there are
            // more than 16 rows; do not report its truncated length as an
            // exact pasted count.
            if lines.len() > MAX_DOT_BATCH_ENTRIES {
                return Err(BatchPrepareError::Format);
            }
            selection.validate_count(lines.len())?;
            validate_count(lines.len(), state)?;
            for (ix, line) in lines.into_iter().enumerate() {
                if line.starts_with('{') {
                    return Err(BatchPrepareError::Credential { entry: ix + 1 });
                }
                let account = selection.fresh_account(ix, &mut names, &mut next_name)?;
                let prepared = NewDotAccountReview::prepare(&account, line.as_bytes())
                    .map_err(|_| BatchPrepareError::Credential { entry: ix + 1 })?;
                result.stage(prepared, credentials, ix + 1)?;
            }
        }
        Ok(result)
    }

    fn stage(
        &mut self,
        prepared: NewDotAccountReview,
        installed: &Credentials,
        entry: usize,
    ) -> std::result::Result<(), BatchPrepareError> {
        let account = prepared.account().clone();
        let kind = prepared.kind();
        if installed.contains(account.id) {
            return Err(BatchPrepareError::Conflict);
        }
        prepared
            .stage(&mut self.staged)
            .map_err(|_| BatchPrepareError::Conflict)?;
        let Some(token) = self.staged.0.get(&account.id) else {
            return Err(BatchPrepareError::Conflict);
        };
        if installed.0.values().any(|other| other == token)
            || self
                .staged
                .0
                .iter()
                .any(|(id, other)| *id != account.id && other == token)
        {
            return Err(BatchPrepareError::Duplicate { entry });
        }
        self.accounts.push(BatchAccount { account, kind });
        Ok(())
    }

    /// Revalidate duplicate credentials, exact fresh IDs, neutral names and
    /// capacity against current local state. Publish all metadata in a single
    /// locked store save, then merge the private staged session credentials.
    /// A Store failure never installs keys. A crash/late fsync failure may
    /// leave metadata present without keys, like single account creation.
    pub fn commit(
        self,
        store: &Store,
        state: &mut Snapshot,
        credentials: &mut Credentials,
        approved: bool,
    ) -> Result<Vec<Id>> {
        if !approved {
            return Err(Error::Conflict);
        }
        validate_count(self.accounts.len(), state).map_err(|_| Error::Conflict)?;
        let mut next = state.clone();
        let mut ids = Vec::with_capacity(self.accounts.len());
        for row in self.accounts {
            let account = row.account;
            let id = account.id;
            let token = self.staged.0.get(&id).ok_or(Error::Conflict)?;
            if credentials.contains(id)
                || credentials.0.values().any(|other| other == token)
                || next
                    .accounts
                    .iter()
                    .any(|a| a.name.eq_ignore_ascii_case(&account.name))
            {
                return Err(Error::Conflict);
            }
            next.add_account(account)?;
            ids.push(id);
        }
        store.save(&next)?;
        *state = next;
        credentials.merge(self.staged);
        Ok(ids)
    }
}

fn validate_count(count: usize, state: &Snapshot) -> std::result::Result<(), BatchPrepareError> {
    if !(2..=MAX_DOT_BATCH_ENTRIES).contains(&count) {
        return Err(BatchPrepareError::Format);
    }
    if state.accounts.len().saturating_add(count) > 512 {
        return Err(BatchPrepareError::Capacity);
    }
    Ok(())
}

fn fresh_account(
    names: &mut BTreeSet<String>,
    next: &mut usize,
    workspace: &str,
) -> std::result::Result<Account, BatchPrepareError> {
    loop {
        let name = format!("Dot {next}");
        *next += 1;
        if names.insert(name.to_lowercase()) {
            let mut account = Account::new(&name, Provider::Dot, Provider::Dot.default_url(), "")
                .map_err(|_| BatchPrepareError::Conflict)?;
            account
                .set_dot_account_id(workspace)
                .map_err(|_| BatchPrepareError::Workspace)?;
            return Ok(account);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn empty() -> (Snapshot, Credentials) {
        (Snapshot::default(), Credentials::default())
    }
    fn account(name: &str) -> Account {
        Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap()
    }
    #[test]
    fn strict_bounded_two_formats_and_workspace() {
        let (state, keys) = empty();
        let lines =
            NewDotBatchReview::prepare(b"# fixture\r\nalpha\r\n\r\n beta \r\n", "", &state, &keys)
                .unwrap();
        assert_eq!(lines.accounts().len(), 2);
        assert!(lines.accounts()[0].kind() == NewDotCredentialKind::AccessToken);
        let objects = NewDotBatchReview::prepare(
            br#"["alpha",{"access_token":"beta","account_id":"workspace"}]"#,
            "workspace",
            &state,
            &keys,
        )
        .unwrap();
        assert!(objects.accounts()[1].kind() == NewDotCredentialKind::MinimalJson);
        for row in objects.accounts() {
            assert_eq!(row.account().dot_account_id.as_deref(), Some("workspace"));
            assert!(row.account().remote_room.is_none());
            assert!(row.account().remote_profile.is_none());
            assert!(row.account().proxy.is_none());
        }
        for input in [
            b"alpha".as_slice(),
            b"alpha\nrt_fixture",
            b"[]",
            b"[\"alpha\"]",
            b"alpha\n{\"accessToken\":\"beta\"}",
            b"[\"alpha\",false]",
            b"[\"alpha\",{\"accessToken\":\"beta\",\"access_token\":\"gamma\"}]",
            b"[\"alpha\",{\"accessToken\":\"beta\",\"refreshToken\":\"secret\"}]",
            b"[\"alpha\",{\"accessToken\":\"beta\",\"chatgptAccountId\":\"different\"}]",
            b"[\"alpha\",{\"accessToken\":\"beta\",\"account\":{\"id\":\"workspace\"}}]",
            br#"["alpha"," {\"accessToken\":\"beta\"}"]"#,
            b"[\"alpha\",[\"beta\"]]",
            b"[\"alpha\",\"beta\"] junk",
            b"\xff\nalpha",
            b"alpha\nBearer beta",
        ] {
            assert!(NewDotBatchReview::prepare(input, "", &state, &keys).is_err());
        }
        assert!(
            NewDotBatchReview::prepare(&vec![b'x'; MAX_DOT_BATCH_BYTES + 1], "", &state, &keys,)
                .is_err()
        );
        assert!(
            NewDotBatchReview::prepare(
                (0..17)
                    .map(|n| format!("token{n}\n"))
                    .collect::<String>()
                    .as_bytes(),
                "",
                &state,
                &keys,
            )
            .is_err()
        );
        let json = serde_json::to_string(&(0..17).map(|n| format!("token{n}")).collect::<Vec<_>>())
            .unwrap();
        assert!(NewDotBatchReview::prepare(json.as_bytes(), "", &state, &keys).is_err());
        let oversized = format!("alpha\n{}", "x".repeat(16385));
        assert!(NewDotBatchReview::prepare(oversized.as_bytes(), "", &state, &keys).is_err());
        assert!(
            NewDotBatchReview::prepare(b"alpha\nbeta", "bad workspace", &state, &keys).is_err()
        );
        assert!(
            NewDotBatchReview::prepare(
                br#"["alpha",{"accessToken":"beta"}]"#,
                "workspace",
                &state,
                &keys,
            )
            .is_err()
        );
    }

    #[test]
    fn exact_mixed_workspaces_selected_before_paste() {
        use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
        let (mut state, mut keys) = empty();
        let routes = vec!["workspace-a".into(), "workspace-b".into(), String::new()];
        let input = br#"[
            {"access_token":"fixture-alpha","account_id":"workspace-a"},
            {"accessToken":"fixture-beta","chatgptAccountId":"workspace-b"},
            "fixture-gamma"
        ]"#;
        let check = |route: &[String]| {
            NewDotBatchReview::prepare_with_workspaces(input, route, &state, &keys)
        };
        assert!(NewDotBatchReview::prepare(input, "workspace-a", &state, &keys).is_err());
        let review = check(&routes).unwrap();
        let actual: Vec<_> = review
            .accounts()
            .iter()
            .map(|row| row.account().dot_account_id.as_deref())
            .collect();
        assert_eq!(actual, vec![Some("workspace-a"), Some("workspace-b"), None]);
        assert!(matches!(
            check(&routes[..2]),
            Err(BatchPrepareError::EntryCount {
                selected: 2,
                actual: 3
            })
        ));
        let reversed = vec![routes[1].clone(), routes[0].clone(), String::new()];
        assert!(matches!(
            check(&reversed),
            Err(BatchPrepareError::Credential { entry: 1 })
        ));
        let missing = vec![String::new(), routes[1].clone(), String::new()];
        assert!(matches!(
            check(&missing),
            Err(BatchPrepareError::Credential { entry: 1 })
        ));
        let invalid = vec![routes[0].clone(), "invalid workspace".into(), String::new()];
        assert!(matches!(
            check(&invalid),
            Err(BatchPrepareError::EntryWorkspace { entry: 2 })
        ));

        let raw = b"# note\nfixture-alpha\n\nfixture-beta\nfixture-gamma\n";
        let raw_review =
            NewDotBatchReview::prepare_with_workspaces(raw, &routes, &state, &keys).unwrap();
        let actual: Vec<_> = raw_review
            .accounts()
            .iter()
            .map(|row| row.account().dot_account_id.as_deref())
            .collect();
        assert_eq!(actual, vec![Some("workspace-a"), Some("workspace-b"), None]);
        assert!(matches!(
            NewDotBatchReview::prepare_with_workspaces(b"one", &routes, &state, &keys),
            Err(BatchPrepareError::EntryCount {
                selected: 3,
                actual: 1
            })
        ));
        assert!(NewDotBatchReview::prepare_with_workspaces(raw, &[], &state, &keys).is_err());
        assert!(
            NewDotBatchReview::prepare_with_workspaces(
                raw,
                &vec![String::new(); 17],
                &state,
                &keys
            )
            .is_err()
        );

        let jwt = format!(
            "{}.{}.fixture",
            URL_SAFE_NO_PAD.encode("{}"),
            URL_SAFE_NO_PAD
                .encode(r#"{"https://api.openai.com/auth":{"chatgpt_account_id":"workspace-a"}}"#)
        );
        let conflicting = format!("fixture-alpha\n{jwt}\nfixture-gamma");
        assert!(matches!(
            NewDotBatchReview::prepare_with_workspaces(
                conflicting.as_bytes(),
                &routes,
                &state,
                &keys
            ),
            Err(BatchPrepareError::Credential { entry: 2 })
        ));
        let default = format!("fixture-alpha\nfixture-beta\n{jwt}");
        let no_inference =
            NewDotBatchReview::prepare_with_workspaces(default.as_bytes(), &routes, &state, &keys)
                .unwrap();
        assert!(
            no_inference.accounts()[2]
                .account()
                .dot_account_id
                .is_none()
        );
        assert!(matches!(
            NewDotBatchReview::prepare_with_workspaces(
                b"same-token\nsame-token\nother-token",
                &routes,
                &state,
                &keys
            ),
            Err(BatchPrepareError::Duplicate { entry: 2 })
        ));

        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(&state).unwrap();
        let before = std::fs::read(store.path()).unwrap();
        assert!(check(&routes).is_ok());
        assert!(keys.is_empty());
        assert!(state.accounts.is_empty());
        assert_eq!(std::fs::read(store.path()).unwrap(), before);
        review.commit(&store, &mut state, &mut keys, true).unwrap();
        let actual: Vec<_> = state
            .accounts
            .iter()
            .map(|a| a.dot_account_id.as_deref())
            .collect();
        assert_eq!(actual, vec![Some("workspace-a"), Some("workspace-b"), None]);
        assert_eq!(keys.len(), 3);
        let disk = std::fs::read_to_string(store.path()).unwrap();
        assert!(
            !disk.contains("fixture-alpha")
                && !disk.contains("fixture-beta")
                && !disk.contains("fixture-gamma")
        );
    }

    #[test]
    fn duplicate_token_and_capacity_rejected_before_mutation() {
        let (mut state, mut keys) = empty();
        let existing = account("Dot 1");
        keys.set(existing.id, "existing-token".into()).unwrap();
        state.add_account(existing.clone()).unwrap();
        let generation = keys.generation(existing.id);
        for input in [
            br#"["duplicate",{"accessToken":"duplicate"}]"#.as_slice(),
            b"distinct\nexisting-token",
            br#"["distinct",{"access_token":"existing-token"}]"#,
        ] {
            assert!(matches!(
                NewDotBatchReview::prepare(input, "", &state, &keys),
                Err(BatchPrepareError::Duplicate { entry: 2 })
            ));
        }
        assert_eq!(keys.generation(existing.id), generation);
        assert_eq!(state.accounts.len(), 1);
        for n in 1..511 {
            state.add_account(account(&format!("fixture {n}"))).unwrap();
        }
        assert!(matches!(
            NewDotBatchReview::prepare(b"alpha\nbeta", "", &state, &keys),
            Err(BatchPrepareError::Capacity)
        ));
    }

    #[test]
    fn approved_single_save_and_late_conflict_no_partial() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let (mut state, mut keys) = empty();
        let existing = account("dot 1");
        let id = existing.id;
        keys.set(id, "existing-token".into()).unwrap();
        state.add_account(existing.clone()).unwrap();
        store.save(&state).unwrap();
        let baseline = std::fs::read(&path).unwrap();
        let generation = keys.generation(id);
        let raw = b"alpha-secret\nbeta-secret";
        let prepare =
            |s: &Snapshot, k: &Credentials| NewDotBatchReview::prepare(raw, "", s, k).unwrap();
        let review = prepare(&state, &keys);
        assert_eq!(review.accounts()[0].account().name, "Dot 2");
        assert!(review.commit(&store, &mut state, &mut keys, false).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        let review = prepare(&state, &keys);
        assert!(
            review
                .commit(&Store::new(path.clone()), &mut state, &mut keys, true)
                .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), baseline);

        let review = prepare(&state, &keys);
        keys.set(id, "beta-secret".into()).unwrap();
        assert!(review.commit(&store, &mut state, &mut keys, true).is_err());
        assert_eq!(state.accounts.len(), 1);
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        keys.set(id, "existing-token".into()).unwrap();
        assert_ne!(keys.generation(id), generation);
        let generation = keys.generation(id);

        let review = prepare(&state, &keys);
        let collision = review.accounts()[1].account().clone();
        state.add_account(collision.clone()).unwrap();
        assert!(review.commit(&store, &mut state, &mut keys, true).is_err());
        assert_eq!(state.accounts.len(), 2);
        assert_eq!(std::fs::read(&path).unwrap(), baseline);
        state.accounts.retain(|a| a.id != collision.id);

        let review = prepare(&state, &keys);
        let expected: Vec<_> = review
            .accounts()
            .iter()
            .map(|r| r.account().clone())
            .collect();
        let ids = review.commit(&store, &mut state, &mut keys, true).unwrap();
        assert_eq!(ids, expected.iter().map(|a| a.id).collect::<Vec<_>>());
        assert_eq!(state.accounts.len(), 3);
        assert_eq!(keys.get(ids[0]).unwrap().as_str(), "alpha-secret");
        assert_eq!(keys.get(ids[1]).unwrap().as_str(), "beta-secret");
        assert_eq!(keys.generation(id), generation);
        let disk = std::fs::read_to_string(path).unwrap();
        assert!(
            !disk.contains("alpha-secret")
                && !disk.contains("beta-secret")
                && !disk.contains("existing-token")
        );
        assert_eq!(store.load().unwrap().accounts, state.accounts);
    }
}

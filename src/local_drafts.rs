//! In-memory only, text-only drafts. No serialization, files, network or retry.
use crate::{Account, Credentials, Error, Id, Provider, Result, Snapshot};
use ring::digest::{Context, SHA256};
use zeroize::Zeroizing;

pub const MAX_DRAFTS: usize = 32;
pub const MAX_DRAFT_BYTES: usize = crate::model::MAX_TEXT;
pub const MAX_TOTAL_DRAFT_BYTES: usize = 1024 * 1024;

/// BotArk's ordinary text quote (not a native Reply relation). Normalize
/// whitespace and retain at most 140 Unicode scalars, without splitting UTF-8
/// or copying an arbitrarily long history body. Only the caller's exact
/// currently visible source/empty-draft authorization may insert this text.
pub fn quote_text_draft(text: &str) -> Option<String> {
    if text == crate::export::REMOTE_DELETED_NOTICE {
        return None;
    }
    let mut snippet = String::new();
    let mut count = 0usize;
    let mut gap = false;
    let mut truncated = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            gap |= count != 0;
            continue;
        }
        if gap && count < 140 {
            snippet.push(' ');
            count += 1;
        }
        gap = false;
        if count == 140 {
            truncated = true;
            break;
        }
        snippet.push(ch);
        count += 1;
    }
    if snippet.is_empty() {
        return None;
    }
    if truncated {
        snippet.push('…');
    }
    Some(format!("> {snippet}\n\n"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftTarget {
    Direct(Id),
    Group(Id),
}
#[derive(Clone, PartialEq, Eq)]
pub struct RoutePin {
    target: DraftTarget,
    label: String,
    hash: [u8; 32],
}
impl RoutePin {
    pub fn target(&self) -> DraftTarget {
        self.target
    }
    pub fn label(&self) -> &str {
        &self.label
    }
    pub fn capture(
        state: &Snapshot,
        credentials: &Credentials,
        target: DraftTarget,
    ) -> Result<Self> {
        let mut hash = Context::new(&SHA256);
        hash.update(b"conclave.session-text-draft.v1");
        fn part(hash: &mut Context, bytes: &[u8]) {
            hash.update(&(bytes.len() as u64).to_be_bytes());
            hash.update(bytes);
        }
        fn member(
            hash: &mut Context,
            state: &Snapshot,
            account: &Account,
            credentials: &Credentials,
        ) -> Result<()> {
            account.validate()?;
            if account.provider != Provider::Dot
                || !account
                    .remote_profile
                    .as_deref()
                    .is_some_and(crate::dot::valid_id)
                || !account
                    .remote_room
                    .as_deref()
                    .is_some_and(crate::dot::valid_id)
            {
                return Err(Error::Invalid("select exact Dot profile and room"));
            }
            let generation = credentials
                .generation(account.id)
                .ok_or(Error::MissingCredential)?;
            part(
                hash,
                &serde_json::to_vec(account).map_err(|_| Error::Local)?,
            );
            part(hash, generation.as_bytes());
            if let Some(revision) = state.account_lifecycle_revision(account.id)? {
                part(hash, revision.as_bytes());
            }
            Ok(())
        }
        let label = match target {
            DraftTarget::Direct(id) => {
                let account = state
                    .active_account(id, crate::active_route::RouteUse::Direct)?
                    .account();
                part(&mut hash, b"direct");
                member(&mut hash, state, account, credentials)?;
                account.name.clone()
            }
            DraftTarget::Group(id) => {
                let room = state
                    .rooms
                    .iter()
                    .find(|r| r.id == id)
                    .ok_or(Error::NotFound)?;
                if room.members.is_empty() {
                    return Err(Error::Conflict);
                }
                part(&mut hash, b"group");
                part(&mut hash, id.as_bytes());
                part(&mut hash, room.name.as_bytes());
                part(
                    &mut hash,
                    &serde_json::to_vec(&(room.mode, room.caps, &room.members))
                        .map_err(|_| Error::Local)?,
                );
                for id in &room.members {
                    let account = state
                        .active_account(*id, crate::active_route::RouteUse::Group(room.id))?
                        .account();
                    let epoch = room.member_epoch(*id)?;
                    part(&mut hash, epoch.id.as_bytes());
                    part(&mut hash, &epoch.joined_at_ms.to_be_bytes());
                    member(&mut hash, state, account, credentials)?;
                }
                room.name.clone()
            }
        };
        Ok(Self {
            target,
            label,
            hash: hash
                .finish()
                .as_ref()
                .try_into()
                .map_err(|_| Error::Local)?,
        })
    }
    pub fn matches(&self, state: &Snapshot, credentials: &Credentials) -> bool {
        Self::capture(state, credentials, self.target).is_ok_and(|fresh| fresh == *self)
    }
}
pub struct KeptDraft {
    id: Id,
    pin: RoutePin,
    text: Zeroizing<String>,
    quarantined: bool,
}
impl KeptDraft {
    pub fn id(&self) -> Id {
        self.id
    }
    pub fn pin(&self) -> &RoutePin {
        &self.pin
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn quarantined(&self) -> bool {
        self.quarantined
    }
}
#[derive(Default)]
pub struct DraftStore {
    entries: Vec<KeptDraft>,
}
impl DraftStore {
    pub fn entries(&self) -> &[KeptDraft] {
        &self.entries
    }
    /// Refuse instead of evicting older private text. One non-quarantined draft per exact route.
    pub fn keep(&mut self, pin: RoutePin, text: String) -> Result<Id> {
        let text = Zeroizing::new(text);
        if text.trim().is_empty() || text.contains('\0') {
            return Err(Error::Invalid("text draft"));
        }
        if text.len() > MAX_DRAFT_BYTES
            || self.entries.len() >= MAX_DRAFTS
            || self
                .entries
                .iter()
                .map(|d| d.text.len())
                .sum::<usize>()
                .saturating_add(text.len())
                > MAX_TOTAL_DRAFT_BYTES
        {
            return Err(Error::Limit);
        }
        if self.entries.iter().any(|d| !d.quarantined && d.pin == pin) {
            return Err(Error::Conflict);
        }
        let id = Id::new_v4();
        self.entries.push(KeptDraft {
            id,
            pin,
            text,
            quarantined: false,
        });
        Ok(id)
    }
    /// Called after every successful credential/target/membership transition,
    /// not just when the user returns to a chat. Quarantine is irreversible
    /// even if an account later regains an identical profile or credential.
    pub fn reconcile(&mut self, state: &Snapshot, credentials: &Credentials) {
        for d in &mut self.entries {
            if !d.quarantined && !d.pin.matches(state, credentials) {
                d.quarantined = true;
            }
        }
    }
    /// Explicitly reviewed local route edit: irreversibly quarantine every
    /// retained draft for that exact target, even a stale pin that happens
    /// to match the new route. No text is removed or reattached.
    pub fn quarantine_target(&mut self, target: DraftTarget) -> usize {
        let mut changed = 0;
        for draft in &mut self.entries {
            if !draft.quarantined && draft.pin.target() == target {
                draft.quarantined = true;
                changed += 1;
            }
        }
        changed
    }
    pub fn restore(
        &mut self,
        id: Id,
        current: &RoutePin,
        state: &Snapshot,
        credentials: &Credentials,
    ) -> Result<(RoutePin, Zeroizing<String>)> {
        self.reconcile(state, credentials);
        let i = self
            .entries
            .iter()
            .position(|d| d.id == id)
            .ok_or(Error::NotFound)?;
        if self.entries[i].quarantined
            || self.entries[i].pin != *current
            || !current.matches(state, credentials)
        {
            return Err(Error::Conflict);
        }
        let d = self.entries.remove(i);
        Ok((d.pin, d.text))
    }
    pub fn discard(&mut self, id: Id) -> Result<()> {
        let i = self
            .entries
            .iter()
            .position(|d| d.id == id)
            .ok_or(Error::NotFound)?;
        self.entries.remove(i);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn ordinary_quote_text_is_bounded_literal_unicode_draft() {
        assert_eq!(
            super::quote_text_draft("  one\t\n β　🧪  ").as_deref(),
            Some("> one β 🧪\n\n")
        );
        assert_eq!(
            super::quote_text_draft(" @other [FINAL] ").as_deref(),
            Some("> @other [FINAL]\n\n")
        );
        let exact = "🧪".repeat(140);
        assert_eq!(
            super::quote_text_draft(&format!("{exact}   ")).unwrap(),
            format!("> {exact}\n\n")
        );
        assert_eq!(
            super::quote_text_draft(&"🧪".repeat(10000)).unwrap(),
            format!("> {exact}…\n\n")
        );
        assert_eq!(
            super::quote_text_draft(&format!("{} x", "a".repeat(139))).unwrap(),
            format!("> {} …\n\n", "a".repeat(139))
        );
        assert!(super::quote_text_draft("  \n\t").is_none());
        assert!(super::quote_text_draft(crate::export::REMOTE_DELETED_NOTICE).is_none());
    }

    use super::*;
    fn fixture() -> (Snapshot, Credentials, Id, Id) {
        let mut state = Snapshot::default();
        let mut credentials = Credentials::default();
        let mut ids = vec![];
        for suffix in ["one", "two"] {
            let mut a =
                Account::new(suffix, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("profile-{suffix}"));
            a.remote_room = Some(format!("room-{suffix}"));
            credentials
                .set(a.id, format!("synthetic-{suffix}"))
                .unwrap();
            ids.push(a.id);
            state.add_account(a).unwrap();
        }
        (state, credentials, ids[0], ids[1])
    }
    #[test]
    fn explicit_quarantine_marks_matching_pin_only_for_reviewed_target() {
        let (state, credentials, a, b) = fixture();
        let pa = RoutePin::capture(&state, &credentials, DraftTarget::Direct(a)).unwrap();
        let pb = RoutePin::capture(&state, &credentials, DraftTarget::Direct(b)).unwrap();
        let mut drafts = DraftStore::default();
        let one = drafts.keep(pa.clone(), "retained A".into()).unwrap();
        let two = drafts.keep(pb.clone(), "retained B".into()).unwrap();
        assert_eq!(drafts.quarantine_target(DraftTarget::Direct(a)), 1);
        assert_eq!(drafts.quarantine_target(DraftTarget::Direct(a)), 0);
        assert!(pa.matches(&state, &credentials));
        assert!(drafts.restore(one, &pa, &state, &credentials).is_err());
        assert_eq!(drafts.entries()[0].text(), "retained A");
        assert_eq!(
            drafts
                .restore(two, &pb, &state, &credentials)
                .unwrap()
                .1
                .as_str(),
            "retained B"
        );
    }
    #[test]
    fn exact_restore_and_limits_never_evict() {
        let (state, credentials, a, b) = fixture();
        let pa = RoutePin::capture(&state, &credentials, DraftTarget::Direct(a)).unwrap();
        let pb = RoutePin::capture(&state, &credentials, DraftTarget::Direct(b)).unwrap();
        let mut store = DraftStore::default();
        let one = store.keep(pa.clone(), "private A".into()).unwrap();
        let two = store.keep(pb.clone(), "private B".into()).unwrap();
        assert!(store.restore(one, &pb, &state, &credentials).is_err());
        assert!(store.keep(pa.clone(), "overwrite".into()).is_err());
        assert_eq!(
            store
                .restore(one, &pa, &state, &credentials)
                .unwrap()
                .1
                .as_str(),
            "private A"
        );
        assert_eq!(
            store
                .restore(two, &pb, &state, &credentials)
                .unwrap()
                .1
                .as_str(),
            "private B"
        );
        assert!(
            store
                .keep(pa.clone(), "x".repeat(MAX_DRAFT_BYTES + 1))
                .is_err()
        );
        for _ in 0..4 {
            store.keep(pa.clone(), "x".repeat(MAX_DRAFT_BYTES)).unwrap();
            store.entries.last_mut().unwrap().quarantined = true;
        }
        assert!(store.keep(pa, "one extra byte".into()).is_err());
        assert_eq!(store.entries().len(), 4);
    }
    #[test]
    fn entry_count_and_return_to_old_route_do_not_revive() {
        let (mut state, credentials, a, _) = fixture();
        let pin = RoutePin::capture(&state, &credentials, DraftTarget::Direct(a)).unwrap();
        let mut store = DraftStore::default();
        let id = store.keep(pin.clone(), "original".into()).unwrap();
        state.account_mut(a).unwrap().remote_room = Some("other-room".into());
        store.reconcile(&state, &credentials);
        state.account_mut(a).unwrap().remote_room = Some("room-one".into());
        assert!(pin.matches(&state, &credentials));
        assert!(store.restore(id, &pin, &state, &credentials).is_err());
        for i in 1..MAX_DRAFTS {
            store.keep(pin.clone(), format!("draft {i}")).unwrap();
            store.entries.last_mut().unwrap().quarantined = true;
        }
        assert!(store.keep(pin.clone(), "too many".into()).is_err());
        assert_eq!(store.entries().len(), MAX_DRAFTS);
        assert_eq!(store.entries()[0].text(), "original");
        store.discard(id).unwrap();
        assert!(store.keep(pin, "slot explicitly freed".into()).is_ok());
    }
    #[test]
    fn join_leave_and_rekey_quarantine_permanently() {
        let (mut state, mut credentials, a, b) = fixture();
        let pa = RoutePin::capture(&state, &credentials, DraftTarget::Direct(a)).unwrap();
        let mut store = DraftStore::default();
        let direct = store.keep(pa.clone(), "old DM".into()).unwrap();
        let group = state
            .create_owned_room("group", vec![a, b], crate::RoomMode::Manual)
            .unwrap();
        store.reconcile(&state, &credentials);
        let pg = RoutePin::capture(&state, &credentials, DraftTarget::Group(group)).unwrap();
        let old_group = store.keep(pg.clone(), "@one private group".into()).unwrap();
        credentials.set(a, "synthetic rotated".into()).unwrap();
        store.reconcile(&state, &credentials);
        credentials.set(a, "synthetic-one".into()).unwrap();
        assert!(store.restore(old_group, &pg, &state, &credentials).is_err());
        state.remove_owned_member(group, a).unwrap();
        store.reconcile(&state, &credentials);
        assert!(!pa.matches(&state, &credentials));
        assert!(store.restore(direct, &pa, &state, &credentials).is_err());
        assert!(store.entries().iter().all(KeptDraft::quarantined));
        assert_eq!(store.entries()[0].text(), "old DM");
    }
}

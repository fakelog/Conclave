//! Local links from exact current public Dot projections only. Retained
//! personal history is never a link source, even for the same member/room.
use crate::{
    Account, Credentials, Delivery, Id, Message, Role, Snapshot,
    artifact_gallery::GroupReplyPin,
    markdown_source::{MAX_BYTES, WebLink, resolve_web_link, web_links},
    room_projected_provenance::ProjectionProvenance,
};

/// Cheap, untrusted display-time scope. It contains no candidate URL or
/// source body and grants nothing until the public row is resolved afresh.
#[derive(Clone, PartialEq, Eq)]
pub struct GroupWebLinkPin {
    public: GroupReplyPin,
    stamp: ProjectionProvenance,
    account: Account,
    lifecycle: Option<Id>,
    credential: Option<Id>,
}

impl GroupWebLinkPin {
    pub fn painted(
        state: &Snapshot,
        credentials: &Credentials,
        public: &GroupReplyPin,
        row: &Message,
    ) -> Option<Self> {
        // Lexical hint only; no per-row Markdown parse or canonical search.
        // The actual open call will derive links exclusively from the now
        // resolved public body. No user/reference, legacy or final fallback.
        if row.id != public.message()
            || row.role != Role::Assistant
            || row.delivery != Delivery::Accepted
            || row.final_deliverable
            || row.text.len() > MAX_BYTES
            || (!row.text.contains("http://") && !row.text.contains("https://"))
        {
            return None;
        }
        let member = row.member?;
        let group = state.rooms.iter().find(|r| r.id == public.group())?;
        let stamp = group.projection_provenance.get(&row.id)?;
        let account = state.account(member).ok()?;
        if !stamp.matches(account, group.member_epoch(member).ok()?)
            || row.remote_id.as_deref() != Some(stamp.remote_id.as_str())
        {
            return None;
        }
        Some(Self {
            public: public.clone(),
            stamp: stamp.clone(),
            account: account.clone(),
            lifecycle: state.account_lifecycle_revision(member).ok()?,
            credential: credentials.generation(member),
        })
    }

    pub fn group(&self) -> Id {
        self.public.group()
    }

    pub fn message(&self) -> Id {
        self.public.message()
    }

    fn current_public<'a>(
        &self,
        state: &'a Snapshot,
        credentials: &Credentials,
    ) -> Option<(&'a Message, [u8; 32])> {
        let member = self.account.id;
        let group = state.rooms.iter().find(|r| r.id == self.group())?;
        if state.account(member).ok()? != &self.account
            || state.account_lifecycle_revision(member).ok()? != self.lifecycle
            || credentials.generation(member) != self.credential
            || group.projection_provenance.get(&self.message()) != Some(&self.stamp)
        {
            return None;
        }
        let (author, public, revision) = self.public.current_dot_public_source_revision(state)?;
        (author == member).then_some((public, revision))
    }

    /// Called only on an explicit, currently visible public-row action. The
    /// GUI must independently enforce its own navigation/viewport/modal pin.
    /// This does not fetch or parse any retained personal row's body.
    pub fn open(&self, state: &Snapshot, credentials: &Credentials) -> Option<GroupWebLinks> {
        let (public, source_revision) = self.current_public(state, credentials)?;
        Some(GroupWebLinks {
            origin: self.clone(),
            source_revision,
            candidates: web_links(&public.text),
        })
    }
}

/// Ephemeral bounded public-only roster. Not persisted and not a clipboard,
/// browser, provider, or relay authorization.
pub struct GroupWebLinks {
    origin: GroupWebLinkPin,
    source_revision: [u8; 32],
    candidates: Vec<WebLink>,
}
impl GroupWebLinks {
    pub fn group(&self) -> Id {
        self.origin.group()
    }

    pub fn message(&self) -> Id {
        self.origin.message()
    }

    pub fn candidates(&self) -> &[WebLink] {
        &self.candidates
    }

    fn public<'a>(&self, state: &'a Snapshot, credentials: &Credentials) -> Option<&'a Message> {
        let (public, revision) = self.origin.current_public(state, credentials)?;
        (revision == self.source_revision).then_some(public)
    }

    pub fn current(&self, state: &Snapshot, credentials: &Credentials) -> bool {
        self.public(state, credentials).is_some()
    }

    /// Exact previously painted slot and source span; reparse only the
    /// current public group text. The borrowed result is part of that public
    /// row, never an account transcript or private canonical attachment.
    pub fn resolve<'a>(
        &self,
        state: &'a Snapshot,
        credentials: &Credentials,
        slot: usize,
        painted: &WebLink,
    ) -> Option<&'a str> {
        if self.candidates.get(slot) != Some(painted) {
            return None;
        }
        let public = self.public(state, credentials)?;
        resolve_web_link(&public.text, painted)
    }

    /// Display-only external-open eligibility in the original slot order.
    /// Resolve the current public/canonical proof once for this bounded list;
    /// actual review/confirmation always reacquires it and reparses.
    #[cfg(all(target_os = "linux", feature = "portal-open"))]
    pub fn external_allowed(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
    ) -> Option<Vec<bool>> {
        let public = self.public(state, credentials)?;
        Some(
            self.candidates
                .iter()
                .map(|candidate| {
                    crate::portal_web_link::external_candidate(state, &public.text, candidate)
                })
                .collect(),
        )
    }

    /// Review only the exact selected public slot. No source body is returned
    /// to the caller and no private/direct transcript is a fallback.
    #[cfg(all(target_os = "linux", feature = "portal-open"))]
    pub fn prepare_open(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        slot: usize,
        painted: &WebLink,
    ) -> crate::Result<GroupWebLinkOpenReview> {
        if self.candidates.get(slot) != Some(painted) {
            return Err(crate::Error::Conflict);
        }
        let public = self
            .public(state, credentials)
            .ok_or(crate::Error::Conflict)?;
        let review =
            crate::portal_web_link::WebLinkOpenReview::prepare(state, &public.text, painted)?;
        Ok(GroupWebLinkOpenReview {
            origin: self.origin.clone(),
            source_revision: self.source_revision,
            slot,
            review,
        })
    }
}

/// Noncloneable public group review. Keeps only exact origin, source revision,
/// selected slot and the existing literal/full-source digest review; no body,
/// credential or route authority is sent to the system portal worker.
#[cfg(all(target_os = "linux", feature = "portal-open"))]
pub struct GroupWebLinkOpenReview {
    origin: GroupWebLinkPin,
    source_revision: [u8; 32],
    slot: usize,
    review: crate::portal_web_link::WebLinkOpenReview,
}
#[cfg(all(target_os = "linux", feature = "portal-open"))]
impl GroupWebLinkOpenReview {
    pub fn group(&self) -> Id {
        self.origin.group()
    }
    pub fn message(&self) -> Id {
        self.origin.message()
    }
    pub fn slot(&self) -> usize {
        self.slot
    }
    pub fn id(&self) -> Id {
        self.review.id()
    }
    pub fn destination(&self) -> &str {
        self.review.destination()
    }
    fn current_public<'a>(
        &self,
        state: &'a Snapshot,
        credentials: &Credentials,
    ) -> Option<&'a Message> {
        let (public, revision) = self.origin.current_public(state, credentials)?;
        (revision == self.source_revision).then_some(public)
    }

    /// The GUI must independently pin the visible row, parent modal and
    /// navigation/Find/scroll generation. This proves only the public source.
    pub fn matches_current(&self, state: &Snapshot, credentials: &Credentials) -> bool {
        self.current_public(state, credentials)
            .is_some_and(|public| self.review.matches_current(state, &public.text))
    }

    /// Consume once after explicit local confirmation. The exact original
    /// slot cannot move while the entire public row and canonical revision
    /// are unchanged; the inner review independently reparses that candidate.
    /// The caller owns cancellation and must invalidate it synchronously
    /// when its GUI/public-source scope changes.
    pub fn confirm(
        self,
        state: &Snapshot,
        credentials: &Credentials,
        expected: Id,
        explicit: bool,
    ) -> crate::Result<(
        crate::portal_web_link::WebLinkOpenCancellation,
        crate::portal_web_link::WebLinkOpenWorker,
    )> {
        let public = self
            .current_public(state, credentials)
            .ok_or(crate::Error::Conflict)?;
        self.review.confirm(state, &public.text, expected, explicit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Provider, RoomMode, artifact_gallery::GroupReplyScope,
        dot_observation::DotObservationMetadata,
    };

    const PUBLIC: &str = "[wrong label](https://example.org/public) https://example.net/two [signed](https://example.org/file?token=synthetic)";
    const PRIVATE: &str = "https://example.org/private-only";

    fn fixture() -> (Snapshot, Credentials, Id, Id, Id, Id) {
        fixture_with_public(PUBLIC)
    }

    fn fixture_with_public(public_text: &str) -> (Snapshot, Credentials, Id, Id, Id, Id) {
        let mut state = Snapshot::default();
        let account = |name: &str| {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("profile-{name}"));
            a.remote_room = Some(format!("room-{name}"));
            a
        };
        let author = account("author");
        let other = account("other");
        let member = author.id;
        state.add_account(author.clone()).unwrap();
        state.add_account(other.clone()).unwrap();
        let mut private =
            Message::new(Role::Assistant, PRIVATE.into(), None, Delivery::Accepted).unwrap();
        private.remote_id = Some("private-retained".into());
        let private = state.append(member, private).unwrap();
        let group = state
            .create_owned_room("Group fixture", vec![member, other.id], RoomMode::Manual)
            .unwrap();
        let mut source = Message::new(
            Role::Assistant,
            public_text.into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        source.remote_id = Some("public-source".into());
        state.append(member, source.clone()).unwrap();
        let stamp = ProjectionProvenance::new(
            &author,
            state.rooms[0].member_epoch(member).unwrap(),
            &source,
        )
        .unwrap();
        let mut row = source;
        row.id = Id::new_v4();
        row.member = Some(member);
        let public = row.id;
        state.rooms[0].projection_provenance.insert(public, stamp);
        state.rooms[0].messages.push(row);
        // Other public text remains local but is not a current proven Dot projection.
        state.rooms[0].messages.push(
            Message::new(
                Role::Assistant,
                "https://example.org/unrelated-public".into(),
                Some(other.id),
                Delivery::Accepted,
            )
            .unwrap(),
        );
        state.validate().unwrap();
        let mut credentials = Credentials::default();
        credentials.set(member, "synthetic-only".into()).unwrap();
        (state, credentials, group, member, public, private)
    }

    fn painted(
        state: &Snapshot,
        credentials: &Credentials,
        group: Id,
        row: Id,
    ) -> Option<GroupWebLinkPin> {
        let public = state
            .rooms
            .iter()
            .find(|r| r.id == group)?
            .messages
            .iter()
            .find(|m| m.id == row)?;
        let pin = GroupReplyScope::capture(state, group)?.pin(public)?;
        GroupWebLinkPin::painted(state, credentials, &pin, public)
    }

    #[test]
    fn group_web_links_exact_public_source_only_and_slot() {
        let (state, credentials, group, member, public, private) = fixture();
        let original = serde_json::to_vec(&state).unwrap();
        assert!(painted(&state, &credentials, group, private).is_none());
        let scope = GroupReplyScope::capture(&state, group).unwrap();
        let retained = state
            .messages(member)
            .iter()
            .find(|m| m.id == private)
            .unwrap();
        let false_public = scope.pin(retained).unwrap();
        assert!(GroupWebLinkPin::painted(&state, &credentials, &false_public, retained).is_none());
        let unproven = state.rooms[0].messages[1].id;
        assert!(painted(&state, &credentials, group, unproven).is_none());
        let pin = painted(&state, &credentials, group, public).unwrap();
        let review = pin.open(&state, &credentials).unwrap();
        assert_eq!(review.group(), group);
        assert_eq!(review.message(), public);
        let links = review.candidates();
        assert_eq!(
            links.iter().map(WebLink::destination).collect::<Vec<_>>(),
            ["https://example.org/public", "https://example.net/two"]
        );
        for (slot, item) in links.iter().enumerate() {
            let result = review.resolve(&state, &credentials, slot, item).unwrap();
            assert_eq!(result, item.destination());
            // The returned literal is actually borrowed from the public body,
            // not a clone of a member's personal/canonical source.
            let row = &state.rooms[0].messages[0];
            assert_eq!(result.as_ptr(), row.text.get(item.span()).unwrap().as_ptr());
        }
        assert!(review.resolve(&state, &credentials, 1, &links[0]).is_none());
        assert!(review.resolve(&state, &credentials, 2, &links[1]).is_none());
        assert_eq!(serde_json::to_vec(&state).unwrap(), original);
    }

    #[test]
    fn group_web_links_current_epoch_and_exact_source_revision_revalidated() {
        let (state, mut credentials, group, member, public, private) = fixture();
        let pin = painted(&state, &credentials, group, public).unwrap();
        let review = pin.open(&state, &credentials).unwrap();
        let candidate = &review.candidates()[0];
        let assert_stale = |changed: &Snapshot| {
            assert!(!review.current(changed, &credentials));
            assert!(
                review
                    .resolve(changed, &credentials, 0, candidate)
                    .is_none()
            );
        };
        let mut changed = state.clone();
        changed.rooms[0].messages[0].text = "https://example.org/new".into();
        assert!(pin.open(&changed, &credentials).is_none());
        assert_stale(&changed);
        let mut changed = state.clone();
        let source = changed
            .conversations
            .get_mut(&member)
            .unwrap()
            .messages
            .iter_mut()
            .find(|m| m.id != private)
            .unwrap();
        source.text = PRIVATE.into();
        assert!(pin.open(&changed, &credentials).is_none());
        assert_stale(&changed);
        let mut changed = state.clone();
        let source = changed
            .conversations
            .get_mut(&member)
            .unwrap()
            .messages
            .iter_mut()
            .find(|m| m.id != private)
            .unwrap();
        source.dot_observation = Some(DotObservationMetadata {
            turn_metadata_observed: true,
            ..Default::default()
        });
        // Same public bytes and exact current source identity, but a new
        // source revision invalidates a previously reviewed modal.
        assert!(pin.open(&changed, &credentials).is_some());
        assert_stale(&changed);
        let mut changed = state.clone();
        let source_id = changed.rooms[0].projection_provenance[&public].source_id;
        changed.conversations.get_mut(&member).unwrap().messages[0].id = source_id;
        assert!(pin.open(&changed, &credentials).is_none());
        assert_stale(&changed);
        let mut changed = state.clone();
        changed.rooms[0].projection_provenance.clear();
        assert!(painted(&changed, &credentials, group, public).is_none());
        assert_stale(&changed);
        let mut changed = state.clone();
        changed.remove_owned_member(group, member).unwrap();
        changed.add_owned_member(group, member).unwrap();
        assert!(painted(&changed, &credentials, group, public).is_none());
        assert_stale(&changed);
        let mut changed = state.clone();
        changed
            .accounts
            .iter_mut()
            .find(|a| a.id == member)
            .unwrap()
            .name = "Renamed".into();
        assert!(pin.open(&changed, &credentials).is_none());
        assert_stale(&changed);
        let mut changed = state.clone();
        changed.account_lifecycle.push(
            serde_json::from_value(serde_json::json!({
                "account":member,"revision":Id::new_v4(),"state":"active",
            }))
            .unwrap(),
        );
        assert!(pin.open(&changed, &credentials).is_none());
        assert_stale(&changed);
        let mut changed = state.clone();
        let account = changed.account(member).unwrap().clone();
        let tombstone = crate::dot_tombstone::RemoteTombstone::from_wire(&account,
            &serde_json::json!({"id":"public-source","room_id":account.remote_room,"deleted_at":"2026-01-01T00:00:00Z"})).unwrap().unwrap();
        changed.dot_tombstones.insert(&account, tombstone).unwrap();
        assert!(pin.open(&changed, &credentials).is_none());
        assert_stale(&changed);
        credentials
            .set(member, "replacement-synthetic-only".into())
            .unwrap();
        assert!(pin.open(&state, &credentials).is_none());
        assert!(review.resolve(&state, &credentials, 0, candidate).is_none());
    }

    #[test]
    fn group_web_links_no_final_user_legacy_or_ambiguous_public_fallback() {
        let (state, credentials, group, _, public, _) = fixture();
        for role in [Role::User, Role::System] {
            let mut changed = state.clone();
            changed.rooms[0].messages[0].role = role;
            assert!(painted(&changed, &credentials, group, public).is_none());
        }
        let mut changed = state.clone();
        changed.rooms[0].messages[0].final_deliverable = true;
        assert!(painted(&changed, &credentials, group, public).is_none());
        let pin = painted(&state, &credentials, group, public).unwrap();
        let mut changed = state.clone();
        changed.rooms[0].messages[1].id = public;
        assert!(pin.open(&changed, &credentials).is_none());
        let mut changed = state.clone();
        changed.rooms.push(changed.rooms[0].clone());
        assert!(pin.open(&changed, &credentials).is_none());
        let mut changed = state.clone();
        changed.rooms[0].messages[0].delivery = Delivery::Unknown;
        assert!(painted(&changed, &credentials, group, public).is_none());
        let mut changed = state.clone();
        changed.rooms[0].messages[0].text =
            format!("https://example.org/{}", "x".repeat(MAX_BYTES));
        assert!(painted(&changed, &credentials, group, public).is_none());
    }
    #[cfg(all(target_os = "linux", feature = "portal-open"))]
    #[test]
    fn group_open_exact_public_slot_explicit_consumption_and_no_private_source() {
        let (mut state, credentials, group, member, public, private) = fixture();
        // A retained personal login/vault link must not enter the public
        // roster or its whole-source session-action check.
        state
            .conversations
            .get_mut(&member)
            .unwrap()
            .messages
            .iter_mut()
            .find(|row| row.id == private)
            .unwrap()
            .text = "[sign in vault](https://example.org/private-only)".into();
        let before = serde_json::to_vec(&state).unwrap();
        let pin = painted(&state, &credentials, group, public).unwrap();
        let links = pin.open(&state, &credentials).unwrap();
        assert_eq!(
            links.external_allowed(&state, &credentials),
            Some(vec![true, true])
        );
        assert_eq!(
            links
                .candidates()
                .iter()
                .map(WebLink::destination)
                .collect::<Vec<_>>(),
            ["https://example.org/public", "https://example.net/two"]
        );
        assert!(painted(&state, &credentials, group, private).is_none());
        let second = &links.candidates()[1];
        assert!(links.prepare_open(&state, &credentials, 0, second).is_err());
        assert!(links.prepare_open(&state, &credentials, 2, second).is_err());
        let prepare = || links.prepare_open(&state, &credentials, 1, second).unwrap();
        let review = prepare();
        assert_eq!(review.group(), group);
        assert_eq!(review.message(), public);
        assert_eq!(review.slot(), 1);
        assert_eq!(review.destination(), "https://example.net/two");
        assert!(review.matches_current(&state, &credentials));
        let nonce = review.id();
        assert!(review.confirm(&state, &credentials, nonce, false).is_err());
        let review = prepare();
        assert!(
            review
                .confirm(&state, &credentials, Id::new_v4(), true)
                .is_err()
        );
        let review = prepare();
        let nonce = review.id();
        // Consume into the existing cancellation and opaque worker only.
        // No test calls worker.open or interacts with any real/fake portal.
        let (cancel, worker) = review.confirm(&state, &credentials, nonce, true).unwrap();
        cancel.cancel();
        drop(worker);
        assert_eq!(serde_json::to_vec(&state).unwrap(), before);
        assert_eq!(
            links.resolve(&state, &credentials, 1, second),
            Some("https://example.net/two")
        );
    }

    #[cfg(all(target_os = "linux", feature = "portal-open"))]
    #[test]
    fn group_open_provider_and_session_context_remain_copyable() {
        for (source, expected) in [
            (
                "[provider](https://chatgpt.com/path) https://example.org/public",
                vec![false, true],
            ),
            (
                "[sign in](https://example.org/path) https://example.net/second",
                vec![false, false],
            ),
            (
                "https://files.oaiusercontent.com/file https://example.org/public",
                vec![false, true],
            ),
            ("https://example.org/path\n云浏览器", vec![false]),
        ] {
            let (state, credentials, group, _, public, _) = fixture_with_public(source);
            let before = serde_json::to_vec(&state).unwrap();
            let links = painted(&state, &credentials, group, public)
                .unwrap()
                .open(&state, &credentials)
                .unwrap();
            assert_eq!(
                links.external_allowed(&state, &credentials),
                Some(expected.clone())
            );
            for (slot, candidate) in links.candidates().iter().enumerate() {
                assert_eq!(
                    links.resolve(&state, &credentials, slot, candidate),
                    Some(candidate.destination())
                );
                assert_eq!(
                    links
                        .prepare_open(&state, &credentials, slot, candidate)
                        .is_ok(),
                    expected[slot]
                );
            }
            assert_eq!(serde_json::to_vec(&state).unwrap(), before);
        }
        // A newly configured adapter origin invalidates only Open, not Copy.
        let (mut state, credentials, group, _, public, _) = fixture();
        let links = painted(&state, &credentials, group, public)
            .unwrap()
            .open(&state, &credentials)
            .unwrap();
        let first = &links.candidates()[0];
        let review = links.prepare_open(&state, &credentials, 0, first).unwrap();
        let account = Account::new(
            "Synthetic adapter",
            Provider::OpenAiCompatible,
            "https://example.org/v1",
            "synthetic-model",
        )
        .unwrap();
        state.add_account(account).unwrap();
        assert!(links.current(&state, &credentials));
        assert_eq!(
            links.external_allowed(&state, &credentials),
            Some(vec![false, true])
        );
        assert_eq!(
            links.resolve(&state, &credentials, 0, first),
            Some(first.destination())
        );
        assert!(!review.matches_current(&state, &credentials));
        let nonce = review.id();
        assert!(review.confirm(&state, &credentials, nonce, true).is_err());
    }

    #[cfg(all(target_os = "linux", feature = "portal-open"))]
    #[test]
    fn group_open_stale_public_canonical_epoch_route_lifecycle_and_credential() {
        let (state, mut credentials, group, member, public, private) = fixture();
        let links = painted(&state, &credentials, group, public)
            .unwrap()
            .open(&state, &credentials)
            .unwrap();
        let first = &links.candidates()[0];
        let assert_stale = |changed: &Snapshot| {
            assert!(links.external_allowed(changed, &credentials).is_none());
            assert!(links.prepare_open(changed, &credentials, 0, first).is_err());
            let review = links.prepare_open(&state, &credentials, 0, first).unwrap();
            assert!(!review.matches_current(changed, &credentials));
            let nonce = review.id();
            assert!(review.confirm(changed, &credentials, nonce, true).is_err());
        };
        let mut changed = state.clone();
        changed.rooms[0].messages[0].text = "https://example.org/new".into();
        assert_stale(&changed);
        let mut changed = state.clone();
        changed
            .conversations
            .get_mut(&member)
            .unwrap()
            .messages
            .iter_mut()
            .find(|row| row.id != private)
            .unwrap()
            .dot_observation = Some(DotObservationMetadata {
            turn_metadata_observed: true,
            ..Default::default()
        });
        // Same public bytes, matching canonical text and unchanged slot still
        // expire because the exact canonical source revision changed.
        assert_stale(&changed);
        let mut changed = state.clone();
        changed.rooms[0].projection_provenance.clear();
        assert_stale(&changed);
        let mut changed = state.clone();
        changed.remove_owned_member(group, member).unwrap();
        changed.add_owned_member(group, member).unwrap();
        assert_stale(&changed);
        let mut changed = state.clone();
        changed
            .accounts
            .iter_mut()
            .find(|a| a.id == member)
            .unwrap()
            .remote_room = Some("replacement-room".into());
        assert_stale(&changed);
        let mut changed = state.clone();
        changed.account_lifecycle.push(
            serde_json::from_value(serde_json::json!({
                "account":member,"revision":Id::new_v4(),"state":"active",
            }))
            .unwrap(),
        );
        assert_stale(&changed);
        let mut changed = state.clone();
        let account = changed.account(member).unwrap().clone();
        let tombstone=crate::dot_tombstone::RemoteTombstone::from_wire(&account,
            &serde_json::json!({"id":"public-source","room_id":account.remote_room,"deleted_at":"2026-01-01T00:00:00Z"})).unwrap().unwrap();
        changed.dot_tombstones.insert(&account, tombstone).unwrap();
        assert_stale(&changed);
        let mut changed = state.clone();
        changed.rooms[0].messages[1].id = public;
        assert_stale(&changed);
        let review = links.prepare_open(&state, &credentials, 0, first).unwrap();
        credentials
            .set(member, "replacement-synthetic-only".into())
            .unwrap();
        assert!(links.external_allowed(&state, &credentials).is_none());
        assert!(!review.matches_current(&state, &credentials));
        let nonce = review.id();
        assert!(review.confirm(&state, &credentials, nonce, true).is_err());
    }
}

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
}

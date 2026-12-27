//! Explicit account-level primary Dot observation. Wire field evidence:
//! beeper/chatgpt-dots a0b5a40f, pkg/chatgpt/client.go L552-600.
//! Original Rust implementation; never selects a profile or constructs a
//! reusable send authorization. Existing /tbo roster remains independent.
use crate::{
    Account, Error, Provider, Result,
    dot::{Profile, parse_profile, valid_id},
    dot_room_proof::{DotRoomProof, SubjectHint},
};
use serde_json::Value;

pub(crate) struct PrimarySelection {
    aeon: String,
    room: String,
    thread: String,
}
impl PrimarySelection {
    pub(crate) fn parse(value: &Value) -> Result<Option<Self>> {
        let selection = value.get("selection").ok_or(Error::Protocol)?;
        if selection.is_null() {
            return Ok(None);
        }
        if !selection.is_object() {
            return Err(Error::Protocol);
        }
        match selection.get("available").and_then(Value::as_bool) {
            Some(false) => return Ok(None),
            Some(true) => {}
            None => return Err(Error::Protocol),
        }
        let id = |key| {
            selection
                .get(key)
                .and_then(Value::as_str)
                .filter(|v| valid_id(v))
                .map(str::to_owned)
                .ok_or(Error::Protocol)
        };
        Ok(Some(Self {
            aeon: id("aeon_id")?,
            room: id("messaging_room_id")?,
            thread: id("thread_id")?,
        }))
    }
    pub(crate) fn room(&self) -> &str {
        &self.room
    }
    pub(crate) fn thread(&self) -> &str {
        &self.thread
    }
    pub(crate) fn verify_profile(&self, value: &Value) -> Result<Profile> {
        if value.get("id").and_then(Value::as_str) != Some(&self.aeon)
            || value.get("messaging_room_id").and_then(Value::as_str) != Some(&self.room)
            || value.get("status").and_then(Value::as_str) != Some("active")
            || value
                .get("messagingRoomId")
                .is_some_and(|v| v.as_str() != Some(&self.room))
        {
            return Err(Error::Conflict);
        }
        // The referenced thread is mandatory in the selection. Beeper allows
        // the profile detail to omit it; never fabricate an echoed thread.
        for name in ["active_root_thread_id", "activeRootThreadId"] {
            if let Some(v) = value.get(name)
                && !v.is_null()
                && v.as_str() != Some("")
                && v.as_str() != Some(&self.thread)
            {
                return Err(Error::Conflict);
            }
        }
        let mut profile = parse_profile(value)?;
        // Only the canonical field in the observed profile counts as echo.
        profile.thread = value
            .get("active_root_thread_id")
            .and_then(Value::as_str)
            .filter(|v| !v.is_empty())
            .map(str::to_owned);
        if profile.id != self.aeon
            || profile.room != self.room
            || profile.status.as_deref() != Some("active")
        {
            return Err(Error::Conflict);
        }
        Ok(profile)
    }
    pub(crate) fn observed(
        self,
        original: &Account,
        secret: &str,
        profile: Profile,
        room: &Value,
    ) -> Result<PrimaryObservation> {
        let mut candidate = original.clone();
        candidate.remote_profile = Some(self.aeon.clone());
        candidate.remote_room = Some(self.room.clone());
        let name = profile.name.clone();
        let thread_echoed = profile.thread.as_deref() == Some(self.thread.as_str());
        // Candidate is a local temporary value only. The proof is consumed
        // for this observation; it never escapes or authorizes later sends.
        let proof = DotRoomProof::from_observed(&candidate, secret, profile, room)?;
        Ok(PrimaryObservation::new(
            original,
            secret,
            PrimaryStatus::Available {
                name,
                profile: self.aeon,
                room: self.room,
                thread: self.thread,
                thread_echoed,
                subject_hint: proof.subject_hint(),
            },
        ))
    }
}

/// Observation only, not an instruction to select the primary Dot.
pub enum PrimaryStatus {
    Unavailable,
    Available {
        name: String,
        profile: String,
        room: String,
        thread: String,
        thread_echoed: bool,
        subject_hint: SubjectHint,
    },
}
/// Transient exact source credential/route. Not cloneable or serializable;
/// debug intentionally redacted. No primary identity ever enters the roster.
pub struct PrimaryObservation {
    account: Account,
    sha: ring::digest::Digest,
    status: PrimaryStatus,
}
impl std::fmt::Debug for PrimaryObservation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PrimaryObservation { account and observation: [REDACTED] }")
    }
}
impl PrimaryObservation {
    fn new(account: &Account, secret: &str, status: PrimaryStatus) -> Self {
        Self {
            account: account.clone(),
            sha: ring::digest::digest(&ring::digest::SHA256, secret.as_bytes()),
            status,
        }
    }
    pub(crate) fn unavailable(account: &Account, secret: &str) -> Self {
        Self::new(account, secret, PrimaryStatus::Unavailable)
    }
    pub fn account_id(&self) -> crate::Id {
        self.account.id
    }
    pub fn status(&self) -> &PrimaryStatus {
        &self.status
    }
    pub fn matches(&self, account: &Account, secret: &str) -> bool {
        account.provider == Provider::Dot
            && &self.account == account
            && self.sha.as_ref()
                == ring::digest::digest(&ring::digest::SHA256, secret.as_bytes()).as_ref()
    }
}

/// Pure test fixture bridge. No transport, credential access or mutation.
#[cfg(feature = "desktop-smoke")]
#[doc(hidden)]
pub fn primary_observation_for_desktop_fixture(
    account: &Account,
    secret: &str,
    value: &Value,
    profile: &Value,
    room: &Value,
) -> Result<PrimaryObservation> {
    crate::dot_room_proof::check_account_hint(account, secret)?;
    match PrimarySelection::parse(value)? {
        None => Ok(PrimaryObservation::unavailable(account, secret)),
        Some(selection) => {
            let profile = selection.verify_profile(profile)?;
            selection.observed(account, secret, profile, room)
        }
    }
}

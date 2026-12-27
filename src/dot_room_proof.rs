//! Dot room identity verification against the explicit selected route.
//! Protocol field names independently inspected in public Beeper
//! chatgpt-dots (AGPL, a0b5a40f); original Rust implementation, no code copied.
//! Server-returned DM/profile/member metadata is scoped to this credential
//! and route, not persisted, and never establishes JWT signature validity.
//! Local token claims are only mismatch checks, not identity authorization.
use crate::{
    Account, Error, Provider, Result, Role,
    dot::{Profile, valid_id},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
use serde_json::Value;
use zeroize::Zeroizing;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubjectHint {
    Consistent,
    Unavailable,
}

/// A transient room proof, constructed only after explicit authenticated
/// profile and room reads. No Serialize/Clone, no credential bytes in Debug.
pub struct DotRoomProof {
    account: Account,
    credential_sha: ring::digest::Digest,
    profile: String,
    room: String,
    thread: Option<String>,
    dot_member: String,
    human_member: String,
    subject_hint: SubjectHint,
}
impl std::fmt::Debug for DotRoomProof {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DotRoomProof { exact route/member metadata: [REDACTED] }")
    }
}

#[derive(Deserialize)]
struct Claims {
    #[serde(rename = "https://api.openai.com/auth")]
    auth: Option<AuthHints>,
}
#[derive(Default, Deserialize)]
struct AuthHints {
    chatgpt_account_id: Option<String>,
    chatgpt_user_id: Option<String>,
    chatgpt_account_user_id: Option<String>,
}
fn token_hints(secret: &str) -> Result<AuthHints> {
    if secret.is_empty()
        || secret.len() > 16_384
        || secret.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(Error::Invalid("Dot credential"));
    }
    let mut parts = secret.split('.');
    let (Some(header), Some(payload), Some(signature)) = (parts.next(), parts.next(), parts.next())
    else {
        return Ok(AuthHints::default());
    };
    if parts.next().is_some()
        || header.is_empty()
        || payload.is_empty()
        || ![header, payload, signature].iter().all(|s| {
            s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        })
    {
        return Ok(AuthHints::default());
    }
    let Ok(decoded) = URL_SAFE_NO_PAD.decode(payload) else {
        return Ok(AuthHints::default());
    };
    let decoded = Zeroizing::new(decoded);
    // A JSON-shaped payload with malformed/duplicate known fields is not
    // silently treated as an absent hint. Never echo token/parser content.
    if decoded.iter().copied().find(|b| !b.is_ascii_whitespace()) != Some(b'{') {
        return Ok(AuthHints::default());
    }
    let raw: Claims =
        serde_json::from_slice(&decoded).map_err(|_| Error::Invalid("Dot identity hints"))?;
    let hints = raw.auth.unwrap_or_default();
    if [
        &hints.chatgpt_account_id,
        &hints.chatgpt_user_id,
        &hints.chatgpt_account_user_id,
    ]
    .into_iter()
    .flatten()
    .any(|id| !valid_id(id))
    {
        return Err(Error::Invalid("Dot identity hints"));
    }
    Ok(hints)
}
pub(crate) fn check_account_hint(account: &Account, secret: &str) -> Result<()> {
    let hints = token_hints(secret)?;
    if let (Some(configured), Some(claimed)) = (&account.dot_account_id, &hints.chatgpt_account_id)
        && configured != claimed
    {
        return Err(Error::Conflict);
    }
    Ok(())
}
pub(crate) fn check_profile(account: &Account, profile: &Profile) -> Result<()> {
    account.validate()?;
    if account.provider != Provider::Dot
        || account.remote_profile.as_deref() != Some(profile.id.as_str())
        || account.remote_room.as_deref() != Some(profile.room.as_str())
        || !valid_id(&profile.id)
        || !valid_id(&profile.room)
        || profile.thread.as_ref().is_some_and(|id| !valid_id(id))
        || profile.status.as_deref() != Some("active")
    {
        return Err(Error::Conflict);
    }
    Ok(())
}
#[derive(Deserialize)]
struct RoomWire {
    #[serde(rename = "type")]
    kind: String,
    app_source: String,
    id: String,
    aeon_id: String,
    members: Vec<MemberWire>,
}
#[derive(Deserialize)]
struct MemberWire {
    account_user_id: String,
    aeon_id: Option<String>,
}
impl DotRoomProof {
    pub(crate) fn from_observed(
        account: &Account,
        secret: &str,
        profile: Profile,
        room: &Value,
    ) -> Result<Self> {
        check_profile(account, &profile)?;
        check_account_hint(account, secret)?;
        // Bound the expected array before parsing its member records; a
        // room of any other cardinality is not an exact one-to-one Dot DM.
        if room
            .get("members")
            .and_then(Value::as_array)
            .is_none_or(|members| members.len() != 2)
        {
            return Err(Error::Conflict);
        }
        // Ignore unrelated response metadata, but the required identity
        // fields must all have exactly the typed wire shape.
        let typed = RoomWire::deserialize(room).map_err(|_| Error::Protocol)?;
        if typed.kind != "DM"
            || typed.app_source != "chatgpt:messaging"
            || typed.id != profile.room
            || typed.aeon_id != profile.id
            || typed.members.len() != 2
        {
            return Err(Error::Conflict);
        }
        let mut dot = None;
        let mut human = None;
        for member in typed.members {
            if !valid_id(&member.account_user_id) {
                return Err(Error::Protocol);
            }
            match member.aeon_id.as_deref() {
                Some(aeon) if aeon == profile.id => {
                    if dot.replace(member.account_user_id).is_some() {
                        return Err(Error::Conflict);
                    }
                }
                None | Some("") => {
                    if human.replace(member.account_user_id).is_some() {
                        return Err(Error::Conflict);
                    }
                }
                _ => return Err(Error::Conflict),
            }
        }
        let (Some(dot_member), Some(human_member)) = (dot, human) else {
            return Err(Error::Conflict);
        };
        if dot_member == human_member {
            return Err(Error::Conflict);
        }
        let hints = token_hints(secret)?;
        let subject_hint = match (
            hints.chatgpt_user_id.as_deref(),
            hints.chatgpt_account_user_id.as_deref(),
        ) {
            (None, None) => SubjectHint::Unavailable,
            (user, account_user)
                if user == Some(human_member.as_str())
                    || account_user == Some(human_member.as_str()) =>
            {
                SubjectHint::Consistent
            }
            _ => return Err(Error::Conflict),
        };
        Ok(Self {
            account: account.clone(),
            credential_sha: ring::digest::digest(&ring::digest::SHA256, secret.as_bytes()),
            profile: profile.id,
            room: profile.room,
            thread: profile.thread,
            dot_member,
            human_member,
            subject_hint,
        })
    }
    pub fn account_id(&self) -> crate::Id {
        self.account.id
    }
    pub fn profile(&self) -> &str {
        &self.profile
    }
    pub fn room(&self) -> &str {
        &self.room
    }
    pub fn thread(&self) -> Option<&str> {
        self.thread.as_deref()
    }
    pub fn dot_member(&self) -> &str {
        &self.dot_member
    }
    pub fn human_member(&self) -> &str {
        &self.human_member
    }
    pub fn subject_hint(&self) -> SubjectHint {
        self.subject_hint
    }
    /// Credential and exact selected local route must still match. Callers
    /// must also fence their session credential generation where available.
    pub fn matches(&self, account: &Account, secret: &str) -> bool {
        &self.account == account
            && self.credential_sha.as_ref()
                == ring::digest::digest(&ring::digest::SHA256, secret.as_bytes()).as_ref()
    }
    /// Exact observed member ID only. Never infer actor from a prefix,
    /// optional role/author field, or any other nonempty account_user_id.
    pub fn role_for_member(&self, member: &str) -> Result<Role> {
        if member == self.dot_member {
            Ok(Role::Assistant)
        } else if member == self.human_member {
            Ok(Role::User)
        } else {
            Err(Error::Conflict)
        }
    }
    pub(crate) fn role_for_message(&self, value: &Value) -> Result<Role> {
        if value
            .get("room_id")
            .is_some_and(|room| room.as_str() != Some(self.room.as_str()))
        {
            return Err(Error::Conflict);
        }
        self.role_for_member(
            value
                .get("account_user_id")
                .and_then(Value::as_str)
                .ok_or(Error::Protocol)?,
        )
    }
}

/// Synthetic proof constructor strictly for local unit/transport fixtures.
/// Never used by production subscription entry points.
#[cfg(any(test, feature = "desktop-smoke"))]
pub(crate) fn live_fixture(a: &Account) -> DotRoomProof {
    let profile = a.remote_profile.as_deref().unwrap();
    let room = a.remote_room.as_deref().unwrap();
    let profile_wire = serde_json::json!({"id":profile,"display_name":"Fixture","messaging_room_id":room,"status":"active"});
    let room_wire = serde_json::json!({"type":"DM","app_source":"chatgpt:messaging","id":room,"aeon_id":profile,"members":[{"account_user_id":"fixture-dot-member","aeon_id":profile},{"account_user_id":"fixture-human"}]});
    DotRoomProof::from_observed(
        a,
        "fixture-token",
        crate::dot::parse_profile(&profile_wire).unwrap(),
        &room_wire,
    )
    .unwrap()
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn fixture() -> (Account, Profile, Value) {
        let mut a =
            Account::new("Synthetic", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some("fixture-aeon".into());
        a.remote_room = Some("fixture-room".into());
        let p=crate::dot::parse_profile(&json!({"id":"fixture-aeon","display_name":"Dot","messaging_room_id":"fixture-room","active_root_thread_id":"fixture-thread","status":"active"})).unwrap();
        let r = json!({"type":"DM","app_source":"chatgpt:messaging","id":"fixture-room","aeon_id":"fixture-aeon","members":[{"account_user_id":"opaque-dot-member","aeon_id":"fixture-aeon"},{"account_user_id":"human-account-user","aeon_id":null}]});
        (a, p, r)
    }
    fn token(auth: Value) -> String {
        let payload = serde_json::to_vec(&json!({"https://api.openai.com/auth":auth})).unwrap();
        format!("e30.{}.synthetic", URL_SAFE_NO_PAD.encode(payload))
    }
    #[test]
    fn exact_room_proof_and_opaque_subject_are_distinct() {
        let (a, p, r) = fixture();
        let proof = DotRoomProof::from_observed(&a, "opaque-fixture", p.clone(), &r).unwrap();
        assert_eq!(proof.subject_hint(), SubjectHint::Unavailable);
        assert_eq!(proof.profile(), "fixture-aeon");
        assert_eq!(proof.room(), "fixture-room");
        assert_eq!(proof.thread(), Some("fixture-thread"));
        assert_eq!(proof.dot_member(), "opaque-dot-member");
        assert_eq!(proof.human_member(), "human-account-user");
        assert_eq!(
            proof.role_for_member("opaque-dot-member").unwrap(),
            Role::Assistant
        );
        assert_eq!(
            proof.role_for_member("human-account-user").unwrap(),
            Role::User
        );
        assert!(proof.role_for_member("calpico-member-imposter").is_err());
        assert!(proof.role_for_message(&json!({"role":"user"})).is_err());
        assert!(proof.matches(&a, "opaque-fixture"));
        assert!(!proof.matches(&a, "other-fixture"));
        let mut changed = a.clone();
        changed.name = "Changed".into();
        assert!(!proof.matches(&changed, "opaque-fixture"));
        let mut scoped = a.clone();
        scoped.dot_account_id = Some("workspace".into());
        let t = token(
            json!({"chatgpt_account_id":"workspace","chatgpt_user_id":"human-user","chatgpt_account_user_id":"human-account-user"}),
        );
        assert_eq!(
            DotRoomProof::from_observed(&scoped, &t, p.clone(), &r)
                .unwrap()
                .subject_hint(),
            SubjectHint::Consistent
        );
        let wrong = token(
            json!({"chatgpt_account_id":"elsewhere","chatgpt_account_user_id":"human-account-user"}),
        );
        assert!(DotRoomProof::from_observed(&scoped, &wrong, p.clone(), &r).is_err());
        let wrong = token(
            json!({"chatgpt_account_id":"workspace","chatgpt_user_id":"unknown-human","chatgpt_account_user_id":"other-human"}),
        );
        assert!(DotRoomProof::from_observed(&scoped, &wrong, p, &r).is_err());
    }
    #[test]
    fn malformed_or_non_dm_rooms_fail_closed() {
        let (a, p, r) = fixture();
        for (field, value) in [
            ("type", json!("GROUP")),
            ("app_source", json!("different")),
            ("id", json!("wrong-room")),
            ("aeon_id", json!("wrong-aeon")),
            ("members", json!([])),
            (
                "members",
                json!([{"account_user_id":"bot","aeon_id":"fixture-aeon"},{"account_user_id":"human"},{"account_user_id":"third"}]),
            ),
            (
                "members",
                json!([{"account_user_id":"same","aeon_id":"fixture-aeon"},{"account_user_id":"same"}]),
            ),
            (
                "members",
                json!([{"account_user_id":"bot","aeon_id":"fixture-aeon"},{"account_user_id":"otherbot","aeon_id":"different"}]),
            ),
            (
                "members",
                json!([{"account_user_id":"bot","aeon_id":"fixture-aeon"},{"account_user_id":"second-bot","aeon_id":"fixture-aeon"}]),
            ),
            (
                "members",
                json!([{"account_user_id":"wrong"},{"account_user_id":"human"}]),
            ),
            (
                "members",
                json!([{"account_user_id":"","aeon_id":"fixture-aeon"},{"account_user_id":"human"}]),
            ),
        ] {
            let mut bad = r.clone();
            bad[field] = value;
            assert!(
                DotRoomProof::from_observed(&a, "opaque-fixture", p.clone(), &bad).is_err(),
                "field {field}"
            );
        }
        let mut p = p;
        p.status = None;
        assert!(DotRoomProof::from_observed(&a, "opaque-fixture", p, &r).is_err());
    }
}

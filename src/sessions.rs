//! Named local conversations for stateless text APIs. No remote session creation.
//! Switching moves the complete transcript; schedules pin the selected session
//! through Account equality, so a schedule cannot silently target another chat.
use crate::{Delivery, Error, Id, Provider, Result, Snapshot};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const MAX_SESSIONS: usize = 512;
const MAX_PER_ACCOUNT: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalSession {
    pub account: Id,
    pub id: Id,
    pub title: String,
}

pub fn supported(provider: Provider) -> bool {
    matches!(
        provider,
        Provider::OpenAiCompatible
            | Provider::GrokApi
            | Provider::GeminiApi
            | Provider::Qwen
            | Provider::Doubao
    )
}
fn title_ok(title: &str) -> bool {
    !title.is_empty()
        && title == title.trim()
        && title.len() <= 120
        && !title.chars().any(char::is_control)
}
pub fn key(account: Id, session: Option<Id>) -> String {
    let suffix = session.map_or("default".to_owned(), |id| id.to_string());
    format!("{account}:api:{suffix}")
}
pub fn validate(s: &Snapshot) -> Result<()> {
    if s.local_sessions.len() > MAX_SESSIONS {
        return Err(Error::Limit);
    }
    let mut ids = BTreeSet::new();
    for row in &s.local_sessions {
        if !ids.insert(row.id)
            || !title_ok(&row.title)
            || !supported(s.account(row.account)?.provider)
        {
            return Err(Error::Conflict);
        }
    }
    for a in &s.accounts {
        let rows = s.local_sessions.iter().filter(|r| r.account == a.id);
        if rows.clone().count() > MAX_PER_ACCOUNT {
            return Err(Error::Limit);
        }
        if a.local_session
            .is_some_and(|id| !rows.clone().any(|r| r.id == id))
        {
            return Err(Error::Conflict);
        }
        if supported(a.provider) && s.saved_sessions.contains_key(&key(a.id, a.local_session)) {
            return Err(Error::Conflict);
        }
    }
    for (k, c) in &s.saved_sessions {
        let prefix = format!("{}:api:", c.account);
        if let Some(suffix) = k.strip_prefix(&prefix) {
            if !supported(s.account(c.account)?.provider) {
                return Err(Error::Conflict);
            }
            if suffix != "default"
                && !s
                    .local_sessions
                    .iter()
                    .any(|r| r.account == c.account && key(c.account, Some(r.id)) == *k)
            {
                return Err(Error::Conflict);
            }
        }
    }
    Ok(())
}
impl Snapshot {
    pub fn local_title(&self, account: Id) -> Result<&str> {
        let a = self.account(account)?;
        if !supported(a.provider) {
            return Err(Error::Unsupported);
        }
        match a.local_session {
            None => Ok("Default chat"),
            Some(id) => self
                .local_sessions
                .iter()
                .find(|r| r.id == id && r.account == account)
                .map(|r| r.title.as_str())
                .ok_or(Error::Conflict),
        }
    }
    /// Transactional in-memory operation. Caller persists once before replacing
    /// the live state. Creating a session creates an empty transcript.
    pub fn create_local_session(&mut self, account: Id, title: &str) -> Result<Id> {
        let title = title.trim();
        if !title_ok(title) {
            return Err(Error::Invalid("session title"));
        }
        let mut next = self.clone();
        let id = Id::new_v4();
        next.local_sessions.push(LocalSession {
            account,
            id,
            title: title.into(),
        });
        next.select_local_session(account, Some(id))?;
        next.validate()?;
        *self = next;
        Ok(id)
    }
    pub fn select_local_session(&mut self, account: Id, session: Option<Id>) -> Result<()> {
        let a = self
            .active_account(account, crate::active_route::RouteUse::Direct)?
            .account();
        if !supported(a.provider) {
            return Err(Error::Unsupported);
        }
        if session.is_some_and(|id| {
            !self
                .local_sessions
                .iter()
                .any(|r| r.id == id && r.account == account)
        }) {
            return Err(Error::NotFound);
        }
        let old = a.local_session;
        if old == session {
            return Ok(());
        }
        if self
            .schedules
            .iter()
            .any(|s| s.target.id == account && s.pending())
            || self
                .messages(account)
                .iter()
                .any(|m| matches!(m.delivery, Delivery::Pending | Delivery::Sending))
        {
            return Err(Error::Conflict);
        }
        let mut next = self.clone();
        let previous = key(account, old);
        let selected = key(account, session);
        if next.saved_sessions.contains_key(&previous) {
            return Err(Error::Conflict);
        }
        if let Some(c) = next.conversations.remove(&account) {
            next.saved_sessions.insert(previous, c);
        }
        if let Some(c) = next.saved_sessions.remove(&selected) {
            next.conversations.insert(account, c);
        }
        next.account_mut(account)?.local_session = session;
        next.validate()?;
        *self = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Account, Message, Role};
    fn account(s: &mut Snapshot, p: Provider) -> Id {
        let a = Account::new("test", p, p.default_url(), p.default_model()).unwrap();
        let id = a.id;
        s.add_account(a).unwrap();
        id
    }
    #[test]
    fn independent_history_exact_account_and_schedule_pin() {
        let mut s = Snapshot::default();
        let a = account(&mut s, Provider::OpenAiCompatible);
        let b = account(&mut s, Provider::GeminiApi);
        let pin = s.account(a).unwrap().clone();
        let msg = Message::new(
            Role::User,
            "default secret".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        let mid = s.append(a, msg).unwrap();
        let named = s.create_local_session(a, "Research").unwrap();
        assert_ne!(s.account(a).unwrap(), &pin);
        assert!(s.messages(a).is_empty());
        assert!(s.select_local_session(b, Some(named)).is_err());
        let second = s
            .append(
                a,
                Message::new(Role::User, "research".into(), None, Delivery::Accepted).unwrap(),
            )
            .unwrap();
        s.select_local_session(a, None).unwrap();
        assert_eq!(s.account(a).unwrap(), &pin);
        assert_eq!(s.messages(a)[0].id, mid);
        assert_eq!(
            s.saved_sessions[&key(a, Some(named))].messages[0].id,
            second
        );
        s.select_local_session(a, Some(named)).unwrap();
        assert_eq!(s.messages(a)[0].id, second);
        assert_eq!(s.local_title(a).unwrap(), "Research");
        let encoded = serde_json::to_vec(&s).unwrap();
        let restored: Snapshot = serde_json::from_slice(&encoded).unwrap();
        restored.validate().unwrap();
    }
    #[test]
    fn pending_invalid_and_remote_sessions_fail_closed() {
        let mut s = Snapshot::default();
        let a = account(&mut s, Provider::GeminiApi);
        let h = account(&mut s, Provider::Hermes);
        s.append(
            a,
            Message::new(Role::User, "in flight".into(), None, Delivery::Sending).unwrap(),
        )
        .unwrap();
        assert!(s.create_local_session(a, "New").is_err());
        assert!(s.create_local_session(h, "New").is_err());
        assert!(s.create_local_session(a, "bad\nname").is_err());
        assert!(s.local_sessions.is_empty());
        assert_eq!(s.messages(a).len(), 1);
    }
}

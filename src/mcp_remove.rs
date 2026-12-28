//! Explicit local-only removal of one MCP configuration. Session connection
//! and leases are owned by the caller; this module never contacts a server.
use crate::{Error, Id, Result, Snapshot, Store, mcp::Server};

/// Immutable one-shot presentation of the exact local record and current
/// in-memory connection generation, not a remote shutdown authorization.
pub struct McpRemovalReview {
    id: Id,
    server: Server,
    generation: Option<Id>,
}
fn unique_server(state: &Snapshot, id: Id) -> Result<&Server> {
    let mut candidates = state.mcp_servers.iter().filter(|server| server.id == id);
    let server = candidates.next().ok_or(Error::NotFound)?;
    if candidates.next().is_some() {
        return Err(Error::Conflict);
    }
    Ok(server)
}
impl McpRemovalReview {
    pub fn prepare(
        state: &Snapshot,
        id: Id,
        session_generation: Option<Id>,
        busy: bool,
    ) -> Result<Self> {
        if busy || session_generation.is_some_and(|generation| generation.is_nil()) {
            return Err(Error::Conflict);
        }
        let server = unique_server(state, id)?;
        server.validate()?;
        Ok(Self {
            id: Id::new_v4(),
            server: server.clone(),
            generation: session_generation,
        })
    }
    pub fn id(&self) -> Id {
        self.id
    }
    pub fn server(&self) -> &Server {
        &self.server
    }
    pub fn current(&self, state: &Snapshot, session_generation: Option<Id>, busy: bool) -> bool {
        !busy
            && self.generation == session_generation
            && unique_server(state, self.server.id).is_ok_and(|server| server == &self.server)
    }
}
impl Store {
    /// Consume the exact reviewed local deletion, retaining all other
    /// records. A save failure never mutates the live snapshot. After success
    /// the view may discard the corresponding *local* idle session handles;
    /// the server process is not stopped and no transport is used.
    pub fn confirm_mcp_removal(
        &self,
        state: &mut Snapshot,
        review: McpRemovalReview,
        review_id: Id,
        session_generation: Option<Id>,
        busy: bool,
        explicit: bool,
    ) -> Result<()> {
        if !explicit || review.id != review_id || !review.current(state, session_generation, busy) {
            return Err(Error::Conflict);
        }
        let mut next = state.clone();
        let before = next.mcp_servers.len();
        next.mcp_servers
            .retain(|server| server.id != review.server.id);
        if before.checked_sub(1) != Some(next.mcp_servers.len()) {
            return Err(Error::Conflict);
        }
        next.validate()?;
        self.save(&next)?;
        *state = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn state() -> (Snapshot, Server, Server) {
        let mut state = Snapshot::default();
        let a = Server::new("Synthetic Alpha", "http://127.0.0.1:1111/mcp").unwrap();
        let b = Server::new("Synthetic Beta", "http://127.0.0.1:2222/mcp").unwrap();
        state.mcp_servers.extend([a.clone(), b.clone()]);
        (state, a, b)
    }
    #[test]
    fn exact_record_review_generation_and_busy_guards() {
        let (mut state, a, b) = state();
        let generation = Some(Id::new_v4());
        assert!(McpRemovalReview::prepare(&state, a.id, generation, true).is_err());
        assert!(McpRemovalReview::prepare(&state, a.id, Some(Id::nil()), false).is_err());
        let review = McpRemovalReview::prepare(&state, a.id, generation, false).unwrap();
        let repeat = McpRemovalReview::prepare(&state, a.id, generation, false).unwrap();
        assert_ne!(review.id(), repeat.id());
        assert_eq!(review.server(), &a);
        assert!(review.current(&state, generation, false));
        assert!(!review.current(&state, generation, true));
        assert!(!review.current(&state, None, false));
        assert!(!review.current(&state, Some(Id::new_v4()), false));
        state.mcp_servers[0].endpoint = "http://127.0.0.1:3333/mcp".into();
        assert!(!review.current(&state, generation, false));
        state.mcp_servers[0] = a.clone();
        state.mcp_servers[1].name = "Unrelated locally edited".into();
        assert!(review.current(&state, generation, false));
        state.mcp_servers.push(a.clone());
        assert!(!review.current(&state, generation, false));
        assert!(McpRemovalReview::prepare(&state, a.id, generation, false).is_err());
        state.mcp_servers.retain(|s| s.id != a.id);
        assert!(!review.current(&state, generation, false));
        assert_eq!(state.mcp_servers[0].id, b.id);
    }
    #[test]
    fn atomic_failure_does_not_remove_records_and_exact_confirmation_commits_one() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let (mut state, a, b) = state();
        store.save(&state).unwrap();
        let before = std::fs::read(store.path()).unwrap();
        let generation = Some(Id::new_v4());
        for (wrong_id, changed_generation, busy, explicit) in [
            (true, false, false, true),
            (false, true, false, true),
            (false, false, true, true),
            (false, false, false, false),
        ] {
            let review = McpRemovalReview::prepare(&state, a.id, generation, false).unwrap();
            let id = if wrong_id { Id::new_v4() } else { review.id() };
            let current = if changed_generation {
                Some(Id::new_v4())
            } else {
                generation
            };
            assert!(
                store
                    .confirm_mcp_removal(&mut state, review, id, current, busy, explicit)
                    .is_err()
            );
            assert_eq!(state.mcp_servers, vec![a.clone(), b.clone()]);
            assert_eq!(std::fs::read(store.path()).unwrap(), before);
        }
        let review = McpRemovalReview::prepare(&state, a.id, generation, false).unwrap();
        let id = review.id();
        let unlocked = Store::new(store.path().to_owned());
        assert!(
            unlocked
                .confirm_mcp_removal(&mut state, review, id, generation, false, true)
                .is_err()
        );
        assert_eq!(state.mcp_servers, vec![a.clone(), b.clone()]);
        assert_eq!(std::fs::read(store.path()).unwrap(), before);
        let review = McpRemovalReview::prepare(&state, a.id, generation, false).unwrap();
        let id = review.id();
        state.mcp_servers[0].name = "Changed local name".into();
        assert!(
            store
                .confirm_mcp_removal(&mut state, review, id, generation, false, true)
                .is_err()
        );
        assert_eq!(std::fs::read(store.path()).unwrap(), before);
        state.mcp_servers[0] = a;
        let review =
            McpRemovalReview::prepare(&state, state.mcp_servers[0].id, None, false).unwrap();
        let id = review.id();
        store
            .confirm_mcp_removal(&mut state, review, id, None, false, true)
            .unwrap();
        assert_eq!(state.mcp_servers, vec![b.clone()]);
        assert_eq!(store.load().unwrap().mcp_servers, vec![b]);
    }
}

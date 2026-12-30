//! Explicit owner-gated native App-Server CLI. A separate durable journal
//! is committed before turn/start and after each observed event. No Calpico
//! transcript, implicit thread creation/resume, retry, or credential storage.
use crate::{
    Account, Adapter, Credentials, Error, Id, Provider, Result, Snapshot, Store,
    active_route::{RouteUse, WorkerRoutePin},
    dot_native::{NativeThreadTarget, NativeTurnDraft, NativeTurnEvent, NativeTurnObservation},
    dot_native_commit::NativeChallengeFinish,
    dot_native_journal::{NativeClaim, NativeMode},
    now_ms,
};
use std::{
    io::{BufRead, IsTerminal, Read, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use zeroize::Zeroizing;

pub const NATIVE_CLI_USAGE: &str = concat!(
    "conclavectl dot-native-thread-read <account-id> <native-thread-id> (direct owner; CONCLAVE_API_KEY)\n",
    "conclavectl dot-native-thread-start <account-id> <model> (interactive review, no retry)\n",
    "conclavectl dot-native-thread-resume <account-id> <native-thread-id> <model> (interactive review)\n",
    "conclavectl dot-native-turn <account-id> <native-thread-id> <existing-or-resume> <model> <effort> <prompt> (interactive review; private local journal)\n",
    "conclavectl dot-native-journal <account-id> [native-thread-id] (private local journal, no network)\n",
    "conclavectl dot-native-export-preview <account-id> <native-thread-id> <new-absolute-md-path> (private redacted Markdown + review hash; local only)\n",
    "conclavectl dot-native-export <account-id> <native-thread-id> <new-absolute-md-path> <approval-sha256> confirm-private-export (local only)\n",
    "conclavectl dot-native-forget <account-id> <record-id> confirm-delete (terminal local journal only)\n",
);

fn parse_id(raw: &str) -> Result<Id> {
    Id::parse_str(raw).map_err(|_| Error::Invalid("local UUID"))
}
fn valid_option(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}
fn account_for_native(state: &Snapshot, id: Id) -> Result<Account> {
    let a = state.active_account(id, RouteUse::Direct)?.account();
    a.validate()?;
    if a.provider != Provider::Dot || a.proxy.is_some() || a.dot_account_id.is_some() {
        return Err(Error::Unsupported);
    }
    crate::room_dispatch_fence::require_direct_write_idle(state, id)?;
    Ok(a.clone())
}
fn credential(active: &crate::active_route::ActiveAccount<'_>) -> Result<Zeroizing<String>> {
    let secret = active.cli_credential();
    Adapter::cred(active.account(), secret.as_ref().map(|s| s.as_str()))?;
    secret.ok_or(Error::MissingCredential)
}
fn confirm(action: &str, word: &str) -> Result<()> {
    if !std::io::stdin().is_terminal() || !std::io::stderr().is_terminal() {
        return Err(Error::Invalid(
            "native mutation requires interactive review",
        ));
    }
    eprintln!("{action}");
    eprint!("Type {word} to approve exactly one explicit operation: ");
    std::io::stderr().flush().map_err(|_| Error::Local)?;
    let mut line = String::new();
    std::io::stdin()
        .lock()
        .take(64)
        .read_line(&mut line)
        .map_err(|_| Error::Local)?;
    if !line.ends_with('\n') || line.trim_end_matches(['\r', '\n']) != word {
        return Err(Error::Cancelled);
    }
    Ok(())
}
fn print_json<T: serde::Serialize>(value: &T) -> Result<()> {
    serde_json::to_writer_pretty(std::io::stdout().lock(), value).map_err(|_| Error::Local)?;
    println!();
    Ok(())
}

struct ReviewedTurn<'a> {
    account: Account,
    thread: &'a str,
    mode: NativeMode,
    model: &'a str,
    effort: &'a str,
    prompt: &'a str,
}
impl<'a> ReviewedTurn<'a> {
    fn new(
        state: &Snapshot,
        id: Id,
        thread: &'a str,
        mode: NativeMode,
        model: &'a str,
        effort: &'a str,
        prompt: &'a str,
    ) -> Result<Self> {
        let account = account_for_native(state, id)?;
        // Validate the exact review parameters before any network or journal mutation.
        NativeTurnDraft::new(
            NativeThreadTarget::new(&account, thread)?,
            model,
            effort,
            prompt,
        )?;
        Ok(Self {
            account,
            thread,
            mode,
            model,
            effort,
            prompt,
        })
    }
    fn review(&self) -> Result<()> {
        confirm(
            &format!(
                "Send exactly one native text turn for account {:?} ({}), authenticated default App-Server route, native thread {:?}, mode {:?}, model {:?}, effort {:?}. No Calpico fallback.\nPrompt (escaped): {:?}\nAn interrupted connection may leave an unknown remote outcome; do not automatically resend.",
                self.account.name,
                self.account.id,
                self.thread,
                self.mode,
                self.model,
                self.effort,
                self.prompt
            ),
            "TURN",
        )
    }
}
struct TurnExecution {
    id: Id,
    remote_error: Option<Error>,
}

fn commit_candidate(state: &mut Snapshot, store: &Store, candidate: Snapshot) -> Result<()> {
    store.save(&candidate)?;
    *state = candidate;
    Ok(())
}

/// One synchronous native CLI operation owns one exact in-memory worker
/// lease. Capture literal credential and route before operation admission.
struct NativeCliWorker {
    credentials: Credentials,
    pin: WorkerRoutePin,
    lease: Arc<AtomicBool>,
    secret: Zeroizing<String>,
}

impl NativeCliWorker {
    fn capture(state: &Snapshot, account: &Account, secret: &str) -> Result<Self> {
        if secret.trim().is_empty() {
            return Err(Error::MissingCredential);
        }
        if secret.trim() != secret {
            return Err(Error::Invalid("credential"));
        }
        let mut credentials = Credentials::default();
        credentials.set(account.id, secret.to_owned())?;
        let pin = WorkerRoutePin::capture(state, &credentials, account.id, RouteUse::Direct)?;
        if pin.account() != account {
            return Err(Error::Conflict);
        }
        let secret = pin
            .credential(state, &credentials)?
            .ok_or(Error::MissingCredential)?;
        let lease = pin.cancellation();
        Ok(Self {
            credentials,
            pin,
            lease,
            secret,
        })
    }

    fn require_current(
        &self,
        state: &Snapshot,
        account: &Account,
        cancel: &AtomicBool,
    ) -> Result<()> {
        if self.pin.account() != account || !std::ptr::eq(cancel, self.lease.as_ref()) {
            return Err(Error::Conflict);
        }
        self.pin
            .require_current_callback(state, &self.credentials, Some(&self.lease))
    }
}

/// An explicit manual native thread operation has no local turn claim.
/// Only the actual first-party upgrade marker may pause future schedules;
/// preserve the original typed error even when that local pause fails.
fn execute_native_thread_operation<T>(
    state: &mut Snapshot,
    store: &Store,
    worker: &NativeCliWorker,
    invoke: impl FnOnce(&Account, &str, &AtomicBool) -> Result<T>,
) -> Result<T> {
    let account = worker.pin.account();
    worker.require_current(state, account, &worker.lease)?;
    let result = invoke(account, worker.secret.as_str(), &worker.lease);
    if let Err(error @ Error::DotChallenge) = &result {
        match store.pause_dot_challenge_schedules(
            state,
            &worker.credentials,
            &worker.pin,
            Some(&worker.lease),
            error,
        ) {
            Ok(0) => eprintln!(
                "Dot challenge reported; this account has no enabled future schedules. No retry."
            ),
            Ok(_) => eprintln!(
                "Dot challenge reported; future enabled schedules for this account were paused. No retry."
            ),
            Err(_) => eprintln!(
                "Dot challenge reported; schedule pause not saved. Manually pause this account's enabled schedules before running scheduled work. Complete verification on the official ChatGPT site if requested. No retry."
            ),
        }
    }
    result
}

/// Generic boundary for fixture tests: production supplies only the exact
/// native adapter methods passed to this one-shot dispatcher. Never exports
/// a reusable send callback or reloads an old claim.
#[cfg(test)]
fn execute_turn(
    state: &mut Snapshot,
    store: &Store,
    reviewed: &ReviewedTurn<'_>,
    cancel: &AtomicBool,
    on_claim: impl FnOnce(Id),
    invoke: impl FnOnce(
        &Account,
        &NativeClaim,
        &AtomicBool,
        &mut dyn FnMut(NativeTurnEvent),
    ) -> Result<NativeTurnObservation>,
) -> Result<TurnExecution> {
    execute_turn_scoped(state, store, reviewed, cancel, None, on_claim, invoke)
}

fn execute_turn_scoped(
    state: &mut Snapshot,
    store: &Store,
    reviewed: &ReviewedTurn<'_>,
    cancel: &AtomicBool,
    worker: Option<&NativeCliWorker>,
    on_claim: impl FnOnce(Id),
    invoke: impl FnOnce(
        &Account,
        &NativeClaim,
        &AtomicBool,
        &mut dyn FnMut(NativeTurnEvent),
    ) -> Result<NativeTurnObservation>,
) -> Result<TurnExecution> {
    if cancel.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    if account_for_native(state, reviewed.account.id)? != reviewed.account {
        return Err(Error::Conflict);
    }
    #[cfg(not(test))]
    if worker.is_none() {
        return Err(Error::Conflict);
    }
    if let Some(worker) = worker {
        worker.require_current(state, &reviewed.account, cancel)?;
    }
    // No transport if this atomic claim fails.
    let claim = store.claim_native_turn(
        state,
        crate::dot_native_commit::NativeClaimSpec {
            account: &reviewed.account,
            thread: reviewed.thread,
            mode: reviewed.mode,
            model: reviewed.model,
            effort: reviewed.effort,
            prompt: reviewed.prompt,
        },
        now_ms(),
    )?;
    let id = claim.id();
    let target = claim.draft().target().clone();
    on_claim(id);
    let mut persistence_error = None;
    let result = invoke(&reviewed.account, &claim, cancel, &mut |event| {
        if persistence_error.is_some() {
            return;
        }
        let update =
            store.commit_native_event(state, &reviewed.account, id, &target, event, now_ms());
        if let Err(e) = update {
            persistence_error = Some(e);
            // The same-socket native adapter may request one interrupt if
            // already accepted; never initiate a second turn to recover.
            cancel.store(true, Ordering::Release);
        }
    });
    if matches!(&result, Err(Error::DotChallenge)) {
        // A first-party HTTP upgrade challenge can only precede all events.
        // Do not route this actual marker through the generic completion or
        // recovery save, including after a failed exact durable prior check.
        let completion = (|| -> Result<()> {
            if let Some(error) = persistence_error.take() {
                return Err(error);
            }
            let worker = worker.ok_or(Error::Conflict)?;
            worker.require_current(state, &reviewed.account, cancel)?;
            store.commit_native_challenge_finish(
                state,
                &worker.credentials,
                &worker.pin,
                Some(&worker.lease),
                NativeChallengeFinish {
                    claim: &claim,
                    result: &result,
                    now: now_ms(),
                },
            )?;
            Ok(())
        })();
        if completion.is_ok() {
            eprintln!(
                "Dot challenge reported; future enabled schedules for this account were paused. No retry."
            );
        } else {
            eprintln!(
                "Dot challenge reported; schedule pause not saved. Manually pause this account's enabled schedules before running scheduled work. Complete verification on the official ChatGPT site if requested. No retry."
            );
        }
        completion?;
        return Ok(TurnExecution {
            id,
            remote_error: result.err(),
        });
    }
    if let Some(e) = persistence_error {
        // Preserve any last durable evidence, classify remaining active
        // claim unknown if possible. A failed save still leaves restart
        // recovery to classify the previous durable active claim.
        let _ = store.mark_native_unknown(state, id, &target, now_ms());
        return Err(e);
    }
    // Keep original error for CLI exit status. Journal interprets any error
    // conservatively unless an exact terminal interrupt event was saved.
    let (journal_result, error) = match result {
        Ok(out) => (Ok(out), None),
        Err(e) => (Err(Error::Transport), Some(e)),
    };
    // The adapter returns Cancelled after exact terminal interrupt statuses.
    let journal_result = if matches!(error, Some(Error::Cancelled)) {
        Err(Error::Cancelled)
    } else {
        journal_result
    };
    if let Err(e) = store.commit_native_finish(
        state,
        &reviewed.account,
        id,
        &target,
        journal_result,
        now_ms(),
    ) {
        let _ = store.mark_native_unknown(state, id, &target, now_ms());
        return Err(e);
    }
    Ok(TurnExecution {
        id,
        remote_error: error,
    })
}

/// Test-only bridge into the actual CLI one-shot persistence orchestration.
/// Production never exposes a fixture endpoint or alternate transport.
#[cfg(test)]
pub(crate) fn execute_native_fixture(
    state: &mut Snapshot,
    store: &Store,
    id: Id,
    mode: NativeMode,
    cancel: &AtomicBool,
    on_claim: impl FnOnce(Id),
    invoke: impl FnOnce(
        &Account,
        &NativeClaim,
        &AtomicBool,
        &mut dyn FnMut(NativeTurnEvent),
    ) -> Result<NativeTurnObservation>,
) -> Result<(Id, Option<Error>)> {
    let reviewed = ReviewedTurn::new(
        state,
        id,
        "th-native",
        mode,
        "gpt-6-astra",
        "medium",
        "hello",
    )?;
    let run = execute_turn(state, store, &reviewed, cancel, on_claim, invoke)?;
    Ok((run.id, run.remote_error))
}

/// Handle only the explicit native command namespace. Unknown native commands
/// fail instead of falling through into any other provider or Calpico path.
pub fn handle_native_cli(state: &mut Snapshot, store: &Store, args: &[&str]) -> Result<bool> {
    if !args.first().is_some_and(|s| s.starts_with("dot-native-")) {
        return Ok(false);
    }
    match args {
        ["dot-native-thread-read", raw, thread] => {
            let a = account_for_native(state, parse_id(raw)?)?;
            let target = NativeThreadTarget::new(&a, thread)?;
            let active = state.active_account_for(&a, RouteUse::Direct)?;
            let secret = credential(&active)?;
            let worker = NativeCliWorker::capture(state, &a, secret.as_str())?;
            let adapter = worker.pin.adapter()?;
            let observation = execute_native_thread_operation(
                state,
                store,
                &worker,
                |account, secret, cancel| {
                    adapter.dot_native_thread_read(account, Some(secret), &target, cancel)
                },
            )?;
            print_json(&observation)?;
        }
        ["dot-native-thread-start", raw, model] => {
            let a = account_for_native(state, parse_id(raw)?)?;
            if !valid_option(model, 160) {
                return Err(Error::Invalid("native model"));
            }
            confirm(
                &format!(
                    "Create one new native thread for account {:?} ({}), default App-Server route, model {:?}. If acknowledgement is lost a remote thread may exist; no automatic retry.",
                    a.name, a.id, model
                ),
                "CREATE",
            )?;
            let active = state.active_account_for(&a, RouteUse::Direct)?;
            let secret = credential(&active)?;
            let worker = NativeCliWorker::capture(state, &a, secret.as_str())?;
            let adapter = worker.pin.adapter()?;
            let observation = execute_native_thread_operation(
                state,
                store,
                &worker,
                |account, secret, cancel| {
                    adapter.dot_native_thread_start(account, Some(secret), model, cancel)
                },
            )
            .inspect_err(|_| {
                eprintln!("Native thread creation not confirmed; do not automatically retry.")
            })?;
            print_json(&observation)?;
        }
        ["dot-native-thread-resume", raw, thread, model] => {
            let a = account_for_native(state, parse_id(raw)?)?;
            let target = NativeThreadTarget::new(&a, thread)?;
            if !valid_option(model, 160) {
                return Err(Error::Invalid("native model"));
            }
            confirm(
                &format!(
                    "Resume exact existing native thread {:?} for account {:?} ({}), default App-Server route, model {:?}. No thread creation or message send.",
                    thread, a.name, a.id, model
                ),
                "RESUME",
            )?;
            let active = state.active_account_for(&a, RouteUse::Direct)?;
            let secret = credential(&active)?;
            let worker = NativeCliWorker::capture(state, &a, secret.as_str())?;
            let adapter = worker.pin.adapter()?;
            let observation = execute_native_thread_operation(
                state,
                store,
                &worker,
                |account, secret, cancel| {
                    adapter.dot_native_thread_resume(account, Some(secret), &target, model, cancel)
                },
            )?;
            print_json(&observation)?;
        }
        ["dot-native-turn", raw, thread, mode, model, effort, prompt] => {
            let mode = match *mode {
                "existing" => NativeMode::ExistingThread,
                "resume" => NativeMode::ExplicitResume,
                _ => return Err(Error::Invalid("native turn mode")),
            };
            let reviewed =
                ReviewedTurn::new(state, parse_id(raw)?, thread, mode, model, effort, prompt)?;
            reviewed.review()?;
            let active = state.active_account_for(&reviewed.account, RouteUse::Direct)?;
            let secret = credential(&active)?;
            let worker = NativeCliWorker::capture(state, &reviewed.account, secret.as_str())?;
            let adapter = worker.pin.adapter()?;
            let run = execute_turn_scoped(
                state,
                store,
                &reviewed,
                &worker.lease,
                Some(&worker),
                |id| eprintln!("Durable native claim {id}; no automatic retry."),
                |a, claim, cancel, event| match claim.mode() {
                    NativeMode::ExistingThread => adapter.dot_native_turn(
                        a,
                        Some(worker.secret.as_str()),
                        claim.draft(),
                        cancel,
                        event,
                    ),
                    NativeMode::ExplicitResume => adapter.dot_native_turn_resumed(
                        a,
                        Some(worker.secret.as_str()),
                        claim.draft(),
                        cancel,
                        event,
                    ),
                },
            )?;
            print_json(state.native_journal.get(run.id)?)?;
            if let Some(e) = run.remote_error {
                eprintln!(
                    "Native turn ended with an error; inspect the persisted journal status, never assume it was not delivered."
                );
                return Err(e);
            }
        }
        ["dot-native-journal", raw] | ["dot-native-journal", raw, _] => {
            let id = parse_id(raw)?;
            state.require_direct_owner(id)?;
            if state.account(id)?.provider != Provider::Dot {
                return Err(Error::Unsupported);
            }
            let thread = args.get(2).copied();
            if thread.is_some_and(|s| !crate::dot::valid_id(s)) {
                return Err(Error::Invalid("native thread ID"));
            }
            let records: Vec<_> = state
                .native_journal
                .records()
                .iter()
                .filter(|r| r.account() == id && thread.is_none_or(|t| r.thread() == t))
                .collect();
            print_json(&records)?;
        }
        ["dot-native-export-preview", raw, thread, path] => {
            let plan = crate::dot_native_export::NativeExportPlan::prepare(
                state,
                parse_id(raw)?,
                thread,
                std::path::Path::new(path),
            )?;
            print_json(
                &serde_json::json!({"summary":plan.summary(),"approval_sha256":plan.approval_sha256(),"redacted_markdown":plan.markdown()}),
            )?;
        }
        [
            "dot-native-export",
            raw,
            thread,
            path,
            approval,
            "confirm-private-export",
        ] => {
            let plan = crate::dot_native_export::NativeExportPlan::prepare(
                state,
                parse_id(raw)?,
                thread,
                std::path::Path::new(path),
            )?;
            plan.save_reviewed(state, approval)?;
            print_json(&plan.summary())?;
        }
        ["dot-native-forget", raw, record, "confirm-delete"] => {
            let id = parse_id(raw)?;
            let record = parse_id(record)?;
            let mut candidate = state.clone();
            candidate.remove_native_journal_record(id, record)?;
            commit_candidate(state, store, candidate)?;
        }
        _ => return Err(Error::Invalid("native CLI command; see usage")),
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        RoomMode,
        dot_native::{NativeInterruptStatus, NativeMessageObservation},
        dot_native_journal::{InterruptProgress, NativeState},
    };
    fn fixture() -> (tempfile::TempDir, Store, Snapshot, Id) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("state.json")).lock().unwrap();
        let mut state = Snapshot::default();
        let mut a = Account::new(
            "fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            Provider::Dot.default_model(),
        )
        .unwrap();
        a.remote_profile = Some("profile-fixture".into());
        a.remote_room = Some("room-fixture".into());
        let id = a.id;
        state.add_account(a).unwrap();
        store.save(&state).unwrap();
        (dir, store, state, id)
    }
    fn raw(store: &Store) -> Snapshot {
        serde_json::from_slice(&std::fs::read(store.path()).unwrap()).unwrap()
    }
    fn review(state: &Snapshot, id: Id, mode: NativeMode) -> ReviewedTurn<'static> {
        ReviewedTurn::new(
            state,
            id,
            "native-thread",
            mode,
            "fixture-model",
            "medium",
            "local fixture prompt",
        )
        .unwrap()
    }
    #[test]
    fn native_claim_refuses_pending_remote_alias_without_blocking_own_completion() {
        use crate::{Delivery, Message, Role, dot_native_commit::NativeClaimSpec};
        let claim = |store: &Store, state: &mut Snapshot, account: &Account| {
            store.claim_native_turn(
                state,
                NativeClaimSpec {
                    account,
                    thread: "fixture-native-thread",
                    mode: NativeMode::ExistingThread,
                    model: "fixture-model",
                    effort: "medium",
                    prompt: "synthetic local claim",
                },
                100,
            )
        };
        for shared_profile in [true, false] {
            let (_dir, store, mut state, id) = fixture();
            let a = state.account(id).unwrap().clone();
            let mut b = a.clone();
            b.id = Id::new_v4();
            b.name = "Alias".into();
            if shared_profile {
                b.remote_room = Some("other-room".into());
            } else {
                b.remote_profile = Some("other-profile".into());
            }
            let mut other = b.clone();
            other.id = Id::new_v4();
            other.name = "Independent".into();
            other.remote_room = Some("independent-room".into());
            other.remote_profile = Some("independent-profile".into());
            state.add_account(b.clone()).unwrap();
            state.add_account(other.clone()).unwrap();
            state.validate().unwrap();
            store.save(&state).unwrap();
            let sending = Message::new(
                Role::User,
                "synthetic DM claim".into(),
                None,
                Delivery::Sending,
            )
            .unwrap();
            let mid = sending.id;
            store
                .claim_dot_text_message(&mut state, id, sending)
                .unwrap();
            let refused = |state: &mut Snapshot| {
                let before = serde_json::to_vec(state).unwrap();
                let disk = std::fs::read(store.path()).unwrap();
                assert!(matches!(claim(&store, state, &b), Err(Error::Conflict)));
                assert!(matches!(
                    account_for_native(state, b.id),
                    Err(Error::Conflict)
                ));
                assert_eq!(serde_json::to_vec(state).unwrap(), before);
                assert_eq!(std::fs::read(store.path()).unwrap(), disk);
            };
            // Reciprocal to the existing ordinary DM direct alias fence.
            refused(&mut state);
            // A distinct remote identity may still claim and interrupt.
            let independent = claim(&store, &mut state, &other).unwrap();
            let target = NativeThreadTarget::new(&other, "fixture-native-thread").unwrap();
            store
                .commit_native_event(
                    &mut state,
                    &other,
                    independent.id(),
                    &target,
                    NativeTurnEvent::Accepted {
                        turn_id: "fixture-turn".into(),
                    },
                    101,
                )
                .unwrap();
            for (now, status) in [
                (102, NativeInterruptStatus::RequestSent),
                (103, NativeInterruptStatus::Acknowledged),
                (104, NativeInterruptStatus::ConfirmedInterrupted),
            ] {
                store
                    .commit_native_event(
                        &mut state,
                        &other,
                        independent.id(),
                        &target,
                        NativeTurnEvent::InterruptStatus {
                            turn_id: "fixture-turn".into(),
                            status,
                        },
                        now,
                    )
                    .unwrap();
            }
            assert_eq!(
                state.native_journal.get(independent.id()).unwrap().state(),
                NativeState::Interrupted
            );
            state.transition(id, mid, Delivery::Unknown).unwrap();
            store.save(&state).unwrap();
            assert!(account_for_native(&state, b.id).is_ok());
            // A persisted legacy Pending row survives Store's restart
            // recovery; it is still a blocker, unlike terminal Unknown.
            let legacy =
                Message::new(Role::User, "legacy pending".into(), None, Delivery::Pending).unwrap();
            let legacy_id = state.append(id, legacy).unwrap();
            store.save(&state).unwrap();
            state = store.load().unwrap();
            refused(&mut state);
            state
                .transition(id, legacy_id, Delivery::Cancelled)
                .unwrap();
            store.save(&state).unwrap();
            let native = claim(&store, &mut state, &b).unwrap();
            let target = NativeThreadTarget::new(&b, "fixture-native-thread").unwrap();
            assert!(account_for_native(&state, b.id).is_err());
            store
                .commit_native_event(
                    &mut state,
                    &b,
                    native.id(),
                    &target,
                    NativeTurnEvent::Accepted {
                        turn_id: "accepted-alias".into(),
                    },
                    105,
                )
                .unwrap();
            // Native admission must not be reused for active callbacks.
            assert_eq!(
                store
                    .commit_native_finish(
                        &mut state,
                        &b,
                        native.id(),
                        &target,
                        Err(Error::Transport),
                        106
                    )
                    .unwrap(),
                NativeState::Unknown
            );
            assert!(account_for_native(&state, b.id).is_ok());
            assert!(account_for_native(&state, a.id).is_ok());
            // Both lifecycle and group gates remain unchanged.
            let room = state
                .create_owned_room("Group", vec![other.id], RoomMode::Manual)
                .unwrap();
            assert!(claim(&store, &mut state, &other).is_err());
            state.remove_owned_member(room, other.id).unwrap();
            let keys = crate::Credentials::default();
            let protected = std::collections::BTreeSet::new();
            let review = crate::account_lifecycle::LifecycleReview::prepare(
                &state,
                &keys,
                other.id,
                crate::account_lifecycle::LifecycleState::Archived,
                &protected,
            )
            .unwrap();
            let review_id = review.id();
            store
                .confirm_account_lifecycle(&mut state, &keys, review, review_id, &protected)
                .unwrap();
            assert!(claim(&store, &mut state, &other).is_err());
            assert!(account_for_native(&state, other.id).is_err());
        }
    }

    #[test]
    fn claim_and_each_event_are_on_disk_before_next_transport_step() {
        let (_dir, store, mut state, id) = fixture();
        let reviewed = review(&state, id, NativeMode::ExplicitResume);
        let cancel = AtomicBool::new(false);
        let run = execute_turn(
            &mut state,
            &store,
            &reviewed,
            &cancel,
            |claim| {
                assert_eq!(
                    raw(&store).native_journal.get(claim).unwrap().state(),
                    NativeState::Claimed
                )
            },
            |account, claim, _, event| {
                assert_eq!(account.id, id);
                assert_eq!(claim.mode(), NativeMode::ExplicitResume);
                assert_eq!(
                    raw(&store).native_journal.get(claim.id()).unwrap().state(),
                    NativeState::Claimed
                );
                event(NativeTurnEvent::Accepted {
                    turn_id: "turn".into(),
                });
                let persisted = raw(&store);
                assert_eq!(
                    persisted.native_journal.get(claim.id()).unwrap().state(),
                    NativeState::Accepted
                );
                assert_eq!(
                    persisted
                        .native_journal
                        .get(claim.id())
                        .unwrap()
                        .remote_turn_id(),
                    Some("turn")
                );
                assert!(persisted.messages(id).is_empty());
                event(NativeTurnEvent::Message(NativeMessageObservation {
                    item_id: "reply".into(),
                    text: "part".into(),
                }));
                assert_eq!(
                    raw(&store)
                        .native_journal
                        .get(claim.id())
                        .unwrap()
                        .messages()[0]
                        .text,
                    "part"
                );
                Ok(NativeTurnObservation {
                    target: claim.draft().target().clone(),
                    turn_id: "turn".into(),
                    messages: vec![NativeMessageObservation {
                        item_id: "reply".into(),
                        text: "part final".into(),
                    }],
                    tools: vec![],
                })
            },
        )
        .unwrap();
        assert!(run.remote_error.is_none());
        let persisted = store.load().unwrap();
        let row = persisted.native_journal.get(run.id).unwrap();
        assert_eq!(row.state(), NativeState::Completed);
        assert_eq!(row.messages()[0].text, "part final");
        assert!(persisted.messages(id).is_empty());
        assert!(persisted.schedules.is_empty());
    }
    #[test]
    fn failed_claim_never_dispatches_and_event_failure_consumes_claim_unknown() {
        let (_dir, store, mut state, id) = fixture();
        let reviewed = review(&state, id, NativeMode::ExistingThread);
        let backup = store.path().with_extension("backup");
        std::fs::rename(store.path(), &backup).unwrap();
        std::fs::create_dir(store.path()).unwrap();
        let cancel = AtomicBool::new(false);
        assert!(
            execute_turn(
                &mut state,
                &store,
                &reviewed,
                &cancel,
                |_| panic!("claim cannot succeed"),
                |_, _, _, _| panic!("transport cannot run")
            )
            .is_err()
        );
        assert!(state.native_journal.is_empty());
        std::fs::remove_dir(store.path()).unwrap();
        std::fs::rename(&backup, store.path()).unwrap();
        let result = execute_turn(
            &mut state,
            &store,
            &reviewed,
            &cancel,
            |_| {},
            |_, claim, cancel, event| {
                event(NativeTurnEvent::Accepted {
                    turn_id: "turn".into(),
                });
                assert_eq!(
                    raw(&store).native_journal.get(claim.id()).unwrap().state(),
                    NativeState::Accepted
                );
                event(NativeTurnEvent::Accepted {
                    turn_id: "different".into(),
                });
                assert!(cancel.load(Ordering::Acquire));
                event(NativeTurnEvent::Message(NativeMessageObservation {
                    item_id: "ignored".into(),
                    text: "ignored".into(),
                }));
                Err(Error::Cancelled)
            },
        );
        assert!(result.is_err());
        let persisted = store.load().unwrap();
        let row = &persisted.native_journal.records()[0];
        assert_eq!(row.state(), NativeState::Unknown);
        assert_eq!(row.remote_turn_id(), Some("turn"));
        assert!(row.messages().is_empty());
        assert!(!persisted.native_journal.active_account(id));
        assert_eq!(persisted.native_journal.records().len(), 1);
    }
    #[test]
    fn cancel_ack_only_vs_exact_interrupt_terminal_are_persisted_without_replay() {
        for terminal in [false, true] {
            let (_dir, store, mut state, id) = fixture();
            let reviewed = review(&state, id, NativeMode::ExistingThread);
            let run = execute_turn(
                &mut state,
                &store,
                &reviewed,
                &AtomicBool::new(false),
                |_| {},
                |_, claim, _, event| {
                    event(NativeTurnEvent::Accepted {
                        turn_id: "turn".into(),
                    });
                    event(NativeTurnEvent::InterruptStatus {
                        turn_id: "turn".into(),
                        status: NativeInterruptStatus::RequestSent,
                    });
                    event(NativeTurnEvent::InterruptStatus {
                        turn_id: "turn".into(),
                        status: NativeInterruptStatus::Acknowledged,
                    });
                    assert_eq!(
                        raw(&store)
                            .native_journal
                            .get(claim.id())
                            .unwrap()
                            .interrupt(),
                        InterruptProgress::Acknowledged
                    );
                    if terminal {
                        event(NativeTurnEvent::InterruptStatus {
                            turn_id: "turn".into(),
                            status: NativeInterruptStatus::ConfirmedInterrupted,
                        });
                        assert_eq!(
                            raw(&store).native_journal.get(claim.id()).unwrap().state(),
                            NativeState::Interrupted
                        );
                    }
                    Err(Error::Cancelled)
                },
            )
            .unwrap();
            assert!(matches!(run.remote_error, Some(Error::Cancelled)));
            let persisted = store.load().unwrap();
            assert_eq!(
                persisted.native_journal.get(run.id).unwrap().state(),
                if terminal {
                    NativeState::Interrupted
                } else {
                    NativeState::Unknown
                }
            );
            assert_eq!(persisted.native_journal.records().len(), 1);
        }
    }
    #[test]
    fn direct_owner_and_exact_route_preflight_block_mutations_and_reads() {
        let (_dir, store, mut state, id) = fixture();
        assert!(
            ReviewedTurn::new(
                &state,
                id,
                "room-fixture",
                NativeMode::ExistingThread,
                "m",
                "low",
                "text"
            )
            .is_err()
        );
        state
            .create_owned_room("group", vec![id], RoomMode::Manual)
            .unwrap();
        store.save(&state).unwrap();
        let account = id.to_string();
        assert!(matches!(
            handle_native_cli(
                &mut state,
                &store,
                &["dot-native-thread-read", &account, "native-thread"]
            ),
            Err(Error::Conflict)
        ));
        assert!(matches!(
            handle_native_cli(
                &mut state,
                &store,
                &[
                    "dot-native-turn",
                    &account,
                    "native-thread",
                    "existing",
                    "m",
                    "low",
                    "text"
                ]
            ),
            Err(Error::Conflict)
        ));
        assert!(state.native_journal.is_empty());
        assert!(!handle_native_cli(&mut state, &store, &["status"]).unwrap());
        assert!(handle_native_cli(&mut state, &store, &["dot-native-unrecognized"]).is_err());
    }

    #[test]
    fn scoped_cli_native_challenge_exact_prior_or_no_legacy_fallback() {
        use crate::schedule::Schedule;
        for mode in [NativeMode::ExistingThread, NativeMode::ExplicitResume] {
            for case in [
                "current",
                "generic403",
                "stale-disk",
                "accepted-marker",
                "event-error-marker",
            ] {
                let (_dir, store, mut state, id) = fixture();
                let account = state.account(id).unwrap().clone();
                let mut other = account.clone();
                other.id = Id::new_v4();
                other.remote_room = Some("other-room-fixture".into());
                state.add_account(other.clone()).unwrap();
                let first = state
                    .add_schedule(
                        Schedule::new(account.clone(), "first", "prompt", 0, 1, Some(10)).unwrap(),
                    )
                    .unwrap();
                let second = state
                    .add_schedule(Schedule::new(other, "second", "prompt", 0, 1, Some(10)).unwrap())
                    .unwrap();
                store.save(&state).unwrap();
                let reviewed = review(&state, id, mode);
                let worker =
                    NativeCliWorker::capture(&state, &account, "synthetic-native-cli-token")
                        .unwrap();
                let mut called = 0;
                let mut durable_before = Vec::new();
                let run = execute_turn_scoped(
                    &mut state,
                    &store,
                    &reviewed,
                    &worker.lease,
                    Some(&worker),
                    |_| {},
                    |actual, claim, cancel, event| {
                        called += 1;
                        assert_eq!(actual, &account);
                        assert_eq!(worker.secret.as_str(), "synthetic-native-cli-token");
                        assert!(std::ptr::eq(cancel, worker.lease.as_ref()));
                        assert_eq!(
                            raw(&store).native_journal.get(claim.id()).unwrap().state(),
                            NativeState::Claimed
                        );
                        if matches!(case, "accepted-marker" | "event-error-marker") {
                            event(NativeTurnEvent::Accepted {
                                turn_id: "turn-fixture".into(),
                            });
                            event(NativeTurnEvent::Message(NativeMessageObservation {
                                item_id: "item".into(),
                                text: "durable evidence".into(),
                            }));
                            if case == "event-error-marker" {
                                event(NativeTurnEvent::Accepted {
                                    turn_id: "different".into(),
                                });
                                assert!(cancel.load(Ordering::Acquire));
                            }
                        }
                        if case == "stale-disk" {
                            let mut disk = raw(&store);
                            disk.schedules
                                .iter_mut()
                                .find(|s| s.id == first)
                                .unwrap()
                                .name = "external fixture".into();
                            std::fs::write(store.path(), serde_json::to_vec(&disk).unwrap())
                                .unwrap();
                        }
                        durable_before = std::fs::read(store.path()).unwrap();
                        Err(if case == "generic403" {
                            Error::Http(403)
                        } else {
                            Error::DotChallenge
                        })
                    },
                );
                assert_eq!(called, 1);
                match case {
                    "current" => assert!(matches!(
                        run.unwrap().remote_error,
                        Some(Error::DotChallenge)
                    )),
                    "generic403" => {
                        assert!(matches!(run.unwrap().remote_error, Some(Error::Http(403))))
                    }
                    _ => {
                        assert!(matches!(run, Err(Error::Conflict)));
                        assert_eq!(std::fs::read(store.path()).unwrap(), durable_before);
                    }
                }
                let disk = raw(&store);
                let row = &disk.native_journal.records()[0];
                assert_eq!(
                    row.state(),
                    match case {
                        "current" | "generic403" => NativeState::Unknown,
                        "accepted-marker" | "event-error-marker" => NativeState::Accepted,
                        _ => NativeState::Claimed,
                    }
                );
                if matches!(case, "accepted-marker" | "event-error-marker") {
                    assert_eq!(row.messages()[0].text, "durable evidence");
                }
                assert_eq!(
                    disk.schedules
                        .iter()
                        .find(|s| s.id == first)
                        .unwrap()
                        .next_at_ms
                        .is_some(),
                    case != "current"
                );
                assert!(
                    disk.schedules
                        .iter()
                        .find(|s| s.id == second)
                        .unwrap()
                        .next_at_ms
                        .is_some()
                );
                assert!(disk.messages(id).is_empty());
                assert!(
                    !String::from_utf8(std::fs::read(store.path()).unwrap())
                        .unwrap()
                        .contains("synthetic-native-cli-token")
                );
            }
        }
    }

    #[test]
    fn scoped_cli_native_foreign_cancel_or_invalid_credential_cannot_claim() {
        let (_dir, store, mut state, id) = fixture();
        let account = state.account(id).unwrap().clone();
        let reviewed = review(&state, id, NativeMode::ExistingThread);
        let before = std::fs::read(store.path()).unwrap();
        for invalid in ["", " ", " padded", "token\n"] {
            assert!(NativeCliWorker::capture(&state, &account, invalid).is_err());
        }
        let worker =
            NativeCliWorker::capture(&state, &account, "synthetic-native-cli-token").unwrap();
        let false_lease = AtomicBool::new(false);
        assert!(matches!(
            execute_turn_scoped(
                &mut state,
                &store,
                &reviewed,
                &false_lease,
                Some(&worker),
                |_| panic!("must not claim"),
                |_, _, _, _| panic!("must not send"),
            ),
            Err(Error::Conflict)
        ));
        assert_eq!(std::fs::read(store.path()).unwrap(), before);
        assert!(state.native_journal.is_empty());
    }

    #[test]
    fn manual_native_thread_marker_pause_is_exact_and_preserves_original_error() {
        use crate::{dot_native::NativeThreadObservation, schedule::Schedule};
        for case in [
            "challenge",
            "generic403",
            "success",
            "zero",
            "stale-disk",
            "zero-stale",
        ] {
            let (_dir, store, mut state, id) = fixture();
            let account = state.account(id).unwrap().clone();
            let mut other = account.clone();
            other.id = Id::new_v4();
            other.remote_room = Some("fixture-other-room".into());
            state.add_account(other.clone()).unwrap();
            let first = state
                .add_schedule(
                    Schedule::new(account.clone(), "first", "prompt", 0, 1, Some(10)).unwrap(),
                )
                .unwrap();
            let second = state
                .add_schedule(Schedule::new(other, "second", "prompt", 0, 1, Some(10)).unwrap())
                .unwrap();
            if case.starts_with("zero") {
                state.pause_schedule(first).unwrap();
            }
            store.save(&state).unwrap();
            let worker =
                NativeCliWorker::capture(&state, &account, "synthetic-native-manual-token")
                    .unwrap();
            let before = std::fs::read(store.path()).unwrap();
            let mut external_bytes = Vec::new();
            let mut calls = 0;
            let result = execute_native_thread_operation(
                &mut state,
                &store,
                &worker,
                |captured, secret, cancel| {
                    calls += 1;
                    assert_eq!(captured, &account);
                    assert_eq!(secret, "synthetic-native-manual-token");
                    assert!(std::ptr::eq(cancel, worker.lease.as_ref()));
                    assert!(!cancel.load(Ordering::Acquire));
                    if case.ends_with("stale") || case == "stale-disk" {
                        let mut disk = raw(&store);
                        disk.schedules
                            .iter_mut()
                            .find(|s| s.id == first)
                            .unwrap()
                            .name = "external fixture".into();
                        external_bytes = serde_json::to_vec(&disk).unwrap();
                        std::fs::write(store.path(), &external_bytes).unwrap();
                    }
                    match case {
                        "generic403" => Err(Error::Http(403)),
                        "success" => Ok(NativeThreadObservation {
                            target: NativeThreadTarget::new(captured, "fixture-native-thread")
                                .unwrap(),
                            status: "idle".into(),
                        }),
                        _ => Err(Error::DotChallenge),
                    }
                },
            );
            assert_eq!(calls, 1);
            match case {
                "generic403" => assert!(matches!(result, Err(Error::Http(403)))),
                "success" => assert_eq!(result.unwrap().status, "idle"),
                _ => assert!(matches!(result, Err(Error::DotChallenge))),
            }
            let bytes = std::fs::read(store.path()).unwrap();
            if case.ends_with("stale") || case == "stale-disk" {
                assert_eq!(bytes, external_bytes, "{case}");
            } else if case != "challenge" {
                assert_eq!(bytes, before, "{case}");
            }
            let durable: Snapshot = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(
                durable
                    .schedules
                    .iter()
                    .find(|s| s.id == first)
                    .unwrap()
                    .next_at_ms
                    .is_some(),
                !matches!(case, "challenge" | "zero" | "zero-stale")
            );
            assert!(
                durable
                    .schedules
                    .iter()
                    .find(|s| s.id == second)
                    .unwrap()
                    .next_at_ms
                    .is_some()
            );
            assert!(durable.native_journal.is_empty());
            assert!(durable.messages(id).is_empty());
            assert!(
                !String::from_utf8(bytes)
                    .unwrap()
                    .contains("synthetic-native-manual-token")
            );
        }
    }

    #[test]
    fn manual_native_thread_preflight_rejects_foreign_cancelled_or_changed_scope() {
        use crate::dot_native::NativeThreadObservation;
        for case in ["foreign-lease", "cancelled", "credential", "route"] {
            let (_dir, store, mut state, id) = fixture();
            let account = state.account(id).unwrap().clone();
            let mut worker =
                NativeCliWorker::capture(&state, &account, "synthetic-native-manual-token")
                    .unwrap();
            let before = std::fs::read(store.path()).unwrap();
            match case {
                "foreign-lease" => worker.lease = Arc::new(AtomicBool::new(false)),
                "cancelled" => worker.lease.store(true, Ordering::Release),
                "credential" => worker
                    .credentials
                    .set(id, "replacement-token".into())
                    .unwrap(),
                "route" => state.account_mut(id).unwrap().remote_room = Some("changed-room".into()),
                _ => unreachable!(),
            }
            let result: Result<NativeThreadObservation> =
                execute_native_thread_operation(&mut state, &store, &worker, |_, _, _| {
                    panic!("must not invoke stale worker")
                });
            assert!(result.is_err());
            assert_eq!(std::fs::read(store.path()).unwrap(), before);
            assert!(state.native_journal.is_empty());
        }
    }

    #[test]
    fn manual_native_challenge_persists_exact_initial_recovery_witness_without_new_claim() {
        use crate::{
            dot_native::NativeThreadObservation, dot_native_commit::NativeClaimSpec,
            schedule::Schedule,
        };
        let (dir, store, mut state, id) = fixture();
        let account = state.account(id).unwrap().clone();
        let scheduled = state
            .add_schedule(
                Schedule::new(account.clone(), "fixture", "prompt", 0, 1, Some(10)).unwrap(),
            )
            .unwrap();
        store.save(&state).unwrap();
        let claim = store
            .claim_native_turn(
                &mut state,
                NativeClaimSpec {
                    account: &account,
                    thread: "fixture-native-thread",
                    mode: NativeMode::ExistingThread,
                    model: "fixture-model",
                    effort: "medium",
                    prompt: "previous claim",
                },
                100,
            )
            .unwrap();
        let record = claim.id();
        assert_eq!(
            raw(&store).native_journal.get(record).unwrap().state(),
            NativeState::Claimed
        );
        drop(store);
        let store = Store::new(dir.path().join("state.json")).lock().unwrap();
        let mut recovered = store.load().unwrap();
        assert_eq!(
            recovered.native_journal.get(record).unwrap().state(),
            NativeState::Unknown
        );
        assert_eq!(
            raw(&store).native_journal.get(record).unwrap().state(),
            NativeState::Claimed
        );
        assert_eq!(account_for_native(&recovered, id).unwrap(), account);
        let worker =
            NativeCliWorker::capture(&recovered, &account, "synthetic-native-manual-token")
                .unwrap();
        let result: Result<NativeThreadObservation> =
            execute_native_thread_operation(&mut recovered, &store, &worker, |_, _, _| {
                Err(Error::DotChallenge)
            });
        assert!(matches!(result, Err(Error::DotChallenge)));
        let disk = raw(&store);
        assert_eq!(disk.native_journal.records().len(), 1);
        assert_eq!(
            disk.native_journal.get(record).unwrap().state(),
            NativeState::Unknown
        );
        assert!(
            disk.schedules
                .iter()
                .find(|s| s.id == scheduled)
                .unwrap()
                .next_at_ms
                .is_none()
        );
        assert!(disk.messages(id).is_empty());
    }
}

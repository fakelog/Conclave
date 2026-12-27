// Included inside dot_native::tests: only the test build has access to the
// private fixed loopback fixture endpoint. No production endpoint override.
use crate::{
    Delivery, Message as LocalMessage, Role, Snapshot, Store,
    dot_native_cli::execute_native_fixture,
    dot_native_commit::NativeClaimSpec,
    dot_native_journal::{InterruptProgress, NativeMode, NativeState},
};

fn durable_state() -> (tempfile::TempDir, Store, Snapshot, Account) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("state.json")).lock().unwrap();
    let mut state = Snapshot::default();
    let mut a = account();
    a.remote_profile = Some("calpico-profile".into());
    a.remote_room = Some("calpico-room".into());
    state.add_account(a.clone()).unwrap();
    state
        .append(
            a.id,
            LocalMessage::new(
                Role::User,
                "independent Calpico transcript".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
    store.save(&state).unwrap();
    (dir, store, state, a)
}
fn durable_raw(store: &Store) -> Snapshot {
    serde_json::from_slice(&std::fs::read(store.path()).unwrap()).unwrap()
}
fn read_native(ws: &mut Ws) {
    assert_eq!(
        recv(ws),
        json!({"jsonrpc":"2.0","id":2,"method":"thread/read","params":{"threadId":"th-native"}})
    );
    result(
        ws,
        2,
        json!({"thread":{"id":"th-native","status":{"type":"idle"}}}),
    );
}
fn assert_calfence(state: &Snapshot, id: Id) {
    assert_eq!(state.messages(id).len(), 1);
    assert_eq!(state.messages(id)[0].text, "independent Calpico transcript");
    assert_eq!(
        state.account(id).unwrap().remote_room.as_deref(),
        Some("calpico-room")
    );
    assert!(state.schedules.is_empty());
}
#[test]
fn durable_cli_wire_claim_before_handshake_and_each_exact_observation() {
    let (_dir, store, mut state, a) = durable_state();
    let (addr, server) = spawn_initialized_fixture(|ws| {
        read_native(ws);
        start(ws); // thread, exact model/effort/prompt and fast tier verified
        note(
            ws,
            "turn/started",
            json!({"threadId":"th-native","turn":{"id":"foreign"}}),
        );
        note(
            ws,
            "item/agentMessage/delta",
            json!({"threadId":"foreign-thread","turnId":"u","itemId":"wrong","delta":"FOREIGN"}),
        );
        result(ws, 3, json!({"threadId":"th-native","turn":{"id":"u"}}));
        note(
            ws,
            "item/agentMessage/delta",
            json!({"threadId":"th-native","turnId":"other-turn","itemId":"wrong","delta":"FOREIGN"}),
        );
        note(
            ws,
            "item/agentMessage/delta",
            json!({"threadId":"th-native","turnId":"u","itemId":"m","delta":"part "}),
        );
        note(
            ws,
            "item/started",
            json!({"threadId":"th-native","turnId":"u","item":{"id":"t","type":"commandExecution","command":"DO NOT EXECUTE"}}),
        );
        note(
            ws,
            "item/completed",
            json!({"threadId":"th-native","turnId":"u","item":{"id":"m","type":"agentMessage","text":"part final"}}),
        );
        note(
            ws,
            "item/completed",
            json!({"threadId":"th-native","turnId":"u","item":{"id":"t","type":"commandExecution"}}),
        );
        note(
            ws,
            "turn/completed",
            json!({"threadId":"th-native","turn":{"id":"other","status":"completed"}}),
        );
        note(
            ws,
            "turn/completed",
            json!({"threadId":"th-native","turn":{"id":"u","status":"completed"}}),
        );
        close_only(ws);
    });
    let (id, err) = execute_native_fixture(
        &mut state,
        &store,
        a.id,
        NativeMode::ExistingThread,
        &AtomicBool::new(false),
        |claim| {
            let snap = durable_raw(&store);
            let row = snap.native_journal.get(claim).unwrap();
            assert_eq!(row.state(), NativeState::Claimed);
            assert_eq!(row.thread(), "th-native");
            assert_eq!(row.model(), "gpt-6-astra");
            assert_eq!(row.effort(), "medium");
            assert_eq!(row.prompt(), "hello");
            assert_calfence(&snap, a.id);
        },
        |_, claim, cancel, publish| {
            // No socket has connected until this callback, after the raw
            // claim on disk was verified above.
            let mut rpc = connect_fixture(addr);
            rpc.turn(claim.draft(), cancel, |event| {
                let e = event.clone();
                publish(event);
                let snap = durable_raw(&store);
                let row = snap.native_journal.get(claim.id()).unwrap();
                match e {
                    NativeTurnEvent::Accepted { turn_id } => {
                        assert_eq!(row.state(), NativeState::Accepted);
                        assert_eq!(row.remote_turn_id(), Some(turn_id.as_str()));
                        assert!(row.messages().is_empty());
                    }
                    NativeTurnEvent::Message(m) => assert!(
                        row.messages()
                            .iter()
                            .any(|v| v.item_id == m.item_id && v.text == m.text)
                    ),
                    NativeTurnEvent::Tool(t) => assert!(
                        row.tools()
                            .iter()
                            .any(|v| v.item_id == t.item_id && v.completed == t.completed)
                    ),
                    _ => panic!("unexpected interrupt"),
                }
                assert_calfence(&snap, a.id);
            })
        },
    )
    .unwrap();
    assert!(err.is_none());
    server.join().unwrap();
    let raw = durable_raw(&store);
    let row = raw.native_journal.get(id).unwrap();
    assert_eq!(row.state(), NativeState::Completed);
    assert_eq!(row.remote_turn_id(), Some("u"));
    assert_eq!(row.messages().len(), 1);
    assert_eq!(row.messages()[0].text, "part final");
    assert_eq!(row.tools().len(), 1);
    assert!(row.tools()[0].completed);
    assert_calfence(&raw, a.id);
    let encoded = std::fs::read_to_string(store.path()).unwrap();
    assert!(!encoded.contains("FOREIGN"));
    assert!(!encoded.contains("DO NOT EXECUTE"));
    assert!(!encoded.contains("fixture-token"));
    let reopened = store.load().unwrap();
    assert_eq!(
        reopened.native_journal.get(id).unwrap().state(),
        NativeState::Completed
    );
}

#[test]
fn durable_resume_wire_disconnect_keeps_accepted_unknown_separate_from_calpico() {
    let (_dir, store, mut state, a) = durable_state();
    let (addr, server) = spawn_initialized_fixture(|ws| {
        resume(ws, "th-native");
        resumed_read(ws);
        assert_eq!(
            recv(ws),
            json!({"jsonrpc":"2.0","id":4,"method":"turn/start","params":{"threadId":"th-native","input":[{"type":"text","text":"hello"}],"model":"gpt-6-astra","effort":"medium","serviceTier":"fast"}})
        );
        result(ws, 4, json!({"turn":{"id":"resumed-u"}}));
        note(
            ws,
            "item/agentMessage/delta",
            json!({"threadId":"th-native","turnId":"resumed-u","itemId":"m","delta":"unknown partial"}),
        );
        // Deliberate unclean socket loss; no final transition.
    });
    let (id, err) = execute_native_fixture(
        &mut state,
        &store,
        a.id,
        NativeMode::ExplicitResume,
        &AtomicBool::new(false),
        |id| {
            assert_eq!(
                durable_raw(&store).native_journal.get(id).unwrap().state(),
                NativeState::Claimed
            )
        },
        |_, claim, cancel, publish| {
            assert_eq!(claim.mode(), NativeMode::ExplicitResume);
            let mut rpc = connect_fixture(addr);
            rpc.turn_resumed(claim.draft(), cancel, publish)
        },
    )
    .unwrap();
    assert!(err.is_some());
    server.join().unwrap();
    let raw = durable_raw(&store);
    let row = raw.native_journal.get(id).unwrap();
    assert_eq!(row.state(), NativeState::Unknown);
    assert_eq!(row.mode(), NativeMode::ExplicitResume);
    assert_eq!(row.remote_turn_id(), Some("resumed-u"));
    assert_eq!(row.messages()[0].text, "unknown partial");
    assert_eq!(raw.native_journal.records().len(), 1);
    assert_calfence(&raw, a.id);
    let reopened = store.load().unwrap();
    assert_eq!(
        reopened.native_journal.get(id).unwrap().state(),
        NativeState::Unknown
    );
    assert!(!reopened.native_journal.active_account(a.id));
}

#[test]
fn durable_wire_interrupt_ack_vs_terminal_and_restart_are_distinct() {
    for terminal in [false, true] {
        let (_dir, store, mut state, a) = durable_state();
        let (addr, server) = spawn_initialized_fixture(move |ws| {
            read_native(ws);
            start(ws);
            result(ws, 3, json!({"turn":{"id":"interrupt-u"}}));
            assert_eq!(
                recv(ws),
                json!({"jsonrpc":"2.0","id":4,"method":"turn/interrupt","params":{"threadId":"th-native","turnId":"interrupt-u"}})
            );
            result(
                ws,
                4,
                json!({"threadId":"th-native","turnId":"interrupt-u"}),
            );
            if terminal {
                note(
                    ws,
                    "turn/completed",
                    json!({"threadId":"foreign","turn":{"id":"interrupt-u","status":"interrupted"}}),
                );
                note(
                    ws,
                    "turn/completed",
                    json!({"threadId":"th-native","turn":{"id":"interrupt-u","status":"interrupted"}}),
                );
                close_only(ws);
            }
        });
        let (id, err) = execute_native_fixture(
            &mut state,
            &store,
            a.id,
            NativeMode::ExistingThread,
            &AtomicBool::new(false),
            |_| {},
            |_, claim, cancel, publish| {
                let mut rpc = connect_fixture(addr);
                rpc.turn(claim.draft(), cancel, |e| {
                    let accepted = matches!(e, NativeTurnEvent::Accepted { .. });
                    publish(e);
                    if accepted {
                        cancel.store(true, Ordering::Release);
                    }
                })
            },
        )
        .unwrap();
        assert!(err.is_some());
        server.join().unwrap();
        let raw = durable_raw(&store);
        let row = raw.native_journal.get(id).unwrap();
        assert_eq!(
            row.state(),
            if terminal {
                NativeState::Interrupted
            } else {
                NativeState::Unknown
            }
        );
        assert_eq!(
            row.interrupt(),
            if terminal {
                InterruptProgress::ConfirmedInterrupted
            } else {
                InterruptProgress::Acknowledged
            }
        );
        assert_eq!(row.remote_turn_id(), Some("interrupt-u"));
        assert_calfence(&raw, a.id);
        assert_eq!(
            store
                .load()
                .unwrap()
                .native_journal
                .get(id)
                .unwrap()
                .state(),
            row.state()
        );
    }
}

#[test]
fn durable_shared_gui_commit_restart_after_completed_wire_before_final_save() {
    let (_dir, store, mut state, a) = durable_state();
    let (addr, server) = spawn_initialized_fixture(|ws| {
        read_native(ws);
        start(ws);
        result(ws, 3, json!({"turn":{"id":"crash-u"}}));
        note(
            ws,
            "item/completed",
            json!({"threadId":"th-native","turnId":"crash-u","item":{"id":"m","type":"agentMessage","text":"observed but final not committed"}}),
        );
        note(
            ws,
            "turn/completed",
            json!({"threadId":"th-native","turn":{"id":"crash-u","status":"completed"}}),
        );
        close_only(ws);
    });
    // Exactly the shared claim/event functions used by GPUI before its ack.
    let claim = store
        .claim_native_turn(
            &mut state,
            NativeClaimSpec {
                account: &a,
                thread: "th-native",
                mode: NativeMode::ExistingThread,
                model: "gpt-6-astra",
                effort: "medium",
                prompt: "hello",
            },
            1,
        )
        .unwrap();
    let id = claim.id();
    assert_eq!(
        durable_raw(&store).native_journal.get(id).unwrap().state(),
        NativeState::Claimed
    );
    let target = claim.draft().target().clone();
    {
        let mut rpc = connect_fixture(addr);
        let final_observation = rpc
            .turn(claim.draft(), &AtomicBool::new(false), |e| {
                store
                    .commit_native_event(&mut state, &a, id, &target, e, 2)
                    .unwrap();
                assert_eq!(
                    durable_raw(&store).native_journal.get(id).unwrap().state(),
                    NativeState::Accepted
                );
            })
            .unwrap();
        assert_eq!(final_observation.turn_id, "crash-u");
        // Simulate termination before the final commit. Never infer complete
        // from event text or the fact that the wire was observed in RAM.
    }
    server.join().unwrap();
    let raw = durable_raw(&store);
    assert_eq!(
        raw.native_journal.get(id).unwrap().state(),
        NativeState::Accepted
    );
    let restarted = store.load().unwrap();
    let row = restarted.native_journal.get(id).unwrap();
    assert_eq!(row.state(), NativeState::Unknown);
    assert_eq!(row.remote_turn_id(), Some("crash-u"));
    assert_eq!(row.messages()[0].text, "observed but final not committed");
    assert_calfence(&restarted, a.id);
}

#[test]
fn durable_shared_projection_rejects_stale_account_or_foreign_native_target() {
    let (_dir, store, mut state, a) = durable_state();
    let claim = store
        .claim_native_turn(
            &mut state,
            NativeClaimSpec {
                account: &a,
                thread: "th-native",
                mode: NativeMode::ExistingThread,
                model: "gpt-6-astra",
                effort: "medium",
                prompt: "hello",
            },
            1,
        )
        .unwrap();
    let id = claim.id();
    let target = claim.draft().target().clone();
    let foreign = NativeThreadTarget::new(&a, "different-native-thread").unwrap();
    assert!(
        store
            .commit_native_event(
                &mut state,
                &a,
                id,
                &foreign,
                NativeTurnEvent::Accepted {
                    turn_id: "foreign".into()
                },
                2
            )
            .is_err()
    );
    assert_eq!(
        durable_raw(&store).native_journal.get(id).unwrap().state(),
        NativeState::Claimed
    );
    // A stale asynchronous operation cannot publish remote evidence under a
    // changed exact account, even if the local UUID is unchanged.
    state.account_mut(a.id).unwrap().name = "changed account metadata".into();
    assert!(
        store
            .commit_native_event(
                &mut state,
                &a,
                id,
                &target,
                NativeTurnEvent::Accepted {
                    turn_id: "late".into()
                },
                2
            )
            .is_err()
    );
    assert_eq!(
        durable_raw(&store).native_journal.get(id).unwrap().state(),
        NativeState::Claimed
    );
    assert_eq!(
        store
            .mark_native_unknown(&mut state, id, &target, 3)
            .unwrap(),
        NativeState::Unknown
    );
    let raw = durable_raw(&store);
    assert!(
        raw.native_journal
            .get(id)
            .unwrap()
            .remote_turn_id()
            .is_none()
    );
    assert_calfence(&raw, a.id);
}

use base64::{Engine, engine::general_purpose::STANDARD};
use conclave::{
    Account, Credentials, Delivery, DotFileJournal, Message, Provider, Role, RoomMode, Snapshot,
    Store,
    dot_native_journal::NativeMode,
    dot_upload::{FileSelection, PreparedFiles},
    local_sections::SectionChangeReview,
    prompts::PromptDraft,
    schedule::Schedule,
    vault::Vault,
};
use std::{fs, path::PathBuf};

const PASS: &str = "synthetic-upgrade-fixture-v012-only";
fn dot(name: &str) -> Account {
    let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    a.remote_profile = Some(format!("fixture-profile-{name}"));
    a.remote_room = Some(format!("fixture-room-{name}"));
    a.dot_account_id = Some(format!("fixture-workspace-{name}"));
    a
}
fn append(s: &mut Snapshot, a: &Account, role: Role, text: &str, delivery: Delivery) {
    let m = Message::new(role, text.into(), None, delivery).unwrap();
    s.append(a.id, m).unwrap();
}

#[test]
fn generate_exact_v012_synthetic_fixture() {
    let output = PathBuf::from(
        std::env::var_os("UPGRADE_FIXTURE_OUTPUT").expect("private output directory"),
    );
    fs::create_dir_all(&output).unwrap();
    let store = Store::new(output.join("workspace.json")).lock().unwrap();
    let mut s = Snapshot::default();
    let direct = dot("direct");
    let files = dot("files");
    let mut native = dot("native");
    native.dot_account_id = None;
    let scheduled = dot("scheduled");
    let group_a = dot("group-a");
    let group_b = dot("group-b");
    let api = Account::new(
        "api",
        Provider::OpenAiCompatible,
        "http://127.0.0.1:8765",
        "fixture-model",
    )
    .unwrap();
    for a in [
        &direct, &files, &native, &scheduled, &group_a, &group_b, &api,
    ] {
        s.add_account(a.clone()).unwrap();
    }
    let mut keys = Credentials::default();
    for a in [
        &direct, &files, &native, &scheduled, &group_a, &group_b, &api,
    ] {
        keys.set(a.id, format!("synthetic-v012-{}-credential", a.name))
            .unwrap();
    }
    append(
        &mut s,
        &direct,
        Role::User,
        "synthetic direct question",
        Delivery::Accepted,
    );
    append(
        &mut s,
        &direct,
        Role::Assistant,
        "synthetic direct answer",
        Delivery::Accepted,
    );
    append(
        &mut s,
        &api,
        Role::Assistant,
        "synthetic saved local transcript",
        Delivery::Accepted,
    );
    s.create_local_session(api.id, "Synthetic local session")
        .unwrap();
    append(
        &mut s,
        &api,
        Role::User,
        "synthetic current API transcript",
        Delivery::Pending,
    );
    append(
        &mut s,
        &group_a,
        Role::Assistant,
        "synthetic retained private DM",
        Delivery::Accepted,
    );
    let room = s
        .create_owned_room(
            "Synthetic group",
            vec![group_a.id, group_b.id],
            RoomMode::Manual,
        )
        .unwrap();
    {
        let g = s.rooms.iter_mut().find(|r| r.id == room).unwrap();
        g.submit("synthetic completed group prompt".into(), &[group_a.id])
            .unwrap();
        let t = g.next_turn().unwrap().unwrap();
        g.finish(t.id, "synthetic group response".into(), &[])
            .unwrap();
        g.submit(
            "synthetic pending group prompt".into(),
            &[group_a.id, group_b.id],
        )
        .unwrap();
        g.next_turn().unwrap().unwrap(); // interrupted active plus unclaimed queue
    }
    store.save_room_pin(&mut s, room, false, true).unwrap();
    store.save_account_pin(&mut s, direct.id, true).unwrap();
    let review = SectionChangeReview::create(&s, "Synthetic named section").unwrap();
    store.confirm_section_change(&mut s, review, true).unwrap();
    let section = s.local_sections().sections()[0].id();
    for a in [&direct, &group_a] {
        let review = SectionChangeReview::assign(&s, a.id, Some(section)).unwrap();
        store.confirm_section_change(&mut s, review, true).unwrap();
    }
    store
        .enqueue_dot_unsent(&mut s, direct.id, &keys, "synthetic unsent draft".into())
        .unwrap();
    let prompt = s
        .prompts
        .create(
            PromptDraft::new(
                "Synthetic template",
                "synthetic prompt body",
                None,
                None,
                Some("fixture".into()),
            )
            .unwrap(),
            100,
        )
        .unwrap();
    s.prompts.pin(prompt, true, 101).unwrap();

    let payload = output.join("fixture.txt");
    fs::write(&payload, b"synthetic attachment bytes only").unwrap();
    let selected = [FileSelection {
        path: &payload,
        name: "fixture.txt",
        mime_type: "text/plain",
    }];
    let prepared =
        PreparedFiles::open_picker_selection(&files, &selected, &[payload.clone()], true).unwrap();
    let caption = "synthetic file caption";
    let journal = DotFileJournal::new(&files, caption, prepared.receipts()).unwrap();
    let message = Message::new_dot_file(&files, caption.into(), journal).unwrap();
    store
        .claim_dot_file_message(&mut s, files.id, message)
        .unwrap();
    drop(prepared);
    fs::remove_file(payload).unwrap();

    s.native_journal
        .claim(
            &native,
            "fixture-native-thread",
            NativeMode::ExistingThread,
            "mock-model",
            "medium",
            "synthetic native prompt",
            123,
        )
        .unwrap();
    let schedule = Schedule::new(
        scheduled,
        "Synthetic schedule",
        "synthetic scheduled prompt",
        100,
        1,
        Some(2),
    )
    .unwrap();
    let sid = s.add_schedule(schedule).unwrap();
    assert!(
        store
            .claim_due(&mut s, sid, 60_100, false, true)
            .unwrap()
            .is_some()
    );
    s.pause_schedule(sid).unwrap();
    store.save(&s).unwrap();
    let before = fs::read(store.path()).unwrap();
    let recovered = store.load().unwrap();
    assert_eq!(fs::read(store.path()).unwrap(), before);
    fs::write(
        output.join("old-recovered.json"),
        serde_json::to_vec_pretty(&recovered).unwrap(),
    )
    .unwrap();
    let vault = output.join("credentials.vault");
    Vault::new(vault.clone()).save(PASS, &keys).unwrap();
    fs::write(
        output.join("credentials.vault.b64"),
        STANDARD.encode(fs::read(vault).unwrap()),
    )
    .unwrap();
    eprintln!(
        "synthetic v0.1.2 fixture: {} workspace bytes, {} accounts",
        before.len(),
        s.accounts.len()
    );
}

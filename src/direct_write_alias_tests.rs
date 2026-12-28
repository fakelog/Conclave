//! Durable reverse-direction guard: a scheduled worker is already admitted,
//! then ordinary text/image/file claims on a duplicate direct Dot alias.
use super::*;
use crate::{
    DotFileJournal, Message, Role, RoomMode, SendOutcome, Store, attachment::ImageReceipt,
    dot_upload::FileReceipt, schedule::Schedule,
};

fn account(name: &str, profile: &str, room: &str) -> Account {
    let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    a.remote_profile = Some(profile.into());
    a.remote_room = Some(room.into());
    a
}
#[test]
fn first_durable_schedule_fences_reverse_direct_alias_text_image_and_files() {
    for profile_alias in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let a = account("Schedule owner", "profile-a", "room-a");
        let b = if profile_alias {
            account("Alias", "profile-a", "room-b")
        } else {
            account("Alias", "profile-b", "room-a")
        };
        let c = account("Independent", "profile-c", "room-c");
        let mut state = Snapshot::default();
        for a in [&a, &b, &c] {
            state.add_account(a.clone()).unwrap();
            assert!(state.require_direct_owner(a.id).is_ok());
        }
        let schedule = state
            .add_schedule(
                Schedule::new(a.clone(), "fixture", "scheduled text", 0, 1, Some(10)).unwrap(),
            )
            .unwrap();
        store.save(&state).unwrap();
        let dispatch = store
            .claim_due(&mut state, schedule, 60_000, false, true)
            .unwrap()
            .unwrap();
        let first = dispatch.message.clone();
        let before = std::fs::read(store.path()).unwrap();
        let image = Message::new_dot_image(
            &b,
            String::new(),
            ImageReceipt {
                sha256: "a".repeat(64),
                width: 1,
                height: 1,
                bytes: 20,
            },
        )
        .unwrap();
        let receipts = vec![FileReceipt {
            name: "fixture.txt".into(),
            mime_type: "text/plain".into(),
            bytes: 5,
            sha256: "b".repeat(64),
            sanitized_image: None,
        }];
        let files = Message::new_dot_file(
            &b,
            String::new(),
            DotFileJournal::new(&b, "", &receipts).unwrap(),
        )
        .unwrap();
        let text = Message::new(
            Role::User,
            "ordinary local text".into(),
            None,
            Delivery::Sending,
        )
        .unwrap();
        assert!(require_direct_write_idle(&state, a.id).is_err());
        assert!(require_direct_write_idle(&state, b.id).is_err());
        assert!(require_direct_write_idle(&state, c.id).is_ok());
        assert!(
            store
                .claim_dot_text_message(&mut state, b.id, text.clone())
                .is_err()
        );
        assert!(
            store
                .claim_dot_image_message(&mut state, b.id, image)
                .is_err()
        );
        assert!(
            store
                .claim_dot_file_message(&mut state, b.id, files)
                .is_err()
        );
        assert!(state.messages(b.id).is_empty());
        assert_eq!(state.messages(a.id), std::slice::from_ref(&first));
        assert_eq!(std::fs::read(store.path()).unwrap(), before);
        assert!(
            state
                .schedules
                .iter()
                .find(|s| s.id == schedule)
                .unwrap()
                .pending()
        );
        // Independent explicit write still admits, demonstrating this is
        // an exact identity fence instead of a global send lock.
        let independent =
            Message::new(Role::User, "independent".into(), None, Delivery::Sending).unwrap();
        store
            .claim_dot_text_message(&mut state, c.id, independent.clone())
            .unwrap();
        assert_eq!(state.messages(c.id), &[independent]);
        // Synthetic confirmed completion of original schedule; no provider.
        state
            .finish_schedule(
                schedule,
                dispatch.run,
                Ok(SendOutcome::Accepted {
                    remote_id: Some("fixture-schedule-remote".into()),
                }),
                60_001,
            )
            .unwrap();
        store.save(&state).unwrap();
        assert!(require_direct_write_idle(&state, b.id).is_ok());
        store
            .claim_dot_text_message(&mut state, b.id, text.clone())
            .unwrap();
        assert_eq!(state.messages(b.id), &[text]);
        assert_eq!(state.messages(a.id)[0].delivery, Delivery::Accepted);
        assert!(require_direct_write_idle(&state, a.id).is_err());
    }
}
#[test]
fn ordinary_text_claim_never_bypasses_group_ownership_or_typed_message_shape() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("workspace.json"))
        .lock()
        .unwrap();
    let a = account("Member", "profile", "room");
    let mut state = Snapshot::default();
    state.add_account(a.clone()).unwrap();
    let group = state
        .create_owned_room("group", vec![a.id], RoomMode::Manual)
        .unwrap();
    store.save(&state).unwrap();
    let text = Message::new(Role::User, "text".into(), None, Delivery::Sending).unwrap();
    let before = std::fs::read(store.path()).unwrap();
    assert!(
        store
            .claim_dot_text_message(&mut state, a.id, text.clone())
            .is_err()
    );
    assert_eq!(std::fs::read(store.path()).unwrap(), before);
    state.remove_owned_member(group, a.id).unwrap();
    store.save(&state).unwrap();
    let before = std::fs::read(store.path()).unwrap();
    let forged = Message::new_dot_image(
        &a,
        String::new(),
        ImageReceipt {
            sha256: "a".repeat(64),
            width: 1,
            height: 1,
            bytes: 10,
        },
    )
    .unwrap();
    assert!(
        store
            .claim_dot_text_message(&mut state, a.id, forged)
            .is_err()
    );
    assert_eq!(std::fs::read(store.path()).unwrap(), before);
    // Unlocked Store cannot change the in-memory snapshot on failure.
    assert!(
        Store::new(dir.path().join("unlocked.json"))
            .claim_dot_text_message(&mut state, a.id, text.clone())
            .is_err()
    );
    assert!(state.messages(a.id).is_empty());
    store
        .claim_dot_text_message(&mut state, a.id, text.clone())
        .unwrap();
    assert_eq!(state.messages(a.id), &[text]);
}

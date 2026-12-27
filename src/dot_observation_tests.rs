use super::*;
use crate::{
    Account, Delivery, Message, Provider, Role, Snapshot,
    dot::normalize_message,
    dot_celsius::{CelsiusEvent, CelsiusObservation},
    room::RoomMode,
    room_async_projection::RoomProjection,
};
use serde_json::json;
fn account() -> Account {
    let mut a = Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
    a.remote_profile = Some("dot-fixture".into());
    a.remote_room = Some("room-fixture".into());
    a
}
fn row(content: Value) -> Value {
    json!({"id":"message-fixture","room_id":"room-fixture","role":"assistant","content":content})
}
fn observe(a: &Account, v: &Value) -> CelsiusObservation {
    let m = normalize_message(v, a.remote_room.as_deref().unwrap()).unwrap();
    CelsiusObservation {
        account: a.id,
        profile: a.remote_profile.clone().unwrap(),
        room: a.remote_room.clone().unwrap(),
        event: CelsiusEvent::Message {
            message: Box::new(m),
            update: true,
        },
    }
}
#[test]
fn exact_normalizer_fields_and_widget_payload_never_retained_as_media() {
    let raw = json!({
        "id":"observed","room_id":"room-fixture","role":"assistant",
        "message_metadata":{"turn_trigger":"aeon_transplant","thread_turn_id":"turn-abc","secret":"IGNORE-METADATA"},
        "metadata":{"turn_trigger":"fallback-ignored","thread_turn_id":"ignore"},
        "content":{
            "text":"Observed text",
            "attachments":[
                {"type":"widget","attachment_id":"widget-id","file_id":"file-widget","html":"<script>WIDGET-HTML</script>","url":"https://invalid.invalid/?secret=widget"},
                {"type":"file","attachment_id":"att-file","file_id":"file-real","name":"report.pdf","mime_type":"application/pdf"}
            ],
            "richWidgets":[{"kind":"html","html":"RICH-HTML"}],
            "options":[{"label":"UNPROVEN-OPTION","command":"EXECUTE"}],
            "reactions":[{"label":"UNPROVEN-REACTION"}],
            "tools":[{"name":"UNPROVEN-TOOL"}]
        },
        "rich_widgets":[{"kind":"html","html":"ROOT-RICH"}]
    });
    let m = normalize_message(&raw, "room-fixture").unwrap();
    let hint = m.dot_observation.as_ref().unwrap();
    assert_eq!(hint.turn_trigger.as_deref(), Some("aeon_transplant"));
    assert_eq!(hint.thread_turn_id.as_deref(), Some("turn-abc"));
    assert_eq!(hint.unsupported_widget_entries, Some(1));
    assert_eq!(m.dot_attachments.len(), 1);
    assert_eq!(m.dot_attachments[0].file_id.as_deref(), Some("file-real"));
    assert_eq!(m.role, Role::Assistant);
    assert_eq!(m.delivery, Delivery::Accepted);
    assert!(!m.final_deliverable);
    let lines = hint.display_lines();
    assert_eq!(
        lines,
        vec![
            "Observed turn trigger: aeon_transplant",
            "Observed thread turn ID: turn-abc",
            "Unsupported widget attachment entries: 1 (not rendered)"
        ]
    );
    let a = account();
    let id = a.id;
    let mut state = Snapshot::default();
    state.add_account(a.clone()).unwrap();
    state
        .merge_celsius_observation(id, observe(&a, &raw))
        .unwrap();
    assert!(
        state
            .dot_download_target(id, "observed", "file-widget")
            .is_err()
    );
    assert!(
        state
            .dot_download_target(id, "observed", "file-real")
            .is_ok()
    );
    let serialized = serde_json::to_string(&m).unwrap();
    for excluded in [
        "widget-id",
        "file-widget",
        "WIDGET-HTML",
        "invalid.invalid",
        "RICH-HTML",
        "UNPROVEN-OPTION",
        "UNPROVEN-REACTION",
        "UNPROVEN-TOOL",
        "ROOT-RICH",
        "IGNORE-METADATA",
        "fallback-ignored",
    ] {
        assert!(!serialized.contains(excluded), "{excluded}");
    }
}
#[test]
fn presence_bounds_and_unsupported_widget_only_are_fail_closed() {
    let mut raw = row(json!({"text":"message"}));
    raw["metadata"] = json!({"turn_trigger":"fallback","thread_turn_id":"turn-id"});
    let hint = normalize_message(&raw, "room-fixture")
        .unwrap()
        .dot_observation
        .unwrap();
    assert_eq!(hint.turn_trigger.as_deref(), Some("fallback"));
    raw["message_metadata"] = json!({});
    let hint = normalize_message(&raw, "room-fixture")
        .unwrap()
        .dot_observation
        .unwrap();
    assert!(hint.turn_metadata_observed);
    assert!(hint.turn_trigger.is_none());
    assert!(hint.thread_turn_id.is_none());
    raw["message_metadata"] =
        json!({"turn_trigger":"<script>","thread_turn_id":"https://invalid.invalid"});
    let hint = normalize_message(&raw, "room-fixture")
        .unwrap()
        .dot_observation
        .unwrap();
    assert!(hint.display_lines().is_empty());
    let raw = row(json!({"attachments":[{"type":"widget","file_id":"unusable","html":"ignored"}]}));
    assert!(normalize_message(&raw, "room-fixture").is_none());
    let many = row(json!({"text":"bounded","attachments":vec![json!({"type":"widget"});17]}));
    assert!(normalize_message(&many, "room-fixture").is_none());
    let w = vec![json!({"type":"widget"}); 16];
    let bounded =
        row(json!({"text":"bounded","attachments":w,"images":w,"videos":w,"media":w,"files":w}));
    let m = normalize_message(&bounded, "room-fixture").unwrap();
    assert!(m.dot_attachments.is_empty());
    assert_eq!(
        m.dot_observation.unwrap().unsupported_widget_entries,
        Some(MAX_WIDGET_ENTRIES)
    );
    assert!(
        normalize_message(
            &row(json!({"text":"plain","richWidgets":[{"kind":"html"}]})),
            "room-fixture"
        )
        .unwrap()
        .dot_observation
        .is_none()
    );
}
#[test]
fn partial_live_merge_preserves_or_clears_only_observed_fields() {
    let a = account();
    let id = a.id;
    let mut s = Snapshot::default();
    s.add_account(a.clone()).unwrap();
    let mut first =
        row(json!({"text":"same","attachments":[{"type":"widget","file_id":"widget-file"}]}));
    first["message_metadata"] = json!({"turn_trigger":"aeon_transplant","thread_turn_id":"turn-1"});
    assert_eq!(
        s.merge_celsius_observation(id, observe(&a, &first))
            .unwrap()
            .added,
        1
    );
    let mid = s.messages(id)[0].id;
    let plain = row(json!({"text":"same"}));
    assert_eq!(
        s.merge_celsius_observation(id, observe(&a, &plain))
            .unwrap()
            .updated,
        0
    );
    let mut metadata = row(json!({"text":"same"}));
    metadata["message_metadata"] = json!({"turn_trigger":"next"});
    assert_eq!(
        s.merge_celsius_observation(id, observe(&a, &metadata))
            .unwrap()
            .updated,
        1
    );
    let hint = s.messages(id)[0].dot_observation.as_ref().unwrap();
    assert_eq!(hint.turn_trigger.as_deref(), Some("next"));
    assert!(hint.thread_turn_id.is_none());
    assert_eq!(hint.unsupported_widget_entries, Some(1));
    let explicit_empty = row(json!({"text":"same","attachments":[]}));
    assert_eq!(
        s.merge_celsius_observation(id, observe(&a, &explicit_empty))
            .unwrap()
            .updated,
        1
    );
    let hint = s.messages(id)[0].dot_observation.as_ref().unwrap();
    assert_eq!(hint.unsupported_widget_entries, Some(0));
    assert_eq!(hint.turn_trigger.as_deref(), Some("next"));
    assert_eq!(
        s.merge_celsius_observation(id, observe(&a, &explicit_empty))
            .unwrap()
            .updated,
        0
    );
    assert_eq!(s.messages(id)[0].id, mid);
    assert_eq!(s.messages(id)[0].delivery, Delivery::Accepted);
    assert_eq!(s.messages(id)[0].role, Role::Assistant);
    assert!(!s.messages(id)[0].final_deliverable);
}
#[test]
fn canonical_hints_not_shared_into_group_and_invalid_model_rejected() {
    let a = account();
    let id = a.id;
    let mut s = Snapshot::default();
    s.add_account(a.clone()).unwrap();
    let owner = s
        .create_owned_room("fixture group", vec![id], RoomMode::Manual)
        .unwrap();
    let cutoff = s.rooms[0].member_epoch(id).unwrap().joined_at_ms;
    let p = RoomProjection::capture(&s, id, owner, cutoff).unwrap();
    let mut raw = row(
        json!({"text":"group-visible text","attachments":[{"type":"widget","file_id":"widget-only-id"}]}),
    );
    raw["message_metadata"] =
        json!({"turn_trigger":"aeon_transplant","thread_turn_id":"turn-private-display"});
    let mut event = observe(&a, &raw);
    if let CelsiusEvent::Message { message, .. } = &mut event.event {
        message.created_at_ms = cutoff + 1;
    }
    let merged = p.merge_celsius(&mut s, event).unwrap();
    assert_eq!(merged.group.added, 1);
    assert!(s.messages(id)[0].dot_observation.is_some());
    assert!(s.rooms[0].messages[0].dot_observation.is_none());
    assert!(s.rooms[0].messages[0].dot_attachments.is_empty());
    s.validate().unwrap();
    let mut bad = s.clone();
    bad.rooms[0].messages[0].dot_observation = s.messages(id)[0].dot_observation.clone();
    assert!(bad.validate().is_err());
    let mut bad = s.clone();
    bad.conversations.get_mut(&id).unwrap().messages[0].delivery = Delivery::Sending;
    assert!(bad.validate().is_err());
    let ordinary = Message::new(Role::User, "legacy text".into(), None, Delivery::Pending).unwrap();
    let old = serde_json::to_value(&ordinary).unwrap();
    assert!(old.get("dot_observation").is_none());
    assert_eq!(serde_json::from_value::<Message>(old).unwrap(), ordinary);
}

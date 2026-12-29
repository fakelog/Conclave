//! One local direct chat sidebar snippet, corresponding to BotArk's
//! BotListItem previewText. No remote activity inference or attachment fetch.
use conclave::{DirectDisplayAccount, Id, Message, Role, export, export_html::TranscriptTarget};

/// Preserve the existing bounded one-line sanitizer. Also used by the
/// unchanged group preview; a hidden member DM is never read there.
pub(super) fn snippet(text: &str) -> String {
    let mut out = String::new();
    let mut seen_space = false;
    for ch in text.chars().take(192) {
        if ch.is_whitespace() || ch.is_control() {
            if !out.is_empty() {
                seen_space = true;
            }
        } else if !bidi(ch) {
            if seen_space {
                out.push(' ');
                seen_space = false;
            }
            out.push(ch);
        }
    }
    out
}
fn bidi(ch: char) -> bool {
    matches!(ch, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Treat names as untrusted literal text, never as a location, URL or
/// capability. Unsafe or unlabelled metadata gets a generic label.
fn safe_name(name: &str) -> Option<&str> {
    (name.len() <= 256
        && !name.is_empty()
        && name.trim() == name
        && !matches!(name, "." | "..")
        && !name.contains(['/', '\\', ':'])
        && !name.chars().any(|ch| ch.is_control() || bidi(ch)))
    .then_some(name)
}

fn attachment_label(id: Id, row: &Message) -> Option<String> {
    if let Some(journal) = row.dot_file_upload.as_ref()
        && row.role == Role::User
        && row.member.is_none()
        && journal.account == id
        && journal.validate().is_ok()
        && let Some(first) = journal.files.first()
    {
        return Some(safe_name(&first.name).map_or_else(
            || {
                if first.sanitized_image.is_some() {
                    "Image".to_owned()
                } else {
                    "Attachment".to_owned()
                }
            },
            |name| format!("Attachment · {name}"),
        ));
    }
    if row
        .image
        .as_ref()
        .is_some_and(|image| image.validate().is_ok())
    {
        // Local sanitized image receipts do not retain an original filename.
        return Some("Image".into());
    }
    if row.remote_id.is_some()
        && row.role != Role::System
        && let Some(first) = row.dot_attachments.first()
        && first.validate().is_ok()
    {
        let fallback = if first
            .mime_type
            .as_deref()
            .is_some_and(|mime| mime.starts_with("image/"))
        {
            "Image"
        } else {
            "Attachment"
        };
        return Some(first.name.as_deref().and_then(safe_name).map_or_else(
            || fallback.to_owned(),
            |name| format!("Attachment · {name}"),
        ));
    }
    None
}

pub(super) fn direct(entry: DirectDisplayAccount<'_>) -> Option<String> {
    let state = entry.snapshot();
    let id = entry.account().id;
    let row = state.messages(id).last()?;
    let target = TranscriptTarget::DirectAccount(id);
    if export::is_remote_deleted(state, target, row) {
        // Preserve the existing exact redaction label even for a user row.
        // Never inspect deleted original caption or attachment metadata.
        return Some(export::REMOTE_DELETED_NOTICE.into());
    }
    let visible = export::current_transcript_row(state, target, row);
    let text = snippet(&visible.text);
    let body = if text.is_empty() {
        attachment_label(id, &visible).unwrap_or_else(|| "Local message".into())
    } else {
        text
    };
    Some(if visible.role == Role::User && visible.member.is_none() {
        format!("You: {body}")
    } else {
        body
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use conclave::{
        Account, Delivery, Provider, RoomMode, Snapshot, attachment::ImageReceipt,
        dot::RemoteAttachment, dot_upload::FileReceipt, model::DotFileJournal,
    };

    fn preview_for(state: &Snapshot, id: Id) -> Option<String> {
        let entry = state
            .direct_display_roster()
            .into_iter()
            .find(|row| row.account().id == id)?;
        direct(entry)
    }

    fn fixture() -> (Snapshot, Vec<Id>) {
        let mut data = Snapshot::default();
        let mut ids = Vec::new();
        for name in ["file", "image", "caption", "deleted", "grouped"] {
            let mut account =
                Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            account.remote_profile = Some(format!("profile-{name}"));
            account.remote_room = Some(format!("room-{name}"));
            ids.push(account.id);
            data.add_account(account).unwrap();
        }
        let mkfile = |data: &Snapshot, id: Id, text: &str, name: &str| {
            let a = data.account(id).unwrap();
            let file = FileReceipt {
                name: name.into(),
                mime_type: "application/pdf".into(),
                bytes: 42,
                sha256: "a".repeat(64),
                sanitized_image: None,
            };
            let journal = DotFileJournal::new(a, text, &[file]).unwrap();
            let mut row = Message::new_dot_file(a, text.into(), journal).unwrap();
            row.delivery = Delivery::Accepted;
            row.remote_id = Some(format!("remote-{id}"));
            row
        };
        let file = mkfile(&data, ids[0], "", "report.pdf");
        data.append(ids[0], file).unwrap();
        let mut image = Message::new_dot_image(
            data.account(ids[1]).unwrap(),
            "".into(),
            ImageReceipt {
                sha256: "b".repeat(64),
                width: 1,
                height: 1,
                bytes: 42,
            },
        )
        .unwrap();
        image.delivery = Delivery::Accepted;
        image.remote_id = Some("remote-image".into());
        data.append(ids[1], image).unwrap();
        let caption = mkfile(&data, ids[2], "Literal caption", "not-caption.pdf");
        data.append(ids[2], caption).unwrap();
        let deleted = mkfile(&data, ids[3], "", "NEVER SHOW DELETED FILE.pdf");
        let remote = deleted.remote_id.clone().unwrap();
        data.append(ids[3], deleted).unwrap();
        let grouped = mkfile(&data, ids[4], "", "NEVER SHOW GROUP MEMBER FILE.pdf");
        data.append(ids[4], grouped).unwrap();
        data.create_owned_room("Group", vec![ids[4]], RoomMode::Manual)
            .unwrap();
        let account = data.account(ids[3]).unwrap();
        let mut json = serde_json::to_value(&data).unwrap();
        json["dot_tombstones"] = serde_json::json!({"rows":[{
            "scope":{"account":ids[3],"profile":account.remote_profile,"room":account.remote_room,"workspace":null},
            "remote_id":remote,
            "deleted_at_ms":conclave::now_ms()
        }]});
        let data: Snapshot = serde_json::from_value(json).unwrap();
        data.validate().unwrap();
        (data, ids)
    }

    #[test]
    fn direct_sidebar_file_image_caption_and_tombstone() {
        let (data, ids) = fixture();
        for (id, expected) in ids[..4].iter().zip([
            "You: Attachment · report.pdf",
            "You: Image",
            "You: Literal caption",
            export::REMOTE_DELETED_NOTICE,
        ]) {
            assert_eq!(preview_for(&data, *id).as_deref(), Some(expected));
        }
        assert_eq!(preview_for(&data, ids[4]), None);
    }

    #[test]
    fn observed_attachment_name_uses_no_capability_or_unsafe_location() {
        let (mut data, ids) = fixture();
        let id = ids[0];
        let mut row =
            Message::new(Role::Assistant, "fixture".into(), None, Delivery::Accepted).unwrap();
        row.text = " ".into();
        row.remote_id = Some("remote-observed".into());
        row.dot_attachments = vec![RemoteAttachment {
            attachment_id: Some("SECRET-ATTACHMENT-ID".into()),
            file_id: Some("SECRET-FILE-ID".into()),
            name: Some("notes.txt".into()),
            mime_type: Some("text/plain".into()),
        }];
        let row_id = data.append(id, row).unwrap();
        assert_eq!(
            preview_for(&data, id).as_deref(),
            Some("Attachment · notes.txt")
        );
        let row = data
            .conversations
            .get_mut(&id)
            .unwrap()
            .messages
            .iter_mut()
            .find(|m| m.id == row_id)
            .unwrap();
        row.dot_attachments[0].name = Some("https://secret.invalid/token".into());
        assert_eq!(preview_for(&data, id).as_deref(), Some("Local message"));
        assert_eq!(safe_name("name\u{202e}.pdf"), None);
        let row = data
            .conversations
            .get_mut(&id)
            .unwrap()
            .messages
            .iter_mut()
            .find(|m| m.id == row_id)
            .unwrap();
        row.dot_attachments[0].name = None;
        assert_eq!(preview_for(&data, id).as_deref(), Some("Attachment"));
    }

    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[::core::prelude::v1::test]
    fn native_direct_sidebar_attachment_only_preview() {
        use crate::View;
        use gpui_kit::test::TestWindowExt;
        use gpui_kit::*;
        use std::sync::Arc;
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                let (data, ids) = fixture();
                let dir = tempfile::tempdir().unwrap();
                let path = dir.path().join("workspace.json");
                let store = conclave::Store::new(path.clone()).lock().unwrap();
                store.save(&data).unwrap();
                let before = std::fs::read(&path).unwrap();
                let mut cx = gpui_kit::HeadlessAppContext::with_platform(
                    gpui_kit::platform::current_platform(true).text_system(),
                    Arc::new(gpui_kit::assets::Assets),
                    gpui_kit::platform::current_headless_renderer,
                );
                cx.update(gpui_kit::init);
                let opening = cx.update(move |cx| {
                    gpui_kit::open_window(
                        WindowOptions {
                            window_bounds: Some(WindowBounds::Windowed(Bounds {
                                origin: Default::default(),
                                size: size(px(1440.), px(900.)),
                            })),
                            focus: false,
                            show: false,
                            ..Default::default()
                        },
                        cx,
                        move |w, cx| cx.new(move |cx| View::new(store, data, w, cx)),
                    )
                });
                cx.run_until_parked();
                let window = cx.update(|cx| cx.windows().last().copied()).unwrap();
                drop(opening);
                cx.update_window(window, |_, w, app| {
                    w.render_frame(app);
                    let labels = gpui_kit::base::test_support::texts(w);
                    for (id, expected) in ids[..4].iter().zip([
                        "You: Attachment · report.pdf",
                        "You: Image",
                        "You: Literal caption",
                        export::REMOTE_DELETED_NOTICE,
                    ]) {
                        let key = SharedString::from(format!("account-{id}"));
                        assert!(w.find(key.clone()).visible());
                        assert!(
                            labels
                                .iter()
                                .any(|t| t.path().contains(&key.clone().into())
                                    && t.text() == expected),
                            "missing preview for {key}"
                        );
                    }
                    assert!(
                        w.try_find(SharedString::from(format!("account-{}", ids[4])))
                            .is_none()
                    );
                    assert!(
                        !labels
                            .iter()
                            .any(|t| t.text().contains("NEVER SHOW DELETED FILE")
                                || t.text().contains("NEVER SHOW GROUP MEMBER FILE"))
                    );
                })
                .unwrap();
                assert_eq!(std::fs::read(&path).unwrap(), before);
            })
            .unwrap()
            .join()
            .unwrap();
    }
}

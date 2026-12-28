//! Explicit, inert selected direct Dot transcript review. Unlike a heuristic
//! focus/previous-prompt export, this only includes exact chosen local rows
//! or every row within an explicitly chosen local inclusive range.
//! No writes, clipboard, transport, or external rendering occurs here.
use crate::{Account, Delivery, Error, Id, Message, Provider, Result, Role, Snapshot};
use crate::{active_route::RouteUse, export_html::TranscriptTarget};
use ring::digest::{Context, SHA256};
use serde::Serialize;
use std::{collections::BTreeMap, io::Write};

pub const MAX_SELECTED_ROWS: usize = 10_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Selection {
    /// Explicit chosen IDs in their exact current transcript order.
    Messages { ids: Vec<Id> },
    /// Every current row between these inclusive ordered boundary IDs.
    Range { first: Id, last: Id },
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Html,
    Markdown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Summary {
    account: Id,
    title: String,
    selection: Selection,
    format: Format,
    message_ids: Vec<Id>,
    bytes: usize,
    body_sha256: String,
    approval_sha256: String,
}
impl Summary {
    pub fn account(&self) -> Id {
        self.account
    }
    pub fn title(&self) -> &str {
        &self.title
    }
    pub fn selection(&self) -> &Selection {
        &self.selection
    }
    pub fn format(&self) -> Format {
        self.format
    }
    pub fn message_ids(&self) -> &[Id] {
        &self.message_ids
    }
    pub fn message_count(&self) -> usize {
        self.message_ids.len()
    }
    pub fn bytes(&self) -> usize {
        self.bytes
    }
    pub fn body_sha256(&self) -> &str {
        &self.body_sha256
    }
    pub fn approval_sha256(&self) -> &str {
        &self.approval_sha256
    }
}

/// Local immutable review candidate, not an output path or share capability.
/// Its body is never executed or automatically included in other contexts.
pub struct SelectedExportReview {
    summary: Summary,
    body: String,
}

fn selected_rows<'a>(
    state: &'a Snapshot,
    account: &Account,
    selection: &Selection,
) -> Result<Vec<&'a Message>> {
    let all = state.messages(account.id);
    if all.len() > MAX_SELECTED_ROWS {
        return Err(Error::Limit);
    }
    let mut positions = BTreeMap::new();
    for (index, row) in all.iter().enumerate() {
        if row.id.is_nil() || positions.insert(row.id, index).is_some() {
            return Err(Error::Conflict);
        }
    }
    let selected = match selection {
        Selection::Messages { ids } => {
            if ids.is_empty() {
                return Err(Error::Invalid("select at least one direct message"));
            }
            if ids.len() > MAX_SELECTED_ROWS {
                return Err(Error::Limit);
            }
            let mut prior = None;
            let mut selected = Vec::with_capacity(ids.len());
            for id in ids {
                let index = *positions.get(id).ok_or(Error::NotFound)?;
                if prior.is_some_and(|old| old >= index) {
                    return Err(Error::Conflict);
                }
                selected.push(&all[index]);
                prior = Some(index);
            }
            selected
        }
        Selection::Range { first, last } => {
            let start = *positions.get(first).ok_or(Error::NotFound)?;
            let end = *positions.get(last).ok_or(Error::NotFound)?;
            if start > end {
                return Err(Error::Conflict);
            }
            all[start..=end].iter().collect()
        }
    };
    let target = TranscriptTarget::DirectAccount(account.id);
    // Never silently skip an ineligible row in an explicitly selected range.
    // Show the caller a review failure; a smaller, explicit selection is separate.
    for row in &selected {
        if row.delivery != Delivery::Accepted
            || !matches!(row.role, Role::User | Role::Assistant)
            || row.member.is_some_and(|member| member != account.id)
            || row.text == crate::export::REMOTE_DELETED_NOTICE
            || crate::export::is_remote_deleted(state, target, row)
            || (row.text.trim().is_empty()
                && row.dot_attachments.is_empty()
                && row.image.is_none()
                && row.dot_file_upload.is_none())
        {
            return Err(Error::Invalid(
                "selected direct message is no longer eligible",
            ));
        }
    }
    Ok(selected)
}

struct DigestWriter(Context);
impl Write for DigestWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
fn revision(value: &impl Serialize) -> Result<[u8; 32]> {
    let mut writer = DigestWriter(Context::new(&SHA256));
    serde_json::to_writer(&mut writer, value).map_err(|_| Error::Local)?;
    writer
        .0
        .finish()
        .as_ref()
        .try_into()
        .map_err(|_| Error::Local)
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn digest_parts(parts: &[&[u8]]) -> String {
    let mut hash = Context::new(&SHA256);
    for part in parts {
        hash.update(&(part.len() as u64).to_be_bytes());
        hash.update(part);
    }
    hex(hash.finish().as_ref())
}
impl SelectedExportReview {
    pub fn prepare(state: &Snapshot, id: Id, selection: Selection, format: Format) -> Result<Self> {
        let active = state.active_account(id, RouteUse::Direct)?;
        let account = active.account();
        if account.provider != Provider::Dot {
            return Err(Error::Unsupported);
        }
        let rows = selected_rows(state, account, &selection)?;
        let body = match format {
            Format::Html => crate::export_html::render_selected_direct(state, account, &rows)?,
            Format::Markdown => crate::export::markdown_selected_direct(state, account, &rows)?,
        };
        let row_pins = rows
            .iter()
            .map(|m| Ok((m.id, revision(*m)?)))
            .collect::<Result<Vec<_>>>()?;
        let scope = revision(account)?;
        let chosen =
            serde_json::to_vec(&(&selection, &format, &row_pins)).map_err(|_| Error::Local)?;
        let body_sha256 = hex(ring::digest::digest(&SHA256, body.as_bytes()).as_ref());
        let approval_sha256 = digest_parts(&[
            b"conclave.direct-selected-export-preview.v1",
            &scope,
            &chosen,
            body.as_bytes(),
        ]);
        let summary = Summary {
            account: id,
            title: account.name.clone(),
            selection,
            format,
            message_ids: rows.iter().map(|m| m.id).collect(),
            bytes: body.len(),
            body_sha256,
            approval_sha256,
        };
        Ok(Self { summary, body })
    }
    pub fn summary(&self) -> &Summary {
        &self.summary
    }
    /// Literal Markdown or inert standalone HTML bytes. Preview only.
    pub fn body(&self) -> &str {
        &self.body
    }
    /// Exact selected scope/row revision and output bytes must still match.
    /// An explicit subset does not silently become a larger selection.
    pub fn matches_current(&self, state: &Snapshot) -> bool {
        Self::prepare(
            state,
            self.summary.account,
            self.summary.selection.clone(),
            self.summary.format,
        )
        .is_ok_and(|current| current.summary == self.summary && current.body == self.body)
    }
    /// Recheck exact approval digest and current review. Returns only inert
    /// bytes; a future destination/clipboard action requires its own scope.
    pub fn verify<'a>(&'a self, state: &Snapshot, approved_sha256: &str) -> Result<&'a str> {
        if approved_sha256 != self.summary.approval_sha256 || !self.matches_current(state) {
            return Err(Error::Conflict);
        }
        Ok(self.body())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dot_tombstone::RemoteTombstone;

    fn fixture() -> (Snapshot, Account, Vec<Id>) {
        let mut state = Snapshot::default();
        let mut account = Account::new(
            "Fixture <local>",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some("fixture-profile".into());
        account.remote_room = Some("fixture-room".into());
        state.add_account(account.clone()).unwrap();
        let other = Account::new(
            "Other private account",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let other_id = other.id;
        state.add_account(other).unwrap();
        state
            .append(
                other_id,
                Message::new(
                    Role::Assistant,
                    "OTHER private account body".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        let mut ids = Vec::new();
        for (index, (role, body, delivery)) in [
            (Role::User, "PRIVATE preceding prompt", Delivery::Accepted),
            (
                Role::Assistant,
                "  Literal **markdown** <script>Ω</script>\n[link](https://example.invalid)  ",
                Delivery::Accepted,
            ),
            (Role::User, "Explicit range interior", Delivery::Accepted),
            (Role::Assistant, "Last selected row", Delivery::Accepted),
            (Role::Assistant, "Unresolved assistant", Delivery::Unknown),
            (Role::Assistant, "Later adjacent answer", Delivery::Accepted),
        ]
        .into_iter()
        .enumerate()
        {
            let mut row = Message::new(role, body.into(), None, delivery).unwrap();
            row.remote_id = Some(format!("fixture-row-{index}"));
            if index == 1 {
                row.dot_attachments.push(crate::dot::RemoteAttachment {
                    attachment_id: Some("fixture-attachment".into()),
                    file_id: Some("file_fixture-selected".into()),
                    name: Some("<selected metadata>.txt".into()),
                    mime_type: Some("text/plain".into()),
                });
            }
            ids.push(row.id);
            state.append(account.id, row).unwrap();
        }
        (state, account, ids)
    }
    fn choose(ids: &[Id]) -> Selection {
        Selection::Messages { ids: ids.to_vec() }
    }
    fn row_mut(state: &mut Snapshot, account: Id, id: Id) -> &mut Message {
        state
            .conversations
            .get_mut(&account)
            .unwrap()
            .messages
            .iter_mut()
            .find(|m| m.id == id)
            .unwrap()
    }

    #[test]
    fn explicit_html_and_markdown_literal_only_selected_rows() {
        let (state, account, ids) = fixture();
        let chosen = choose(&[ids[1], ids[3]]);
        let html = SelectedExportReview::prepare(&state, account.id, chosen.clone(), Format::Html)
            .unwrap();
        let md =
            SelectedExportReview::prepare(&state, account.id, chosen.clone(), Format::Markdown)
                .unwrap();
        for review in [&html, &md] {
            assert_eq!(review.summary().account(), account.id);
            assert_eq!(review.summary().selection(), &chosen);
            assert_eq!(review.summary().message_ids(), &[ids[1], ids[3]]);
            assert_eq!(review.summary().message_count(), 2);
            assert_eq!(review.summary().bytes(), review.body().len());
            assert_eq!(
                review.summary().body_sha256(),
                hex(ring::digest::digest(&SHA256, review.body().as_bytes()).as_ref())
            );
            assert_eq!(
                review
                    .verify(&state, review.summary().approval_sha256())
                    .unwrap(),
                review.body()
            );
            assert!(review.verify(&state, "wrong").is_err());
            assert!(review.body().contains("Last selected row"));
            for hidden in [
                "PRIVATE preceding prompt",
                "Explicit range interior",
                "Unresolved assistant",
                "Later adjacent answer",
                "OTHER private account body",
                "Other private account",
                "file_fixture-selected",
                "fixture-profile",
            ] {
                assert!(
                    !review.body().contains(hidden),
                    "{hidden} leaked into selected output"
                );
            }
        }
        assert_eq!(html.summary().format(), Format::Html);
        assert_eq!(md.summary().format(), Format::Markdown);
        assert_ne!(
            html.summary().approval_sha256(),
            md.summary().approval_sha256()
        );
        assert!(
            html.body()
                .contains("Literal **markdown** &lt;script&gt;Ω&lt;/script&gt;")
        );
        assert!(html.body().contains("&lt;selected metadata&gt;.txt"));
        assert!(html.body().contains("script-src 'none'"));
        assert!(!html.body().contains("<script>") && !html.body().contains("<a href="));
        assert!(
            md.body()
                .contains(state.messages(account.id)[1].text.as_str())
        );
        assert!(!md.body().contains("selected metadata"));
    }

    #[test]
    fn exact_order_and_inclusive_range_no_silent_gaps() {
        let (mut state, account, ids) = fixture();
        let range = Selection::Range {
            first: ids[1],
            last: ids[3],
        };
        let review =
            SelectedExportReview::prepare(&state, account.id, range.clone(), Format::Markdown)
                .unwrap();
        assert_eq!(review.summary().message_ids(), &ids[1..=3]);
        assert!(review.body().contains("Explicit range interior"));
        assert!(!review.body().contains("PRIVATE preceding prompt"));
        for bad in [
            choose(&[]),
            choose(&[ids[1], ids[1]]),
            choose(&[ids[3], ids[1]]),
            choose(&[Id::new_v4()]),
            Selection::Range {
                first: ids[3],
                last: ids[1],
            },
            Selection::Range {
                first: ids[3],
                last: ids[5],
            }, // Unknown interior
            Selection::Range {
                first: ids[1],
                last: Id::new_v4(),
            },
        ] {
            assert!(SelectedExportReview::prepare(&state, account.id, bad, Format::Html).is_err());
        }
        let single = SelectedExportReview::prepare(
            &state,
            account.id,
            Selection::Range {
                first: ids[1],
                last: ids[1],
            },
            Format::Markdown,
        )
        .unwrap();
        assert_eq!(single.summary().message_count(), 1);
        state
            .append(
                account.id,
                Message::new(
                    Role::Assistant,
                    "New outside range".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        assert!(review.matches_current(&state));
        // A new row between the chosen boundaries invalidates the exact
        // original range. An independently renewed review explicitly includes it.
        let inserted = Message::new(
            Role::Assistant,
            "New inside range".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        let inserted_id = inserted.id;
        state
            .conversations
            .get_mut(&account.id)
            .unwrap()
            .messages
            .insert(3, inserted);
        assert!(!review.matches_current(&state));
        let current =
            SelectedExportReview::prepare(&state, account.id, range, Format::Markdown).unwrap();
        assert_eq!(
            current.summary().message_ids(),
            &[ids[1], ids[2], inserted_id, ids[3]]
        );
        assert!(current.body().contains("New inside range"));
        assert!(single.matches_current(&state));
    }

    #[test]
    fn stale_revision_account_owner_and_tombstone_reject_exact_preview() {
        let (state, account, ids) = fixture();
        let review =
            SelectedExportReview::prepare(&state, account.id, choose(&[ids[1]]), Format::Markdown)
                .unwrap();
        let mut changed = state.clone();
        row_mut(&mut changed, account.id, ids[1]).created_at_ms += 1;
        // Markdown output doesn't show recorded time, but the row revision
        // still changed and cannot reuse the prior approval.
        let replacement = SelectedExportReview::prepare(
            &changed,
            account.id,
            choose(&[ids[1]]),
            Format::Markdown,
        )
        .unwrap();
        assert_eq!(replacement.body(), review.body());
        assert_ne!(
            replacement.summary().approval_sha256(),
            review.summary().approval_sha256()
        );
        assert!(!review.matches_current(&changed));
        let mut changed = state.clone();
        row_mut(&mut changed, account.id, ids[1]).text = "Changed same UUID".into();
        assert!(
            review
                .verify(&changed, review.summary().approval_sha256())
                .is_err()
        );
        let mut changed = state.clone();
        changed
            .accounts
            .iter_mut()
            .find(|a| a.id == account.id)
            .unwrap()
            .remote_room = Some("different-room".into());
        assert!(!review.matches_current(&changed));
        let mut changed = state.clone();
        changed
            .create_owned_room(
                "Now group owned",
                vec![account.id],
                crate::room::RoomMode::Manual,
            )
            .unwrap();
        assert!(!review.matches_current(&changed));
        assert!(
            SelectedExportReview::prepare(&changed, account.id, choose(&[ids[1]]), Format::Html)
                .is_err()
        );
        let mut changed = state.clone();
        let deletion = RemoteTombstone::from_wire(
            &account,
            &serde_json::json!({
                "id":"fixture-row-1","room_id":"fixture-room","deleted_at":"2026-01-01T00:00:00Z"
            }),
        )
        .unwrap()
        .unwrap();
        changed.dot_tombstones.insert(&account, deletion).unwrap();
        assert_eq!(
            changed.messages(account.id)[1].text,
            state.messages(account.id)[1].text
        );
        assert!(!review.matches_current(&changed));
        assert!(
            SelectedExportReview::prepare(&changed, account.id, choose(&[ids[1]]), Format::Html)
                .is_err()
        );
        let unrelated =
            SelectedExportReview::prepare(&state, account.id, choose(&[ids[3]]), Format::Html)
                .unwrap();
        assert!(unrelated.matches_current(&changed));
    }

    #[test]
    fn selected_non_direct_non_dot_and_redacted_rows_fail_closed() {
        let (mut state, account, ids) = fixture();
        let other = state
            .accounts
            .iter()
            .find(|a| a.id != account.id)
            .unwrap()
            .id;
        assert!(
            SelectedExportReview::prepare(
                &state,
                account.id,
                choose(&[state.messages(other)[0].id]),
                Format::Html
            )
            .is_err()
        );
        row_mut(&mut state, account.id, ids[1]).member = Some(other);
        assert!(
            SelectedExportReview::prepare(&state, account.id, choose(&[ids[1]]), Format::Html)
                .is_err()
        );
        row_mut(&mut state, account.id, ids[1]).member = None;
        row_mut(&mut state, account.id, ids[1]).text = crate::export::REMOTE_DELETED_NOTICE.into();
        assert!(
            SelectedExportReview::prepare(&state, account.id, choose(&[ids[1]]), Format::Markdown)
                .is_err()
        );
        let gemini = Account::new(
            "Deferred",
            Provider::GeminiApi,
            Provider::GeminiApi.default_url(),
            "fixture-model",
        )
        .unwrap();
        let mid = gemini.id;
        state.add_account(gemini).unwrap();
        let row =
            Message::new(Role::Assistant, "Deferred".into(), None, Delivery::Accepted).unwrap();
        let rid = row.id;
        state.append(mid, row).unwrap();
        assert!(SelectedExportReview::prepare(&state, mid, choose(&[rid]), Format::Html).is_err());
    }
}

//! Explicit, inert selected direct Dot transcript review. Unlike a heuristic
//! focus/previous-prompt export, this only includes exact chosen local rows
//! or every row within an explicitly chosen local inclusive range.
//! Source preview is inert. Only a separate consumed destination review can
//! write its exact approved bytes to a new local file. No clipboard/transport
//! or external rendering occurs here.
use crate::{Account, Delivery, Error, Id, Message, Provider, Result, Role, Snapshot};
use crate::{active_route::RouteUse, export_html::TranscriptTarget};
use ring::digest::{Context, SHA256};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    io::Write,
    path::{Path, PathBuf},
};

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
    Json,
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
    // JSON carries an explicit export timestamp. Keep it immutable so a
    // later source/destination verification never regenerates different bytes.
    exported_at_ms: u64,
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
    // Never silently skip an ineligible row in an explicitly selected range.
    for row in &selected {
        if !row_eligible(state, account, row) {
            return Err(Error::Invalid(
                "selected direct message is no longer eligible",
            ));
        }
    }
    Ok(selected)
}

fn row_eligible(state: &Snapshot, account: &Account, row: &Message) -> bool {
    let target = TranscriptTarget::DirectAccount(account.id);
    row.delivery == Delivery::Accepted
        && matches!(row.role, Role::User | Role::Assistant)
        && row.member.is_none_or(|member| member == account.id)
        && row.text != crate::export::REMOTE_DELETED_NOTICE
        && !crate::export::is_remote_deleted(state, target, row)
        && (!row.text.trim().is_empty()
            || !row.dot_attachments.is_empty()
            || row.image.is_some()
            || row.dot_file_upload.is_some())
}

/// Read-only boundary candidates for the exact current direct Dot transcript.
/// The review still validates every row inside an explicitly selected range.
pub fn eligible_rows(state: &Snapshot, id: Id) -> Result<Vec<&Message>> {
    let active = state.active_account(id, RouteUse::Direct)?;
    let account = active.account();
    if account.provider != Provider::Dot {
        return Err(Error::Unsupported);
    }
    let all = state.messages(id);
    if all.len() > MAX_SELECTED_ROWS {
        return Err(Error::Limit);
    }
    let mut ids = std::collections::BTreeSet::new();
    let mut eligible = Vec::new();
    for row in all {
        if row.id.is_nil() || !ids.insert(row.id) {
            return Err(Error::Conflict);
        }
        if row_eligible(state, account, row) {
            eligible.push(row);
        }
    }
    Ok(eligible)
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
        Self::prepare_at(state, id, selection, format, crate::now_ms())
    }
    fn prepare_at(
        state: &Snapshot,
        id: Id,
        selection: Selection,
        format: Format,
        exported_at_ms: u64,
    ) -> Result<Self> {
        let active = state.active_account(id, RouteUse::Direct)?;
        let account = active.account();
        if account.provider != Provider::Dot {
            return Err(Error::Unsupported);
        }
        let rows = selected_rows(state, account, &selection)?;
        let body = match format {
            Format::Html => crate::export_html::render_selected_direct(state, account, &rows)?,
            Format::Markdown => crate::export::markdown_selected_direct(state, account, &rows)?,
            Format::Json => {
                crate::export_json::render_selected_direct(state, account, &rows, exported_at_ms)?
            }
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
        Ok(Self {
            summary,
            body,
            exported_at_ms,
        })
    }
    pub fn summary(&self) -> &Summary {
        &self.summary
    }
    /// Literal Markdown, schema-v2 JSON or inert standalone HTML. Preview only.
    pub fn body(&self) -> &str {
        &self.body
    }
    /// Exact selected scope/row revision and output bytes must still match.
    /// An explicit subset does not silently become a larger selection.
    pub fn matches_current(&self, state: &Snapshot) -> bool {
        Self::prepare_at(
            state,
            self.summary.account,
            self.summary.selection.clone(),
            self.summary.format,
            self.exported_at_ms,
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

/// Exact local destination review, separate from the source-only preview.
/// The source review stays immutable and caller-owned; no second body copy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DestinationSummary {
    source: Summary,
    destination: PathBuf,
    approval_sha256: String,
}
impl DestinationSummary {
    pub fn source(&self) -> &Summary {
        &self.source
    }
    pub fn destination(&self) -> &Path {
        &self.destination
    }
    pub fn approval_sha256(&self) -> &str {
        &self.approval_sha256
    }
}

/// The reviewed new file and its parent directory identity. Consumed on
/// confirmation (including failure); dropping/cancelling never opens a file.
pub struct DestinationReview {
    summary: DestinationSummary,
    output: crate::export::PinnedOutput,
}

fn exact_destination(format: Format, path: &Path) -> Result<crate::export::PinnedOutput> {
    let extension = match format {
        Format::Html => "html",
        Format::Markdown => "md",
        Format::Json => "json",
    };
    // Unlike download destinations, the selected export path is an explicit
    // absolute spelling. Reject lexical aliases (embedded ".", repeated
    // separators, trailing separator) rather than silently normalizing them.
    // The shared PinnedOutput handles bounds, no-follow directory traversal,
    // absence of the final entry and retained directory descriptor.
    let normalized = path.components().collect::<PathBuf>();
    if !path.is_absolute()
        || path.extension().and_then(|value| value.to_str()) != Some(extension)
        || normalized.as_os_str() != path.as_os_str()
    {
        return Err(Error::Invalid(
            "new exact absolute export path with matching extension",
        ));
    }
    crate::export::PinnedOutput::prepare(path)
}

fn destination_approval(
    source: &SelectedExportReview,
    output: &crate::export::PinnedOutput,
) -> Result<String> {
    let path = output
        .path()
        .to_str()
        .ok_or(Error::Invalid("UTF-8 export path"))?;
    Ok(digest_parts(&[
        b"conclave.direct-selected-export-destination.v1",
        source.summary.approval_sha256.as_bytes(),
        source.summary.body_sha256.as_bytes(),
        path.as_bytes(),
        &output.parent_identity(),
        source.body.as_bytes(),
    ]))
}

impl DestinationReview {
    /// Explicit source approval, followed by pinning a separately reviewed
    /// destination. This only reads metadata; no file is created here.
    pub fn prepare(
        state: &Snapshot,
        source: &SelectedExportReview,
        approved_source_sha256: &str,
        destination: &Path,
    ) -> Result<Self> {
        source.verify(state, approved_source_sha256)?;
        let output = exact_destination(source.summary.format, destination)?;
        let approval_sha256 = destination_approval(source, &output)?;
        Ok(Self {
            summary: DestinationSummary {
                source: source.summary.clone(),
                destination: output.path().to_owned(),
                approval_sha256,
            },
            output,
        })
    }
    pub fn summary(&self) -> &DestinationSummary {
        &self.summary
    }

    /// Consume this exact destination review. The still-present source
    /// preview, current input path, exact approval and current selected rows
    /// must all agree. The shared writer rechecks the current parent identity
    /// and exclusively creates a mode-0600 file through the reviewed fd.
    pub fn confirm(
        self,
        state: &Snapshot,
        current_source: &SelectedExportReview,
        current_destination: &Path,
        approved_sha256: &str,
    ) -> Result<DestinationSummary> {
        if approved_sha256 != self.summary.approval_sha256
            || current_source.summary() != &self.summary.source
            || current_destination.as_os_str() != self.summary.destination.as_os_str()
            || destination_approval(current_source, &self.output)? != self.summary.approval_sha256
        {
            return Err(Error::Conflict);
        }
        let bytes = current_source.verify(state, self.summary.source.approval_sha256())?;
        // All serializers already enforce their output cap; require exactly
        // the byte length reviewed, not a newly computed size or changed file.
        if bytes.len() != self.summary.source.bytes() {
            return Err(Error::Conflict);
        }
        self.output
            .write(bytes.as_bytes(), self.summary.source.bytes())?;
        Ok(self.summary)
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
    fn selected_json_schema_exact_subset_and_immutable_timestamp() {
        use serde_json::Value;
        let (mut state, account, ids) = fixture();
        let timestamp = 1_700_000_000_001;
        row_mut(&mut state, account.id, ids[1]).created_at_ms = 1_700_000_000_123;
        row_mut(&mut state, account.id, ids[3]).created_at_ms = 0;
        let selected = choose(&[ids[1], ids[3]]);
        let before = serde_json::to_vec(&state).unwrap();
        let review = SelectedExportReview::prepare_at(
            &state,
            account.id,
            selected.clone(),
            Format::Json,
            timestamp,
        )
        .unwrap();
        assert_eq!(review.summary().format(), Format::Json);
        assert_eq!(review.summary().selection(), &selected);
        assert_eq!(review.summary().message_ids(), &[ids[1], ids[3]]);
        assert_eq!(review.summary().bytes(), review.body().len());
        assert_eq!(
            review.summary().body_sha256(),
            hex(ring::digest::digest(&SHA256, review.body().as_bytes()).as_ref())
        );
        let document: Value = serde_json::from_str(review.body()).unwrap();
        assert_eq!(document["schemaVersion"], 2);
        assert_eq!(document["kind"], "bot");
        assert_eq!(document["title"], "Fixture <local> (Dot)");
        assert_eq!(document["exportedAt"], "2023-11-14T22:13:20.001Z");
        assert_eq!(
            document["platform"],
            serde_json::json!({"id":"dot","name":"Dot"})
        );
        assert_eq!(
            document["participants"],
            serde_json::json!([
                {"name":"Me","role":"user"},
                {"name":"Fixture <local>","role":"bot","platform":"Dot"}
            ])
        );
        let rows = document["messages"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[0],
            serde_json::json!({
                "sender":"Fixture <local>",
                "role":"assistant",
                "timestamp":"2023-11-14T22:13:20.123Z",
                "text":state.messages(account.id)[1].text,
                "delivery":"accepted",
                "attachments":[{"kind":"file","name":"<selected metadata>.txt","mimeType":"text/plain"}]
            })
        );
        assert_eq!(
            rows[1],
            serde_json::json!({
                "sender":"Fixture <local>", "role":"assistant", "text":"Last selected row", "delivery":"accepted"
            })
        );
        for hidden in [
            "PRIVATE preceding prompt",
            "Explicit range interior",
            "Unresolved assistant",
            "Later adjacent answer",
            "OTHER private account body",
            "Other private account",
            "fixture-attachment",
            "file_fixture-selected",
            "fixture-profile",
            "fixture-room",
            "fixture-row-",
            "remote_id",
            "remote_profile",
            "remote_room",
            "base_url",
            "sha256",
        ] {
            assert!(!review.body().contains(hidden), "{hidden}");
        }
        for id in std::iter::once(account.id).chain(ids.iter().copied()) {
            assert!(!review.body().contains(&id.to_string()));
        }
        assert!(review.body().ends_with('\n'));
        #[cfg(target_os = "linux")]
        {
            let temp = tempfile::tempdir().unwrap();
            let whole = crate::export_json::JsonExportReview::prepare_at(
                &state,
                TranscriptTarget::DirectAccount(account.id),
                &temp.path().join("whole.json"),
                timestamp,
            )
            .unwrap();
            let mut equivalent: Value = serde_json::from_str(whole.json()).unwrap();
            let all = equivalent["messages"].as_array().unwrap();
            equivalent["messages"] = Value::Array(vec![all[1].clone(), all[3].clone()]);
            assert_eq!(document, equivalent);
            assert!(!temp.path().join("whole.json").exists());
        }
        assert!(review.matches_current(&state));
        assert_eq!(
            review
                .verify(&state, review.summary().approval_sha256())
                .unwrap(),
            review.body()
        );
        assert!(review.verify(&state, "wrong").is_err());
        assert_eq!(serde_json::to_vec(&state).unwrap(), before);

        // A fresh review may have a new exportedAt. The already reviewed
        // body can still be verified using its exact frozen timestamp.
        let renewed = SelectedExportReview::prepare_at(
            &state,
            account.id,
            selected,
            Format::Json,
            timestamp + 1,
        )
        .unwrap();
        assert_ne!(renewed.body(), review.body());
        assert_ne!(
            renewed.summary().approval_sha256(),
            review.summary().approval_sha256()
        );
        assert!(review.matches_current(&state));
        let live =
            SelectedExportReview::prepare(&state, account.id, choose(&[ids[1]]), Format::Json)
                .unwrap();
        assert!(live.matches_current(&state));
    }

    #[test]
    fn selected_json_range_and_stale_hidden_revision_fail_closed() {
        let (mut state, account, ids) = fixture();
        let timestamp = 1_700_000_000_001;
        let range = Selection::Range {
            first: ids[1],
            last: ids[3],
        };
        let source = SelectedExportReview::prepare_at(
            &state,
            account.id,
            range.clone(),
            Format::Json,
            timestamp,
        )
        .unwrap();
        let parsed: serde_json::Value = serde_json::from_str(source.body()).unwrap();
        let rows = parsed["messages"].as_array().unwrap();
        assert_eq!(
            rows.iter()
                .map(|row| row["text"].as_str().unwrap())
                .collect::<Vec<_>>(),
            state.messages(account.id)[1..=3]
                .iter()
                .map(|row| row.text.as_str())
                .collect::<Vec<_>>()
        );
        assert_eq!(source.summary().message_ids(), &ids[1..=3]);
        let missing = Id::new_v4();
        for bad in [
            choose(&[]),
            choose(&[ids[1], ids[1]]),
            choose(&[ids[3], ids[1]]),
            choose(&[missing]),
            choose(&[ids[4]]),
            Selection::Range {
                first: ids[3],
                last: ids[5],
            },
            Selection::Range {
                first: ids[3],
                last: ids[1],
            },
            Selection::Range {
                first: ids[1],
                last: missing,
            },
        ] {
            assert!(
                SelectedExportReview::prepare_at(&state, account.id, bad, Format::Json, timestamp)
                    .is_err()
            );
        }
        let mut changed = state.clone();
        // This private ID change does not alter the JSON body, but the
        // approval's exact row revision must still become invalid.
        row_mut(&mut changed, account.id, ids[1]).remote_id = Some("different-private-id".into());
        let renewed = SelectedExportReview::prepare_at(
            &changed,
            account.id,
            range.clone(),
            Format::Json,
            timestamp,
        )
        .unwrap();
        assert_eq!(renewed.body(), source.body());
        assert_ne!(
            renewed.summary().approval_sha256(),
            source.summary().approval_sha256()
        );
        assert!(!source.matches_current(&changed));
        let mut changed = state.clone();
        changed.account_mut(account.id).unwrap().remote_room = Some("changed-route".into());
        assert!(!source.matches_current(&changed));
        let mut changed = state.clone();
        changed
            .create_owned_room("Group owner", vec![account.id], crate::RoomMode::Manual)
            .unwrap();
        assert!(!source.matches_current(&changed));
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
        assert!(!source.matches_current(&changed));
        assert!(
            SelectedExportReview::prepare_at(&changed, account.id, range, Format::Json, timestamp)
                .is_err()
        );

        state
            .append(
                account.id,
                Message::new(
                    Role::Assistant,
                    "Outside range".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        assert!(source.matches_current(&state));
        state
            .conversations
            .get_mut(&account.id)
            .unwrap()
            .messages
            .insert(
                3,
                Message::new(
                    Role::Assistant,
                    "Inside range".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            );
        assert!(!source.matches_current(&state));
    }

    #[test]
    fn selected_json_bounded_writer_counts_json_escaping() {
        let (mut state, account, _) = fixture();
        let escaped = "\u{1}".repeat(crate::MAX_TEXT);
        // 14 * 256KiB raw is under the cap, but each ASCII control byte
        // becomes a six-byte JSON escape, so serialization must fail closed.
        let mut ids = Vec::new();
        for _ in 0..14 {
            let row =
                Message::new(Role::Assistant, escaped.clone(), None, Delivery::Accepted).unwrap();
            ids.push(state.append(account.id, row).unwrap());
        }
        assert!(ids.len() * escaped.len() < crate::export_json::MAX_JSON_BYTES);
        assert!(ids.len() * escaped.len() * 6 > crate::export_json::MAX_JSON_BYTES);
        assert!(matches!(
            SelectedExportReview::prepare(&state, account.id, choose(&ids), Format::Json),
            Err(Error::Limit)
        ));
        let single =
            SelectedExportReview::prepare(&state, account.id, choose(&ids[..1]), Format::Json)
                .unwrap();
        let parsed: serde_json::Value = serde_json::from_str(single.body()).unwrap();
        assert_eq!(
            parsed["messages"][0]["text"].as_str(),
            Some(escaped.as_str())
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn selected_json_exact_review_timestamp_destination_and_no_writes_on_stale() {
        let (state, account, ids) = fixture();
        let timestamp = 1_700_000_000_001;
        let selection = choose(&[ids[1]]);
        let source = SelectedExportReview::prepare_at(
            &state,
            account.id,
            selection.clone(),
            Format::Json,
            timestamp,
        )
        .unwrap();
        let later = SelectedExportReview::prepare_at(
            &state,
            account.id,
            selection.clone(),
            Format::Json,
            timestamp + 99,
        )
        .unwrap();
        let markdown = SelectedExportReview::prepare_at(
            &state,
            account.id,
            selection,
            Format::Markdown,
            timestamp,
        )
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("точный.json");
        for bad in [
            dir.path().join("wrong.md"),
            dir.path().join("bad.JSON"),
            PathBuf::from(format!("{}/./alias.json", dir.path().display())),
            PathBuf::from("relative.json"),
        ] {
            assert!(
                DestinationReview::prepare(
                    &state,
                    &source,
                    source.summary().approval_sha256(),
                    &bad
                )
                .is_err()
            );
        }
        let review = reviewed_destination(&state, &source, &path);
        assert!(!path.exists());
        assert!(confirm_destination(review, &state, &later, &path).is_err());
        let review = reviewed_destination(&state, &source, &path);
        assert!(confirm_destination(review, &state, &markdown, &path).is_err());
        let mut changed = state.clone();
        row_mut(&mut changed, account.id, ids[1]).created_at_ms += 1;
        let review = reviewed_destination(&state, &source, &path);
        assert!(confirm_destination(review, &changed, &source, &path).is_err());
        assert!(!path.exists());
        let review = reviewed_destination(&state, &source, &path);
        let summary = confirm_destination(review, &state, &source, &path).unwrap();
        assert_eq!(summary.source(), source.summary());
        assert_eq!(std::fs::read(&path).unwrap(), source.body().as_bytes());
        assert!(
            DestinationReview::prepare(&state, &source, source.summary().approval_sha256(), &path)
                .is_err()
        );
    }

    #[test]
    fn exact_order_and_inclusive_range_no_silent_gaps() {
        let (mut state, account, ids) = fixture();
        assert_eq!(
            eligible_rows(&state, account.id)
                .unwrap()
                .iter()
                .map(|row| row.id)
                .collect::<Vec<_>>(),
            vec![ids[0], ids[1], ids[2], ids[3], ids[5]]
        );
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

    #[cfg(target_os = "linux")]
    fn reviewed_destination(
        state: &Snapshot,
        source: &SelectedExportReview,
        path: &Path,
    ) -> DestinationReview {
        DestinationReview::prepare(state, source, source.summary().approval_sha256(), path).unwrap()
    }
    #[cfg(target_os = "linux")]
    fn confirm_destination(
        review: DestinationReview,
        state: &Snapshot,
        source: &SelectedExportReview,
        path: &Path,
    ) -> Result<DestinationSummary> {
        let digest = review.summary().approval_sha256().to_owned();
        review.confirm(state, source, path, &digest)
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn selected_destination_exact_bytes_mode_and_cancel() {
        use std::{fs, os::unix::fs::PermissionsExt};
        let (state, account, ids) = fixture();
        let dir = tempfile::tempdir().unwrap();
        for (format, ext) in [
            (Format::Html, "html"),
            (Format::Markdown, "md"),
            (Format::Json, "json"),
        ] {
            let source = SelectedExportReview::prepare(
                &state,
                account.id,
                choose(&[ids[1], ids[3]]),
                format,
            )
            .unwrap();
            let path = dir.path().join(format!("selected.{ext}"));
            let cancelled = reviewed_destination(&state, &source, &path);
            let expected = cancelled.summary().approval_sha256().to_owned();
            assert_eq!(cancelled.summary().source(), source.summary());
            assert_eq!(cancelled.summary().destination(), path);
            assert_ne!(expected, source.summary().approval_sha256());
            drop(cancelled);
            assert!(
                !path.exists(),
                "dropping reviewed destination must not create output"
            );
            let review = reviewed_destination(&state, &source, &path);
            assert_eq!(review.summary().approval_sha256(), expected);
            assert!(!path.exists());
            let receipt = confirm_destination(review, &state, &source, &path).unwrap();
            let bytes = fs::read(&path).unwrap();
            assert_eq!(bytes, source.body().as_bytes());
            assert_eq!(receipt.source().bytes(), bytes.len());
            assert_eq!(
                receipt.source().body_sha256(),
                hex(ring::digest::digest(&SHA256, &bytes).as_ref())
            );
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
            assert!(
                DestinationReview::prepare(
                    &state,
                    &source,
                    source.summary().approval_sha256(),
                    &path
                )
                .is_err()
            );
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn selected_destination_wrong_approval_source_path_and_stale_state_no_writes() {
        let (state, account, ids) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let source =
            SelectedExportReview::prepare(&state, account.id, choose(&[ids[1]]), Format::Markdown)
                .unwrap();
        let other =
            SelectedExportReview::prepare(&state, account.id, choose(&[ids[3]]), Format::Markdown)
                .unwrap();
        let path = dir.path().join("reviewed.md");
        let different_path = dir.path().join("different.md");
        let alias = PathBuf::from(format!("{}/./reviewed.md", dir.path().display()));
        assert!(
            DestinationReview::prepare(&state, &source, "wrong source approval", &path).is_err()
        );
        assert!(
            DestinationReview::prepare(&state, &source, source.summary().approval_sha256(), &alias)
                .is_err()
        );
        assert!(
            DestinationReview::prepare(
                &state,
                &source,
                source.summary().approval_sha256(),
                Path::new("relative.md")
            )
            .is_err()
        );
        assert!(
            DestinationReview::prepare(
                &state,
                &source,
                source.summary().approval_sha256(),
                &dir.path().join("wrong.html")
            )
            .is_err()
        );
        let review = reviewed_destination(&state, &source, &path);
        assert!(
            review
                .confirm(&state, &source, &path, "wrong destination approval")
                .is_err()
        );
        for changed_path in [&different_path, &alias] {
            let review = reviewed_destination(&state, &source, &path);
            assert!(confirm_destination(review, &state, &source, changed_path).is_err());
        }
        let review = reviewed_destination(&state, &source, &path);
        assert!(confirm_destination(review, &state, &other, &path).is_err());
        let review = reviewed_destination(&state, &source, &path);
        let mut changed = state.clone();
        row_mut(&mut changed, account.id, ids[1]).created_at_ms += 1;
        assert!(confirm_destination(review, &changed, &source, &path).is_err());
        let review = reviewed_destination(&state, &source, &path);
        let mut changed = state.clone();
        changed
            .create_owned_room(
                "Group owner fixture",
                vec![account.id],
                crate::room::RoomMode::Manual,
            )
            .unwrap();
        assert!(confirm_destination(review, &changed, &source, &path).is_err());
        let review = reviewed_destination(&state, &source, &path);
        let mut changed = state.clone();
        let deleted = RemoteTombstone::from_wire(
            &account,
            &serde_json::json!({
                "id":"fixture-row-1","room_id":"fixture-room","deleted_at":"2026-01-01T00:00:00Z"
            }),
        )
        .unwrap()
        .unwrap();
        changed.dot_tombstones.insert(&account, deleted).unwrap();
        assert!(confirm_destination(review, &changed, &source, &path).is_err());
        assert!(!path.exists() && !different_path.exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn selected_destination_parent_replacement_symlink_and_existing_alias_reject() {
        use std::{fs, os::unix::fs::symlink};
        let (state, account, ids) = fixture();
        let source =
            SelectedExportReview::prepare(&state, account.id, choose(&[ids[1]]), Format::Html)
                .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let parent = dir.path().join("parent");
        let moved = dir.path().join("moved");
        let other = dir.path().join("other");
        fs::create_dir(&parent).unwrap();
        fs::create_dir(&other).unwrap();
        let path = parent.join("selected.html");
        let review = reviewed_destination(&state, &source, &path);
        fs::rename(&parent, &moved).unwrap();
        fs::create_dir(&parent).unwrap();
        assert!(confirm_destination(review, &state, &source, &path).is_err());
        assert!(!path.exists() && !moved.join("selected.html").exists());
        let second = parent.join("second.html");
        let review = reviewed_destination(&state, &source, &second);
        fs::remove_dir(&parent).unwrap();
        symlink(&other, &parent).unwrap();
        assert!(confirm_destination(review, &state, &source, &second).is_err());
        assert!(
            DestinationReview::prepare(&state, &source, source.summary().approval_sha256(), &path)
                .is_err()
        );
        assert!(!other.join("second.html").exists() && !other.join("selected.html").exists());
        fs::remove_file(&parent).unwrap();
        fs::create_dir(&parent).unwrap();
        let target = other.join("private-existing");
        fs::write(&target, b"untouched").unwrap();
        let review = reviewed_destination(&state, &source, &path);
        symlink(&target, &path).unwrap();
        assert!(confirm_destination(review, &state, &source, &path).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"untouched");
        assert!(
            DestinationReview::prepare(&state, &source, source.summary().approval_sha256(), &path)
                .is_err()
        );
        fs::remove_file(&path).unwrap();
        fs::hard_link(&target, &path).unwrap();
        assert!(
            DestinationReview::prepare(&state, &source, source.summary().approval_sha256(), &path)
                .is_err()
        );
        assert_eq!(fs::read(&target).unwrap(), b"untouched");
        fs::remove_file(&path).unwrap();
        let review = reviewed_destination(&state, &source, &path);
        fs::write(&path, b"new preexisting file").unwrap();
        assert!(confirm_destination(review, &state, &source, &path).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"new preexisting file");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn selected_destination_unwritable_parent_stays_closed() {
        use std::{fs, os::unix::fs::PermissionsExt};
        // Root can legitimately bypass ordinary DAC; other selected-output
        // tests still assert private file permissions in every environment.
        if rustix::process::geteuid().is_root() {
            return;
        }
        let (state, account, ids) = fixture();
        let source =
            SelectedExportReview::prepare(&state, account.id, choose(&[ids[1]]), Format::Markdown)
                .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let parent = dir.path().join("readonly");
        fs::create_dir(&parent).unwrap();
        let path = parent.join("selected.md");
        let review = reviewed_destination(&state, &source, &path);
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o500)).unwrap();
        let result = confirm_destination(review, &state, &source, &path);
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(result.is_err());
        assert!(!path.exists());
    }
}

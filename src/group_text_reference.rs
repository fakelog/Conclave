//! Explicit local text-file reference preparation, based on MIT BotArk
//! roomAttachments.ts (bb0d6f53). No provider, composer, history, dispatch,
//! recursive directory reading or reference persistence.
use crate::{Account, Error, Id, MemberEpoch, Result, Snapshot};
use std::{
    collections::BTreeSet,
    io::Read,
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use zeroize::Zeroizing;

pub const MAX_ATTACHMENT_FILE_BYTES: usize = 200_000;
pub const MAX_ATTACHMENT_TEXT_UNITS: usize = 100_000;
pub const MAX_ATTACHMENTS_PER_PICK: usize = 8;
pub const MAX_ROOM_REFERENCES: usize = 12;
// Bound the number of rejected rows reported by this API as well.
const MAX_CHOOSER_ROWS: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16LeBom,
    Utf16BeBom,
    Utf16LeHeuristic,
    Utf16BeHeuristic,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkipReason {
    TooLarge,
    Empty,
    Binary,
    ReadFailed,
    TooMany,
    InvalidMetadata,
}
pub struct SkippedReference {
    name: String,
    reason: SkipReason,
}
impl SkippedReference {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn reason(&self) -> SkipReason {
        self.reason
    }
}
/// Exact selected path and its explicitly reviewed display metadata. MIME is
/// a caller-declared text type; it is never claimed to be detected/verified.
pub struct Selection<'a> {
    path: &'a Path,
    reviewed_name: &'a str,
    declared_mime: &'a str,
}
impl<'a> Selection<'a> {
    pub fn new(path: &'a Path, reviewed_name: &'a str, declared_mime: &'a str) -> Self {
        Self {
            path,
            reviewed_name,
            declared_mime,
        }
    }
}
pub struct TextReference {
    id: Id,
    name: String,
    declared_mime: String,
    source_bytes: usize,
    source_sha256: String,
    retained_sha256: String,
    encoding: Encoding,
    decoded_units: usize,
    omitted_units: usize,
    replacement_units: usize,
    text: Zeroizing<String>,
}
impl TextReference {
    pub fn id(&self) -> Id {
        self.id
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn declared_mime(&self) -> &str {
        &self.declared_mime
    }
    pub fn source_bytes(&self) -> usize {
        self.source_bytes
    }
    pub fn source_sha256(&self) -> &str {
        &self.source_sha256
    }
    pub fn retained_sha256(&self) -> &str {
        &self.retained_sha256
    }
    pub fn encoding(&self) -> Encoding {
        self.encoding
    }
    pub fn decoded_units(&self) -> usize {
        self.decoded_units
    }
    pub fn omitted_units(&self) -> usize {
        self.omitted_units
    }
    pub fn replacement_units(&self) -> usize {
        self.replacement_units
    }
    /// Inert literal candidate only, not an addressed prompt or approval.
    pub fn text(&self) -> &str {
        self.text.as_str()
    }
}
/// An owned exact roster pin only, safe to pass to a local file worker.
/// It contains no message history, credentials, composer or dispatch state.
#[derive(Clone, PartialEq, Eq)]
pub struct ReferenceScope {
    group: Id,
    name: String,
    members: Vec<(Account, MemberEpoch)>,
}
impl ReferenceScope {
    pub fn capture(state: &Snapshot, group: Id) -> Result<Self> {
        let mut rooms = state.rooms.iter().filter(|room| room.id == group);
        let room = rooms.next().ok_or(Error::NotFound)?;
        if rooms.next().is_some()
            || room.members.is_empty()
            || room.members.len() > 32
            || room.members.iter().copied().collect::<BTreeSet<_>>().len() != room.members.len()
        {
            return Err(Error::Conflict);
        }
        let mut members = Vec::new();
        for member in &room.members {
            state.require_group_owner(group, *member)?;
            let account = state
                .active_account(*member, crate::active_route::RouteUse::Group(group))?
                .account()
                .clone();
            let epoch = *room.member_epochs.get(member).ok_or(Error::Conflict)?;
            members.push((account, epoch));
        }
        Ok(Self {
            group,
            name: room.name.clone(),
            members,
        })
    }
}
/// Immutable preparation scoped to an exact current group roster. No paths,
/// private histories, provider credentials or dispatch state are returned.
pub struct PreparedReferences {
    pin: ReferenceScope,
    existing_count: usize,
    added: Vec<TextReference>,
    skipped: Vec<SkippedReference>,
}
impl PreparedReferences {
    pub fn group(&self) -> Id {
        self.pin.group
    }
    pub fn existing_count(&self) -> usize {
        self.existing_count
    }
    pub fn added(&self) -> &[TextReference] {
        &self.added
    }
    pub fn skipped(&self) -> &[SkippedReference] {
        &self.skipped
    }
    /// Remove only the exact local candidate ID; dropping zeroizes its text.
    pub fn remove(&mut self, id: Id) -> bool {
        let Some(index) = self.added.iter().position(|item| item.id() == id) else {
            return false;
        };
        self.added.remove(index);
        true
    }
    pub fn matches_current(&self, state: &Snapshot, existing_count: usize) -> bool {
        self.existing_count == existing_count
            && ReferenceScope::capture(state, self.pin.group).is_ok_and(|pin| pin == self.pin)
    }
    /// Exact picker rows; all paths must match the user's selection verbatim
    /// before any byte is opened. No broad workspace permission fallback.
    pub fn open_picker_selection(
        state: &Snapshot,
        group: Id,
        selected: &[Selection<'_>],
        chosen_paths: &[PathBuf],
        existing_count: usize,
        explicit_read_approval: bool,
    ) -> Result<Self> {
        let pin = ReferenceScope::capture(state, group)?;
        Self::open_picker_selection_with_scope(
            pin,
            selected,
            chosen_paths,
            existing_count,
            explicit_read_approval,
            &AtomicBool::new(false),
        )
    }
    /// Local worker input with no Snapshot or history clone. Caller reacquires
    /// current scope before publication; cancel is checked for each bounded read.
    pub fn open_picker_selection_with_scope(
        pin: ReferenceScope,
        selected: &[Selection<'_>],
        chosen_paths: &[PathBuf],
        existing_count: usize,
        explicit_read_approval: bool,
        cancel: &AtomicBool,
    ) -> Result<Self> {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        if !explicit_read_approval
            || selected.len() != chosen_paths.len()
            || selected.len() > MAX_CHOOSER_ROWS
            || existing_count > MAX_ROOM_REFERENCES
            || chosen_paths.iter().collect::<BTreeSet<_>>().len() != chosen_paths.len()
            || selected.iter().zip(chosen_paths).any(|(row, chosen)| {
                row.path.as_os_str() != chosen.as_os_str()
                    || !chosen.is_absolute()
                    || chosen.file_name().is_none()
                    || chosen
                        .components()
                        .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
            })
        {
            return Err(Error::Conflict);
        }
        let mut added = Vec::new();
        let mut skipped = Vec::new();
        for (index, row) in selected.iter().enumerate() {
            if cancel.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            // Avoid displaying untrusted path strings or invalid names.
            let valid_name = valid_name(row.reviewed_name)
                && row.path.file_name().and_then(|name| name.to_str()) == Some(row.reviewed_name);
            let skip_name = if valid_name {
                row.reviewed_name.to_owned()
            } else {
                "Unusable filename".into()
            };
            let result = if index >= MAX_ATTACHMENTS_PER_PICK
                || existing_count + added.len() >= MAX_ROOM_REFERENCES
            {
                Err(SkipReason::TooMany)
            } else if !valid_name || !valid_mime(row.declared_mime) {
                Err(SkipReason::InvalidMetadata)
            } else {
                read_candidate(row)
            };
            if cancel.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            match result {
                Ok(reference) => added.push(reference),
                Err(reason) => skipped.push(SkippedReference {
                    name: skip_name,
                    reason,
                }),
            }
        }
        Ok(Self {
            pin,
            existing_count,
            added,
            skipped,
        })
    }
}
fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len()<=256 && !matches!(name,"."|"..")
        && !name.chars().any(|c| c.is_control() || matches!(c,'/'|'\\'|'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}
fn valid_mime(mime: &str) -> bool {
    // Original accepts textual contents independent of extension. Our
    // explicit review also requires a bounded declared textual MIME hint.
    mime.len() <= 128
        && (mime.strip_prefix("text/").is_some_and(|sub| {
            !sub.is_empty()
                && sub.bytes().all(|b| {
                    b.is_ascii_lowercase()
                        || b.is_ascii_digit()
                        || matches!(b, b'-' | b'+' | b'.' | b'_')
                })
        }) || matches!(
            mime,
            "application/json" | "application/xml" | "application/yaml" | "application/x-yaml"
        ))
}
fn sha(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn read_candidate(row: &Selection<'_>) -> std::result::Result<TextReference, SkipReason> {
    // On Linux read_pinned walks from the root with no-follow directory
    // descriptors and opens only a regular file. No canonicalization.
    let file = crate::workspace::read_pinned(row.path).map_err(|_| SkipReason::ReadFailed)?;
    let metadata = file.metadata().map_err(|_| SkipReason::ReadFailed)?;
    if metadata.len() > MAX_ATTACHMENT_FILE_BYTES as u64 {
        return Err(SkipReason::TooLarge);
    }
    let mut bytes = Zeroizing::new(Vec::new());
    (&file)
        .take(MAX_ATTACHMENT_FILE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| SkipReason::ReadFailed)?;
    if bytes.len() > MAX_ATTACHMENT_FILE_BYTES {
        return Err(SkipReason::TooLarge);
    }
    // A changed size during read cannot be reviewed as the selected file.
    let after = file.metadata().map_err(|_| SkipReason::ReadFailed)?;
    if bytes.len() as u64 != metadata.len()
        || after.len() != metadata.len()
        || metadata.modified().ok() != after.modified().ok()
    {
        return Err(SkipReason::ReadFailed);
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt as _;
        if (
            metadata.dev(),
            metadata.ino(),
            metadata.mtime(),
            metadata.mtime_nsec(),
            metadata.ctime(),
            metadata.ctime_nsec(),
        ) != (
            after.dev(),
            after.ino(),
            after.mtime(),
            after.mtime_nsec(),
            after.ctime(),
            after.ctime_nsec(),
        ) {
            return Err(SkipReason::ReadFailed);
        }
    }
    let (decoded, encoding, replacement_units) = decode(&bytes)?;
    let decoded_units = decoded.encode_utf16().count();
    let (retained, omitted_units) = truncate(&decoded);
    Ok(TextReference {
        id: Id::new_v4(),
        name: row.reviewed_name.to_owned(),
        declared_mime: row.declared_mime.to_owned(),
        source_bytes: bytes.len(),
        source_sha256: sha(&bytes),
        retained_sha256: sha(retained.as_bytes()),
        encoding,
        decoded_units,
        omitted_units,
        replacement_units,
        text: retained,
    })
}
fn decode(bytes: &[u8]) -> std::result::Result<(Zeroizing<String>, Encoding, usize), SkipReason> {
    if bytes.is_empty() {
        return Err(SkipReason::Empty);
    }
    let (encoding, offset) = if bytes.starts_with(&[0xff, 0xfe]) {
        (Encoding::Utf16LeBom, 2)
    } else if bytes.starts_with(&[0xfe, 0xff]) {
        (Encoding::Utf16BeBom, 2)
    } else if bytes.starts_with(&[0xef, 0xbb, 0xbf]) {
        (Encoding::Utf8Bom, 3)
    } else {
        let sample = &bytes[..bytes.len().min(4096)];
        let (pairs, _) = sample.as_chunks::<2>();
        let even = pairs.iter().filter(|pair| pair[0] == 0).count();
        let odd = pairs.iter().filter(|pair| pair[1] == 0).count();
        let count = pairs.len();
        if count > 0 && odd * 5 > count && even * 50 < count {
            (Encoding::Utf16LeHeuristic, 0)
        } else if count > 0 && even * 5 > count && odd * 50 < count {
            (Encoding::Utf16BeHeuristic, 0)
        } else if sample.contains(&0) {
            return Err(SkipReason::Binary);
        } else {
            (Encoding::Utf8, 0)
        }
    };
    let content = &bytes[offset..];
    let mut text = match encoding {
        Encoding::Utf8 | Encoding::Utf8Bom => {
            Zeroizing::new(String::from_utf8_lossy(content).into_owned())
        }
        _ => {
            let little = matches!(encoding, Encoding::Utf16LeBom | Encoding::Utf16LeHeuristic);
            let (pairs, remainder) = content.as_chunks::<2>();
            let units = Zeroizing::new(
                pairs
                    .iter()
                    .map(|pair| {
                        if little {
                            u16::from_le_bytes(*pair)
                        } else {
                            u16::from_be_bytes(*pair)
                        }
                    })
                    .collect::<Vec<_>>(),
            );
            let mut text = Zeroizing::new(String::from_utf16_lossy(&units));
            if !remainder.is_empty() {
                text.push('\u{fffd}');
            }
            text
        }
    };
    if text.starts_with('\u{feff}') {
        text.drain(..'\u{feff}'.len_utf8());
    }
    let mut replacements = 0usize;
    let mut units = 0usize;
    for c in text.chars() {
        units += c.len_utf16();
        if c == '\u{fffd}' {
            replacements += 1;
        } else if (c < '\u{20}' && !matches!(c, '\t' | '\n' | '\u{c}' | '\r'))
            || matches!(c, '\u{7f}'..='\u{9f}')
        {
            return Err(SkipReason::Binary);
        }
    }
    if replacements * 100 > units {
        return Err(SkipReason::Binary);
    }
    if text
        .trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
        .is_empty()
    {
        return Err(SkipReason::Empty);
    }
    Ok((text, encoding, replacements))
}
fn truncate(text: &str) -> (Zeroizing<String>, usize) {
    let total = text.encode_utf16().count();
    if total <= MAX_ATTACHMENT_TEXT_UNITS {
        return (Zeroizing::new(text.to_owned()), 0);
    }
    let mut limit = MAX_ATTACHMENT_TEXT_UNITS;
    loop {
        let mut kept = 0usize;
        let mut cut = 0usize;
        for (at, c) in text.char_indices() {
            if kept + c.len_utf16() > limit {
                break;
            }
            kept += c.len_utf16();
            cut = at + c.len_utf8();
        }
        let omitted = total - kept;
        let marker = format!("\n\n[Truncated: {omitted} more characters]");
        if kept + marker.len() <= MAX_ATTACHMENT_TEXT_UNITS {
            let mut out = Zeroizing::new(text[..cut].to_owned());
            out.push_str(&marker);
            return (out, omitted);
        }
        // Marker is ASCII; length grows only when the omitted count gains a
        // digit. Each unsuccessful pass strictly lowers the keep limit.
        limit = MAX_ATTACHMENT_TEXT_UNITS - marker.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Delivery, Message, Provider, Role, RoomMode};
    fn synth_group() -> (Snapshot, Id, Id, Id) {
        let mut state = Snapshot::default();
        let a = Account::new("Alpha", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let b = Account::new("Beta", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let (aid, bid) = (a.id, b.id);
        state.add_account(a).unwrap();
        state.add_account(b).unwrap();
        state
            .append(
                aid,
                Message::new(
                    Role::Assistant,
                    "PRIVATE HISTORY NEVER IMPORT".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        let group = state
            .create_owned_room("Reference fixture", vec![aid, bid], RoomMode::Manual)
            .unwrap();
        (state, group, aid, bid)
    }
    fn utf16(text: &str, little: bool, bom: bool) -> Vec<u8> {
        let mut bytes = Vec::new();
        if bom {
            bytes.extend_from_slice(if little { &[0xff, 0xfe] } else { &[0xfe, 0xff] });
        }
        for unit in text.encode_utf16() {
            let encoded = if little {
                unit.to_le_bytes()
            } else {
                unit.to_be_bytes()
            };
            bytes.extend_from_slice(&encoded);
        }
        bytes
    }
    #[test]
    fn group_reference_encoding_binary_empty_and_replacement_boundary() {
        let text = "Hello group\nText @Alpha remains literal 😀\r\t";
        let mut bom = vec![0xef, 0xbb, 0xbf];
        bom.extend_from_slice(text.as_bytes());
        for (bytes, expected) in [
            (text.as_bytes().to_vec(), Encoding::Utf8),
            (bom, Encoding::Utf8Bom),
            (utf16(text, true, true), Encoding::Utf16LeBom),
            (utf16(text, false, true), Encoding::Utf16BeBom),
            // BOM-less heuristic requires Latin NUL parity; emoji may
            // legitimately place NUL on both parities, so test it separately.
        ] {
            let (decoded, encoding, replacements) = decode(&bytes).unwrap();
            assert_eq!(decoded.as_str(), text);
            assert_eq!(encoding, expected);
            assert_eq!(replacements, 0);
        }
        let latin = "log line one\nlog line two\nlog line three";
        for (little, expected) in [
            (true, Encoding::Utf16LeHeuristic),
            (false, Encoding::Utf16BeHeuristic),
        ] {
            let (decoded, encoding, replacements) = decode(&utf16(latin, little, false)).unwrap();
            assert_eq!(decoded.as_str(), latin);
            assert_eq!(encoding, expected);
            assert_eq!(replacements, 0);
        }
        for empty in [&b""[..], b" \n\t", &[0xef, 0xbb, 0xbf], &[0xff, 0xfe]] {
            assert!(matches!(decode(empty), Err(SkipReason::Empty)));
        }
        let mut pcm = Vec::new();
        for i in 1..=90u16 {
            pcm.extend_from_slice(&i.to_le_bytes());
        }
        for binary in [
            vec![0x89, 0x50, 0, 0, 1, 0],
            vec![0x80; 512],
            pcm,
            b"\x01not text".to_vec(),
            vec![0xff, 0xfe, 0, 0],
        ] {
            assert!(matches!(decode(&binary), Err(SkipReason::Binary)));
        }
        let mut sparse = vec![b'a'; 99];
        sparse.push(0xff);
        let (decoded, _, count) = decode(&sparse).unwrap();
        assert_eq!(count, 1);
        assert_eq!(decoded.encode_utf16().count(), 100);
        sparse[0] = 0xff;
        assert!(matches!(decode(&sparse), Err(SkipReason::Binary)));
    }
    #[test]
    fn group_reference_truncation_exact_utf16_surrogate_boundary_and_marker() {
        let (small, omitted) = truncate("short 😀");
        assert_eq!(small.as_str(), "short 😀");
        assert_eq!(omitted, 0);
        let (retained, omitted) = truncate(&"a".repeat(150_000));
        assert_eq!(omitted, 50_036);
        assert_eq!(retained.encode_utf16().count(), MAX_ATTACHMENT_TEXT_UNITS);
        assert!(retained.ends_with("[Truncated: 50036 more characters]"));
        for text in [
            "a".repeat(99_965) + "😀" + &"b".repeat(200),
            "a".repeat(MAX_ATTACHMENT_TEXT_UNITS - 10) + &"😀".repeat(2_000),
            "é".repeat(150_000),
        ] {
            let (retained, omitted) = truncate(&text);
            let marker = format!("\n\n[Truncated: {omitted} more characters]");
            let kept = retained.strip_suffix(&marker).unwrap();
            assert!(text.starts_with(kept));
            assert_eq!(
                text.encode_utf16().count() - kept.encode_utf16().count(),
                omitted
            );
            assert!(retained.encode_utf16().count() <= MAX_ATTACHMENT_TEXT_UNITS);
        }
    }
    #[test]
    fn group_reference_exact_picker_immutable_source_metadata_and_owner_scope() {
        let (mut state, group, _aid, bid) = synth_group();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("reference.txt");
        let other = dir.path().join("other.txt");
        let original = b"Literal @Alpha file reference\n";
        std::fs::write(&path, original).unwrap();
        std::fs::write(&other, b"unapproved").unwrap();
        let selected = [Selection::new(&path, "reference.txt", "text/plain")];
        let before = serde_json::to_vec(&state).unwrap();
        assert!(
            PreparedReferences::open_picker_selection(
                &state,
                group,
                &selected,
                std::slice::from_ref(&path),
                0,
                false
            )
            .is_err()
        );
        assert!(
            PreparedReferences::open_picker_selection(
                &state,
                group,
                &selected,
                std::slice::from_ref(&other),
                0,
                true
            )
            .is_err()
        );
        let batch = PreparedReferences::open_picker_selection(
            &state,
            group,
            &selected,
            std::slice::from_ref(&path),
            0,
            true,
        )
        .unwrap();
        assert_eq!(batch.group(), group);
        assert_eq!(batch.existing_count(), 0);
        assert!(batch.skipped().is_empty());
        assert_eq!(batch.added().len(), 1);
        let item = &batch.added()[0];
        assert_eq!(item.name(), "reference.txt");
        assert_eq!(item.declared_mime(), "text/plain");
        assert_eq!(item.source_bytes(), original.len());
        assert_eq!(item.source_sha256(), sha(original));
        assert_eq!(item.retained_sha256(), sha(original));
        assert_eq!(item.encoding(), Encoding::Utf8);
        assert_eq!(item.text().as_bytes(), original);
        assert_eq!(item.omitted_units(), 0);
        assert!(!item.text().contains("PRIVATE HISTORY"));
        std::fs::write(&path, b"replacement").unwrap();
        assert_eq!(item.text().as_bytes(), original);
        assert_eq!(serde_json::to_vec(&state).unwrap(), before);
        assert!(batch.matches_current(&state, 0));
        assert!(!batch.matches_current(&state, 1));
        state.remove_owned_member(group, bid).unwrap();
        state.add_owned_member(group, bid).unwrap();
        assert!(!batch.matches_current(&state, 0));
    }
    #[test]
    fn group_reference_file_caps_and_per_file_skip_reasons() {
        let (state, group, _, _) = synth_group();
        let dir = tempfile::tempdir().unwrap();
        let files = [
            ("good.txt", b"good".to_vec()),
            ("oversize.txt", vec![b'a'; MAX_ATTACHMENT_FILE_BYTES + 1]),
            ("empty.txt", b" \n".to_vec()),
            ("binary.txt", vec![0, 1, 2, 3]),
            ("invalid.txt", b"valid text".to_vec()),
            ("valid.json", b"{\"literal\":true}".to_vec()),
            ("missing.txt", vec![]),
            ("another.txt", b"extra".to_vec()),
            ("cap.txt", vec![]),
        ];
        let paths: Vec<_> = files
            .iter()
            .map(|(name, _)| dir.path().join(name))
            .collect();
        for (i, (_, bytes)) in files.iter().enumerate() {
            if !matches!(i, 6 | 8) {
                std::fs::write(&paths[i], bytes).unwrap();
            }
        }
        let selected: Vec<_> = paths
            .iter()
            .enumerate()
            .map(|(i, p)| {
                Selection::new(
                    p,
                    files[i].0,
                    if i == 4 {
                        "application/octet-stream"
                    } else if i == 5 {
                        "application/json"
                    } else {
                        "text/plain"
                    },
                )
            })
            .collect();
        let batch =
            PreparedReferences::open_picker_selection(&state, group, &selected, &paths, 0, true)
                .unwrap();
        assert_eq!(batch.added().len(), 3);
        assert_eq!(
            batch
                .skipped()
                .iter()
                .map(|s| (s.name(), s.reason()))
                .collect::<Vec<_>>(),
            vec![
                ("oversize.txt", SkipReason::TooLarge),
                ("empty.txt", SkipReason::Empty),
                ("binary.txt", SkipReason::Binary),
                ("invalid.txt", SkipReason::InvalidMetadata),
                ("missing.txt", SkipReason::ReadFailed),
                ("cap.txt", SkipReason::TooMany),
            ]
        );
        let at_cap =
            PreparedReferences::open_picker_selection(&state, group, &selected, &paths, 11, true)
                .unwrap();
        assert_eq!(at_cap.added().len(), 1);
        assert!(
            at_cap
                .skipped()
                .iter()
                .all(|s| s.reason() == SkipReason::TooMany)
        );
    }
    #[test]
    fn group_reference_owned_worker_scope_exact_remove_and_cancel() {
        let (state, group, _, _) = synth_group();
        let dir = tempfile::tempdir().unwrap();
        let paths = [dir.path().join("same-a.txt"), dir.path().join("same-b.txt")];
        for path in &paths {
            std::fs::write(path, "identical").unwrap();
        }
        let rows = [
            Selection::new(&paths[0], "same-a.txt", "text/plain"),
            Selection::new(&paths[1], "same-b.txt", "text/plain"),
        ];
        let scope = ReferenceScope::capture(&state, group).unwrap();
        let cancel = AtomicBool::new(true);
        assert!(matches!(
            PreparedReferences::open_picker_selection_with_scope(
                scope.clone(),
                &rows,
                &paths,
                0,
                true,
                &cancel
            ),
            Err(Error::Cancelled)
        ));
        cancel.store(false, Ordering::Release);
        let mut prepared = PreparedReferences::open_picker_selection_with_scope(
            scope, &rows, &paths, 0, true, &cancel,
        )
        .unwrap();
        let first = prepared.added()[0].id();
        let second = prepared.added()[1].id();
        assert_ne!(first, second);
        assert_eq!(
            prepared.added()[0].source_sha256(),
            prepared.added()[1].source_sha256()
        );
        assert!(prepared.remove(first));
        assert!(!prepared.remove(first));
        assert_eq!(prepared.added()[0].id(), second);
        assert!(prepared.matches_current(&state, 0));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn group_reference_pinned_path_refuses_symlink_ancestor_and_non_file() {
        let (state, group, _, _) = synth_group();
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real");
        std::fs::create_dir(&real).unwrap();
        let file = real.join("text.txt");
        std::fs::write(&file, b"text").unwrap();
        let leaf = dir.path().join("leaf.txt");
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&file, &leaf).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let paths = [leaf, link.join("text.txt"), real];
        let selected: Vec<_> = paths
            .iter()
            .map(|p| Selection::new(p, p.file_name().unwrap().to_str().unwrap(), "text/plain"))
            .collect();
        let batch =
            PreparedReferences::open_picker_selection(&state, group, &selected, &paths, 0, true)
                .unwrap();
        assert!(batch.added().is_empty());
        assert!(
            batch
                .skipped()
                .iter()
                .all(|s| s.reason() == SkipReason::ReadFailed)
        );
    }
}

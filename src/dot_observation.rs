//! Passive metadata for Calpico room observations, deliberately limited to
//! fields demonstrated by BotArk's MIT dotNormalizers.ts. The direct Dot
//! contract does not normalize arbitrary rich widget payloads, option/reaction
//! chips or tool items. A narrow verified assistant elicitation is observed
//! separately as passive labels. Widgets remain unsupported attachment entries;
//! their IDs, URLs, commands, HTML, actions and data are never retained.
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Five known attachment categories, each limited to MAX_ATTACHMENTS by the
/// room parser. Count wire entries, not a fabricated set of unique widgets.
pub const MAX_WIDGET_ENTRIES: u8 = (crate::dot::MAX_ATTACHMENTS * 5) as u8;
/// Known native non-file discriminators. These are only passive counts,
/// not a URI, a task identifier, a media/file reference or a capability.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NonFileAttachmentCounts {
    pub links: u8,
    pub threads: u8,
}
impl NonFileAttachmentCounts {
    pub fn has_entries(self) -> bool {
        self.links != 0 || self.threads != 0
    }
    fn within_bound(self, widgets: u8) -> bool {
        self.has_entries()
            && u16::from(self.links) + u16::from(self.threads) + u16::from(widgets)
                <= u16::from(MAX_WIDGET_ENTRIES)
    }
}
pub const NON_FILE_ATTACHMENT_NOTICE: &str = "[Non-file attachment observed]";

/// Explicit native created_at from an authenticated, exact-participant
/// room row. This local witness is not an ACK, timestamp inferred from an
/// arrival clock, or a signature. It binds the precise remote row identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct VerifiedCreatedAt {
    ns: u64,
    identity: [u8; 32],
}
fn created_identity(room: &str, remote: &str, role: crate::Role, ns: u64) -> [u8; 32] {
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    hash.update(b"conclave.dot-created-at.v1\0");
    for part in [room, remote] {
        hash.update(&(part.len() as u64).to_be_bytes());
        hash.update(part.as_bytes());
    }
    hash.update(&[match role {
        crate::Role::User => 1,
        crate::Role::Assistant => 2,
        crate::Role::System => 0,
    }]);
    hash.update(&ns.to_be_bytes());
    hash.finish().as_ref().try_into().expect("SHA256")
}
impl VerifiedCreatedAt {
    fn valid(&self) -> bool {
        self.ns >= 1_000_000 && self.identity != [0; 32]
    }
    pub(crate) fn matches_display_date(&self, message: &crate::Message) -> bool {
        self.valid() && self.ns / 1_000_000 == message.created_at_ms
    }
}
pub(crate) fn has_verified_created_at(message: &crate::Message) -> bool {
    message
        .dot_observation
        .as_ref()
        .is_some_and(|o| o.verified_created_at.is_some())
}
/// Return a proven date only when the exact room, remote identity, role and
/// display milliseconds still match the captured native observation.
pub(crate) fn verified_created_at_ns(message: &crate::Message, room: &str) -> Option<u64> {
    let remote = message
        .remote_id
        .as_deref()
        .filter(|id| crate::dot::valid_id(id))?;
    let date = message
        .dot_observation
        .as_ref()?
        .verified_created_at
        .as_ref()?;
    (message.delivery == crate::Delivery::Accepted
        && matches!(message.role, crate::Role::User | crate::Role::Assistant)
        && crate::dot::valid_id(room)
        && date.matches_display_date(message)
        && date.identity == created_identity(room, remote, message.role, date.ns))
    .then_some(date.ns)
}
/// Called only by the normalizer after exact participant proof. Neither a
/// local constructor nor the ordinary ACK path can supply this witness.
pub(crate) fn record_verified_created_at(
    message: &mut crate::Message,
    room: &str,
    ns: u64,
) -> Result<()> {
    let remote = message.remote_id.as_deref().ok_or(Error::Protocol)?;
    if message.delivery != crate::Delivery::Accepted
        || !matches!(message.role, crate::Role::User | crate::Role::Assistant)
        || !crate::dot::valid_id(room)
        || !crate::dot::valid_id(remote)
        || ns < 1_000_000
        || ns / 1_000_000 != message.created_at_ms
    {
        return Err(Error::Protocol);
    }
    let identity = created_identity(room, remote, message.role, ns);
    let observation = message
        .dot_observation
        .get_or_insert_with(DotObservationMetadata::default);
    observation.verified_created_at = Some(VerifiedCreatedAt { ns, identity });
    observation.validate()
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DotObservationMetadata {
    /// A present metadata object is authoritative even when empty.
    pub turn_metadata_observed: bool,
    pub turn_trigger: Option<String>,
    pub thread_turn_id: Option<String>,
    /// None means attachment categories were absent in this observation.
    /// Some(0) is an explicit observation with no widget entries.
    pub unsupported_widget_entries: Option<u8>,
    /// Only exact type=link/thread entries, never their contents or IDs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub non_file_attachments: Option<NonFileAttachmentCounts>,
    /// Strict proven assistant observation only. Omitted components preserve
    /// prior observations; explicit Cleared hides the old passive card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elicitation: Option<crate::dot_elicitation::PassiveElicitation>,
    /// Narrow observed native option labels; no interactive capability.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub option_picker: Option<crate::dot_option_picker::PassiveOptionPicker>,
    /// Verified message relationship; unobserved target IDs stay hashed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply: Option<crate::dot_reply::ReplyObservation>,
    /// Provider's explicit message edit time, not a local receive clock or
    /// creation time. Nanosecond precision preserves sub-millisecond ordering.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at_ns: Option<u64>,
    /// Default absent for all legacy and locally generated dates; never
    /// inferred from Message.created_at_ms or an ACK remote ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) verified_created_at: Option<VerifiedCreatedAt>,
    /// Transient wire evidence only: a media observation supplied neither
    /// content.text nor fallback text (or supplied null). The local
    /// attachment-only placeholder is not a provider caption edit.
    #[serde(skip)]
    pub(crate) attachment_caption_omitted: bool,
    /// Transient normalization evidence: this row has only synthesized
    /// option-picker display text, not a real assistant caption or reply.
    #[serde(skip)]
    pub(crate) option_picker_only: bool,
}
fn safe_token(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && !matches!(s, "." | "..")
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}
impl DotObservationMetadata {
    pub fn validate(&self) -> Result<()> {
        if (!self.turn_metadata_observed
            && (self.turn_trigger.is_some() || self.thread_turn_id.is_some()))
            || (!self.turn_metadata_observed
                && self.unsupported_widget_entries.is_none()
                && self.elicitation.is_none()
                && self.option_picker.is_none()
                && self.reply.is_none()
                && self.updated_at_ns.is_none()
                && self.verified_created_at.is_none())
            || (self.option_picker_only && self.option_picker.is_none())
            || self.updated_at_ns == Some(0)
            || self
                .verified_created_at
                .as_ref()
                .is_some_and(|d| !d.valid())
            || self.reply.as_ref().is_some_and(|r| !r.valid())
            || self
                .elicitation
                .as_ref()
                .is_some_and(|e| e.validate().is_err())
            || self.option_picker.as_ref().is_some_and(|picker| {
                picker.validate().is_err()
                    || self.verified_created_at.is_none()
                    || (self.has_active_elicitation()
                        && !matches!(
                            picker,
                            crate::dot_option_picker::PassiveOptionPicker::Cleared
                        ))
            })
            || self
                .turn_trigger
                .as_deref()
                .is_some_and(|s| !safe_token(s, 64))
            || self
                .thread_turn_id
                .as_deref()
                .is_some_and(|s| !safe_token(s, 256))
            || self
                .unsupported_widget_entries
                .is_some_and(|n| n > MAX_WIDGET_ENTRIES)
            || self.non_file_attachments.is_some_and(|counts| {
                self.unsupported_widget_entries
                    .is_none_or(|widgets| !counts.within_bound(widgets))
            })
        {
            return Err(Error::Protocol);
        }
        Ok(())
    }
    fn has_active_elicitation(&self) -> bool {
        self.elicitation.as_ref().is_some_and(|card| {
            !matches!(card, crate::dot_elicitation::PassiveElicitation::Cleared)
        })
    }
    /// Set only by a verified assistant-row normalizer. An elicitation
    /// supersedes the option picker; retain no choice text in this case.
    pub(crate) fn observe_option_picker(
        &mut self,
        observed: Option<crate::dot_option_picker::PassiveOptionPicker>,
    ) -> Result<()> {
        self.option_picker = observed;
        self.suppress_option_picker_for_elicitation();
        self.validate()
    }
    fn suppress_option_picker_for_elicitation(&mut self) {
        if self.has_active_elicitation() && self.option_picker.is_some() {
            self.option_picker = Some(crate::dot_option_picker::PassiveOptionPicker::Cleared);
        }
    }
    /// Plain local labels only. Turn fields do not establish ACK, causality,
    /// finality, successful tool use, or any interactive capability.
    pub fn display_lines(&self) -> Vec<String> {
        if self.validate().is_err() {
            return Vec::new();
        }
        let mut out = Vec::new();
        if let Some(s) = &self.turn_trigger {
            out.push(format!("Observed turn trigger: {s}"));
        }
        if let Some(s) = &self.thread_turn_id {
            out.push(format!("Observed thread turn ID: {s}"));
        }
        if let Some(n) = self.unsupported_widget_entries.filter(|n| *n > 0) {
            out.push(format!(
                "Unsupported widget attachment entries: {n} (not rendered)"
            ));
        }
        if let Some(counts) = self.non_file_attachments {
            if counts.links > 0 {
                out.push(format!(
                    "Native link entries observed: {} (not opened)",
                    counts.links
                ));
            }
            if counts.threads > 0 {
                out.push(format!(
                    "Native thread entries observed: {} (details not loaded)",
                    counts.threads
                ));
            }
        }
        out
    }
    /// Merge only components actually observed in the incoming page/live
    /// message. Explicit empty metadata/attachment arrays clear prior hints;
    /// omitted components do not erase an earlier partial observation.
    pub(crate) fn merged_with(&self, observed: &Self) -> Self {
        let mut next = self.clone();
        next.attachment_caption_omitted = false;
        next.option_picker_only = false;
        if observed.turn_metadata_observed {
            next.turn_metadata_observed = true;
            next.turn_trigger = observed.turn_trigger.clone();
            next.thread_turn_id = observed.thread_turn_id.clone();
        }
        if observed.unsupported_widget_entries.is_some() {
            next.unsupported_widget_entries = observed.unsupported_widget_entries;
            // The known attachment arrays were observed. A non-file count
            // is cleared when absent in an explicitly observed collection.
            next.non_file_attachments = observed.non_file_attachments;
        }
        if observed.elicitation.is_some() {
            next.elicitation = observed.elicitation.clone();
        }
        next.option_picker = crate::dot_option_picker::merge(
            self.option_picker.as_ref(),
            observed.option_picker.as_ref(),
            self.updated_at_ns,
            observed.updated_at_ns,
        );
        // Suppress the old picker even when the new elicitation omitted
        // that field. Clearing the elicitation later cannot revive labels.
        next.suppress_option_picker_for_elicitation();
        if observed.reply.is_some() {
            next.reply = observed.reply.clone();
        }
        // Missing edit times do not erase a previously observed revision.
        // The caller rejects strictly older rows before merging any fields.
        if let Some(revision) = observed.updated_at_ns {
            next.updated_at_ns = Some(
                next.updated_at_ns
                    .map_or(revision, |known| known.max(revision)),
            );
        }
        // Missing or legacy unproven creation dates never erase evidence.
        // The history merger rejects contradictory verified dates first.
        if observed.verified_created_at.is_some() {
            next.verified_created_at = observed.verified_created_at.clone();
        }
        next
    }
}
/// Compare only explicit provider edit times, never creation/arrival time.
/// Unknown/equal revisions keep the existing compatibility path.
pub(crate) fn older_revision(incoming: Option<u64>, current: Option<u64>) -> bool {
    matches!((incoming,current),(Some(incoming),Some(current)) if incoming<current)
}
pub(crate) fn message_revision(message: &crate::Message) -> Option<u64> {
    message
        .dot_observation
        .as_ref()
        .and_then(|m| m.updated_at_ns)
}
fn updated_at_revision(v: &Value) -> Result<Option<u64>> {
    use time::{OffsetDateTime, format_description::well_known::Rfc3339};
    let Some(raw) = v.get("updated_at").filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let raw = raw
        .as_str()
        .filter(|s| s.len() <= 64)
        .ok_or(Error::Protocol)?;
    let time = OffsetDateTime::parse(raw, &Rfc3339).map_err(|_| Error::Protocol)?;
    let ns = u64::try_from(time.unix_timestamp_nanos())
        .ok()
        .filter(|ns| *ns > 0)
        .ok_or(Error::Protocol)?;
    Ok(Some(ns))
}
pub(crate) fn parse(
    v: &Value,
    widgets: Option<u8>,
    elicitation: Option<crate::dot_elicitation::PassiveElicitation>,
    reply: Option<crate::dot_reply::ReplyObservation>,
) -> Result<Option<DotObservationMetadata>> {
    // The upstream normalizer uses primary message_metadata object when
    // present (including {}); otherwise falls back to metadata. Do not look
    // into content/arbitrary nested fields or infer other capability types.
    let fields = v
        .get("message_metadata")
        .and_then(Value::as_object)
        .or_else(|| v.get("metadata").and_then(Value::as_object));
    let updated_at_ns = updated_at_revision(v)?;
    if fields.is_none()
        && widgets.is_none()
        && elicitation.is_none()
        && reply.is_none()
        && updated_at_ns.is_none()
    {
        return Ok(None);
    }
    let hint = DotObservationMetadata {
        turn_metadata_observed: fields.is_some(),
        turn_trigger: fields
            .and_then(|m| m.get("turn_trigger"))
            .and_then(Value::as_str)
            .filter(|s| safe_token(s, 64))
            .map(str::to_owned),
        thread_turn_id: fields
            .and_then(|m| m.get("thread_turn_id"))
            .and_then(Value::as_str)
            .filter(|s| safe_token(s, 256))
            .map(str::to_owned),
        unsupported_widget_entries: widgets,
        non_file_attachments: None,
        elicitation,
        option_picker: None,
        reply,
        updated_at_ns,
        verified_created_at: None,
        attachment_caption_omitted: false,
        option_picker_only: false,
    };
    hint.validate()?;
    Ok(Some(hint))
}

#[cfg(test)]
#[path = "dot_observation_tests.rs"]
mod tests;

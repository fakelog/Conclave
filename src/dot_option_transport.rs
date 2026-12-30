//! Bounded wire helpers exclusively for a consumed native option selection.
//! Independent source facts: Beeper chatgpt-dots a0b5a40f, interactions.go
//! 27-68, 103-132; confirmations.go 452-479, 497-539. The source confirms
//! the POST shape, not a guaranteed relation/text/selection response echo.
//! No receipt is ever evidence that a question was answered.
use crate::{Error, Id, Result, Role, dot::valid_id, dot_room_proof::DotRoomProof};
use serde::de::{DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Number, Value, json};
use std::{fmt, io::Read};

const MAX_BYTES: u64 = 8 * 1024 * 1024;
const MAX_DEPTH: usize = 32;
const MAX_NODES: usize = 65_536;

// Generic Value deserialization collapses duplicate keys. This isolated
// decoder rejects them at every nesting level, with explicit depth/node
// limits before growing an array/object. No global decoder behavior changes.
struct Budget(usize);
impl Budget {
    fn charge<E: serde::de::Error>(&mut self) -> std::result::Result<(), E> {
        self.0 = self
            .0
            .checked_add(1)
            .filter(|n| *n <= MAX_NODES)
            .ok_or_else(|| E::custom("option response node limit"))?;
        Ok(())
    }
}
struct StrictSeed<'a> {
    budget: &'a mut Budget,
    depth: usize,
}
impl<'de> DeserializeSeed<'de> for StrictSeed<'_> {
    type Value = Value;
    fn deserialize<D: serde::Deserializer<'de>>(
        self,
        d: D,
    ) -> std::result::Result<Value, D::Error> {
        if self.depth > MAX_DEPTH {
            return Err(serde::de::Error::custom("option response depth limit"));
        }
        self.budget.charge()?;
        d.deserialize_any(StrictVisitor {
            budget: self.budget,
            depth: self.depth,
        })
    }
}
struct StrictVisitor<'a> {
    budget: &'a mut Budget,
    depth: usize,
}
impl<'de> Visitor<'de> for StrictVisitor<'_> {
    type Value = Value;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("bounded JSON with unique keys")
    }
    fn visit_bool<E: serde::de::Error>(self, v: bool) -> std::result::Result<Value, E> {
        Ok(Value::Bool(v))
    }
    fn visit_i64<E: serde::de::Error>(self, v: i64) -> std::result::Result<Value, E> {
        Ok(Value::Number(v.into()))
    }
    fn visit_u64<E: serde::de::Error>(self, v: u64) -> std::result::Result<Value, E> {
        Ok(Value::Number(v.into()))
    }
    fn visit_f64<E: serde::de::Error>(self, v: f64) -> std::result::Result<Value, E> {
        Number::from_f64(v)
            .map(Value::Number)
            .ok_or_else(|| E::custom("invalid number"))
    }
    fn visit_str<E: serde::de::Error>(self, v: &str) -> std::result::Result<Value, E> {
        Ok(Value::String(v.into()))
    }
    fn visit_string<E: serde::de::Error>(self, v: String) -> std::result::Result<Value, E> {
        Ok(Value::String(v))
    }
    fn visit_unit<E: serde::de::Error>(self) -> std::result::Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_none<E: serde::de::Error>(self) -> std::result::Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> std::result::Result<Value, A::Error> {
        let mut values = Vec::new();
        while let Some(value) = seq.next_element_seed(StrictSeed {
            budget: &mut *self.budget,
            depth: self.depth + 1,
        })? {
            values.push(value);
        }
        Ok(Value::Array(values))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> std::result::Result<Value, A::Error> {
        let mut values = Map::new();
        while let Some(key) = map.next_key::<String>()? {
            self.budget.charge()?;
            if values.contains_key(&key) {
                return Err(serde::de::Error::custom("duplicate option response key"));
            }
            let value = map.next_value_seed(StrictSeed {
                budget: &mut *self.budget,
                depth: self.depth + 1,
            })?;
            values.insert(key, value);
        }
        Ok(Value::Object(values))
    }
}
pub(crate) fn strict_json(reader: impl Read) -> Result<Value> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Transport)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(Error::Limit);
    }
    let mut decoder = serde_json::Deserializer::from_slice(&bytes);
    let value = StrictSeed {
        budget: &mut Budget(0),
        depth: 0,
    }
    .deserialize(&mut decoder)
    .map_err(|_| Error::Protocol)?;
    decoder.end().map_err(|_| Error::Protocol)?;
    Ok(value)
}

/// Source native snake-case fields only. No camel alias fallback, even
/// if an unexpected alias duplicates a native field.
pub(crate) fn check_scope(v: &Value, room: &str, workspace: &str) -> Result<()> {
    let fields = v.as_object().ok_or(Error::Protocol)?;
    if [
        "roomId",
        "accountId",
        "accountUserId",
        "messageId",
        "replyTo",
        "replyRootMessageId",
        "requestId",
        "idempotencyToken",
        "messageMetadata",
        "createdAt",
        "updatedAt",
        "deletedAt",
        "elicitation",
        "option_picker",
        "optionPicker",
    ]
    .iter()
    .any(|k| fields.contains_key(*k))
        || v.get("room_id").is_some_and(|x| x.as_str() != Some(room))
        || v.get("account_id")
            .is_some_and(|x| x.as_str() != Some(workspace))
        || v.pointer("/message_metadata/optionPicker").is_some()
        || v.pointer("/metadata/option_picker").is_some()
        || v.pointer("/metadata/optionPicker").is_some()
        || v.get("metadata")
            .is_some_and(|value| !value.is_null() && !value.is_object())
    {
        return Err(Error::Conflict);
    }
    Ok(())
}
pub(crate) fn check_page_scope(doc: &Value, room: &str, workspace: &str) -> Result<()> {
    check_scope(doc, room, workspace)?;
    let rows = doc
        .get("items")
        .and_then(Value::as_array)
        .ok_or(Error::Protocol)?;
    if doc.get("data").is_some() || rows.len() > crate::dot::MAX_PAGE {
        return Err(Error::Protocol);
    }
    for row in rows {
        check_scope(row, room, workspace)?;
    }
    Ok(())
}

/// Do not reinterpret a reported contradictory actor. The native member
/// remains the proof; optional legacy role/author hints can only agree.
pub(crate) fn check_reported_actor(v: &Value, role: Role) -> Result<()> {
    let declared = match role {
        Role::User => "user",
        Role::Assistant => "assistant",
        Role::System => return Err(Error::Conflict),
    };
    if v.get("role")
        .is_some_and(|value| value.as_str() != Some(declared))
        || v.get("author").is_some_and(|value| match role {
            Role::User => value.as_str() != Some("user"),
            Role::Assistant => !matches!(value.as_str(), Some("assistant" | "bot" | "aeon")),
            Role::System => true,
        })
    {
        return Err(Error::Conflict);
    }
    Ok(())
}

/// Mutating preflight needs stronger absence evidence than the ordinary
/// read-only inspector. Every exact native picker field must be tied to a
/// valid immediate target and actor. Ambiguous/nonhuman exact-target picker
/// (even null) cannot be ignored as if no selection existed. A known ordinary
/// assistant card for a different explicit target is not an answer.
pub(crate) fn check_reply_evidence(
    doc: &Value,
    proof: &DotRoomProof,
    question: &str,
) -> Result<()> {
    let rows = doc
        .get("items")
        .and_then(Value::as_array)
        .ok_or(Error::Protocol)?;
    for row in rows {
        if crate::dot_tombstone::has_deletion_marker(row) {
            return Err(Error::Conflict);
        }
        let role = proof.role_for_message(row)?;
        check_reported_actor(row, role)?;
        let Some(picker) = row.pointer("/message_metadata/option_picker") else {
            continue;
        };
        let relation = row
            .get("reply_to")
            .and_then(Value::as_object)
            .ok_or(Error::Conflict)?;
        let target = relation
            .get("message_id")
            .and_then(Value::as_str)
            .filter(|id| valid_id(id))
            .ok_or(Error::Conflict)?;
        match role {
            Role::User => {
                let fields = picker.as_object().ok_or(Error::Protocol)?;
                if fields.len() != 1 || fields.get("selection").and_then(Value::as_u64).is_none() {
                    return Err(Error::Conflict);
                }
            }
            Role::Assistant => {
                if target == question
                    || !matches!(
                        crate::dot_option_picker::parse(row),
                        Some(crate::dot_option_picker::PassiveOptionPicker::Observed { .. })
                    )
                {
                    return Err(Error::Conflict);
                }
            }
            Role::System => return Err(Error::Conflict),
        }
    }
    Ok(())
}

/// Every field is explicitly evidenced in pinned interactions.go:113-132.
/// In particular this is not the generic text builder: NO attachments,
/// implicit root, alternate target or extra interaction field.
pub(crate) fn body(literal: &str, index: u8, request: Id, question: &str) -> Result<Value> {
    if request.is_nil()
        || !valid_id(question)
        || literal.trim().is_empty()
        || literal.len() > crate::dot_elicitation::MAX_LABEL
        || usize::from(index) >= crate::dot_elicitation::MAX_CHOICES
    {
        return Err(Error::Conflict);
    }
    let request = request.to_string();
    Ok(
        json!({"content":{"text":literal},"request_id":request,"idempotency_token":request,"reply_to":{"message_id":question},"message_metadata":{"option_picker":{"selection":index}}}),
    )
}
/// Exact correlated request echo only. The upstream acknowledges nonempty
/// ID + request ID + human sender. We additionally require exact relation,
/// selected value and index echoes; source does not guarantee their presence,
/// so a missing echo stays Unknown. Never record a reply or answered card.
pub(crate) struct ExpectedReceipt<'a> {
    pub workspace: &'a str,
    pub question: &'a str,
    pub root: &'a str,
    pub request: Id,
    pub index: u8,
    pub literal: &'a str,
}
pub(crate) fn receipt(
    v: &Value,
    proof: &DotRoomProof,
    expected: ExpectedReceipt<'_>,
) -> Result<()> {
    let ExpectedReceipt {
        workspace,
        question,
        root,
        request,
        index,
        literal,
    } = expected;
    check_scope(v, proof.room(), workspace)?;
    // Neither scope echo is guaranteed by the pinned reference. Requiring
    // both simply means absent fields cannot mint our stricter local echo.
    if v.get("room_id").and_then(Value::as_str) != Some(proof.room())
        || v.get("account_id").and_then(Value::as_str) != Some(workspace)
    {
        return Err(Error::Protocol);
    }
    check_reported_actor(v, Role::User)?;
    let id = v
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| valid_id(s) && *s != question)
        .ok_or(Error::Protocol)?;
    if crate::dot::accepted_verified_message(v, proof, request)? != id
        || v.get("message_id")
            .is_some_and(|alias| alias.as_str() != Some(id))
        || proof.role_for_message(v)? != Role::User
        || v.get("reply_root_message_id")
            .is_some_and(|r| r.as_str() != Some(root))
    {
        return Err(Error::Protocol);
    }
    let relation = v
        .get("reply_to")
        .and_then(Value::as_object)
        .ok_or(Error::Protocol)?;
    if relation
        .keys()
        .any(|k| !matches!(k.as_str(), "message_id" | "room_id"))
        || relation.get("message_id").and_then(Value::as_str) != Some(question)
        || relation
            .get("room_id")
            .is_some_and(|r| r.as_str() != Some(proof.room()))
    {
        return Err(Error::Protocol);
    }
    let content = v
        .get("content")
        .and_then(Value::as_object)
        .ok_or(Error::Protocol)?;
    if content
        .keys()
        .any(|k| !matches!(k.as_str(), "text" | "attachments"))
        || content.get("text").and_then(Value::as_str) != Some(literal)
        || content
            .get("attachments")
            .is_some_and(|x| !x.is_null() && !x.as_array().is_some_and(Vec::is_empty))
        || v.get("text").is_some_and(|x| x.as_str() != Some(literal))
        || ["attachments", "images", "videos", "media", "files"]
            .iter()
            .any(|k| {
                v.get(*k)
                    .is_some_and(|x| !x.is_null() && !x.as_array().is_some_and(Vec::is_empty))
            })
    {
        return Err(Error::Protocol);
    }
    let choice = v
        .pointer("/message_metadata/option_picker")
        .and_then(Value::as_object)
        .ok_or(Error::Protocol)?;
    if choice.len() != 1
        || choice.get("selection").and_then(Value::as_u64) != Some(u64::from(index))
    {
        return Err(Error::Protocol);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_transport_decoder_depth_node_byte_and_duplicate_bounds() {
        assert_eq!(
            strict_json(br#"{"valid":[true,null,1,-2,1.5,"text"]}"#.as_slice()).unwrap(),
            json!({"valid":[true,null,1,-2,1.5,"text"]})
        );
        for raw in [
            r#"{"x":1,"x":1}"#,
            r#"{"outer":{"x":1,"x":2}}"#,
            r#"[{"x":1,"\u0078":2}]"#,
            r#"{} {}"#,
        ] {
            assert!(strict_json(raw.as_bytes()).is_err());
        }
        let depth = format!(
            "{}null{}",
            "[".repeat(MAX_DEPTH + 1),
            "]".repeat(MAX_DEPTH + 1)
        );
        assert!(strict_json(depth.as_bytes()).is_err());
        let nodes = format!("[{}]", "null,".repeat(MAX_NODES) + "null");
        assert!(strict_json(nodes.as_bytes()).is_err());
        let bytes = vec![b' '; MAX_BYTES as usize + 1];
        assert!(matches!(strict_json(bytes.as_slice()), Err(Error::Limit)));
    }
}

//! Hatch HTTP-over-Noise authenticated record framing, adapted from BotArk
//! muse-native/transport.ts (MIT). Only the daemon chat/session allowlist is
//! modeled. No network handshake or production key provisioning in this layer.
use super::proto::{self, Wire, Writer};
use crate::{Error, MAX_TEXT, Result};
use ring::aead::{self, Aad, LessSafeKey, Nonce, UnboundKey};
use serde_json::json;
use std::{
    collections::{BTreeMap, VecDeque},
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

const CHUNK: usize = 65489;
const CHUNKS: usize = 256;
const MAX_CIPHERTEXT: usize = 65535;
const MAX_PENDING: usize = 16;
const REKEY_AT: u64 = (1u64 << 32) - (1u64 << 16);
const HARD_LIMIT: u64 = 1u64 << 32;

struct Cipher {
    key: LessSafeKey,
    nonce: u64,
    dead: bool,
}
impl Cipher {
    fn new(key: &[u8; 32]) -> Result<Self> {
        let key = UnboundKey::new(&aead::AES_256_GCM, key).map_err(|_| Error::Protocol)?;
        Ok(Self {
            key: LessSafeKey::new(key),
            nonce: 0,
            dead: false,
        })
    }
    fn next(&mut self) -> Result<Nonce> {
        if self.dead || self.nonce >= HARD_LIMIT {
            self.dead = true;
            return Err(Error::Protocol);
        }
        let mut bytes = [0; 12];
        bytes[4..].copy_from_slice(&self.nonce.to_be_bytes());
        self.nonce += 1;
        Ok(Nonce::assume_unique_for_key(bytes))
    }
    fn seal(&mut self, plain: &[u8]) -> Result<Vec<u8>> {
        if plain.len() > MAX_CIPHERTEXT - 16 {
            return Err(Error::Limit);
        }
        let nonce = self.next()?;
        let mut data = plain.to_vec();
        if self
            .key
            .seal_in_place_append_tag(nonce, Aad::empty(), &mut data)
            .is_err()
        {
            self.dead = true;
            return Err(Error::Protocol);
        }
        Ok(data)
    }
    fn open(&mut self, data: &[u8]) -> Result<Vec<u8>> {
        if !(16..=MAX_CIPHERTEXT).contains(&data.len()) {
            self.dead = true;
            return Err(Error::Protocol);
        }
        let nonce = self.next()?;
        let mut buf = data.to_vec();
        match self.key.open_in_place(nonce, Aad::empty(), &mut buf) {
            Ok(plain) => Ok(plain.to_vec()),
            Err(_) => {
                self.dead = true;
                Err(Error::Protocol)
            }
        }
    }
}
pub enum Request<'a> {
    ListSessions,
    History {
        session: &'a str,
        limit: u16,
    },
    SendText {
        session: &'a str,
        node: &'a str,
        text: &'a str,
    },
    Cancel {
        session: &'a str,
    },
}
fn identifier(s: &str) -> Result<&str> {
    if s.is_empty() || s.len() > 240 || s.chars().any(char::is_control) {
        Err(Error::Invalid("Muse identifier"))
    } else {
        Ok(s)
    }
}
fn fields(request: Request<'_>) -> Result<(&'static str, String, Vec<u8>)> {
    let (verb, path, body) = match request {
        Request::ListSessions => ("GET", "/api/session/list".into(), None),
        Request::History { session, limit } => {
            if !(1..=100).contains(&limit) {
                return Err(Error::Invalid("history limit"));
            }
            let mut q = url::form_urlencoded::Serializer::new(String::new());
            q.append_pair("session_id", identifier(session)?)
                .append_pair("limit", &limit.to_string());
            ("GET", format!("/chat/history?{}", q.finish()), None)
        }
        Request::SendText {
            session,
            node,
            text,
        } => {
            if text.trim().is_empty() || text.len() > MAX_TEXT {
                return Err(Error::Invalid("Muse text"));
            }
            (
                "POST",
                "/chat/stream".into(),
                Some(
                    json!({"session_id":identifier(session)?,"node_id":identifier(node)?,"items":[{"type":"text","text":text}],"capabilities":[]}),
                ),
            )
        }
        Request::Cancel { session } => (
            "POST",
            "/chat/cancel".into(),
            Some(json!({"session_id":identifier(session)?})),
        ),
    };
    let body = body
        .map(|v| serde_json::to_vec(&v).map_err(|_| Error::Protocol))
        .transpose()?
        .unwrap_or_default();
    Ok((verb, path, body))
}
fn request_payload(stream: u64, request: Request<'_>) -> Result<Vec<u8>> {
    let (verb, path, body) = fields(request)?;
    let mut app = Writer::new();
    app.string(1, verb)?.string(2, &path)?;
    let mut h = Writer::new();
    h.string(1, "accept")?.string(2, "application/json")?;
    app.bytes(3, &h.finish())?;
    if !body.is_empty() {
        let mut h = Writer::new();
        h.string(1, "content-type")?.string(2, "application/json")?;
        app.bytes(3, &h.finish())?.bytes(4, &body)?;
    }
    app.uint(5, 1)?;
    let mut frame = Writer::new();
    frame.uint(1, stream)?.bytes(2, &app.finish())?;
    // Daemon service enum zero is omitted by the pinned writer.
    let mut outer = Writer::new();
    outer.bytes(2, &frame.finish())?;
    Ok(outer.finish())
}
fn chunk_payload(id: u64, whole: &[u8]) -> Result<Vec<Vec<u8>>> {
    if whole.is_empty() || whole.len() > CHUNK * CHUNKS {
        return Err(Error::Limit);
    }
    let total = whole.len().div_ceil(CHUNK);
    whole
        .chunks(CHUNK)
        .enumerate()
        .map(|(i, c)| {
            let mut w = Writer::new();
            w.uint(1, id)?
                .uint(2, i as u64)?
                .uint(3, total as u64)?
                .bytes(4, c)?;
            let frame = w.finish();
            if frame.len() > MAX_CIPHERTEXT - 16 {
                return Err(Error::Limit);
            }
            Ok(frame)
        })
        .collect()
}
#[derive(Debug, PartialEq, Eq)]
pub enum Inbound {
    Response {
        stream: u64,
        status: u16,
        body: Vec<u8>,
        end: bool,
    },
    Body {
        stream: u64,
        body: Vec<u8>,
        end: bool,
    },
    Reset {
        stream: u64,
        code: u64,
    },
}
fn boolean(fields: &[proto::Field<'_>], number: u32) -> Result<bool> {
    match proto::uint(fields, number)?.unwrap_or(0) {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(Error::Protocol),
    }
}
fn decode_response(payload: &[u8]) -> Result<Inbound> {
    let outer = proto::decode(payload)?;
    let frame = proto::decode(proto::bytes(&outer, 1)?.ok_or(Error::Protocol)?)?;
    let stream = proto::uint(&frame, 1)?
        .filter(|n| *n > 0)
        .ok_or(Error::Protocol)?;
    if proto::unique(&frame, 2)?.is_some() {
        return Err(Error::Protocol);
    }
    let variants = [
        proto::bytes(&frame, 3)?,
        proto::bytes(&frame, 4)?,
        proto::bytes(&frame, 5)?,
    ];
    if variants.iter().flatten().count() != 1 {
        return Err(Error::Protocol);
    }
    if let Some(r) = variants[0] {
        let fields = proto::decode(r)?;
        let status = proto::uint(&fields, 1)?
            .filter(|n| (100..=599).contains(n))
            .ok_or(Error::Protocol)? as u16;
        // Headers are not forwarded or interpreted at this layer, but validate
        // shape, length and controls to prevent ambiguous response metadata.
        for field in fields.iter().filter(|f| f.number == 2) {
            let Wire::Bytes(raw) = field.wire else {
                return Err(Error::Protocol);
            };
            let h = proto::decode(raw)?;
            for n in [1, 2] {
                let v = std::str::from_utf8(proto::bytes(&h, n)?.ok_or(Error::Protocol)?)
                    .map_err(|_| Error::Protocol)?;
                if v.len() > 8192 || v.chars().any(|c| c.is_control() && c != '\t') {
                    return Err(Error::Protocol);
                }
            }
        }
        Ok(Inbound::Response {
            stream,
            status,
            body: proto::bytes(&fields, 3)?.unwrap_or_default().to_vec(),
            end: boolean(&fields, 4)?,
        })
    } else if let Some(b) = variants[1] {
        let fields = proto::decode(b)?;
        Ok(Inbound::Body {
            stream,
            body: proto::bytes(&fields, 1)?.unwrap_or_default().to_vec(),
            end: boolean(&fields, 2)?,
        })
    } else {
        let fields = proto::decode(variants[2].ok_or(Error::Protocol)?)?;
        Ok(Inbound::Reset {
            stream,
            code: proto::uint(&fields, 1)?.ok_or(Error::Protocol)?,
        })
    }
}
struct Assembly {
    count: usize,
    parts: BTreeMap<usize, Vec<u8>>,
    bytes: usize,
    at: Instant,
}
#[derive(Default)]
struct Assembler {
    pending: BTreeMap<u64, Assembly>,
    completed: VecDeque<u64>,
    bytes: usize,
}
impl Assembler {
    fn push(&mut self, frame: &[u8]) -> Result<Option<Vec<u8>>> {
        let f = proto::decode(frame)?;
        let id = proto::uint(&f, 1)?.ok_or(Error::Protocol)?;
        let index = usize::try_from(proto::uint(&f, 2)?.ok_or(Error::Protocol)?)
            .map_err(|_| Error::Limit)?;
        let count = usize::try_from(proto::uint(&f, 3)?.ok_or(Error::Protocol)?)
            .map_err(|_| Error::Limit)?;
        let data = proto::bytes(&f, 4)?.ok_or(Error::Protocol)?;
        if count == 0
            || count > CHUNKS
            || index >= count
            || data.is_empty()
            || data.len() > CHUNK
            || self.completed.contains(&id)
        {
            return Err(Error::Protocol);
        }
        if self
            .pending
            .values()
            .any(|a| a.at.elapsed() > Duration::from_secs(60))
        {
            return Err(Error::Transport);
        }
        if count == 1 {
            if self.pending.contains_key(&id) {
                return Err(Error::Protocol);
            }
            self.remember(id);
            return Ok(Some(data.to_vec()));
        }
        if !self.pending.contains_key(&id) && self.pending.len() >= MAX_PENDING {
            return Err(Error::Limit);
        }
        let entry = self.pending.entry(id).or_insert_with(|| Assembly {
            count,
            parts: BTreeMap::new(),
            bytes: 0,
            at: Instant::now(),
        });
        if entry.count != count || entry.parts.contains_key(&index) {
            return Err(Error::Protocol);
        }
        self.bytes = self.bytes.checked_add(data.len()).ok_or(Error::Limit)?;
        if self.bytes > proto::MAX_BYTES {
            return Err(Error::Limit);
        }
        entry.bytes += data.len();
        entry.parts.insert(index, data.to_vec());
        if entry.parts.len() != count {
            return Ok(None);
        }
        let done = self.pending.remove(&id).ok_or(Error::Protocol)?;
        self.bytes -= done.bytes;
        let mut all = Vec::with_capacity(done.bytes);
        for part in done.parts.into_values() {
            all.extend_from_slice(&part);
        }
        self.remember(id);
        Ok(Some(all))
    }
    fn remember(&mut self, id: u64) {
        self.completed.push_back(id);
        if self.completed.len() > 64 {
            self.completed.pop_front();
        }
    }
}
enum Traffic {
    Prederived {
        send: Box<Cipher>,
        recv: Box<Cipher>,
    },
    VerifiedNoise(Box<snow::TransportState>),
}
impl Traffic {
    fn needs_rehandshake(&self) -> bool {
        match self {
            Self::Prederived { send, recv } => send.nonce >= REKEY_AT || recv.nonce >= REKEY_AT,
            Self::VerifiedNoise(state) => {
                state.sending_nonce() >= REKEY_AT || state.receiving_nonce() >= REKEY_AT
            }
        }
    }
    fn seal(&mut self, plain: &[u8]) -> Result<Vec<u8>> {
        match self {
            Self::Prederived { send, .. } => send.seal(plain),
            Self::VerifiedNoise(state) => {
                if plain.len() > MAX_CIPHERTEXT - 16 {
                    return Err(Error::Limit);
                }
                let mut out = vec![0; plain.len() + 16];
                let n = state
                    .write_message(plain, &mut out)
                    .map_err(|_| Error::Protocol)?;
                out.truncate(n);
                Ok(out)
            }
        }
    }
    fn open(&mut self, encrypted: &[u8]) -> Result<Vec<u8>> {
        match self {
            Self::Prederived { recv, .. } => recv.open(encrypted),
            Self::VerifiedNoise(state) => {
                if !(16..=MAX_CIPHERTEXT).contains(&encrypted.len()) {
                    return Err(Error::Protocol);
                }
                let mut out = vec![0; encrypted.len()];
                let n = state
                    .read_message(encrypted, &mut out)
                    .map_err(|_| Error::Protocol)?;
                out.truncate(n);
                Ok(out)
            }
        }
    }
}
struct Pending {
    headers: bool,
    bytes: usize,
}
/// Session-local transport. Construction requires distinct already derived
/// traffic keys; no public network path uses this until handshake trust exists.
pub struct Transport {
    traffic: Traffic,
    assembler: Assembler,
    next_stream: u64,
    pending: BTreeMap<u64, Pending>,
    dead: bool,
}
impl Transport {
    pub fn from_established_keys(
        send: Zeroizing<[u8; 32]>,
        recv: Zeroizing<[u8; 32]>,
    ) -> Result<Self> {
        if *send == *recv {
            return Err(Error::Protocol);
        }
        Ok(Self {
            traffic: Traffic::Prederived {
                send: Box::new(Cipher::new(&send)?),
                recv: Box::new(Cipher::new(&recv)?),
            },
            assembler: Assembler::default(),
            next_stream: 1,
            pending: BTreeMap::new(),
            dead: false,
        })
    }
    pub(crate) fn from_verified_noise(state: snow::TransportState) -> Self {
        Self {
            traffic: Traffic::VerifiedNoise(Box::new(state)),
            assembler: Assembler::default(),
            next_stream: 1,
            pending: BTreeMap::new(),
            dead: false,
        }
    }
    pub fn needs_rehandshake(&self) -> bool {
        self.dead || self.traffic.needs_rehandshake()
    }
    pub fn request(&mut self, request: Request<'_>) -> Result<(u64, Vec<Vec<u8>>)> {
        if self.needs_rehandshake() {
            return Err(Error::Protocol);
        }
        if self.pending.len() >= MAX_PENDING {
            return Err(Error::Limit);
        }
        let stream = self.next_stream;
        let whole = request_payload(stream, request)?;
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).map_err(|_| Error::Local)?;
        let chunks = chunk_payload(u64::from_le_bytes(random), &whole)?;
        let result = (|| {
            let mut encrypted = vec![];
            for chunk in chunks {
                encrypted.push(self.traffic.seal(&chunk)?);
            }
            Ok::<_, Error>(encrypted)
        })();
        match result {
            Ok(encrypted) => {
                self.next_stream = self.next_stream.checked_add(1).ok_or(Error::Limit)?;
                self.pending.insert(
                    stream,
                    Pending {
                        headers: false,
                        bytes: 0,
                    },
                );
                Ok((stream, encrypted))
            }
            Err(e) => {
                self.dead = true;
                Err(e)
            }
        }
    }
    pub fn receive(&mut self, encrypted: &[u8]) -> Result<Option<Inbound>> {
        if self.needs_rehandshake() {
            return Err(Error::Protocol);
        }
        let result = (|| {
            let plain = self.traffic.open(encrypted)?;
            let Some(payload) = self.assembler.push(&plain)? else {
                return Ok(None);
            };
            let frame = decode_response(&payload)?;
            let (id, body, end, headers) = match &frame {
                Inbound::Response {
                    stream, body, end, ..
                } => (*stream, body.len(), *end, true),
                Inbound::Body { stream, body, end } => (*stream, body.len(), *end, false),
                Inbound::Reset { stream, .. } => {
                    if self.pending.remove(stream).is_none() {
                        return Err(Error::Protocol);
                    }
                    return Ok(Some(frame));
                }
            };
            let pending = self.pending.get_mut(&id).ok_or(Error::Protocol)?;
            if pending.headers == headers {
                return Err(Error::Protocol);
            }
            pending.headers = true;
            pending.bytes = pending.bytes.checked_add(body).ok_or(Error::Limit)?;
            if pending.bytes > proto::MAX_BYTES {
                return Err(Error::Limit);
            }
            if end {
                self.pending.remove(&id);
            }
            Ok(Some(frame))
        })();
        if result.is_err() {
            self.dead = true;
        }
        result
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn hex(v: &[u8]) -> String {
        v.iter().map(|b| format!("{b:02x}")).collect()
    }
    #[test]
    fn aesgcm_independent_big_endian_vectors_and_replay() {
        let key = std::array::from_fn(|i| i as u8);
        let mut sender = Cipher::new(&key).unwrap();
        let mut receiver = Cipher::new(&key).unwrap();
        let first = sender.seal(b"muse").unwrap();
        assert_eq!(hex(&first), "63c9c6bbc028c1ad52c5a7dbe4492f52af0dcf28");
        let second = sender.seal(b"fixture").unwrap();
        assert_eq!(
            hex(&second),
            "73bfc7883186550d9d637be36ced335e22af8c76d748a4"
        );
        assert_eq!(receiver.open(&first).unwrap(), b"muse");
        assert_eq!(receiver.open(&second).unwrap(), b"fixture");
        assert!(receiver.open(&first).is_err());
        assert!(receiver.open(&second).is_err());
        sender.nonce = HARD_LIMIT;
        assert!(sender.seal(b"x").is_err());
    }
    fn response(stream: u64, body: &[u8], end: bool) -> Vec<u8> {
        let mut r = Writer::new();
        r.uint(1, 200)
            .unwrap()
            .bytes(3, body)
            .unwrap()
            .uint(4, u64::from(end))
            .unwrap();
        let mut f = Writer::new();
        f.uint(1, stream).unwrap().bytes(3, &r.finish()).unwrap();
        let mut outer = Writer::new();
        outer.bytes(1, &f.finish()).unwrap();
        outer.finish()
    }
    #[test]
    fn actual_encrypted_chunked_roundtrip_and_exact_stream_scope() {
        let mut client =
            Transport::from_established_keys(Zeroizing::new([1; 32]), Zeroizing::new([2; 32]))
                .unwrap();
        let mut server_recv = Cipher::new(&[1; 32]).unwrap();
        let mut server_send = Cipher::new(&[2; 32]).unwrap();
        let (stream, frames) = client
            .request(Request::History {
                session: "s/1",
                limit: 50,
            })
            .unwrap();
        assert_eq!(stream, 1);
        assert_eq!(frames.len(), 1);
        let plain = server_recv.open(&frames[0]).unwrap();
        let whole = Assembler::default().push(&plain).unwrap().unwrap();
        let outer = proto::decode(&whole).unwrap();
        let f = proto::decode(proto::bytes(&outer, 2).unwrap().unwrap()).unwrap();
        let app = proto::decode(proto::bytes(&f, 2).unwrap().unwrap()).unwrap();
        assert_eq!(proto::bytes(&app, 1).unwrap(), Some(b"GET".as_slice()));
        assert_eq!(
            proto::bytes(&app, 2).unwrap(),
            Some(b"/chat/history?session_id=s%2F1&limit=50".as_slice())
        );
        let data = vec![7; CHUNK + 123];
        let payload = response(stream, &data, true);
        let fr = chunk_payload(42, &payload).unwrap();
        assert_eq!(fr.len(), 2);
        assert!(
            client
                .receive(&server_send.seal(&fr[1]).unwrap())
                .unwrap()
                .is_none()
        );
        assert_eq!(
            client.receive(&server_send.seal(&fr[0]).unwrap()).unwrap(),
            Some(Inbound::Response {
                stream,
                status: 200,
                body: data,
                end: true
            })
        );
        let duplicate = chunk_payload(43, &response(stream, b"late", true)).unwrap();
        assert!(
            client
                .receive(&server_send.seal(&duplicate[0]).unwrap())
                .is_err()
        );
        assert!(client.needs_rehandshake());
    }
    #[test]
    fn duplicate_chunk_is_rejected() {
        let chunks = chunk_payload(42, &vec![0; CHUNK + 1]).unwrap();
        let mut a = Assembler::default();
        assert!(a.push(&chunks[0]).unwrap().is_none());
        assert!(a.push(&chunks[0]).is_err());
    }
}

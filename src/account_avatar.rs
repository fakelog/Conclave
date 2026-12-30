//! Local, per-account avatar photos. No account-route identity change,
//! provider request, source path, attachment or export capability.
use crate::{
    Account, Error, Id, MemberEpoch, Provider, Result, Snapshot, Store, active_route::RouteUse,
    room_ownership::RoomOwner,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use image::{ImageEncoder, ImageFormat, ImageReader, Limits};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    io::Cursor,
    path::Path,
    sync::Arc,
};

pub const AVATAR_SIDE: u32 = 160;
pub const MAX_AVATAR_PNG: usize = 128 * 1024;
pub const MAX_AVATAR_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_AVATAR_RECORDS: usize = 512;
const MAX_ENCODED: usize = MAX_AVATAR_PNG.div_ceil(3) * 4;

fn digest(png: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, png)
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Only the canonical output profile of our RGBA encoder: fixed-size
/// noninterlaced PNG pixels. No ancillary chunks, animations, metadata,
/// external references or appended bytes may survive persisted input.
fn validate_png(png: &[u8]) -> Result<()> {
    if png.len() > MAX_AVATAR_PNG {
        return Err(Error::Limit);
    }
    if !png.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(Error::Invalid("avatar PNG"));
    }
    let mut chunks = &png[8..];
    let mut header = false;
    let mut idat = Vec::new();
    loop {
        if chunks.len() < 12 {
            return Err(Error::Invalid("avatar PNG chunks"));
        }
        let len = u32::from_be_bytes(chunks[..4].try_into().expect("length")) as usize;
        let total = len.checked_add(12).ok_or(Error::Limit)?;
        if total > chunks.len() {
            return Err(Error::Invalid("avatar PNG chunks"));
        }
        let kind = &chunks[4..8];
        let data = &chunks[8..8 + len];
        let crc = u32::from_be_bytes(chunks[8 + len..total].try_into().expect("CRC length"));
        if crc32fast::hash(&chunks[4..8 + len]) != crc {
            return Err(Error::Invalid("avatar PNG CRC"));
        }
        chunks = &chunks[total..];
        match kind {
            b"IHDR" if !header && len == 13 => {
                let side = AVATAR_SIDE.to_be_bytes();
                if data[..4] != side || data[4..8] != side || data[8..] != [8, 6, 0, 0, 0] {
                    return Err(Error::Invalid("avatar PNG dimensions or color"));
                }
                header = true;
            }
            b"IDAT" if header => {
                idat.extend_from_slice(data);
            }
            b"IEND" if header && !idat.is_empty() && len == 0 && chunks.is_empty() => break,
            _ => return Err(Error::Invalid("avatar PNG chunks")),
        }
    }
    // Require a complete zlib stream with exactly one scanline per row;
    // image decoders may otherwise ignore extra bytes after the pixel data.
    const SCANLINE: usize = AVATAR_SIDE as usize * 4 + 1;
    const FILTERED: usize = SCANLINE * AVATAR_SIDE as usize;
    let mut filtered = vec![0; FILTERED + 1];
    let mut decompressor = flate2::Decompress::new(true);
    if decompressor
        .decompress(&idat, &mut filtered, flate2::FlushDecompress::Finish)
        .map_err(|_| Error::Invalid("avatar PNG zlib"))?
        != flate2::Status::StreamEnd
        || decompressor.total_in() != idat.len() as u64
        || decompressor.total_out() != FILTERED as u64
        || filtered[..FILTERED]
            .as_chunks::<SCANLINE>()
            .0
            .iter()
            .any(|row| row[0] > 4)
    {
        return Err(Error::Invalid("avatar PNG stream"));
    }
    // Full bounded pixel decode also validates the PNG's critical chunks.
    // This is performed on creation/deserialization, never ordinary save.
    let mut reader = ImageReader::with_format(Cursor::new(png), ImageFormat::Png);
    let mut limits = Limits::default();
    limits.max_image_width = Some(AVATAR_SIDE);
    limits.max_image_height = Some(AVATAR_SIDE);
    limits.max_alloc = Some(4 * 1024 * 1024);
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|_| Error::Invalid("avatar PNG decode"))?;
    if image.width() != AVATAR_SIDE
        || image.height() != AVATAR_SIDE
        || image.color() != image::ColorType::Rgba8
    {
        return Err(Error::Invalid("avatar PNG pixels"));
    }
    Ok(())
}

/// Immutable validated PNG and its canonical wire representation. Arc
/// clones are cheap; neither the source file nor metadata is retained.
#[derive(Clone, PartialEq, Eq)]
pub struct AvatarPhoto {
    png: Arc<[u8]>,
    encoded: Arc<str>,
    sha256: Arc<str>,
}
impl std::fmt::Debug for AvatarPhoto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AvatarPhoto")
            .field("bytes", &self.png.len())
            .finish_non_exhaustive()
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PhotoWire<'a> {
    #[serde(borrow)]
    sha256: Cow<'a, str>,
    #[serde(borrow)]
    png_base64: Cow<'a, str>,
}
impl PhotoWire<'_> {
    fn matches(&self, photo: &AvatarPhoto) -> bool {
        self.sha256.as_ref() == photo.sha256.as_ref()
            && self.png_base64.as_ref() == photo.encoded.as_ref()
    }
}
impl Serialize for AvatarPhoto {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut output = serializer.serialize_struct("AvatarPhoto", 2)?;
        output.serialize_field("sha256", self.sha256.as_ref())?;
        output.serialize_field("png_base64", self.encoded.as_ref())?;
        output.end()
    }
}
impl<'de> Deserialize<'de> for AvatarPhoto {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let wire = PhotoWire::deserialize(deserializer)?;
        if wire.png_base64.is_empty() || wire.png_base64.len() > MAX_ENCODED {
            return Err(serde::de::Error::custom("avatar encoded size limit"));
        }
        let png = STANDARD
            .decode(wire.png_base64.as_bytes())
            .map_err(serde::de::Error::custom)?;
        if png.len() > MAX_AVATAR_PNG || STANDARD.encode(&png) != wire.png_base64.as_ref() {
            return Err(serde::de::Error::custom("avatar canonical encoding"));
        }
        if digest(&png) != wire.sha256.as_ref() {
            return Err(serde::de::Error::custom("avatar digest mismatch"));
        }
        validate_png(&png).map_err(serde::de::Error::custom)?;
        Ok(Self {
            png: png.into(),
            encoded: Arc::from(wire.png_base64.into_owned()),
            sha256: Arc::from(wire.sha256.into_owned()),
        })
    }
}
impl AvatarPhoto {
    /// Exact chosen regular file, not an arbitrary parent directory or URI.
    pub fn open_picker_selection(path: &Path, chosen: &Path, approved: bool) -> Result<Self> {
        let bytes = crate::attachment::read_picker_image_bytes(path, chosen, approved)?;
        Self::decode(&bytes)
    }

    /// Bound the source before decoding, crop around its center, and
    /// re-encode only the square pixels; source bytes are never persisted.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let image = crate::attachment::decode_bounded_rgba(bytes)?;
        let side = image.width().min(image.height());
        let crop = image::imageops::crop_imm(
            &image,
            (image.width() - side) / 2,
            (image.height() - side) / 2,
            side,
            side,
        )
        .to_image();
        let square = image::imageops::resize(
            &crop,
            AVATAR_SIDE,
            AVATAR_SIDE,
            image::imageops::FilterType::Lanczos3,
        );
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png)
            .write_image(
                square.as_raw(),
                AVATAR_SIDE,
                AVATAR_SIDE,
                image::ExtendedColorType::Rgba8,
            )
            .map_err(|_| Error::Local)?;
        validate_png(&png)?;
        Ok(Self {
            sha256: Arc::from(digest(&png)),
            encoded: Arc::from(STANDARD.encode(&png)),
            png: png.into(),
        })
    }
    pub fn png(&self) -> &[u8] {
        &self.png
    }
    pub fn sha256(&self) -> &str {
        &self.sha256
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AccountAvatarRecord {
    revision: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    photo: Option<AvatarPhoto>,
}

pub(crate) fn validate_records(
    records: &BTreeMap<Id, AccountAvatarRecord>,
    accounts: &[Account],
) -> Result<()> {
    if records.len() > MAX_AVATAR_RECORDS {
        return Err(Error::Limit);
    }
    let known: BTreeSet<_> = accounts
        .iter()
        .filter(|a| a.provider == Provider::Dot)
        .map(|a| a.id)
        .collect();
    let mut revisions = BTreeSet::new();
    let mut bytes = 0usize;
    for (id, record) in records {
        if id.is_nil()
            || !known.contains(id)
            || record.revision.is_nil()
            || !revisions.insert(record.revision)
        {
            return Err(Error::Conflict);
        }
        if let Some(photo) = &record.photo {
            bytes = bytes
                .checked_add(photo.png.len())
                .filter(|n| *n <= MAX_AVATAR_BYTES)
                .ok_or(Error::Limit)?;
        }
    }
    Ok(())
}

/// Bounded prior-file comparison without decoding an already validated
/// photo on every unrelated metadata save. Borrow unescaped wire strings.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordWitness<'a> {
    revision: Id,
    #[serde(default, borrow)]
    photo: Option<PhotoWire<'a>>,
}
#[derive(Default, Deserialize)]
#[serde(transparent)]
pub(crate) struct AvatarMapWitness<'a>(
    #[serde(borrow, deserialize_with = "crate::model::deserialize_unique_map")]
    BTreeMap<Id, RecordWitness<'a>>,
);
impl AvatarMapWitness<'_> {
    pub(crate) fn matches(&self, records: &BTreeMap<Id, AccountAvatarRecord>) -> bool {
        self.0.len() == records.len()
            && self.0.iter().all(|(id, prior)| {
                records.get(id).is_some_and(|current| {
                    prior.revision == current.revision
                        && match (&prior.photo, &current.photo) {
                            (None, None) => true,
                            (Some(prior), Some(current)) => prior.matches(current),
                            _ => false,
                        }
                })
            })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum AvatarWrite {
    Keep,
    Edit(Id),
    RemoveAccount(Id),
}
impl AvatarWrite {
    pub(crate) fn permits(self, prior: &Snapshot, next: &Snapshot) -> bool {
        let old = &prior.account_avatars;
        let new = &next.account_avatars;
        let id = match self {
            Self::Keep => return old == new,
            Self::Edit(id) | Self::RemoveAccount(id) => id,
        };
        if old
            .iter()
            .filter(|(key, _)| **key != id)
            .ne(new.iter().filter(|(key, _)| **key != id))
        {
            return false;
        }
        match self {
            Self::Keep => false,
            Self::Edit(_) => new.get(&id).is_some_and(|current| {
                let previous = old.get(&id);
                previous.is_none_or(|r| r.revision != current.revision)
                    && previous.and_then(|r| r.photo.as_ref()) != current.photo.as_ref()
                    && prior.account(id).is_ok_and(|account| {
                        next.account(id).is_ok_and(|current| current == account)
                    })
            }),
            Self::RemoveAccount(_) => {
                old.contains_key(&id)
                    && !new.contains_key(&id)
                    && prior.account(id).is_ok()
                    && next.account(id).is_err()
            }
        }
    }
}

impl Snapshot {
    fn exact_avatar_record(&self, id: Id) -> Result<Option<&AccountAvatarRecord>> {
        let mut accounts = self.accounts.iter().filter(|a| a.id == id);
        let account = accounts.next().ok_or(Error::NotFound)?;
        if accounts.next().is_some() || account.provider != Provider::Dot || id.is_nil() {
            return Err(Error::Conflict);
        }
        Ok(self.account_avatars.get(&id))
    }
    /// Local display only, including grouped and archived bot identity.
    /// Missing/reset photo is the stock avatar fallback.
    pub fn account_avatar(&self, id: Id) -> Option<(Id, &AvatarPhoto)> {
        let record = self.exact_avatar_record(id).ok().flatten()?;
        Some((record.revision, record.photo.as_ref()?))
    }
    pub(crate) fn account_avatar_revision(&self, id: Id) -> Option<Id> {
        self.account_avatars.get(&id).map(|record| record.revision)
    }
    pub(crate) fn forget_account_avatar(&mut self, id: Id) {
        self.account_avatars.remove(&id);
    }
}

/// Capture before opening the chooser; local route/ownership and prior
/// avatar revision are exact, but credentials are irrelevant to a photo.
#[derive(Clone, PartialEq, Eq)]
pub struct AccountAvatarScope {
    account: Account,
    owner: RoomOwner,
    membership: Option<MemberEpoch>,
    lifecycle: Option<Id>,
    prior: Option<(Id, Option<String>)>,
}
impl AccountAvatarScope {
    pub fn capture(state: &Snapshot, id: Id) -> Result<Self> {
        let active = state.active_account(id, RouteUse::Management)?;
        let prior = state.exact_avatar_record(id)?.map(|record| {
            (
                record.revision,
                record.photo.as_ref().map(|photo| photo.sha256().to_owned()),
            )
        });
        let membership = match active.owner() {
            RoomOwner::Direct => None,
            RoomOwner::Group(room) => Some(
                state
                    .rooms
                    .iter()
                    .find(|r| r.id == room)
                    .ok_or(Error::Conflict)?
                    .member_epoch(id)?,
            ),
        };
        Ok(Self {
            account: active.account().clone(),
            owner: active.owner(),
            membership,
            lifecycle: state.account_lifecycle_revision(id)?,
            prior,
        })
    }
    pub fn account_id(&self) -> Id {
        self.account.id
    }
    pub fn matches_current(&self, state: &Snapshot) -> bool {
        Self::capture(state, self.account.id).is_ok_and(|current| current == *self)
    }
}

/// Separate exact local photo preview/reset review. Only explicit consuming
/// Store confirmation can change the committed account's appearance.
pub struct AccountAvatarReview {
    scope: AccountAvatarScope,
    photo: Option<AvatarPhoto>,
    nonce: Id,
}
impl AccountAvatarReview {
    pub fn prepare_set(
        scope: AccountAvatarScope,
        state: &Snapshot,
        photo: AvatarPhoto,
    ) -> Result<Self> {
        if !scope.matches_current(state) {
            return Err(Error::Conflict);
        }
        if state
            .account_avatar(scope.account_id())
            .is_some_and(|(_, prior)| prior == &photo)
        {
            return Err(Error::Invalid("unchanged avatar"));
        }
        Ok(Self {
            scope,
            photo: Some(photo),
            nonce: Id::new_v4(),
        })
    }
    pub fn prepare_reset(scope: AccountAvatarScope, state: &Snapshot) -> Result<Self> {
        if !scope.matches_current(state) || state.account_avatar(scope.account_id()).is_none() {
            return Err(Error::Conflict);
        }
        Ok(Self {
            scope,
            photo: None,
            nonce: Id::new_v4(),
        })
    }
    pub fn id(&self) -> Id {
        self.nonce
    }
    pub fn account_id(&self) -> Id {
        self.scope.account_id()
    }
    pub fn photo(&self) -> Option<&AvatarPhoto> {
        self.photo.as_ref()
    }
    pub fn matches_current(&self, state: &Snapshot) -> bool {
        self.scope.matches_current(state)
    }
}

impl Store {
    pub fn confirm_account_avatar(
        &self,
        state: &mut Snapshot,
        review: AccountAvatarReview,
        expected: Id,
        explicit: bool,
    ) -> Result<()> {
        if !explicit || expected != review.id() || !review.matches_current(state) {
            return Err(Error::Conflict);
        }
        let id = review.account_id();
        let mut next = state.clone();
        next.account_avatars.insert(
            id,
            AccountAvatarRecord {
                revision: Id::new_v4(),
                photo: review.photo,
            },
        );
        self.save_avatar_edit(state, &next, AvatarWrite::Edit(id))?;
        *state = next;
        Ok(())
    }
}

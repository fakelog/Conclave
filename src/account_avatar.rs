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
    if records.is_empty() {
        return Ok(());
    }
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
    /// A coherent display-only photo map for renderer cache synchronization.
    /// Count every matching raw account row; an ambiguous ID has no photo.
    /// No image decoding or credential/route authority is involved.
    pub fn account_avatar_photos(&self) -> BTreeMap<Id, (Id, &AvatarPhoto)> {
        if self.account_avatars.is_empty() {
            return BTreeMap::new();
        }
        let mut unique = BTreeMap::new();
        for account in &self.accounts {
            if self
                .account_avatars
                .get(&account.id)
                .is_some_and(|record| record.photo.is_some())
            {
                unique
                    .entry(account.id)
                    .and_modify(|valid| *valid = false)
                    .or_insert(account.provider == Provider::Dot && !account.id.is_nil());
            }
        }
        unique
            .into_iter()
            .filter_map(|(id, valid)| {
                if !valid {
                    return None;
                }
                let record = self.account_avatars.get(&id)?;
                Some((id, (record.revision, record.photo.as_ref()?)))
            })
            .collect()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Credentials, account_remove_unused::UnusedDotRemovalReview};

    fn png(image: &image::RgbaImage) -> Vec<u8> {
        let mut result = Vec::new();
        image::codecs::png::PngEncoder::new(&mut result)
            .write_image(
                image.as_raw(),
                image.width(),
                image.height(),
                image::ExtendedColorType::Rgba8,
            )
            .unwrap();
        result
    }
    fn photo(color: [u8; 4]) -> AvatarPhoto {
        AvatarPhoto::decode(&png(&image::RgbaImage::from_pixel(
            160,
            160,
            image::Rgba(color),
        )))
        .unwrap()
    }
    fn fixture() -> (Snapshot, Id) {
        let mut state = Snapshot::default();
        let account = Account::new(
            "Synthetic avatar bot",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let id = account.id;
        state.add_account(account).unwrap();
        (state, id)
    }
    fn set(store: &Store, state: &mut Snapshot, id: Id, photo: AvatarPhoto) {
        let review = AccountAvatarReview::prepare_set(
            AccountAvatarScope::capture(state, id).unwrap(),
            state,
            photo,
        )
        .unwrap();
        let nonce = review.id();
        store
            .confirm_account_avatar(state, review, nonce, true)
            .unwrap();
    }
    fn reset(store: &Store, state: &mut Snapshot, id: Id) {
        let review = AccountAvatarReview::prepare_reset(
            AccountAvatarScope::capture(state, id).unwrap(),
            state,
        )
        .unwrap();
        let nonce = review.id();
        store
            .confirm_account_avatar(state, review, nonce, true)
            .unwrap();
    }
    #[test]
    fn square_crop_alpha_and_jpeg_canonical_pixels() {
        let wide = image::RgbaImage::from_fn(320, 160, |x, _| {
            image::Rgba(if x < 80 {
                [255, 0, 0, 255]
            } else if x < 240 {
                [0, 255, 0, 140]
            } else {
                [0, 0, 255, 255]
            })
        });
        let original = png(&wide);
        let result = AvatarPhoto::decode(&original).unwrap();
        let pixels = image::load_from_memory(result.png()).unwrap().into_rgba8();
        assert_eq!(pixels.dimensions(), (160, 160));
        assert!(pixels.pixels().all(|p| p.0 == [0, 255, 0, 140]));
        assert_ne!(result.png(), original);
        validate_png(result.png()).unwrap();
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90)
            .encode(&[70; 24 * 16 * 3], 24, 16, image::ExtendedColorType::Rgb8)
            .unwrap();
        let converted = AvatarPhoto::decode(&jpeg).unwrap();
        validate_png(converted.png()).unwrap();
        assert_eq!(
            image::load_from_memory(converted.png())
                .unwrap()
                .into_rgba8()
                .get_pixel(80, 80)
                .0,
            [70, 70, 70, 255]
        );
        assert!(AvatarPhoto::decode(b"not image").is_err());
        assert!(AvatarPhoto::decode(&vec![0; 8 * 1024 * 1024 + 1]).is_err());
        assert!(AvatarPhoto::decode(&png(&image::RgbaImage::new(4097, 1))).is_err());
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn exact_picker_file_only() {
        let dir = tempfile::tempdir().unwrap();
        let chosen = dir.path().join("Synthetic photo.png");
        std::fs::write(&chosen, png(&image::RgbaImage::new(160, 160))).unwrap();
        let result = AvatarPhoto::open_picker_selection(&chosen, &chosen, true).unwrap();
        assert!(AvatarPhoto::open_picker_selection(&chosen, &chosen, false).is_err());
        assert!(AvatarPhoto::open_picker_selection(&chosen, dir.path(), true).is_err());
        let link = dir.path().join("link.png");
        std::os::unix::fs::symlink(&chosen, &link).unwrap();
        assert!(AvatarPhoto::open_picker_selection(&link, &link, true).is_err());
        let wire = serde_json::to_string(&result).unwrap();
        assert!(!wire.contains("Synthetic photo"));
        assert!(!format!("{result:?}").contains(result.sha256()));
    }
    #[test]
    fn strict_wire_digest_profile_and_no_trailing_payload() {
        let original = photo([20, 40, 60, 128]);
        let value = serde_json::to_value(&original).unwrap();
        assert_eq!(
            serde_json::from_value::<AvatarPhoto>(value.clone()).unwrap(),
            original
        );
        let mut changed = value.clone();
        changed["sha256"] = serde_json::Value::String("0".repeat(64));
        assert!(serde_json::from_value::<AvatarPhoto>(changed).is_err());
        let mut changed = value.clone();
        changed["png_base64"] = serde_json::Value::String("A".repeat(MAX_ENCODED + 4));
        assert!(serde_json::from_value::<AvatarPhoto>(changed).is_err());
        let decode_wire = |bytes: Vec<u8>| {
            serde_json::from_value::<AvatarPhoto>(
                serde_json::json!({"sha256":digest(&bytes),"png_base64":STANDARD.encode(bytes)}),
            )
        };
        let mut trailing = original.png().to_vec();
        trailing.extend(b"local-source-metadata");
        assert!(decode_wire(trailing).is_err());
        assert!(decode_wire(png(&image::RgbaImage::new(159, 160))).is_err());
        let mut bad_idat = original.png().to_vec();
        bad_idat[45] ^= 128;
        assert!(decode_wire(bad_idat).is_err());
        let mut duplicated = value;
        duplicated["source_path"] = serde_json::json!("/synthetic/private/path");
        assert!(serde_json::from_value::<AvatarPhoto>(duplicated).is_err());
    }
    #[test]
    fn sparse_revisions_and_stale_ordinary_save_never_revert() {
        let (mut state, id) = fixture();
        let account = state.account(id).unwrap().clone();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(&state).unwrap();
        assert!(
            !serde_json::to_string(&state)
                .unwrap()
                .contains("account_avatars")
        );
        let stale = state.clone();
        let old_scope = AccountAvatarScope::capture(&state, id).unwrap();
        let original = photo([255, 0, 0, 255]);
        set(&store, &mut state, id, original.clone());
        let (revision, actual) = state.account_avatar(id).unwrap();
        assert_eq!(actual, &original);
        assert_eq!(state.account(id).unwrap(), &account);
        let persisted = std::fs::read(store.path()).unwrap();
        assert!(store.save(&stale).is_err());
        assert_eq!(std::fs::read(store.path()).unwrap(), persisted);
        assert!(!old_scope.matches_current(&state));
        assert!(
            AccountAvatarReview::prepare_set(
                AccountAvatarScope::capture(&state, id).unwrap(),
                &state,
                original.clone()
            )
            .is_err()
        );
        let old = state.clone();
        reset(&store, &mut state, id);
        let tombstone = state.account_avatars[&id].revision;
        assert_ne!(revision, tombstone);
        assert!(state.account_avatar(id).is_none());
        assert!(store.save(&old).is_err());
        assert!(!old_scope.matches_current(&state));
        assert_eq!(store.load().unwrap().account_avatars, state.account_avatars);
        set(&store, &mut state, id, original);
        assert_ne!(state.account_avatar(id).unwrap().0, revision);
        assert_ne!(state.account_avatar(id).unwrap().0, tombstone);
        assert!(!old_scope.matches_current(&state));
        state.set_account_pinned(id, true).unwrap();
        store.save(&state).unwrap();
        assert_eq!(store.load().unwrap().account_avatars, state.account_avatars);
    }
    #[test]
    fn explicit_exact_confirmation_stale_concurrent_cas_and_wrong_store() {
        let (mut state, id) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(&state).unwrap();
        let review = |state: &Snapshot| {
            AccountAvatarReview::prepare_set(
                AccountAvatarScope::capture(state, id).unwrap(),
                state,
                photo([0, 255, 0, 255]),
            )
            .unwrap()
        };
        let pending = review(&state);
        let nonce = pending.id();
        assert!(
            store
                .confirm_account_avatar(&mut state, pending, nonce, false)
                .is_err()
        );
        let pending = review(&state);
        assert!(
            store
                .confirm_account_avatar(&mut state, pending, Id::new_v4(), true)
                .is_err()
        );
        let other_dir = tempfile::tempdir().unwrap();
        let other = Store::new(other_dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let pending = review(&state);
        let nonce = pending.id();
        assert!(
            other
                .confirm_account_avatar(&mut state, pending, nonce, true)
                .is_err()
        );
        assert!(!other.path().exists());
        let barrier = std::sync::Barrier::new(2);
        std::thread::scope(|threads| {
            let worker = || {
                let mut stale = state.clone();
                let pending = review(&stale);
                let nonce = pending.id();
                barrier.wait();
                store
                    .confirm_account_avatar(&mut stale, pending, nonce, true)
                    .is_ok()
            };
            let a = threads.spawn(worker);
            let b = threads.spawn(worker);
            assert_ne!(a.join().unwrap(), b.join().unwrap());
        });
        assert!(store.load().unwrap().account_avatar(id).is_some());
        assert!(state.account_avatar(id).is_none());
        assert!(store.save(&state).is_err());
    }
    #[test]
    fn unused_removal_clears_avatar_atomically_and_no_stale_resurrection() {
        let (mut state, id) = fixture();
        let mut keys = Credentials::default();
        let protected = BTreeSet::new();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(&state).unwrap();
        let stale = state.clone();
        let stale_review = UnusedDotRemovalReview::prepare(&stale, &keys, id, &protected).unwrap();
        set(&store, &mut state, id, photo([0, 0, 255, 255]));
        assert!(!stale_review.current(&state, &keys, &protected));
        assert!(
            stale_review
                .confirm(&store, &mut state, &mut keys, &protected, true)
                .is_err()
        );
        let review = UnusedDotRemovalReview::prepare(&stale, &keys, id, &protected).unwrap();
        let mut stale = stale;
        assert!(
            review
                .confirm(&store, &mut stale, &mut keys, &protected, true)
                .is_err()
        );
        let before = state.clone();
        let review = UnusedDotRemovalReview::prepare(&state, &keys, id, &protected).unwrap();
        assert_eq!(
            review
                .confirm(&store, &mut state, &mut keys, &protected, true)
                .unwrap(),
            id
        );
        assert!(state.account_avatars.is_empty());
        assert!(store.load().unwrap().account_avatars.is_empty());
        assert!(store.save(&before).is_err());
    }
    #[test]
    fn malformed_prior_duplicate_or_oversize_cannot_be_overwritten() {
        let (mut state, id) = fixture();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(&state).unwrap();
        set(&store, &mut state, id, photo([2, 4, 6, 255]));
        let valid = serde_json::to_value(&state).unwrap();
        let record = serde_json::to_string(&valid["account_avatars"][id.to_string()]).unwrap();
        let duplicate = format!("{{\"account_avatars\":{{\"{id}\":{record},\"{id}\":{record}}}}}");
        std::fs::write(store.path(), &duplicate).unwrap();
        assert!(store.save(&state).is_err());
        assert_eq!(std::fs::read_to_string(store.path()).unwrap(), duplicate);
        let mut oversized = valid.clone();
        oversized["account_avatars"][id.to_string()]["photo"]["png_base64"] =
            serde_json::Value::String("A".repeat(MAX_ENCODED + 4));
        let raw = serde_json::to_vec(&oversized).unwrap();
        std::fs::write(store.path(), &raw).unwrap();
        assert!(store.save(&state).is_err());
        assert_eq!(std::fs::read(store.path()).unwrap(), raw);
    }
    #[test]
    fn exact_png_stream_and_crc_checks() {
        fn chunk(kind: &[u8; 4], data: &[u8], out: &mut Vec<u8>) {
            out.extend((data.len() as u32).to_be_bytes());
            let start = out.len();
            out.extend(kind);
            out.extend(data);
            out.extend(crc32fast::hash(&out[start..]).to_be_bytes());
        }
        fn compressed(raw: &[u8]) -> Vec<u8> {
            use std::io::Write;
            let mut encoder =
                flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
            encoder.write_all(raw).unwrap();
            encoder.finish().unwrap()
        }
        fn assembled(stream: &[u8]) -> Vec<u8> {
            let mut result = b"\x89PNG\r\n\x1a\n".to_vec();
            let mut header = Vec::new();
            header.extend(160u32.to_be_bytes());
            header.extend(160u32.to_be_bytes());
            header.extend([8, 6, 0, 0, 0]);
            chunk(b"IHDR", &header, &mut result);
            // Multiple contiguous IDAT chunks are a valid equivalent profile.
            let middle = stream.len() / 2;
            chunk(b"IDAT", &stream[..middle], &mut result);
            chunk(b"IDAT", &stream[middle..], &mut result);
            chunk(b"IEND", &[], &mut result);
            result
        }
        let raw = vec![0; (160 * 4 + 1) * 160];
        let good = compressed(&raw);
        let valid = assembled(&good);
        assert!(validate_png(&valid).is_ok());
        let mut tail = good.clone();
        tail.extend(b"source-content-hidden-tail");
        assert!(validate_png(&assembled(&tail)).is_err());
        let mut second = good.clone();
        second.extend(compressed(b"second"));
        assert!(validate_png(&assembled(&second)).is_err());
        let mut extra = raw.clone();
        extra.push(0);
        assert!(validate_png(&assembled(&compressed(&extra))).is_err());
        let mut invalid_filter = raw.clone();
        invalid_filter[641] = 5;
        assert!(validate_png(&assembled(&compressed(&invalid_filter))).is_err());
        let mut corrupt = valid;
        *corrupt.last_mut().unwrap() ^= 1;
        assert!(validate_png(&corrupt).is_err());
    }
    #[test]
    fn record_caps_and_known_dot_identity() {
        let mut state = Snapshot::default();
        let mut rng = 1u64;
        let noisy = image::RgbaImage::from_fn(160, 160, |_, _| {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
            image::Rgba((rng >> 32).to_le_bytes()[..4].try_into().unwrap())
        });
        let photo = AvatarPhoto::decode(&png(&noisy)).unwrap();
        let count = MAX_AVATAR_BYTES / photo.png().len();
        assert!(count < MAX_AVATAR_RECORDS);
        for i in 0..=count {
            let account = Account::new(
                &format!("Synthetic {i}"),
                Provider::Dot,
                Provider::Dot.default_url(),
                "",
            )
            .unwrap();
            let id = account.id;
            state.add_account(account).unwrap();
            state.account_avatars.insert(
                id,
                AccountAvatarRecord {
                    revision: Id::new_v4(),
                    photo: Some(photo.clone()),
                },
            );
        }
        assert!(validate_records(&state.account_avatars, &state.accounts).is_err());
        let last = state.accounts.last().unwrap().id;
        state.account_avatars.get_mut(&last).unwrap().photo = None;
        assert!(validate_records(&state.account_avatars, &state.accounts).is_ok());
        state.account_avatars.get_mut(&last).unwrap().revision = Id::nil();
        assert!(validate_records(&state.account_avatars, &state.accounts).is_err());
        state.account_avatars.get_mut(&last).unwrap().revision = Id::new_v4();
        state.accounts.retain(|a| a.id != last);
        assert!(validate_records(&state.account_avatars, &state.accounts).is_err());
    }
    #[test]
    fn archive_restore_retains_photo_and_invalidates_scope() {
        use crate::account_lifecycle::{LifecycleReview, LifecycleState};
        let (mut state, id) = fixture();
        let keys = Credentials::default();
        let protected = BTreeSet::new();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(&state).unwrap();
        let original = photo([10, 20, 30, 255]);
        set(&store, &mut state, id, original.clone());
        let old = AccountAvatarScope::capture(&state, id).unwrap();
        for target in [LifecycleState::Archived, LifecycleState::Active] {
            let review = LifecycleReview::prepare(&state, &keys, id, target, &protected).unwrap();
            let nonce = review.id();
            store
                .confirm_account_lifecycle(&mut state, &keys, review, nonce, &protected)
                .unwrap();
            assert_eq!(state.account_avatar(id).unwrap().1, &original);
            assert!(!old.matches_current(&state));
        }
    }
    #[test]
    fn batch_photos_exact_singleton_including_malformed_duplicates() {
        let mut state = Snapshot::default();
        assert!(state.account_avatar_photos().is_empty());
        let photo = photo([20, 70, 100, 255]);
        let mut ids = Vec::new();
        for i in 0..64 {
            let account = Account::new(
                &format!("Synthetic {i}"),
                Provider::Dot,
                Provider::Dot.default_url(),
                "",
            )
            .unwrap();
            let id = account.id;
            ids.push(id);
            state.add_account(account).unwrap();
            if i % 3 != 0 {
                state.account_avatars.insert(
                    id,
                    AccountAvatarRecord {
                        revision: Id::new_v4(),
                        photo: (i % 3 == 1).then(|| photo.clone()),
                    },
                );
            }
        }
        let assert_exact = |state: &Snapshot| {
            let expected: BTreeMap<_, _> = state
                .accounts
                .iter()
                .filter_map(|account| {
                    state
                        .account_avatar(account.id)
                        .map(|value| (account.id, value))
                })
                .collect();
            assert_eq!(state.account_avatar_photos(), expected);
        };
        assert_exact(&state);
        let copy = state.accounts[1].clone();
        state.accounts.push(copy);
        let mut invalid_duplicate = state.accounts[4].clone();
        invalid_duplicate.provider = Provider::Hermes;
        state.accounts.push(invalid_duplicate);
        let mut nil = state.accounts[7].clone();
        nil.id = Id::nil();
        state.accounts.push(nil);
        state.account_avatars.insert(
            Id::nil(),
            AccountAvatarRecord {
                revision: Id::new_v4(),
                photo: Some(photo.clone()),
            },
        );
        state.account_avatars.insert(
            Id::new_v4(),
            AccountAvatarRecord {
                revision: Id::new_v4(),
                photo: Some(photo),
            },
        );
        assert_exact(&state);
        assert!(!state.account_avatar_photos().contains_key(&ids[1]));
        assert!(!state.account_avatar_photos().contains_key(&ids[4]));
        assert!(!state.account_avatar_photos().contains_key(&Id::nil()));
    }
    #[test]
    fn batch_photos_include_grouped_and_archived_without_route_authority() {
        use crate::account_lifecycle::{LifecycleReview, LifecycleState};
        let (mut state, grouped) = fixture();
        let account = Account::new(
            "Synthetic archive",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let archived = account.id;
        state.add_account(account).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(&state).unwrap();
        set(&store, &mut state, grouped, photo([0, 255, 0, 255]));
        set(&store, &mut state, archived, photo([0, 0, 255, 255]));
        let before = AccountAvatarScope::capture(&state, grouped).unwrap();
        let room = state
            .create_owned_room("Synthetic group", vec![grouped], crate::RoomMode::Manual)
            .unwrap();
        store.save(&state).unwrap();
        assert!(!before.matches_current(&state));
        assert_eq!(
            AccountAvatarScope::capture(&state, grouped).unwrap().owner,
            RoomOwner::Group(room)
        );
        let keys = Credentials::default();
        let protected = BTreeSet::new();
        let review = LifecycleReview::prepare(
            &state,
            &keys,
            archived,
            LifecycleState::Archived,
            &protected,
        )
        .unwrap();
        let nonce = review.id();
        store
            .confirm_account_lifecycle(&mut state, &keys, review, nonce, &protected)
            .unwrap();
        assert!(AccountAvatarScope::capture(&state, archived).is_err());
        let photos = state.account_avatar_photos();
        assert_eq!(photos.len(), 2);
        assert_eq!(photos[&grouped], state.account_avatar(grouped).unwrap());
        assert_eq!(photos[&archived], state.account_avatar(archived).unwrap());
    }
}

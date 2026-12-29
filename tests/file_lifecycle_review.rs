//! Actual detached file review claims, using only local fixture bytes.
use conclave::{
    Account, Credentials, Delivery, Error, Provider, Snapshot, Store,
    account_lifecycle::{LifecycleReview, LifecycleState},
    attachment::PreparedImage,
    dot_upload::{
        FileSelection, MixedAttachment, MixedBatchReview, MixedPreparedFiles, PreparedFiles,
        SignedFilePrepared, SignedFileReview,
    },
};
use std::collections::BTreeSet;

struct Fixture {
    dir: tempfile::TempDir,
    store: Store,
    state: Snapshot,
    keys: Credentials,
    account: Account,
}
impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut account =
            Account::new("fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        account.remote_profile = Some("fixture-profile".into());
        account.remote_room = Some("fixture-room".into());
        let mut state = Snapshot::default();
        state.add_account(account.clone()).unwrap();
        let mut keys = Credentials::default();
        keys.set(account.id, "synthetic-credential".into()).unwrap();
        store.save(&state).unwrap();
        Self {
            dir,
            store,
            state,
            keys,
            account,
        }
    }
    fn file(&self) -> PreparedFiles {
        let path = self.dir.path().join("fixture.txt");
        std::fs::write(&path, b"local fixture").unwrap();
        PreparedFiles::open_picker_selection(
            &self.account,
            &[FileSelection {
                path: &path,
                name: "fixture.txt",
                mime_type: "text/plain",
            }],
            std::slice::from_ref(&path),
            true,
        )
        .unwrap()
    }
    fn cycle(&mut self) {
        let id = self.account.id;
        let generation = self.keys.generation(id);
        let old = self.state.account_lifecycle_revision(id).unwrap();
        let busy = BTreeSet::new();
        for target in [LifecycleState::Archived, LifecycleState::Active] {
            let review =
                LifecycleReview::prepare(&self.state, &self.keys, id, target, &busy).unwrap();
            let review_id = review.id();
            self.store
                .confirm_account_lifecycle(&mut self.state, &self.keys, review, review_id, &busy)
                .unwrap();
        }
        assert_ne!(self.state.account_lifecycle_revision(id).unwrap(), old);
        assert_eq!(self.state.account(id).unwrap(), &self.account);
        assert_eq!(self.keys.generation(id), generation);
        assert!(self.state.messages(id).is_empty());
    }
    fn mixed(&self) -> MixedPreparedFiles {
        let mut raw = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(2, 3, image::Rgb([5, 50, 100]))
            .write_to(&mut raw, image::ImageFormat::Png)
            .unwrap();
        let image = PreparedImage::decode(&raw.into_inner()).unwrap();
        MixedPreparedFiles::prepare(
            &self.state,
            &self.keys,
            self.account.id,
            "caption",
            vec![
                MixedAttachment::generic(self.file()),
                MixedAttachment::SanitizedImage {
                    name: "fixture.png".into(),
                    image,
                },
            ],
            &BTreeSet::new(),
        )
        .unwrap()
    }
    fn signed(&self) -> SignedFilePrepared {
        SignedFilePrepared::prepare(
            &self.state,
            &self.keys,
            self.file(),
            "caption",
            &BTreeSet::new(),
        )
        .unwrap()
    }
    fn bytes(&self) -> (Vec<u8>, Vec<u8>) {
        (
            std::fs::read(self.store.path()).unwrap(),
            serde_json::to_vec(&self.state).unwrap(),
        )
    }
}

#[test]
fn mixed_detached_review_does_not_revive() {
    let mut f = Fixture::new();
    let stale = f.mixed();
    f.cycle();
    let before = f.bytes();
    let busy = BTreeSet::new();
    let receipts = stale.receipts().to_vec();
    let review = MixedBatchReview {
        caption: "caption",
        receipts: &receipts,
        explicit_confirm: true,
        blocked: &busy,
    };
    match stale.claim(&f.store, &mut f.state, &f.keys, &review) {
        Ok(claim) => {
            assert_eq!(claim.message().delivery, Delivery::Sending);
            assert_ne!(f.bytes(), before);
            panic!("old detached mixed file preparation issued durable Sending claim after Restore")
        }
        Err(Error::Conflict) => (),
        Err(e) => panic!("unexpected result: {e}"),
    }
    assert_eq!(f.bytes(), before);
    let fresh = f.mixed();
    let claim = fresh
        .claim(&f.store, &mut f.state, &f.keys, &review)
        .unwrap();
    assert_eq!(claim.message().delivery, Delivery::Sending);
    drop(claim);
    assert_eq!(
        f.store.load().unwrap().messages(f.account.id)[0].delivery,
        Delivery::Unknown
    );
}
#[test]
fn signed_detached_review_does_not_revive() {
    let mut f = Fixture::new();
    let stale = f.signed();
    f.cycle();
    let before = f.bytes();
    let busy = BTreeSet::new();
    let receipts = stale.receipts().to_vec();
    let review = SignedFileReview {
        caption: "caption",
        receipts: &receipts,
        explicit_signed_transport: true,
        blocked: &busy,
    };
    match stale.claim(&f.store, &mut f.state, &f.keys, &review) {
        Ok(claim) => {
            assert_eq!(claim.message().delivery, Delivery::Sending);
            assert_ne!(f.bytes(), before);
            panic!(
                "old detached signed file preparation issued durable Sending claim after Restore"
            )
        }
        Err(Error::Conflict) => (),
        Err(e) => panic!("unexpected result: {e}"),
    }
    assert_eq!(f.bytes(), before);
    let fresh = f.signed();
    let claim = fresh
        .claim(&f.store, &mut f.state, &f.keys, &review)
        .unwrap();
    assert_eq!(claim.message().delivery, Delivery::Sending);
    drop(claim);
    assert_eq!(
        f.store.load().unwrap().messages(f.account.id)[0].delivery,
        Delivery::Unknown
    );
}

//! Account-local hold from an exact live immutable file attempt. This
//! never infers challenge from a stored diagnostic or generic failure.
use super::*;
use conclave::{
    active_route::WorkerRoutePin,
    dot_upload::{FileSendReport, ReplyFileCompletion, SignedFileCompletion},
};

pub(super) enum TypedFileChallenge<'a> {
    Reply(&'a ReplyFileCompletion),
    Signed(&'a SignedFileCompletion),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FileChallenge {
    None,
    Paused,
    PausePending,
}
impl FileChallenge {
    pub(super) fn pause_pending(self) -> bool {
        self == Self::PausePending
    }

    pub(super) fn status(self, original: String) -> String {
        match self {
            Self::None => original,
            Self::Paused => format!(
                "{original} Dot challenge reported; future schedules for this account are paused. Complete verification on the official ChatGPT site if requested. No retry."
            ),
            Self::PausePending => format!(
                "Dot challenge reported; schedule pause not saved. Automatic schedules are blocked this session. Explicitly pause all enabled schedules for this account before closing or restarting Conclave. Complete verification on the official ChatGPT site if requested. {original} No retry."
            ),
        }
    }
}

impl View {
    pub(super) fn exact_sending_file_row(&self, id: Id, expected: &Message) -> bool {
        expected.delivery == Delivery::Sending
            && expected.dot_file_upload.is_some()
            && self
                .data
                .conversations
                .get(&id)
                .is_some_and(|conversation| {
                    conversation.account == id
                        && conversation
                            .messages
                            .iter()
                            .filter(|row| row.id == expected.id)
                            .eq(std::iter::once(expected))
                })
    }

    /// Ordinary and mixed attempts have an atomic challenge-only completion:
    /// the Unknown journal, its real diagnostic and future schedule pause
    /// commit against the same exact prior. Never use legacy completion for
    /// a verified challenge after this path has installed its session hold.
    pub(super) fn finish_file_report_challenge(
        &mut self,
        route: &WorkerRoutePin,
        expected: &Message,
        report: &FileSendReport,
    ) -> FileChallenge {
        let id = route.account().id;
        let lease = self.busy.get(&id).cloned();
        if !report.reported_dot_challenge_for(expected)
            || !self.exact_sending_file_row(id, expected)
            || route
                .require_current_callback(&self.data, &self.credentials, lease.as_ref())
                .is_err()
        {
            return FileChallenge::None;
        }
        let Some(scope) = dot_challenge_hold::HoldScope::capture(&self.data, &self.credentials, id)
        else {
            return FileChallenge::None;
        };
        if !self.record_current_schedule_challenge(scope) {
            return FileChallenge::None;
        }
        match self.store.finish_dot_file_challenge(
            &mut self.data,
            &self.credentials,
            route,
            lease.as_ref(),
            expected,
            report,
        ) {
            Ok(_) => {
                self.dot_challenge_holds.schedule_pause_committed(id);
                let _ = route.retire_callback(&self.data, &self.credentials, &mut self.busy);
                FileChallenge::Paused
            }
            Err(_) => FileChallenge::PausePending,
        }
    }

    /// Complete a verified typed file challenge in one exact durable write.
    /// The caller has already checked the original typed marker and route
    /// scope; this helper proves the still-current opaque completion and
    /// registered worker again. No legacy second write on this branch.
    pub(super) fn finish_typed_file_challenge(
        &mut self,
        route: &WorkerRoutePin,
        message: Id,
        completion: TypedFileChallenge<'_>,
    ) -> FileChallenge {
        let id = route.account().id;
        let proved = match &completion {
            TypedFileChallenge::Reply(value) if value.message().id == message => {
                value.current_dot_challenge_account(&self.data, &self.credentials)
            }
            TypedFileChallenge::Signed(value) if value.message().id == message => {
                value.current_dot_challenge_account(&self.data, &self.credentials)
            }
            _ => None,
        };
        let lease = self.busy.get(&id).cloned();
        if proved != Some(id)
            || !self.dot_challenge_holds.observe_worker(
                &self.data,
                &self.credentials,
                route,
                lease.as_ref(),
                &Error::DotChallenge,
            )
        {
            return FileChallenge::None;
        }
        self.stop_challenged_observations(id, lease.as_ref());
        self.schedule_row_action_generation = Id::new_v4();
        self.invalidate_paused_schedule_run_review();
        let result = match completion {
            TypedFileChallenge::Reply(value) => self.store.finish_dot_reply_file_challenge(
                &mut self.data,
                &self.credentials,
                route,
                lease.as_ref(),
                value,
            ),
            TypedFileChallenge::Signed(value) => self.store.finish_dot_signed_file_challenge(
                &mut self.data,
                &self.credentials,
                route,
                lease.as_ref(),
                value,
            ),
        };
        match result {
            Ok(_) => {
                self.dot_challenge_holds.schedule_pause_committed(id);
                let _ = route.retire_callback(&self.data, &self.credentials, &mut self.busy);
                FileChallenge::Paused
            }
            Err(_) => FileChallenge::PausePending,
        }
    }
}

impl View {
    pub(super) fn finish_raw_file_claim(
        &mut self,
        pin: &WorkerRoutePin,
        expected: &Message,
        report: FileSendReport,
        cx: &mut Context<Self>,
    ) {
        let id = pin.account().id;
        if !pin.owns_lease(self.busy.get(&id)) || !self.exact_sending_file_row(id, expected) {
            return;
        }
        let current = pin
            .require_current_callback(&self.data, &self.credentials, self.busy.get(&id))
            .is_ok();
        let challenge = self.finish_file_report_challenge(pin, expected, &report);
        if challenge != FileChallenge::None {
            let status = if challenge.pause_pending() {
                "File claim was not finalized. Do not resend.".into()
            } else {
                report.diagnostic().map_or_else(
                    || "File delivery Unknown. Do not resend.".into(),
                    |d| d.label(),
                )
            };
            self.status = challenge.status(status);
            cx.notify();
            return;
        }
        let _ = pin.retire_callback(&self.data, &self.credentials, &mut self.busy);
        let report = if current {
            report
        } else {
            report.invalidate_route()
        };
        let outcome = self
            .store
            .finish_dot_file_report(&mut self.data, id, expected, report);
        let status=match outcome {
            Ok(SendOutcome::Accepted { remote_id: Some(_) }) => "Dot accepted the reviewed file message. Refresh history for replies.".into(),
            Ok(_) => "File delivery unconfirmed. Do not retry automatically.".into(),
            Err(e) if self.data.messages(id).iter().any(|m|m.id==expected.id&&m.delivery==Delivery::Unknown) =>
                self.data.messages(id).iter().find(|m|m.id==expected.id)
                    .and_then(|m|m.dot_file_upload.as_ref()).and_then(|j|j.last_failure.as_ref())
                    .map_or_else(||format!("File delivery unconfirmed: {e}. No retry; uploaded or registered orphans may remain."),|d|d.label()),
            Err(e) => format!("Final file receipt could not be saved: {e}. Do not resend."),
        };
        self.status = status;
        cx.notify();
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use conclave::{
        DotFileJournal,
        active_route::RouteUse,
        attachment::PreparedImage,
        dot_reply_send::ReplyDraft,
        dot_upload::{
            FileFailureCause, FileSelection, FileSendPhase, MixedAttachment, MixedBatchReview,
            MixedPreparedFiles, PreparedFiles, ReplyFileCompletion, ReplyFilePrepared,
            ReplyFileReview, SignedFileCompletion, SignedFilePrepared, SignedFileReview,
        },
        schedule::Schedule,
    };
    use gpui::test::TestWindowExt;
    use gpui_kit::HeadlessAppContext;
    use std::{cell::RefCell, rc::Rc};

    const TOKEN: &str = "synthetic-file-challenge-token";
    const CAPTION: &str = "exact approved synthetic caption";
    #[derive(Clone, Copy)]
    enum Kind {
        Raw,
        Mixed,
        Reply,
        Signed,
    }
    enum Completion {
        Raw(FileSendReport),
        Mixed(FileSendReport),
        Reply(Box<ReplyFileCompletion>),
        Signed(Box<SignedFileCompletion>),
    }
    fn prepared(account: &Account, dir: &tempfile::TempDir) -> PreparedFiles {
        let path = dir.path().join("local.txt");
        std::fs::write(&path, b"fixture file contents").unwrap();
        PreparedFiles::open(
            &conclave::workspace::Scope::new(&[dir.path().to_owned()]).unwrap(),
            account,
            &[FileSelection {
                path: &path,
                name: "reviewed.txt",
                mime_type: "text/plain",
            }],
            true,
        )
        .unwrap()
    }
    fn admit(
        v: &mut View,
        kind: Kind,
        dir: &tempfile::TempDir,
        route: &WorkerRoutePin,
        target: Id,
    ) -> (Message, Completion) {
        let account = route.account();
        let files = prepared(account, dir);
        let blocked = BTreeSet::new();
        match kind {
            Kind::Raw => {
                let receipts = files.receipts().to_vec();
                let row = Message::new_dot_file(
                    account,
                    CAPTION.into(),
                    DotFileJournal::new(account, CAPTION, &receipts).unwrap(),
                )
                .unwrap();
                let approved = files.approve(account, &row, &receipts, true).unwrap();
                v.store
                    .claim_dot_file_message(&mut v.data, account.id, row.clone())
                    .unwrap();
                let report = approved
                    .challenge_before_transport_fixture(account, &row, TOKEN)
                    .unwrap();
                (row, Completion::Raw(report))
            }
            Kind::Mixed => {
                let mut bytes = std::io::Cursor::new(Vec::new());
                image::RgbImage::from_pixel(3, 2, image::Rgb([13, 77, 123]))
                    .write_to(&mut bytes, image::ImageFormat::Jpeg)
                    .unwrap();
                let prepared = MixedPreparedFiles::prepare(
                    &v.data,
                    &v.credentials,
                    account.id,
                    CAPTION,
                    vec![
                        MixedAttachment::SanitizedImage {
                            name: "reviewed.png".into(),
                            image: PreparedImage::decode(bytes.get_ref()).unwrap(),
                        },
                        MixedAttachment::generic(files),
                    ],
                    &blocked,
                )
                .unwrap();
                let receipts = prepared.receipts().to_vec();
                let claim = prepared
                    .claim(
                        &v.store,
                        &mut v.data,
                        &v.credentials,
                        &MixedBatchReview {
                            caption: CAPTION,
                            receipts: &receipts,
                            explicit_confirm: true,
                            blocked: &blocked,
                        },
                    )
                    .unwrap();
                let row = claim.message().clone();
                let worker = claim.authorize(&v.data, &v.credentials, &blocked).unwrap();
                (
                    row,
                    Completion::Mixed(worker.challenge_before_transport_fixture().unwrap()),
                )
            }
            Kind::Reply => {
                let draft =
                    ReplyDraft::prepare(&v.data, &v.credentials, account.id, target).unwrap();
                let prepared = ReplyFilePrepared::prepare(
                    &v.data,
                    &v.credentials,
                    draft,
                    files,
                    CAPTION,
                    &blocked,
                )
                .unwrap();
                let receipts = prepared.receipts().to_vec();
                let claim = prepared
                    .claim(
                        &v.store,
                        &mut v.data,
                        &v.credentials,
                        &ReplyFileReview {
                            target,
                            caption: CAPTION,
                            receipts: &receipts,
                            explicit_confirm: true,
                            blocked: &blocked,
                        },
                    )
                    .unwrap();
                let row = claim.message().clone();
                let worker = claim
                    .authorize(&v.data, &v.credentials, &blocked)
                    .ok()
                    .unwrap();
                (
                    row,
                    Completion::Reply(Box::new(
                        worker.challenge_before_transport_fixture().unwrap(),
                    )),
                )
            }
            Kind::Signed => {
                let prepared =
                    SignedFilePrepared::prepare(&v.data, &v.credentials, files, CAPTION, &blocked)
                        .unwrap();
                let receipts = prepared.receipts().to_vec();
                let claim = prepared
                    .claim(
                        &v.store,
                        &mut v.data,
                        &v.credentials,
                        &SignedFileReview {
                            caption: CAPTION,
                            receipts: &receipts,
                            explicit_signed_transport: true,
                            blocked: &blocked,
                        },
                    )
                    .unwrap();
                let row = claim.message().clone();
                let worker = claim
                    .authorize(&v.data, &v.credentials, &blocked)
                    .ok()
                    .unwrap();
                (
                    row,
                    Completion::Signed(Box::new(
                        worker.challenge_before_transport_fixture().unwrap(),
                    )),
                )
            }
        }
    }

    #[::core::prelude::v1::test]
    fn native_file_challenge_callbacks_exact_current_and_failed_prior_no_transport() {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                for kind in [Kind::Raw, Kind::Mixed, Kind::Reply, Kind::Signed] {
                    for mode in 0..3 {
                        exercise(kind, mode);
                    }
                }
            })
            .unwrap()
            .join()
            .unwrap();
    }
    fn exercise(kind: Kind, mode: u8) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut account = Account::new(
            "fixture-file-challenge",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some("fixture-file-challenge-profile".into());
        account.remote_room = Some("fixture-file-challenge-room".into());
        account.dot_account_id = Some("fixture-file-challenge-workspace".into());
        let aid = account.id;
        data.add_account(account.clone()).unwrap();
        let mut other = Account::new(
            "Independent fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        other.remote_profile = Some("independent-profile".into());
        other.remote_room = Some("independent-room".into());
        let bid = other.id;
        data.add_account(other.clone()).unwrap();
        let mut source = Message::new(
            Role::Assistant,
            "fixture source".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        source.remote_id = Some("fixture-file-challenge-source".into());
        let target = data.append(aid, source.clone()).unwrap();
        let now = conclave::now_ms();
        let sid = data
            .add_schedule(
                Schedule::new(
                    account,
                    "future",
                    "local scheduled text",
                    now,
                    120,
                    Some(120),
                )
                .unwrap(),
            )
            .unwrap();
        let other_sid = data
            .add_schedule(
                Schedule::new(other, "other", "other scheduled text", now, 120, Some(120)).unwrap(),
            )
            .unwrap();
        let other_before = data
            .schedules
            .iter()
            .find(|s| s.id == other_sid)
            .unwrap()
            .clone();
        store.save(&data).unwrap();
        let capture = Rc::new(RefCell::new(None::<Entity<View>>));
        let slot = capture.clone();
        let mut app = HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        app.update(gpui_kit::init);
        let opening = app.update(move |cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: if matches!(kind, Kind::Raw | Kind::Reply) {
                            size(px(1440.), px(900.))
                        } else {
                            size(px(1024.), px(768.))
                        },
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |w, cx| {
                    let view = cx.new(move |cx| View::new(store, data, w, cx));
                    *slot.borrow_mut() = Some(view.clone());
                    view
                },
            )
        });
        app.run_until_parked();
        let handle = app.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = capture.borrow_mut().take().unwrap();
        app.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                // No real transport entry is used. Genuine core claims and
                // the feature-only fixed exact synthetic completion are
                // consumed by the same actual GUI callback as production.
                v.navigate_inner_with_mode(
                    Selection::Account(aid),
                    false,
                    NavigationMode::LocalHistory,
                    w,
                    cx,
                );
                v.reply_test_forbid_dispatch = true;
                v.stop_dot_watch();
                v.set_group_watch(None);
                v.credentials.set(aid, TOKEN.into()).unwrap();
                v.composer
                    .update(cx, |s, cx| s.set_value("independent draft", w, cx));
                let route = WorkerRoutePin::capture(&v.data, &v.credentials, aid, RouteUse::Direct)
                    .unwrap();
                let original = route.cancellation();
                let (expected, completion) = admit(v, kind, &dir, &route, target);
                let durable: Snapshot =
                    serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                assert_eq!(durable.messages(aid), &[source.clone(), expected.clone()]);
                if mode == 1 {
                    let mut newer = v.data.clone();
                    newer
                        .accounts
                        .iter_mut()
                        .find(|a| a.id == bid)
                        .unwrap()
                        .name = "newer fixture".into();
                    v.store.save(&newer).unwrap();
                }
                let before = std::fs::read(&path).unwrap();
                let replacement = Arc::new(AtomicBool::new(false));
                let replace = (mode == 2).then(|| replacement.clone());
                match completion {
                    Completion::Raw(report) => {
                        v.busy.insert(aid, original.clone());
                        if let Some(replacement) = replace {
                            v.busy.insert(aid, replacement);
                        }
                        v.finish_raw_file_claim(&route, &expected, report, cx);
                    }
                    Completion::Mixed(report) => {
                        v.finish_mixed_challenge_fixture(route, &expected, report, replace, cx)
                    }
                    Completion::Reply(completion) => v.finish_reply_files_challenge_fixture(
                        route,
                        &expected,
                        *completion,
                        replace,
                        cx,
                    ),
                    Completion::Signed(completion) => v.finish_signed_files_challenge_fixture(
                        route,
                        &expected,
                        *completion,
                        replace,
                        cx,
                    ),
                }
                let row = v.data.messages(aid).last().unwrap();
                assert_eq!(row.id, expected.id);
                assert_eq!(row.text, CAPTION);
                assert!(row.remote_id.is_none());
                assert_eq!(v.data.messages(aid)[0], source);
                assert_eq!(v.data.messages(aid).len(), 2);
                assert_eq!(
                    v.data.schedules.iter().find(|s| s.id == other_sid).unwrap(),
                    &other_before
                );
                assert!(!v.dot_challenge_holds.blocks_automatic(bid));
                assert_eq!(v.composer.read(cx).value().as_ref(), "independent draft");
                if mode == 0 {
                    assert_eq!(row.delivery, Delivery::Unknown);
                    let diagnostic = row
                        .dot_file_upload
                        .as_ref()
                        .unwrap()
                        .last_failure
                        .as_ref()
                        .unwrap();
                    assert_eq!(diagnostic.phase, FileSendPhase::Preflight);
                    assert_eq!(diagnostic.confirmed_uploads, 0);
                    assert_eq!(diagnostic.cause, FileFailureCause::Challenge);
                    let mut immutable = row.clone();
                    immutable.delivery = expected.delivery;
                    immutable.dot_file_upload.as_mut().unwrap().last_failure =
                        expected.dot_file_upload.as_ref().unwrap().last_failure;
                    assert_eq!(immutable, expected);
                    assert!(v.dot_challenge_holds.blocks_automatic(aid));
                    assert!(!v.dot_challenge_holds.schedule_pause_pending(aid));
                    assert!(
                        v.data
                            .schedules
                            .iter()
                            .find(|s| s.id == sid)
                            .unwrap()
                            .next_at_ms
                            .is_none()
                    );
                    assert!(v.busy.is_empty());
                    assert!(
                        v.mixed_send_lease.is_none()
                            && v.reply_files_lease.is_none()
                            && v.signed_files_lease.is_none()
                    );
                    let durable: Snapshot =
                        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                    assert_eq!(durable.messages(aid), v.data.messages(aid));
                    assert_eq!(durable.schedules, v.data.schedules);
                    assert_eq!(
                        serde_json::to_value(&durable).unwrap(),
                        serde_json::to_value(&v.data).unwrap()
                    );
                    assert!(
                        v.status
                            .contains("future schedules for this account are paused")
                    );
                } else if mode == 1 {
                    assert_eq!(row, &expected);
                    assert!(v.dot_challenge_holds.blocks_automatic(aid));
                    assert!(v.dot_challenge_holds.schedule_pause_pending(aid));
                    assert!(
                        v.data
                            .schedules
                            .iter()
                            .find(|s| s.id == sid)
                            .unwrap()
                            .next_at_ms
                            .is_some()
                    );
                    assert!(Arc::ptr_eq(v.busy.get(&aid).unwrap(), &original));
                    assert_eq!(v.mixed_send_lease.is_some(), matches!(kind, Kind::Mixed));
                    assert_eq!(v.reply_files_lease.is_some(), matches!(kind, Kind::Reply));
                    assert_eq!(v.signed_files_lease.is_some(), matches!(kind, Kind::Signed));
                    assert_eq!(std::fs::read(&path).unwrap(), before);
                    assert!(v.status.contains("pause not saved"));
                    assert!(v.status.contains("before closing or restarting"));
                } else {
                    assert!(!v.dot_challenge_holds.blocks_schedule(aid));
                    assert!(
                        v.data
                            .schedules
                            .iter()
                            .find(|s| s.id == sid)
                            .unwrap()
                            .next_at_ms
                            .is_some()
                    );
                    assert!(Arc::ptr_eq(v.busy.get(&aid).unwrap(), &replacement));
                    assert!(!replacement.load(Ordering::Acquire));
                    if matches!(kind, Kind::Raw) {
                        assert_eq!(row, &expected);
                        assert_eq!(std::fs::read(&path).unwrap(), before);
                    } else {
                        assert_eq!(row.delivery, Delivery::Unknown);
                    }
                }
                // Designated fixture forbids a proxy; remove its synthetic
                // credential and all observation before final rendering.
                v.credentials.remove(aid);
                v.stop_dot_watch();
                v.set_group_watch(None);
                cx.notify();
            });
            w.render_frame(cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update(|cx| cx.quit());
        app.run_until_parked();
    }
}

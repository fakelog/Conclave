//! Explicit BotArk generic-only alternative, never selected by multipart
//! failures. Source protocol: BotArk dotClient.ts uploadDotRoomAttachment;
//! actual production transport is independent of the historical test oracle.
use super::*;

pub struct SignedFilePrepared {
    prepared: PreparedFiles,
    scope: SignedScope,
    caption: Zeroizing<String>,
}
#[derive(Clone)]
struct SignedScope {
    account: Account,
    generation: Id,
    lifecycle_revision: Option<Id>,
    aliases: Vec<Account>,
}
pub struct SignedFileReview<'a> {
    pub caption: &'a str,
    pub receipts: &'a [FileReceipt],
    pub explicit_signed_transport: bool,
    pub blocked: &'a BTreeSet<Id>,
}
pub struct SignedFileClaim {
    prepared: PreparedFiles,
    scope: SignedScope,
    message: Message,
}
pub struct SignedFileWorker {
    claim: SignedFileClaim,
    secret: Zeroizing<String>,
}
pub struct SignedFileCompletion {
    scope: SignedScope,
    expected: Message,
    credential_sha: Option<ring::digest::Digest>,
    report: FileSendReport,
}

impl SignedScope {
    fn capture(
        state: &Snapshot,
        credentials: &Credentials,
        account: &Account,
        blocked: &BTreeSet<Id>,
    ) -> Result<Self> {
        if mixed_route(state, account.id, blocked)? != account {
            return Err(Error::Conflict);
        }
        let generation = credentials
            .generation(account.id)
            .ok_or(Error::MissingCredential)?;
        if !credentials.contains(account.id) {
            return Err(Error::MissingCredential);
        }
        Ok(Self {
            account: account.clone(),
            generation,
            lifecycle_revision: state.account_lifecycle_revision(account.id)?,
            aliases: reply_file_aliases(state, account),
        })
    }
    fn identity_current(&self, state: &Snapshot, credentials: &Credentials) -> bool {
        credentials.generation(self.account.id) == Some(self.generation)
            && state
                .account_lifecycle_revision(self.account.id)
                .is_ok_and(|revision| revision == self.lifecycle_revision)
            && state
                .active_account_for(&self.account, crate::active_route::RouteUse::Direct)
                .is_ok()
            && reply_file_aliases(state, &self.account) == self.aliases
    }
    fn idle(&self, state: &Snapshot, credentials: &Credentials, blocked: &BTreeSet<Id>) -> bool {
        self.identity_current(state, credentials)
            && mixed_route(state, self.account.id, blocked).is_ok_and(|a| a == &self.account)
    }
    fn claimed(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        message: &Message,
        blocked: &BTreeSet<Id>,
    ) -> bool {
        let id = self.account.id;
        self.identity_current(state, credentials)
            && state.messages(id).last() == Some(message)
            && !blocked.contains(&id)
            && !crate::room_dispatch_fence::active_wire_claim(state, id)
            && !state.messages(id).iter().any(|row| {
                row.id != message.id
                    && matches!(row.delivery, Delivery::Pending | Delivery::Sending)
            })
            && !state
                .saved_sessions
                .values()
                .filter(|c| c.account == id)
                .any(|c| {
                    c.messages
                        .iter()
                        .any(|row| matches!(row.delivery, Delivery::Pending | Delivery::Sending))
                })
            && !state
                .schedules
                .iter()
                .any(|s| s.target.id == id && s.pending())
            && !self.aliases.iter().any(|a| {
                blocked.contains(&a.id) || crate::room_dispatch_fence::pending_account(state, a.id)
            })
    }
}
impl SignedFilePrepared {
    pub fn prepare(
        state: &Snapshot,
        credentials: &Credentials,
        prepared: PreparedFiles,
        caption: &str,
        blocked: &BTreeSet<Id>,
    ) -> Result<Self> {
        if caption.len() > MAX_TEXT
            || prepared
                .receipts
                .iter()
                .any(|f| f.sanitized_image.is_some())
        {
            return Err(Error::Conflict);
        }
        let scope = SignedScope::capture(state, credentials, &prepared.account, blocked)?;
        Ok(Self {
            prepared,
            scope,
            caption: Zeroizing::new(caption.to_owned()),
        })
    }
    pub fn account(&self) -> &Account {
        &self.scope.account
    }
    pub fn caption(&self) -> &str {
        self.caption.as_str()
    }
    pub fn receipts(&self) -> &[FileReceipt] {
        &self.prepared.receipts
    }
    pub fn matches_current(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
        review: &SignedFileReview<'_>,
    ) -> bool {
        review.explicit_signed_transport
            && self.scope.idle(state, credentials, review.blocked)
            && review.caption == self.caption.as_str()
            && review.receipts == self.prepared.receipts
    }
    pub fn claim(
        self,
        store: &Store,
        state: &mut Snapshot,
        credentials: &Credentials,
        review: &SignedFileReview<'_>,
    ) -> Result<SignedFileClaim> {
        if !self.matches_current(state, credentials, review) {
            return Err(Error::Conflict);
        }
        let message = Message::new_dot_signed_file(
            &self.scope.account,
            review.caption.to_owned(),
            review.receipts,
        )?;
        store.claim_dot_signed_file_message(state, self.scope.account.id, message.clone())?;
        Ok(SignedFileClaim {
            prepared: self.prepared,
            scope: self.scope,
            message,
        })
    }
}
impl SignedFileClaim {
    pub fn message(&self) -> &Message {
        &self.message
    }
    fn fail(self, error: Error) -> SignedFileCompletion {
        let report =
            FileProgress::new(self.prepared.receipts.len(), &self.message).finish(Err(error));
        SignedFileCompletion {
            scope: self.scope,
            expected: self.message,
            credential_sha: None,
            report,
        }
    }
    pub fn authorize(
        self,
        state: &Snapshot,
        credentials: &Credentials,
        blocked: &BTreeSet<Id>,
    ) -> std::result::Result<SignedFileWorker, Box<SignedFileCompletion>> {
        if !self
            .scope
            .claimed(state, credentials, &self.message, blocked)
        {
            return Err(Box::new(self.fail(Error::Conflict)));
        }
        let Some(secret) = credentials.get(self.scope.account.id) else {
            return Err(Box::new(self.fail(Error::MissingCredential)));
        };
        Ok(SignedFileWorker {
            claim: self,
            secret,
        })
    }
}
impl SignedFileWorker {
    pub fn send(self, cancel: &AtomicBool) -> SignedFileCompletion {
        let route = validate_endpoint(
            self.claim.scope.account.provider,
            &self.claim.scope.account.base_url,
        );
        self.run(cancel, route, &StoragePolicy::Production)
    }
    fn run(
        self,
        cancel: &AtomicBool,
        root: Result<Url>,
        storage: &StoragePolicy,
    ) -> SignedFileCompletion {
        let Self { claim, secret } = self;
        let SignedFileClaim {
            prepared,
            scope,
            message,
        } = claim;
        let digest = ring::digest::digest(&ring::digest::SHA256, secret.as_bytes());
        let mut progress = FileProgress::new(prepared.receipts.len(), &message);
        let result = root.and_then(|root| {
            send_signed(
                prepared,
                &message,
                secret.as_str(),
                cancel,
                root,
                storage,
                &mut progress,
            )
        });
        SignedFileCompletion {
            scope,
            expected: message,
            credential_sha: Some(digest),
            report: progress.finish(result),
        }
    }
    /// Fixed synthetic challenge for a genuinely admitted desktop worker.
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[doc(hidden)]
    pub fn challenge_before_transport_fixture(self) -> Result<SignedFileCompletion> {
        let Self { claim, secret } = self;
        let SignedFileClaim {
            prepared,
            scope,
            message,
        } = claim;
        if prepared.account != scope.account {
            return Err(Error::Conflict);
        }
        let credential_sha = Some(ring::digest::digest(
            &ring::digest::SHA256,
            secret.as_bytes(),
        ));
        let report = desktop_file_challenge_report(
            &scope.account,
            &message,
            &prepared.receipts,
            secret.as_str(),
        )?;
        Ok(SignedFileCompletion {
            scope,
            expected: message,
            credential_sha,
            report,
        })
    }
    /// Deterministic synthetic GUI cancellation before any transport.
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[doc(hidden)]
    pub fn cancelled_before_transport_fixture(self) -> SignedFileCompletion {
        self.claim.fail(Error::Cancelled)
    }
    #[cfg(test)]
    pub(super) fn send_fixture(self, cancel: &AtomicBool, root: Url) -> SignedFileCompletion {
        let storage = StoragePolicy::Fixture(root.clone());
        self.run(cancel, Ok(root), &storage)
    }
}
impl SignedFileCompletion {
    pub fn message(&self) -> &Message {
        &self.expected
    }
    pub fn diagnostic(&self) -> Option<&FileSendDiagnostic> {
        self.report.diagnostic()
    }
    /// Current local claim evidence only; caller must also validate the
    /// original worker route and lease before retiring that worker.
    pub fn current_dot_challenge_account(
        &self,
        state: &Snapshot,
        credentials: &Credentials,
    ) -> Option<Id> {
        let id = self.scope.account.id;
        (self.report.reported_dot_challenge_for(&self.expected)
            && self
                .expected
                .dot_file_upload
                .as_ref()
                .is_some_and(|j| j.botark_signed_request == Some(self.expected.id))
            && current_file_claim_row(state, id, &self.expected)
            && self
                .scope
                .claimed(state, credentials, &self.expected, &BTreeSet::new())
            && self.credential_sha.as_ref().is_some_and(|digest| {
                credentials.get(id).is_some_and(|secret| {
                    ring::digest::digest(&ring::digest::SHA256, secret.as_bytes()).as_ref()
                        == digest.as_ref()
                })
            }))
        .then_some(id)
    }
    pub fn invalidate_route(mut self) -> Self {
        if self.report.result.is_ok() {
            self.report.result = Err(Error::Conflict);
        }
        self
    }
}
impl Store {
    pub fn finish_dot_signed_files(
        &self,
        state: &mut Snapshot,
        credentials: &Credentials,
        completion: SignedFileCompletion,
    ) -> Result<SendOutcome> {
        let SignedFileCompletion {
            scope,
            expected,
            credential_sha,
            report,
        } = completion;
        let id = scope.account.id;
        if !report.matches(&expected)
            || expected
                .dot_file_upload
                .as_ref()
                .is_none_or(|j| j.botark_signed_request != Some(expected.id))
            || !state.messages(id).iter().any(|m| m == &expected)
        {
            return Err(Error::Conflict);
        }
        let (mut result, diagnostic) = report.split();
        if result.is_ok()
            && (!scope.claimed(state, credentials, &expected, &BTreeSet::new())
                || !credential_sha.as_ref().is_some_and(|digest| {
                    credentials.get(id).is_some_and(|secret| {
                        ring::digest::digest(&ring::digest::SHA256, secret.as_bytes()).as_ref()
                            == digest.as_ref()
                    })
                }))
        {
            result = Err(Error::Conflict);
        }
        self.finish_dot_file_message_inner(state, id, &expected, result, diagnostic)
    }
}

// Optional known scope fields are mismatch checks, never workspace discovery.
// An unpinned local Default cannot be reinterpreted from an API reply.
fn scope_echo(account: &Account, value: &Value) -> Result<()> {
    for key in ["account_id", "workspace_id"] {
        if let Some(echo) = value.get(key)
            && (echo.as_str().filter(|s| crate::dot::valid_id(s))
                != account.dot_account_id.as_deref()
                || account.dot_account_id.is_none())
        {
            return Err(Error::Conflict);
        }
    }
    Ok(())
}
fn signed_post(
    client: &Client,
    account: &Account,
    key: &str,
    url: Url,
    body: Value,
) -> Result<Value> {
    let value = read_response(crate::Adapter::checked_dot(
        authenticated_post(client, account, key, url)
            .json(&body)
            .send(),
    )?)?;
    scope_echo(account, &value)?;
    Ok(value)
}
fn proof(
    account: &Account,
    key: &str,
    cancel: &AtomicBool,
    _root: &Url,
) -> Result<crate::dot_room_proof::DotRoomProof> {
    let adapter = crate::Adapter::for_account(account)?;
    #[cfg(not(test))]
    let proof = adapter.dot_verify_room(account, Some(key), cancel)?;
    #[cfg(test)]
    let proof = adapter.dot_verify_room_fixture(account, Some(key), cancel, _root.clone())?;
    if !proof.matches(account, key) {
        return Err(Error::Conflict);
    }
    Ok(proof)
}
fn valid_signed_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 256
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}
fn send_signed(
    prepared: PreparedFiles,
    message: &Message,
    key: &str,
    cancel: &AtomicBool,
    root: Url,
    storage: &StoragePolicy,
    progress: &mut FileProgress,
) -> Result<SendOutcome> {
    let account = &prepared.account;
    target(account)?;
    let journal = message.dot_file_upload.as_ref().ok_or(Error::Conflict)?;
    if journal.botark_signed_request != Some(message.id)
        || journal.reply_intent.is_some()
        || !journal.matches_outbound(account, message)?
        || journal.files != prepared.receipts
        || prepared
            .receipts
            .iter()
            .any(|f| f.sanitized_image.is_some())
    {
        return Err(Error::Conflict);
    }
    cancelled(cancel)?;
    let initial = proof(account, key, cancel, &root)?;
    let room = initial.room();
    let client = client(account)?;
    let init = path(&root, &["files"])?;
    let send = path(&root, &["messaging", "rooms", room, "messages"])?;
    let mut ids = BTreeSet::new();
    // Signed URL query credentials can rotate without changing the addressed
    // storage path. Conservatively reject a repeated origin/path in one batch
    // rather than overwrite a previous reviewed file. Keep only a temporary
    // digest, never the signed capability or destination string in the journal.
    let mut destinations = BTreeSet::new();
    let mut attachments = Vec::new();
    for (receipt, bytes) in prepared.receipts.into_iter().zip(prepared.contents) {
        progress.phase = FileSendPhase::SignedInitialize;
        cancelled(cancel)?;
        let initialized = signed_post(
            &client,
            account,
            key,
            init.clone(),
            json!({"file_name":receipt.name,"file_size":receipt.bytes,"use_case":"my_files","timezone_offset_min":0}),
        )?;
        let id = initialized
            .get("file_id")
            .and_then(Value::as_str)
            .filter(|id| valid_signed_id(id))
            .ok_or(Error::Protocol)?
            .to_owned();
        if !ids.insert(id.clone()) {
            return Err(Error::Protocol);
        }
        let raw = initialized
            .get("upload_url")
            .and_then(Value::as_str)
            .ok_or(Error::Protocol)?;
        let (url, azure) = signed_url(raw, storage)?;
        let mut destination = url.clone();
        destination.set_query(None);
        if !destinations.insert(hash(destination.as_str().as_bytes())) {
            return Err(Error::Protocol);
        }
        // The signed destination receives only literal reviewed bytes and
        // MIME; no bearer, workspace headers, Origin, Referer or redirect.
        progress.phase = FileSendPhase::SignedStoragePut;
        cancelled(cancel)?;
        let mut request = client
            .put(url)
            .header("Content-Type", receipt.mime_type.as_str())
            .body(Body::sized(Cursor::new(bytes), receipt.bytes));
        if azure {
            request = request.header("x-ms-blob-type", "BlockBlob");
        }
        let put = request.send().map_err(|_| Error::Transport)?;
        if !put.status().is_success() {
            return Err(Error::Http(put.status().as_u16()));
        }
        // Partial/range responses are not whole-body registration receipts.
        if put.status().as_u16() == 206
            || put.headers().contains_key(reqwest::header::CONTENT_RANGE)
        {
            return Err(Error::Protocol);
        }
        drop(put);
        progress.phase = FileSendPhase::SignedFinalize;
        cancelled(cancel)?;
        let finalized = signed_post(
            &client,
            account,
            key,
            path(&root, &["files", &id, "uploaded"])?,
            json!({}),
        )?;
        if finalized
            .get("file_id")
            .is_some_and(|v| v.as_str() != Some(id.as_str()))
        {
            return Err(Error::Protocol);
        }
        attachments.push(json!({"attachment_id":Id::new_v4().to_string(),"type":"file","file_id":id,"file":{"id":id,"name":receipt.name,"mime_type":receipt.mime_type,"size":receipt.bytes}}));
        progress.confirmed_uploads += 1;
    }
    progress.phase = FileSendPhase::BeforeMessage;
    cancelled(cancel)?;
    let fresh = proof(account, key, cancel, &root)?;
    if fresh.profile() != initial.profile()
        || fresh.room() != room
        || fresh.dot_member() != initial.dot_member()
        || fresh.human_member() != initial.human_member()
    {
        return Err(Error::Conflict);
    }
    cancelled(cancel)?;
    let rid = message.id.to_string();
    let request=authenticated_post(&client,account,key,send).json(&json!({"content":{"text":message.text,"attachments":attachments},"request_id":rid,"idempotency_token":rid}));
    progress.phase = FileSendPhase::MessagePost;
    let response = crate::Adapter::checked_dot(request.send())?;
    progress.phase = FileSendPhase::MessageReceipt;
    let result = read_response(response)?;
    scope_echo(account, &result)?;
    let remote = crate::dot::accepted_verified_message(&result, &fresh, message.id)?;
    Ok(SendOutcome::Accepted {
        remote_id: Some(remote),
    })
}

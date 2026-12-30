//! Separate direct-only GPUI native App-Server mode. No Calpico composer,
//! transcript merging, implicit native thread creation, or retry.
use super::*;
use conclave::{
    active_route::{RouteUse, WorkerRoutePin},
    dot_goal::{DotModelRoster, DotNativeModelSelection},
    dot_native::{
        NativeThreadObservation, NativeThreadTarget, NativeTurnDraft, NativeTurnEvent,
        NativeTurnObservation,
    },
    dot_native_journal::{InterruptProgress, NativeClaim, NativeMode, NativeRecord, NativeState},
    native_model_preference::{NativeModelPreferenceReview, NativeModelPreferenceScope},
};
use gpui_kit::component::ActiveTheme as _;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Intent {
    Start,
    Resume,
    Turn(NativeMode),
}
#[derive(Clone, PartialEq, Eq)]
struct Review {
    account: Account,
    intent: Intent,
    target: Option<NativeThreadTarget>,
    model: String,
    effort: String,
    prompt: String,
    credential_pin: Option<[u8; 32]>,
    credential_generation: Option<Id>,
}
const JOURNAL_PAGE_SIZE: usize = 12;
const JOURNAL_THREAD_LIMIT: usize = 40;
const TOOL_ROSTER_PREVIEW: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum JournalFilter {
    #[default]
    All,
    Active,
    Terminal,
    Unknown,
}
impl JournalFilter {
    const ALL: [Self; 4] = [Self::All, Self::Active, Self::Terminal, Self::Unknown];
    fn id(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Active => "active",
            Self::Terminal => "terminal",
            Self::Unknown => "unknown",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Active => "Claimed / accepted",
            Self::Terminal => "Remote terminal",
            Self::Unknown => "Unknown",
        }
    }
    fn matches(self, state: NativeState) -> bool {
        match self {
            Self::All => true,
            Self::Active => state.active(),
            Self::Terminal => !state.active() && state != NativeState::Unknown,
            Self::Unknown => state == NativeState::Unknown,
        }
    }
}
#[derive(Default, Clone, Copy)]
struct JournalCounts {
    claimed: usize,
    accepted: usize,
    terminal: usize,
    unknown: usize,
}
impl JournalCounts {
    fn add(&mut self, state: NativeState) {
        match state {
            NativeState::Claimed => self.claimed += 1,
            NativeState::Accepted => self.accepted += 1,
            NativeState::Unknown => self.unknown += 1,
            _ => self.terminal += 1,
        }
    }
    fn total(self) -> usize {
        self.claimed + self.accepted + self.terminal + self.unknown
    }
    fn label(self) -> String {
        format!(
            "{} claimed · {} accepted · {} remote terminal · {} unknown",
            self.claimed, self.accepted, self.terminal, self.unknown
        )
    }
}
fn state_label(state: NativeState) -> &'static str {
    match state {
        NativeState::Claimed => "Local claim · remote acceptance not confirmed",
        NativeState::Accepted => "Accepted remotely · final reply not confirmed",
        NativeState::Completed => "Completed remotely · final items observed",
        NativeState::Interrupted => "Remote interruption confirmed",
        NativeState::RemoteCompletedWithoutResult => "Remote completed · final result unavailable",
        NativeState::RemoteFailed => "Remote failure confirmed",
        NativeState::Unknown => "Unknown outcome · never automatically resend",
    }
}
/// Local request intent is session-only; remote interrupt evidence is the
/// exact journal transition. Never conflate an acknowledgement with stopping.
fn stop_status_label(
    state: NativeState,
    progress: InterruptProgress,
    local_requested: bool,
    signal: bool,
) -> Option<&'static str> {
    match state {
        NativeState::Interrupted => {
            Some("Remote interruption confirmed by exact terminal evidence.")
        }
        NativeState::RemoteCompletedWithoutResult => {
            Some("Remote completed during stop; final result unavailable, not an interruption.")
        }
        NativeState::RemoteFailed => {
            Some("Remote failure confirmed during stop; not an interruption.")
        }
        NativeState::Unknown => Some(match progress {
            InterruptProgress::Acknowledged => {
                "Remote interrupt acknowledged; terminal outcome Unknown, stop not confirmed."
            }
            InterruptProgress::RequestSent => {
                "Remote interrupt request observed; acknowledgement and terminal outcome Unknown."
            }
            _ => "Outcome Unknown; no remote interruption evidence. Do not infer non-delivery.",
        }),
        NativeState::Completed => None,
        NativeState::Claimed | NativeState::Accepted => match progress {
            InterruptProgress::RequestSent => Some(
                "Remote interrupt request observed; acknowledgement and terminal result not confirmed.",
            ),
            InterruptProgress::Acknowledged => {
                Some("Remote interrupt acknowledged; terminal result not confirmed.")
            }
            InterruptProgress::None if local_requested => {
                Some("Local stop requested; no remote interrupt request observed yet.")
            }
            InterruptProgress::None if signal => Some(
                "Worker cancellation signaled locally; no explicit stop request or remote interruption observed.",
            ),
            _ => None,
        },
    }
}
struct NativeTurnLease {
    account: Account,
    record: Id,
    target: NativeThreadTarget,
    flag: Arc<AtomicBool>,
    local_requested: bool,
    credential_generation: Option<Id>,
}
impl NativeTurnLease {
    fn matches_record(&self, row: &NativeRecord) -> bool {
        row.id() == self.record
            && row.account() == self.account.id
            && row.account() == self.target.account()
            && row.thread() == self.target.thread()
    }
}
/// One ephemeral local watch; no serialized preference or provider request.
#[derive(Clone)]
struct NativeWatchPin {
    account: Account,
    target: NativeThreadTarget,
    record: Id,
    flag: Arc<AtomicBool>,
    credential_generation: Id,
    view_generation: Id,
    settings_generation: Id,
}
impl NativeWatchPin {
    fn matches(&self, lease: &NativeTurnLease) -> bool {
        self.account == lease.account
            && self.target == lease.target
            && self.record == lease.record
            && Arc::ptr_eq(&self.flag, &lease.flag)
            && Some(self.credential_generation) == lease.credential_generation
    }
}
#[derive(Clone)]
struct NativeWatchAction {
    pin: NativeWatchPin,
    nonce: Id,
    expected_state: NativeState,
    expected_armed: bool,
}
fn native_completion_notice(state: NativeState) -> Option<gpui::SystemNotification> {
    let body = match state {
        NativeState::Completed => "A Native turn completed. Open Conclave to view the result.",
        NativeState::Interrupted => "A Native turn's remote interruption was confirmed.",
        NativeState::RemoteCompletedWithoutResult => {
            "A Native turn completed remotely; the final result is unavailable."
        }
        NativeState::RemoteFailed => {
            "A Native turn failed remotely. Open Conclave to review the journal."
        }
        NativeState::Claimed | NativeState::Accepted | NativeState::Unknown => return None,
    };
    Some(gpui::SystemNotification {
        tag: "conclave-native-turn".into(),
        title: "Conclave".into(),
        body: body.into(),
        actions: vec![],
    })
}
fn request_native_completion_notice(state: NativeState, cx: &App) {
    if cx.active_window().is_none()
        && let Some(notice) = native_completion_notice(state)
    {
        cx.show_system_notification(notice);
    }
}
fn state_color(state: NativeState, theme: &Theme) -> Hsla {
    match state {
        NativeState::Claimed | NativeState::Accepted => theme.warning,
        NativeState::Completed => theme.success,
        NativeState::Interrupted | NativeState::RemoteCompletedWithoutResult => {
            theme.muted_foreground
        }
        NativeState::RemoteFailed | NativeState::Unknown => theme.danger,
    }
}
fn journal_time(ms: u64) -> String {
    time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000)
        .map(|t| {
            format!(
                "{:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC",
                t.year(),
                t.month() as u8,
                t.day(),
                t.hour(),
                t.minute(),
                t.second()
            )
        })
        .unwrap_or_else(|_| format!("Unix ms {ms}"))
}
struct JournalThread<'a> {
    thread: &'a str,
    counts: JournalCounts,
    latest: u64,
}
fn journal_threads(state: &Snapshot, id: Id) -> Vec<JournalThread<'_>> {
    let mut threads: BTreeMap<&str, (JournalCounts, u64)> = BTreeMap::new();
    for row in state
        .native_journal
        .records()
        .iter()
        .filter(|r| r.account() == id)
    {
        let (counts, latest) = threads.entry(row.thread()).or_default();
        counts.add(row.state());
        *latest = (*latest).max(row.updated_at_ms());
    }
    let mut rows: Vec<_> = threads
        .into_iter()
        .map(|(thread, (counts, latest))| JournalThread {
            thread,
            counts,
            latest,
        })
        .collect();
    rows.sort_by(|a, b| b.latest.cmp(&a.latest).then_with(|| a.thread.cmp(b.thread)));
    rows
}
struct JournalPage<'a> {
    counts: JournalCounts,
    matching: usize,
    page: usize,
    rows: Vec<&'a NativeRecord>,
}
fn journal_page<'a>(
    state: &'a Snapshot,
    id: Id,
    thread: &str,
    filter: JournalFilter,
    requested: usize,
) -> JournalPage<'a> {
    let mut counts = JournalCounts::default();
    let mut matching = vec![];
    for row in state
        .native_journal
        .records()
        .iter()
        .rev()
        .filter(|r| r.account() == id && r.thread() == thread)
    {
        counts.add(row.state());
        if filter.matches(row.state()) {
            matching.push(row);
        }
    }
    let page = requested.min(matching.len().saturating_sub(1) / JOURNAL_PAGE_SIZE);
    JournalPage {
        counts,
        matching: matching.len(),
        page,
        rows: matching
            .into_iter()
            .skip(page * JOURNAL_PAGE_SIZE)
            .take(JOURNAL_PAGE_SIZE)
            .collect(),
    }
}
/// One exact painted local journal row shared by local-only detail actions.
/// Digest private content without retaining a second prompt or assistant text.
#[derive(Clone, PartialEq, Eq)]
struct NativeJournalRowPin {
    account: Account,
    target: NativeThreadTarget,
    record: Id,
    revision: [u8; 32],
    view_generation: Id,
    navigation_generation: Id,
    settings_generation: Id,
    credential_generation: Option<Id>,
    filter: JournalFilter,
    page: usize,
}
struct ToolRosterAction {
    pin: NativeJournalRowPin,
    nonce: Id,
    expected_expanded: bool,
}
#[derive(Clone)]
struct NativeItemReadPin {
    row: NativeJournalRowPin,
    view_nonce: Id,
    item_page: usize,
    item_id: String,
}
struct NativeItemReaderSession {
    handle: gpui_kit::component::dialog::DialogId,
    nonce: Id,
    focus: FocusHandle,
    pin: NativeItemReadPin,
}
#[derive(Clone)]
struct NativeItemPage {
    row: NativeJournalRowPin,
    page: usize,
}
#[derive(Clone)]
struct NativeItemPageAction {
    row: NativeJournalRowPin,
    nonce: Id,
    expected_page: usize,
}
const NATIVE_ITEM_PAGE_SIZE: usize = 16;
const NATIVE_ITEM_PREVIEW_CHARS: usize = 4096;
fn native_journal_row_revision(row: &NativeRecord) -> Option<[u8; 32]> {
    struct DigestWriter(ring::digest::Context);
    impl std::io::Write for DigestWriter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.update(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut writer = DigestWriter(ring::digest::Context::new(&ring::digest::SHA256));
    serde_json::to_writer(&mut writer, row).ok()?;
    writer.0.finish().as_ref().try_into().ok()
}
#[derive(Clone)]
struct RemovalReview {
    account: Account,
    target: NativeThreadTarget,
    record: NativeRecord,
    generation: Id,
}
fn prepare_removal(
    state: &Snapshot,
    account: &Account,
    target: &NativeThreadTarget,
    record: Id,
    generation: Id,
) -> conclave::Result<RemovalReview> {
    if supported_account(state, account.id)? != *account
        || NativeThreadTarget::new(account, target.thread())? != *target
    {
        return Err(Error::Conflict);
    }
    let row = state.native_journal.get(record)?;
    if row.account() != account.id || row.thread() != target.thread() || row.state().active() {
        return Err(Error::Conflict);
    }
    Ok(RemovalReview {
        account: account.clone(),
        target: target.clone(),
        record: row.clone(),
        generation,
    })
}
fn removal_candidate(
    state: &Snapshot,
    review: &RemovalReview,
    account: &Account,
    target: &NativeThreadTarget,
    generation: Id,
) -> conclave::Result<Snapshot> {
    if &review.account != account || &review.target != target || review.generation != generation {
        return Err(Error::Conflict);
    }
    let current = prepare_removal(state, account, target, review.record.id(), generation)?;
    if current.record != review.record {
        return Err(Error::Conflict);
    }
    let mut next = state.clone();
    next.remove_native_journal_record(account.id, review.record.id())?;
    next.validate()?;
    Ok(next)
}
#[derive(Clone, PartialEq, Eq)]
struct ModelRosterObservation {
    account: Account,
    credential_generation: Option<Id>,
    revision: Id,
}
#[derive(Clone, PartialEq, Eq)]
struct SelectedModelObservation {
    row: String,
    pair: DotNativeModelSelection,
    revision: Id,
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct NativeCatalogChoice {
    account: Account,
    row: String,
    pair: DotNativeModelSelection,
    observation_revision: Option<Id>,
    route_generation: Id,
    settings_generation: Id,
    credential_generation: Option<Id>,
}
#[derive(Clone, PartialEq, Eq)]
struct NativePreferenceUiPin {
    scope: NativeModelPreferenceScope,
    route_generation: Id,
    settings_generation: Id,
    view_generation: Id,
    credential_generation: Option<Id>,
    roster_revision: Option<Id>,
    chosen: Option<SelectedModelObservation>,
    model: String,
    effort: String,
}
#[derive(Clone, Copy)]
enum PreferenceAction {
    Remember,
    Use,
    Forget,
}

/// Local export scope, not a transport authorization. The credential
/// generation is optional: private local journal export needs no token.
#[derive(Clone, PartialEq, Eq)]
struct NativeExportScope {
    account: Account,
    target: NativeThreadTarget,
    view_generation: Id,
    navigation_generation: Id,
    settings_generation: Id,
    credential_generation: Option<Id>,
    lifecycle_revision: Option<Id>,
    export_generation: Id,
    open: bool,
    path: String,
}
struct NativeExportReview {
    scope: NativeExportScope,
    plan: conclave::dot_native_export::NativeExportPlan,
}

pub(super) struct NativeViewState {
    thread: Entity<InputState>,
    model: Entity<InputState>,
    effort: Entity<InputState>,
    prompt: Entity<TextareaState>,
    selected: Option<(Account, NativeThreadTarget)>,
    observed: Option<(Account, NativeThreadObservation)>,
    review: Option<Review>,
    journal_filter: JournalFilter,
    journal_page: usize,
    removal_review: Option<RemovalReview>,
    export_path: Entity<InputState>,
    export_open: bool,
    details_open: bool,
    export_review: Option<NativeExportReview>,
    export_chooser: Option<NativeExportScope>,
    export_generation: Id,
    export_path_value: String,
    export_thread_value: String,
    // Changes to local view identity fence read/start/resume observations;
    // durable turn journals intentionally continue across navigation.
    view_generation: Id,
    // Only exact native worker leases may project journal results.
    jobs: BTreeMap<Id, Arc<AtomicBool>>,
    turn_leases: BTreeMap<Id, NativeTurnLease>,
    completion_watch: Option<NativeWatchPin>,
    watch_nonce: Id,
    expanded_tool_roster: Option<NativeJournalRowPin>,
    tool_roster_nonce: Id,
    item_page: Option<NativeItemPage>,
    item_page_nonce: Id,
    item_reader: Option<NativeItemReaderSession>,
    model_roster_observation: Option<ModelRosterObservation>,
    selected_model_observation: Option<SelectedModelObservation>,
}
impl NativeViewState {
    pub(super) fn new(w: &mut Window, cx: &mut Context<View>) -> Self {
        let thread =
            cx.new(|cx| InputState::new(w, cx).placeholder("Exact existing native thread ID"));
        cx.observe(&thread, |this, _, cx| {
            this.native.removal_review = None;
            let value = this.native.thread.read(cx).value().to_string();
            if this.native.export_thread_value != value {
                this.native.export_thread_value = value;
                this.native.invalidate_export_actions();
            }
            if this.native.selected.as_ref().is_none_or(|(_, target)| {
                target.thread() != this.native.thread.read(cx).value().as_ref()
            }) {
                this.native.clear_completion_watch();
                this.native.clear_tool_roster();
                this.native.clear_item_page();
            }
            cx.notify();
        })
        .detach();
        let export_path =
            cx.new(|cx| InputState::new(w, cx).placeholder("New absolute private .md path"));
        cx.observe(&export_path, |this, _, cx| {
            let value = this.native.export_path.read(cx).value().to_string();
            if this.native.export_path_value != value {
                this.native.export_path_value = value;
                this.native.invalidate_export_actions();
            }
            cx.notify();
        })
        .detach();
        let model = cx.new(|cx| InputState::new(w, cx).placeholder("Explicit native model ID"));
        let effort =
            cx.new(|cx| InputState::new(w, cx).placeholder("Explicit effort (e.g. medium)"));
        cx.observe(&model, |_, _, cx| cx.notify()).detach();
        cx.observe(&effort, |_, _, cx| cx.notify()).detach();
        let prompt = cx.new(|cx| {
            // Same measured wrapping as the direct/group composer. Eight
            // 22px rows plus stock input padding stay below 200px.
            TextareaState::new(w, cx)
                .auto_grow(1, 8)
                .placeholder("Native prompt; never sent to Calpico")
        });
        Self {
            thread,
            model,
            effort,
            prompt,
            selected: None,
            observed: None,
            review: None,
            journal_filter: JournalFilter::All,
            journal_page: 0,
            removal_review: None,
            export_path,
            export_open: false,
            details_open: false,
            export_review: None,
            export_chooser: None,
            export_generation: Id::new_v4(),
            export_path_value: String::new(),
            export_thread_value: String::new(),
            view_generation: Id::new_v4(),
            jobs: BTreeMap::new(),
            turn_leases: BTreeMap::new(),
            completion_watch: None,
            watch_nonce: Id::new_v4(),
            expanded_tool_roster: None,
            tool_roster_nonce: Id::new_v4(),
            item_page: None,
            item_page_nonce: Id::new_v4(),
            item_reader: None,
            model_roster_observation: None,
            selected_model_observation: None,
        }
    }
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    pub(super) fn details_open_for_test(&self) -> bool {
        self.details_open
    }
    pub(super) fn lifecycle_work_pending(&self, cx: &App) -> bool {
        self.has_jobs()
            || !self.turn_leases.is_empty()
            || self.has_draft(cx)
            || self.review.is_some()
            || self.removal_review.is_some()
            || self.export_review.is_some()
            || self.export_chooser.is_some()
            || self.completion_watch.is_some()
            || self.item_reader.is_some()
    }
    pub(super) fn has_jobs(&self) -> bool {
        !self.jobs.is_empty()
    }
    pub(super) fn has_job_for(&self, id: Id) -> bool {
        self.jobs.contains_key(&id)
    }
    pub(super) fn has_draft(&self, cx: &App) -> bool {
        !self.prompt.read(cx).value().trim().is_empty()
    }
    pub(super) fn reset(&mut self, w: &mut Window, cx: &mut Context<View>) {
        self.thread.update(cx, |i, cx| i.set_value("", w, cx));
        self.model.update(cx, |i, cx| i.set_value("", w, cx));
        self.effort.update(cx, |i, cx| i.set_value("", w, cx));
        self.prompt.update(cx, |i, cx| i.set_value("", w, cx));
        self.export_path.update(cx, |i, cx| i.set_value("", w, cx));
        self.invalidate_all();
    }
    /// Invalidate cached remote route observations and approvals without
    /// deleting a user's unsent local native prompt or durable journal.
    fn clear_completion_watch(&mut self) {
        self.completion_watch = None;
        self.watch_nonce = Id::new_v4();
    }
    fn clear_tool_roster(&mut self) {
        self.expanded_tool_roster = None;
        self.tool_roster_nonce = Id::new_v4();
    }
    fn clear_item_page(&mut self) {
        self.item_reader = None;
        self.item_page = None;
        self.item_page_nonce = Id::new_v4();
    }
    pub(super) fn clear_model_roster_observation(&mut self) {
        self.model_roster_observation = None;
        self.selected_model_observation = None;
    }
    pub(super) fn record_model_roster_observation(&mut self, account: Account, generation: Id) {
        self.clear_model_roster_observation();
        self.model_roster_observation = Some(ModelRosterObservation {
            account,
            credential_generation: Some(generation),
            revision: Id::new_v4(),
        });
    }
    fn invalidate_export_actions(&mut self) {
        self.export_review = None;
        self.export_chooser = None;
        self.export_generation = Id::new_v4();
    }
    fn remember_export_inputs(&mut self, cx: &App) {
        self.export_path_value = self.export_path.read(cx).value().to_string();
        self.export_thread_value = self.thread.read(cx).value().to_string();
    }
    pub(super) fn invalidate_all(&mut self) {
        self.clear_model_roster_observation();
        self.clear_completion_watch();
        self.clear_tool_roster();
        self.clear_item_page();
        self.selected = None;
        self.observed = None;
        self.review = None;
        self.journal_filter = JournalFilter::All;
        self.journal_page = 0;
        self.removal_review = None;
        self.invalidate_export_actions();
        self.export_open = false;
        self.view_generation = Id::new_v4();
    }
    pub(super) fn invalidate_accounts(&mut self, changed: &BTreeSet<Id>) {
        let touches_view = self
            .selected
            .as_ref()
            .is_some_and(|(a, _)| changed.contains(&a.id))
            || self
                .observed
                .as_ref()
                .is_some_and(|(a, _)| changed.contains(&a.id))
            || self
                .review
                .as_ref()
                .is_some_and(|r| changed.contains(&r.account.id))
            || self
                .removal_review
                .as_ref()
                .is_some_and(|r| changed.contains(&r.account.id))
            || self.jobs.keys().any(|id| changed.contains(id));
        if touches_view {
            self.invalidate_all();
        }
    }
}
fn valid_option(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}
fn supported_account(state: &Snapshot, id: Id) -> conclave::Result<Account> {
    let active = state.active_account(id, RouteUse::Direct)?;
    let a = active.account();
    if a.provider != Provider::Dot || a.proxy.is_some() || a.dot_account_id.is_some() {
        return Err(Error::Unsupported);
    }
    conclave::room_dispatch_fence::require_direct_write_idle(state, id)?;
    Ok(a.clone())
}
fn reviewed_target(
    account: &Account,
    typed: &str,
    selected: Option<&(Account, NativeThreadTarget)>,
) -> conclave::Result<NativeThreadTarget> {
    let target = NativeThreadTarget::new(account, typed)?;
    if selected != Some(&(account.clone(), target.clone())) {
        return Err(Error::Conflict);
    }
    Ok(target)
}
fn preview_text(s: &str, max: usize) -> String {
    let mut chars = s.chars();
    let mut out: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        out.push_str("\n[View truncated; exact text retained in local journal]");
    }
    out
}
impl View {
    fn current_native_model_roster<'a>(
        &'a self,
        account: &Account,
    ) -> conclave::Result<Option<(&'a DotModelRoster, Id)>> {
        let Some((target, roster)) = self
            .dot_usage_models
            .as_ref()
            .filter(|(target, _)| target == account)
        else {
            return Ok(None);
        };
        let observation = self
            .native
            .model_roster_observation
            .as_ref()
            .ok_or(Error::Conflict)?;
        if &observation.account != target
            || self.credentials.generation(account.id) != observation.credential_generation
        {
            return Err(Error::Conflict);
        }
        Ok(Some((roster, observation.revision)))
    }
    pub(super) fn native_catalog_choice(
        &self,
        id: Id,
        row: &str,
        effort: &str,
    ) -> Option<NativeCatalogChoice> {
        if self.selection != Selection::Account(id)
            || self.dot_pane != DotPane::Usage
            || self.group_management
            || self.proxy_locked(id)
        {
            return None;
        }
        let account = self
            .data
            .active_account(id, conclave::active_route::RouteUse::Direct)
            .ok()?
            .account();
        let (target, roster) = self.dot_usage_models.as_ref()?;
        if target != account || account.proxy.is_some() || account.dot_account_id.is_some() {
            return None;
        }
        let pair = roster.select_native(row, effort).ok()?;
        let observation_revision = self
            .current_native_model_roster(account)
            .ok()?
            .map(|(_, revision)| revision);
        Some(NativeCatalogChoice {
            account: account.clone(),
            row: row.into(),
            pair,
            observation_revision,
            route_generation: self.profile_switch_route_generation,
            settings_generation: self.app_settings_scope_generation,
            credential_generation: self.credentials.generation(id),
        })
    }
    /// Explicitly use one advertised row/effort pair in the separate native
    /// editor. No auto selection, route fallback, entitlement or dispatch.
    pub(super) fn native_apply_catalog_selection(
        &mut self,
        choice: &NativeCatalogChoice,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::WindowExt as _;
        let id = choice.account.id;
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self
                .native_catalog_choice(id, &choice.row, &choice.pair.effort)
                .as_ref()
                != Some(choice)
        {
            return;
        }
        if !self.allow_dot_pane(id, DotPane::Native, w, cx) {
            return;
        }
        self.native
            .model
            .update(cx, |i, cx| i.set_value(&choice.pair.model, w, cx));
        self.native
            .effort
            .update(cx, |i, cx| i.set_value(&choice.pair.effort, w, cx));
        self.native.selected_model_observation =
            choice
                .observation_revision
                .map(|revision| SelectedModelObservation {
                    row: choice.row.clone(),
                    pair: choice.pair.clone(),
                    revision,
                });
        self.native.review = None;
        self.dot_pane = DotPane::Native;
        self.status="Explicit observed model and effort copied into Native editor. Not sent; entitlement unknown.".into();
        cx.notify();
    }
    fn native_preference_pin(&self, id: Id, cx: &App) -> Option<NativePreferenceUiPin> {
        if self.native_account(id).is_err()
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || self.direct_reader.is_some()
            || self.native.review.is_some()
            || self.native.removal_review.is_some()
            || self.native.export_review.is_some()
            || self.native.item_reader.is_some()
        {
            return None;
        }
        let scope = NativeModelPreferenceScope::capture(&self.data, id).ok()?;
        let roster = self.current_native_model_roster(scope.account()).ok()?;
        let model = self.native.model.read(cx).value().to_string();
        let effort = self.native.effort.read(cx).value().to_string();
        let chosen = self
            .native
            .selected_model_observation
            .as_ref()
            .filter(|choice| {
                choice.pair.model == model
                    && choice.pair.effort == effort
                    && roster.is_some_and(|(roster, revision)| {
                        revision == choice.revision
                            && roster
                                .select_native(&choice.row, &choice.pair.effort)
                                .is_ok_and(|pair| pair == choice.pair)
                    })
            })
            .cloned();
        Some(NativePreferenceUiPin {
            scope,
            route_generation: self.profile_switch_route_generation,
            settings_generation: self.app_settings_scope_generation,
            view_generation: self.native.view_generation,
            credential_generation: self.credentials.generation(id),
            roster_revision: roster.map(|(_, revision)| revision),
            chosen,
            model,
            effort,
        })
    }
    fn native_apply_preference(
        &mut self,
        pin: &NativePreferenceUiPin,
        action: PreferenceAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        use gpui_kit::component::WindowExt as _;
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self
                .native_preference_pin(pin.scope.account().id, cx)
                .as_ref()
                != Some(pin)
        {
            return false;
        }
        let result = (|| -> conclave::Result<()> {
            let roster = self
                .current_native_model_roster(pin.scope.account())?
                .map(|(roster, _)| roster.clone());
            match action {
                PreferenceAction::Remember => {
                    let choice = pin.chosen.as_ref().ok_or(Error::Conflict)?;
                    let roster = roster.as_ref().ok_or(Error::Conflict)?;
                    let review = NativeModelPreferenceReview::prepare_remember(
                        &self.data,
                        &pin.scope,
                        roster,
                        &choice.row,
                        &choice.pair.effort,
                    )?;
                    let approved = review.id();
                    self.store.save_native_model_preference(
                        &mut self.data,
                        review,
                        approved,
                        Some(roster),
                    )?;
                }
                PreferenceAction::Forget => {
                    let review =
                        NativeModelPreferenceReview::prepare_forget(&self.data, &pin.scope)?;
                    let approved = review.id();
                    self.store.save_native_model_preference(
                        &mut self.data,
                        review,
                        approved,
                        None,
                    )?;
                }
                PreferenceAction::Use => {
                    let pair = pin.scope.use_pair(&self.data, roster.as_ref())?;
                    self.native
                        .model
                        .update(cx, |i, cx| i.set_value(&pair.model, w, cx));
                    self.native
                        .effort
                        .update(cx, |i, cx| i.set_value(&pair.effort, w, cx));
                    self.native.review = None;
                    self.native.selected_model_observation = None;
                }
            }
            Ok(())
        })();
        self.status=match (&result,action){
            (Ok(()),PreferenceAction::Remember)=>"Previously observed model and effort remembered locally. No current availability or entitlement claim.".into(),
            (Ok(()),PreferenceAction::Forget)=>"Local model preference forgotten.".into(),
            (Ok(()),PreferenceAction::Use)=>"Remembered pair copied into Native editor. Review remains required; nothing sent.".into(),
            (Err(e),_)=>format!("Native model preference unavailable: {e}"),
        };
        cx.notify();
        result.is_ok()
    }
    fn native_preference_controls(&self, id: Id, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pin = self.native_preference_pin(id, cx)?;
        let pair = pin.scope.pair();
        let can_remember = pin.chosen.as_ref().is_some_and(|choice| {
            pair.is_none_or(|saved| {
                saved.row_id() != choice.row
                    || saved.model() != choice.pair.model
                    || saved.effort() != choice.pair.effort
            })
        });
        let can_forget = pair.is_some() || pin.scope.has_stale_pair();
        if !can_remember && !can_forget {
            return None;
        }
        let can_use = pair.is_some()
            && pin
                .scope
                .use_pair(
                    &self.data,
                    self.current_native_model_roster(pin.scope.account())
                        .ok()?
                        .map(|(r, _)| r),
                )
                .is_ok();
        let remember_pin = pin.clone();
        let use_pin = pin.clone();
        let forget_pin = pin.clone();
        Some(v_flex().id("native-model-preference").gap_1().min_w_0()
            .when_some(pair,|panel,pair|panel.child(div().text_xs().text_color(cx.theme().muted_foreground)
                .child(format!("Previously observed: {} / {} · availability and entitlement unknown",pair.model(),pair.effort()))))
            .when(pin.scope.has_stale_pair(),|panel|panel.child(div().text_xs().text_color(cx.theme().muted_foreground).child("Previous model preference belongs to a different route; unavailable.")))
            .child(h_flex().gap_1().flex_wrap().items_center()
                .when(can_remember,|bar|bar.child(Button::new("native-remember-model-pair").small().label("Remember model & effort")
                    .tooltip("Save only this selected observed roster pair locally")
                    .on_click(cx.listener(move|this,_,w,cx|{this.native_apply_preference(&remember_pin,PreferenceAction::Remember,w,cx);}))))
                .when(pair.is_some(),|bar|bar.child(Button::new("native-use-remembered-model-pair").small().label("Use remembered pair")
                    .tooltip(if can_use{"Replace Native editor model/effort; no turn is sent"}else{"Current roster no longer advertises this exact pair"})
                    .disabled(!can_use)
                    .on_click(cx.listener(move|this,_,w,cx|{this.native_apply_preference(&use_pin,PreferenceAction::Use,w,cx);}))))
                .when(can_forget,|bar|bar.child(Button::new("native-forget-model-pair").small().ghost().label("Forget")
                    .tooltip("Remove only the local model preference")
                    .on_click(cx.listener(move|this,_,w,cx|{this.native_apply_preference(&forget_pin,PreferenceAction::Forget,w,cx);})))))
            .test_support().into_any_element())
    }
    pub(super) fn allow_dot_pane(
        &mut self,
        id: Id,
        pane: DotPane,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if pane == DotPane::Native {
            if self.group_management
                || self.selection != Selection::Account(id)
                || self.data.require_direct_owner(id).is_err()
                || !self
                    .data
                    .account(id)
                    .is_ok_and(|a| a.provider == Provider::Dot)
            {
                self.status = "Native mode is a direct Dot route only.".into();
                cx.notify();
                return false;
            }
            if self.reply_intent_pending()
                || !self.composer.read(cx).value().trim().is_empty()
                || self.dot_image.is_some()
                || self.generic_files_pending(cx)
            {
                self.status =
                    "Finish or clear the separate Calpico draft/attachments before opening Native."
                        .into();
                cx.notify();
                return false;
            }
        }
        if self.dot_pane == DotPane::Native && pane != DotPane::Native && self.native.has_draft(cx)
        {
            self.status = "Clear or copy the native draft before leaving Native mode.".into();
            cx.notify();
            return false;
        }
        if self.dot_pane != pane {
            if self.dot_pane == DotPane::Media {
                self.cancel_history_media_save(w, cx);
                self.cancel_account_file_only(w, cx);
            }
            self.cancel_remote_preview_scope(w, cx);
            self.invalidate_profile_switch_route();
            self.native.clear_completion_watch();
            self.native.clear_tool_roster();
            self.native.clear_item_page();
            if self.dot_pane == DotPane::Library {
                self.cancel_library_url_scope(w, cx);
                self.cancel_account_file_scope(w, cx);
            }
            if self.dot_pane == DotPane::Settings {
                self.discard_dot_credential_draft(w, cx);
            }
            self.native.review = None;
            self.native.removal_review = None;
            self.native.invalidate_export_actions();
        }
        true
    }
    fn native_account(&self, id: Id) -> conclave::Result<Account> {
        if self.selection != Selection::Account(id)
            || self.dot_pane != DotPane::Native
            || self.group_management
            || self.proxy_locked(id)
            || self
                .dot_live
                .as_ref()
                .is_some_and(|(target, _)| target.id == id)
        {
            return Err(Error::Conflict);
        }
        supported_account(&self.data, id)
    }
    fn native_select(
        &mut self,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
        observed: Option<String>,
    ) {
        let result = (|| -> conclave::Result<()> {
            let a = self.native_account(id)?;
            let raw = observed.unwrap_or_else(|| self.native.thread.read(cx).value().to_string());
            let target = NativeThreadTarget::new(&a, &raw)?;
            if self.native.has_draft(cx)
                && self
                    .native
                    .selected
                    .as_ref()
                    .is_some_and(|(old, t)| old != &a || t != &target)
            {
                return Err(Error::Invalid(
                    "clear or copy the native draft before changing native thread",
                ));
            }
            self.native
                .thread
                .update(cx, |i, cx| i.set_value(raw, w, cx));
            self.native.clear_completion_watch();
            self.native.clear_tool_roster();
            self.native.clear_item_page();
            self.native.selected = Some((a, target));
            self.native.review = None;
            self.native.removal_review = None;
            self.native.invalidate_export_actions();
            self.native.export_open = false;
            self.native.journal_filter = JournalFilter::All;
            self.native.journal_page = 0;
            Ok(())
        })();
        self.status = match result {
            Ok(()) => {
                "Exact native thread selected locally; read it before reviewing a turn.".into()
            }
            Err(e) => e.to_string(),
        };
        cx.notify();
    }
    fn native_build_review(
        &self,
        id: Id,
        intent: Intent,
        cx: &Context<Self>,
    ) -> conclave::Result<Review> {
        let account = self.native_account(id)?;
        let model = self.native.model.read(cx).value().to_string();
        if !valid_option(&model, 160) {
            return Err(Error::Invalid("explicit native model"));
        }
        let target = if intent == Intent::Start {
            None
        } else {
            Some(reviewed_target(
                &account,
                &self.native.thread.read(cx).value(),
                self.native.selected.as_ref(),
            )?)
        };
        let (effort, prompt) = if matches!(intent, Intent::Turn(_)) {
            let effort = self.native.effort.read(cx).value().to_string();
            let prompt = self.native.prompt.read(cx).value().to_string();
            NativeTurnDraft::new(
                target.clone().ok_or(Error::Conflict)?,
                &model,
                &effort,
                &prompt,
            )?;
            (effort, prompt)
        } else {
            (String::new(), String::new())
        };
        // Session-only pin; never serialized, displayed or stored in journal.
        let credential_pin = self.credentials.get(id).map(|secret| {
            let digest = ring::digest::digest(&ring::digest::SHA256, secret.as_bytes());
            let mut pin = [0u8; 32];
            pin.copy_from_slice(digest.as_ref());
            pin
        });
        Ok(Review {
            account,
            intent,
            target,
            model,
            effort,
            prompt,
            credential_pin,
            credential_generation: self.credentials.generation(id),
        })
    }
    fn native_review(&mut self, id: Id, intent: Intent, cx: &mut Context<Self>) {
        self.native.removal_review = None;
        self.native.invalidate_export_actions();
        self.native.review = None;
        self.status = match self.native_build_review(id, intent, cx) {
            Ok(r) => {
                self.native.review = Some(r);
                "Review exact native route and operation, then confirm separately.".into()
            }
            Err(e) => e.to_string(),
        };
        cx.notify();
    }
    fn native_read(&mut self, id: Id, cx: &mut Context<Self>) {
        let result = (|| -> conclave::Result<_> {
            let account = self.native_account(id)?;
            let target = reviewed_target(
                &account,
                &self.native.thread.read(cx).value(),
                self.native.selected.as_ref(),
            )?;
            Ok((account, target))
        })();
        match result {
            Ok((a, target)) => self.native_thread_operation(a, Some(target), None, cx),
            Err(e) => {
                self.status = e.to_string();
                cx.notify();
            }
        }
    }
    fn native_confirm(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        let Some(review) = self.native.review.take() else {
            return;
        };
        let current = self.native_build_review(id, review.intent, cx);
        if current.as_ref().ok() != Some(&review) {
            self.status = "Native review changed; prepare and approve again.".into();
            cx.notify();
            return;
        }
        match review.intent {
            Intent::Start | Intent::Resume => {
                self.native_thread_operation(review.account, review.target, Some(review.model), cx)
            }
            Intent::Turn(mode) => self.native_dispatch(review, mode, w, cx),
        }
    }
    fn native_register_lease(&mut self, id: Id, flag: Arc<AtomicBool>) -> Arc<AtomicBool> {
        self.busy.insert(id, flag.clone());
        self.native.jobs.insert(id, flag.clone());
        flag
    }
    fn native_begin_turn_lease(
        &mut self,
        account: &Account,
        record: Id,
        target: NativeThreadTarget,
        flag: Arc<AtomicBool>,
    ) -> Arc<AtomicBool> {
        let flag = self.native_register_lease(account.id, flag);
        if self
            .native
            .completion_watch
            .as_ref()
            .is_some_and(|watch| watch.account.id == account.id)
        {
            self.native.clear_completion_watch();
        }
        self.native.turn_leases.insert(
            account.id,
            NativeTurnLease {
                account: account.clone(),
                record,
                target,
                flag: flag.clone(),
                local_requested: false,
                credential_generation: self.credentials.generation(account.id),
            },
        );
        flag
    }
    fn native_lease_matches(&self, id: Id, flag: &Arc<AtomicBool>) -> bool {
        self.busy.get(&id).is_some_and(|f| Arc::ptr_eq(f, flag))
            && self
                .native
                .jobs
                .get(&id)
                .is_some_and(|f| Arc::ptr_eq(f, flag))
    }
    /// Journal events (including a real remote interrupt receipt after Stop)
    /// may still arrive on a cancelled flag. The current route, credential
    /// generation, exact journal record/target and both existing worker
    /// leases are mandatory; local cancellation is not remote evidence.
    fn native_turn_route_current(
        &self,
        account: &Account,
        record: Id,
        target: &NativeThreadTarget,
        flag: &Arc<AtomicBool>,
    ) -> bool {
        let id = account.id;
        self.native_lease_matches(id, flag)
            && self
                .data
                .active_account_for(account, RouteUse::Direct)
                .is_ok()
            && self.native.turn_leases.get(&id).is_some_and(|lease| {
                &lease.account == account
                    && lease.record == record
                    && &lease.target == target
                    && Arc::ptr_eq(&lease.flag, flag)
                    && lease.credential_generation.is_some()
                    && lease.credential_generation == self.credentials.generation(id)
                    && self
                        .data
                        .native_journal
                        .get(record)
                        .is_ok_and(|row| lease.matches_record(row))
            })
    }
    fn native_end_lease(&mut self, id: Id, flag: &Arc<AtomicBool>) {
        if self.native_lease_matches(id, flag) {
            if self
                .native
                .completion_watch
                .as_ref()
                .is_some_and(|watch| Arc::ptr_eq(&watch.flag, flag))
            {
                self.native.clear_completion_watch();
            }
            self.busy.remove(&id);
            self.native.jobs.remove(&id);
            if self
                .native
                .turn_leases
                .get(&id)
                .is_some_and(|lease| Arc::ptr_eq(&lease.flag, flag))
            {
                self.native.turn_leases.remove(&id);
            }
        }
    }
    fn native_thread_operation(
        &mut self,
        a: Account,
        target: Option<NativeThreadTarget>,
        model: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let id = a.id;
        if self.native_account(id).as_ref().ok() != Some(&a) {
            return;
        }
        let Ok(pin) = WorkerRoutePin::capture(&self.data, &self.credentials, id, RouteUse::Direct)
        else {
            return;
        };
        let Ok(Some(secret)) = pin.credential(&self.data, &self.credentials) else {
            self.status = "Enter Dot session credential in Settings.".into();
            cx.notify();
            return;
        };
        let view_generation = self.native.view_generation;
        let credential_generation = self.credentials.generation(id);
        self.native_register_lease(id, pin.cancellation());
        self.status = "One explicit native thread operation…".into();
        cx.notify();
        let job = cx.background_executor().spawn(async move {
            let cancel = pin.cancellation();
            let result = pin.adapter().and_then(|adapter| match (target, model) {
                (Some(t), None) => adapter.dot_native_thread_read(
                    pin.account(),
                    Some(secret.as_str()),
                    &t,
                    &cancel,
                ),
                (Some(t), Some(m)) => adapter.dot_native_thread_resume(
                    pin.account(),
                    Some(secret.as_str()),
                    &t,
                    &m,
                    &cancel,
                ),
                (None, Some(m)) => adapter.dot_native_thread_start(
                    pin.account(),
                    Some(secret.as_str()),
                    &m,
                    &cancel,
                ),
                _ => Err(Error::Conflict),
            });
            (pin, result)
        });
        cx.spawn(async move |weak, cx| {
            let (pin, result) = job.await;
            let _ = weak.update(cx, |this, cx| {
                this.finish_native_thread_operation(
                    &pin,
                    view_generation,
                    credential_generation,
                    result,
                    cx,
                );
            });
        })
        .detach();
    }
    /// Account-local challenge evidence from the original manual thread
    /// operation, never from a recaptured route or historical status text.
    fn finish_native_thread_operation(
        &mut self,
        pin: &WorkerRoutePin,
        view_generation: Id,
        credential_generation: Option<Id>,
        result: conclave::Result<NativeThreadObservation>,
        cx: &mut Context<Self>,
    ) {
        let expected = pin.account();
        let id = expected.id;
        let flag = pin.cancellation();
        if !self.native_lease_matches(id, &flag) {
            return;
        }
        let current = pin.require_current_callback(&self.data, &self.credentials, Some(&flag));
        let visible = self.selection == Selection::Account(id)
            && self.dot_pane == DotPane::Native
            && self.native.view_generation == view_generation
            && self
                .data
                .active_account_for(expected, RouteUse::Direct)
                .is_ok()
            && self.credentials.generation(id) == credential_generation;
        let challenge = current.is_ok()
            && visible
            && result
                .as_ref()
                .err()
                .is_some_and(|error| self.record_dot_challenge(pin, Some(&flag), error));
        self.native_end_lease(id, &flag);
        if visible {
            self.status = if challenge {
                if self.dot_challenge_holds.schedule_pause_pending(id) {
                    "Dot challenge reported. Native thread operation unconfirmed; schedule pause not saved. Automatic scheduled work stays blocked this session. Explicitly pause all enabled schedules for this account before closing or restarting Conclave. Complete verification on the official ChatGPT site if requested. No retry.".into()
                } else {
                    "Dot challenge reported. Native thread operation unconfirmed; automatic observation and schedules paused. Complete verification on the official ChatGPT site if requested. No retry.".into()
                }
            } else {
                match current.and(result) {
                    Ok(o) => {
                        self.native.observed = Some((expected.clone(), o));
                        "Native thread observed. New thread is NOT selected automatically.".into()
                    }
                    Err(e) => {
                        format!("Native thread operation unconfirmed: {e}. No automatic retry.")
                    }
                }
            };
        }
        cx.notify();
    }
    fn native_dispatch(
        &mut self,
        review: Review,
        mode: NativeMode,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = review.account.id;
        if self.native_account(id).as_ref().ok() != Some(&review.account)
            || self.credentials.generation(id) != review.credential_generation
        {
            self.status = "Native review changed; prepare and approve again.".into();
            cx.notify();
            return;
        }
        let Ok(pin) = WorkerRoutePin::capture(&self.data, &self.credentials, id, RouteUse::Direct)
        else {
            return;
        };
        let Ok(Some(secret)) = pin.credential(&self.data, &self.credentials) else {
            self.status = "Enter Dot session credential in Settings.".into();
            cx.notify();
            return;
        };
        let result = (|| -> conclave::Result<_> {
            if self.native_account(id)? != review.account {
                return Err(Error::Conflict);
            }
            let target = review.target.as_ref().ok_or(Error::Conflict)?;
            self.store.claim_native_turn(
                &mut self.data,
                conclave::dot_native_commit::NativeClaimSpec {
                    account: &review.account,
                    thread: target.thread(),
                    mode,
                    model: &review.model,
                    effort: &review.effort,
                    prompt: &review.prompt,
                },
                conclave::now_ms(),
            )
        })();
        let claim = match result {
            Ok(c) => c,
            Err(e) => {
                self.status = format!("Native claim not saved; no send: {e}");
                cx.notify();
                return;
            }
        };
        let local_id = claim.id();
        let target = claim.draft().target().clone();
        self.native
            .prompt
            .update(cx, |i, cx| i.set_value("", w, cx));
        let expected = review.account.clone();
        let a = review.account;
        let flag = self.native_begin_turn_lease(&a, local_id, target.clone(), pin.cancellation());
        let cancel = flag.clone();
        self.status = format!("Durable native claim {local_id}; no retry.");
        cx.notify();
        // Each event is acknowledged by GPUI only after its workspace commit.
        // The adapter must not proceed to the next observation before that ack.
        let (tx, rx) = async_channel::bounded::<(NativeTurnEvent, async_channel::Sender<bool>)>(1);
        let job = cx.background_executor().spawn(async move {
            let result = pin.adapter().and_then(|adapter| {
                let mut persistence_failed = false;
                let mut emit = |event| {
                    if persistence_failed {
                        return;
                    }
                    let (ack, wait) = async_channel::bounded(1);
                    if tx.send_blocking((event, ack)).is_err() || wait.recv_blocking() != Ok(true) {
                        persistence_failed = true;
                        cancel.store(true, Ordering::Release);
                    }
                };
                match claim.mode() {
                    NativeMode::ExistingThread => adapter.dot_native_turn(
                        pin.account(),
                        Some(secret.as_str()),
                        claim.draft(),
                        &cancel,
                        &mut emit,
                    ),
                    NativeMode::ExplicitResume => adapter.dot_native_turn_resumed(
                        pin.account(),
                        Some(secret.as_str()),
                        claim.draft(),
                        &cancel,
                        &mut emit,
                    ),
                }
            });
            // Close the event channel before returning the original claim,
            // including when adapter creation itself failed.
            drop(tx);
            (pin, claim, result)
        });
        cx.spawn(async move |weak, cx| {
            let mut failed = false;
            while let Ok((event, ack)) = rx.recv().await {
                let applied = weak.update(cx, |this, cx| -> conclave::Result<()> {
                    if !this.native_turn_route_current(&expected, local_id, &target, &flag) {
                        return Err(Error::Conflict);
                    }
                    let before = this.data.native_journal.get(local_id)?.state();
                    this.store.commit_native_event(
                        &mut this.data,
                        &expected,
                        local_id,
                        &target,
                        event,
                        conclave::now_ms(),
                    )?;
                    this.native_watch_after_commit(&expected, local_id, &target, &flag, before, cx);
                    cx.notify();
                    Ok(())
                });
                let ok = matches!(applied, Ok(Ok(())));
                let _ = ack.try_send(ok);
                if !ok {
                    failed = true;
                    flag.store(true, Ordering::Release);
                    break;
                }
            }
            drop(rx);
            let (pin, claim, result) = job.await;
            let _ = weak.update(cx, |this, cx| {
                this.finish_native_turn_worker(&pin, &claim, result, failed, cx);
            });
        })
        .detach();
    }
    /// The reported HTTP upgrade challenge can only be current before any
    /// native event. Keep the original claim, route and registered leases
    /// through the single atomic Unknown/schedule-pause transaction.
    fn finish_native_turn_worker(
        &mut self,
        pin: &WorkerRoutePin,
        claim: &NativeClaim,
        result: conclave::Result<NativeTurnObservation>,
        failed: bool,
        cx: &mut Context<Self>,
    ) {
        let expected = pin.account();
        let id = expected.id;
        let local_id = claim.id();
        let target = claim.draft().target();
        let flag = pin.cancellation();
        if !self.native_lease_matches(id, &flag) {
            return;
        }
        let before = self
            .data
            .native_journal
            .get(local_id)
            .ok()
            .map(|r| r.state());
        let current = self.native_turn_route_current(expected, local_id, target, &flag);
        if matches!(&result, Err(Error::DotChallenge)) {
            if !self.native.turn_leases.get(&id).is_some_and(|lease| {
                &lease.account == expected
                    && lease.record == local_id
                    && &lease.target == target
                    && Arc::ptr_eq(&lease.flag, &flag)
            }) {
                return;
            }
            let status_current = current
                && pin
                    .require_current_callback(&self.data, &self.credentials, Some(&flag))
                    .is_ok()
                && self.selection == Selection::Account(id)
                && self.dot_pane == DotPane::Native
                && self.workbench_page == WorkbenchPage::Chat
                && !self.app_settings_open
                && !self.group_management
                && !self.adding
                && !self.room_creating
                && !self.vault_busy
                && self.workbench_tool.is_none()
                && self.command_palette.is_none()
                && self.saved_document.is_none();
            let pristine = !failed
                && current
                && self.data.current_native_challenge_account(
                    &self.credentials,
                    pin,
                    Some(&flag),
                    claim,
                    &result,
                ) == Some(id);
            if pristine
                && self.dot_challenge_holds.observe_worker(
                    &self.data,
                    &self.credentials,
                    pin,
                    Some(&flag),
                    &Error::DotChallenge,
                )
            {
                self.stop_challenged_observations(id, Some(&flag));
                self.schedule_row_action_generation = Id::new_v4();
                self.invalidate_paused_schedule_run_review();
                match self.store.commit_native_challenge_finish(
                    &mut self.data,
                    &self.credentials,
                    pin,
                    Some(&flag),
                    conclave::dot_native_commit::NativeChallengeFinish {
                        claim,
                        result: &result,
                        now: conclave::now_ms(),
                    },
                ) {
                    Ok(_) => {
                        self.dot_challenge_holds.schedule_pause_committed(id);
                        if let Some(before) = before {
                            self.native_watch_after_commit(
                                expected, local_id, target, &flag, before, cx,
                            );
                        }
                        self.native_end_lease(id, &flag);
                        if status_current {
                            self.status = "Dot challenge reported. Native turn outcome unconfirmed; automatic observation and schedules paused. Complete verification on the official ChatGPT site if requested. No retry.".into();
                        }
                    }
                    Err(_) => {
                        // The exact prior did not commit. Keep both original
                        // leases and claim; no ordinary finish or second save.
                        if status_current {
                            self.status = "Dot challenge reported. Native turn outcome unconfirmed; schedule pause not saved. Automatic scheduled work stays blocked this session. Explicitly pause all enabled schedules for this account before closing or restarting Conclave. Complete verification on the official ChatGPT site if requested. No retry.".into();
                        }
                    }
                }
                cx.notify();
                return;
            }
            // Stale or contradictory typed upgrade evidence cannot settle
            // even the old pending claim through a legacy save: its durable
            // prior may have changed. Preserve the journal for normal local
            // recovery; accepted/terminal evidence is never downgraded.
            self.native_end_lease(id, &flag);
            if status_current {
                self.status = "Native upgrade challenge did not match the original current pristine claim. Existing journal evidence kept; no retry.".into();
            }
            cx.notify();
            return;
        }
        let outcome = if failed || !current {
            self.store
                .mark_native_unknown(&mut self.data, local_id, target, conclave::now_ms())
        } else {
            match self.store.commit_native_finish(
                &mut self.data,
                expected,
                local_id,
                target,
                result,
                conclave::now_ms(),
            ) {
                Ok(state) => Ok(state),
                Err(e) => {
                    let _ = self.store.mark_native_unknown(
                        &mut self.data,
                        local_id,
                        target,
                        conclave::now_ms(),
                    );
                    Err(e)
                }
            }
        };
        if outcome.is_ok()
            && let Some(before) = before
        {
            self.native_watch_after_commit(expected, local_id, target, &flag, before, cx);
        }
        self.native_end_lease(id, &flag);
        self.status = match outcome {
            Ok(state) => format!("Native turn {local_id}: {state:?}. No automatic retry."),
            Err(e) => format!(
                "Native final journal save unconfirmed: {e}. Do not resend automatically; restart recovers active claim as Unknown."
            ),
        };
        cx.notify();
    }
    fn native_watch_scope_current(&self, pin: &NativeWatchPin, cx: &App) -> bool {
        let id = pin.account.id;
        self.selection == Selection::Account(id)
            && self.dot_pane == DotPane::Native
            && self.workbench_page == WorkbenchPage::Chat
            && !self.group_management
            && !self.app_settings_open
            && !self.adding
            && !self.room_creating
            && !self.vault_busy
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.saved_document.is_none()
            && self.native.view_generation == pin.view_generation
            && self.app_settings_scope_generation == pin.settings_generation
            && self.credentials.generation(id) == Some(pin.credential_generation)
            && self
                .data
                .active_account_for(&pin.account, conclave::active_route::RouteUse::Direct)
                .is_ok()
            && self
                .native
                .selected
                .as_ref()
                .is_some_and(|(a, t)| a == &pin.account && t == &pin.target)
            && self.native.thread.read(cx).value().as_ref() == pin.target.thread()
            && self.native_lease_matches(id, &pin.flag)
            && self.native.turn_leases.get(&id).is_some_and(|lease| {
                pin.matches(lease)
                    && self
                        .data
                        .native_journal
                        .get(pin.record)
                        .is_ok_and(|row| lease.matches_record(row))
            })
    }
    fn native_watch_action(
        &self,
        id: Id,
        row: &NativeRecord,
        cx: &App,
    ) -> Option<NativeWatchAction> {
        let lease = self.native.turn_leases.get(&id)?;
        if !row.state().active() || !lease.matches_record(row) {
            return None;
        }
        let pin = NativeWatchPin {
            account: lease.account.clone(),
            target: lease.target.clone(),
            record: lease.record,
            flag: lease.flag.clone(),
            credential_generation: lease.credential_generation?,
            view_generation: self.native.view_generation,
            settings_generation: self.app_settings_scope_generation,
        };
        if !self.native_watch_scope_current(&pin, cx) {
            return None;
        }
        let expected_armed = self
            .native
            .completion_watch
            .as_ref()
            .is_some_and(|watch| watch.matches(lease));
        Some(NativeWatchAction {
            pin,
            nonce: self.native.watch_nonce,
            expected_state: row.state(),
            expected_armed,
        })
    }
    fn native_toggle_watch(&mut self, action: &NativeWatchAction, cx: &mut Context<Self>) {
        if action.nonce != self.native.watch_nonce
            || !self.native_watch_scope_current(&action.pin, cx)
        {
            return;
        }
        let Ok(row) = self.data.native_journal.get(action.pin.record) else {
            return;
        };
        let Some(current) = self.native_watch_action(action.pin.account.id, row, cx) else {
            return;
        };
        if current.expected_state != action.expected_state
            || current.expected_armed != action.expected_armed
        {
            return;
        }
        self.native.clear_completion_watch();
        if !action.expected_armed {
            self.native.completion_watch = Some(action.pin.clone());
            self.status="Watching this exact Native turn once. Notification only for a durably observed remote terminal result while the app is unfocused.".into();
        } else {
            self.status = "Native completion notification cancelled.".into();
        }
        cx.notify();
    }
    pub(super) fn invalidate_native_completion_watch(&mut self, cx: &App) {
        if self.native.completion_watch.as_ref().is_some_and(|pin| {
            !self.native_watch_scope_current(pin, cx)
                || !self
                    .data
                    .native_journal
                    .get(pin.record)
                    .is_ok_and(|r| r.state().active())
        }) {
            self.native.clear_completion_watch();
        }
    }
    /// Called synchronously only after the current worker's durable commit.
    /// A terminal old row, ACK/active state, stale lease or foreign callback
    /// cannot satisfy this one-shot watch. Unknown consumes without a notice.
    fn native_watch_after_commit(
        &mut self,
        account: &Account,
        record: Id,
        target: &NativeThreadTarget,
        flag: &Arc<AtomicBool>,
        before: NativeState,
        cx: &App,
    ) {
        let Some(pin) = self.native.completion_watch.as_ref() else {
            return;
        };
        if pin.record != record
            || &pin.account != account
            || &pin.target != target
            || !Arc::ptr_eq(&pin.flag, flag)
        {
            return;
        }
        if !self.native_watch_scope_current(pin, cx) {
            self.native.clear_completion_watch();
            return;
        }
        let Ok(row) = self.data.native_journal.get(record) else {
            return;
        };
        let state = row.state();
        if state.active() {
            return;
        }
        self.native.clear_completion_watch();
        if before.active() {
            request_native_completion_notice(state, cx);
        }
    }
    fn native_stop_target(
        &self,
        id: Id,
        record: Id,
        cx: &Context<Self>,
    ) -> Option<&NativeTurnLease> {
        if self.selection != Selection::Account(id)
            || self.dot_pane != DotPane::Native
            || self.group_management
            || self.data.require_direct_owner(id).is_err()
        {
            return None;
        }
        let account = self.data.account(id).ok()?;
        let target = reviewed_target(
            account,
            &self.native.thread.read(cx).value(),
            self.native.selected.as_ref(),
        )
        .ok()?;
        let lease = self.native.turn_leases.get(&id)?;
        let row = self.data.native_journal.get(record).ok()?;
        if &lease.account != account
            || lease.target != target
            || !lease.matches_record(row)
            || !row.state().active()
            || !self.native_lease_matches(id, &lease.flag)
        {
            return None;
        }
        Some(lease)
    }
    fn native_stop_turn(&mut self, id: Id, record: Id, cx: &mut Context<Self>) {
        let Some(lease) = self.native_stop_target(id, record, cx) else {
            self.status = "Stop not requested: select the exact active Native turn.".into();
            cx.notify();
            return;
        };
        if lease.local_requested
            || lease.flag.load(Ordering::Acquire)
            || self
                .data
                .native_journal
                .get(record)
                .is_ok_and(|r| r.interrupt() != InterruptProgress::None)
        {
            return;
        }
        let Some(lease) = self.native.turn_leases.get_mut(&id) else {
            return;
        };
        lease.local_requested = true;
        lease.flag.store(true, Ordering::Release);
        self.status = format!(
            "Local stop requested for Native record {record}; remote interruption not confirmed."
        );
        cx.notify();
    }
    fn native_cancel_thread_operation(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.selection == Selection::Account(id)
            && self.dot_pane == DotPane::Native
            && !self.group_management
            && self.data.require_direct_owner(id).is_ok()
            && !self.native.turn_leases.contains_key(&id)
            && let Some(flag) = self.native.jobs.get(&id)
            && self.native_lease_matches(id, flag)
        {
            flag.store(true, Ordering::Release);
            self.status =
                "Local thread-operation cancellation requested; remote effect unconfirmed.".into();
            cx.notify();
        }
    }
    fn native_prepare_removal(&mut self, id: Id, record: Id, cx: &mut Context<Self>) {
        self.native.removal_review = None;
        self.native.invalidate_export_actions();
        self.native.review = None;
        let result = (|| {
            let account = self.native_account(id)?;
            let target = reviewed_target(
                &account,
                &self.native.thread.read(cx).value(),
                self.native.selected.as_ref(),
            )?;
            prepare_removal(
                &self.data,
                &account,
                &target,
                record,
                self.native.view_generation,
            )
        })();
        self.status = match result {
            Ok(review) => {
                self.native.removal_review = Some(review);
                "Review removal of exact local journal evidence. No remote action.".into()
            }
            Err(e) => e.to_string(),
        };
        cx.notify();
    }
    fn native_confirm_removal(&mut self, id: Id, cx: &mut Context<Self>) {
        let Some(review) = self.native.removal_review.take() else {
            return;
        };
        let result = (|| -> conclave::Result<()> {
            let account = self.native_account(id)?;
            let target = reviewed_target(
                &account,
                &self.native.thread.read(cx).value(),
                self.native.selected.as_ref(),
            )?;
            let next = removal_candidate(
                &self.data,
                &review,
                &account,
                &target,
                self.native.view_generation,
            )?;
            self.store.save(&next)?;
            self.data = next;
            Ok(())
        })();
        self.status=match result{Ok(())=>"Exact local native journal record removed. No remote deletion, retry, or Calpico change.".into(),Err(e)=>format!("Local journal removal not committed: {e}")};
        cx.notify();
    }
    fn native_set_journal_filter(&mut self, filter: JournalFilter, cx: &mut Context<Self>) {
        self.native.clear_tool_roster();
        self.native.clear_item_page();
        self.native.journal_filter = filter;
        self.native.journal_page = 0;
        self.native.removal_review = None;
        cx.notify();
    }
    fn native_set_journal_page(&mut self, page: usize, cx: &mut Context<Self>) {
        self.native.clear_tool_roster();
        self.native.clear_item_page();
        self.native.journal_page = page;
        self.native.removal_review = None;
        cx.notify();
    }
    /// Local browsing remains available during an active native worker:
    /// selecting evidence cannot change the already pinned worker target.
    pub(super) fn native_select_journal_thread(
        &mut self,
        id: Id,
        thread: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let result = (|| -> conclave::Result<()> {
            if self.selection != Selection::Account(id)
                || self.dot_pane != DotPane::Native
                || self.group_management
            {
                return Err(Error::Conflict);
            }
            self.data.require_direct_owner(id)?;
            let a = self.data.account(id)?.clone();
            if !self
                .data
                .native_journal
                .records()
                .iter()
                .any(|r| r.account() == id && r.thread() == thread)
            {
                return Err(Error::NotFound);
            }
            let target = NativeThreadTarget::new(&a, &thread)?;
            if self.native.has_draft(cx)
                && self
                    .native
                    .selected
                    .as_ref()
                    .is_some_and(|(old, t)| old != &a || t != &target)
            {
                return Err(Error::Invalid(
                    "clear or copy the native draft before changing native thread",
                ));
            }
            self.native
                .thread
                .update(cx, |i, cx| i.set_value(thread, w, cx));
            self.native.clear_completion_watch();
            self.native.clear_tool_roster();
            self.native.clear_item_page();
            self.native.selected = Some((a, target));
            // A local journal view change must fence any older read/start/
            // resume result; durable native turns keep their own exact lease.
            self.native.view_generation = Id::new_v4();
            self.native.observed = None;
            self.native.review = None;
            self.native.removal_review = None;
            self.native.invalidate_export_actions();
            self.native.export_open = false;
            self.native.journal_filter = JournalFilter::All;
            self.native.journal_page = 0;
            Ok(())
        })();
        self.status = match result {
            Ok(()) => "Viewing exact local native thread journal; no remote operation.".into(),
            Err(e) => e.to_string(),
        };
        cx.notify();
    }
    fn native_tool_roster_pin(
        &self,
        id: Id,
        row: &NativeRecord,
        page: usize,
        cx: &App,
    ) -> Option<NativeJournalRowPin> {
        if row.tools().len() <= TOOL_ROSTER_PREVIEW {
            return None;
        }
        self.native_journal_row_pin(id, row, page, cx)
    }
    fn native_journal_row_pin(
        &self,
        id: Id,
        row: &NativeRecord,
        page: usize,
        cx: &App,
    ) -> Option<NativeJournalRowPin> {
        if self.selection != Selection::Account(id)
            || self.dot_pane != DotPane::Native
            || self.workbench_page != WorkbenchPage::Chat
            || self.group_management
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.vault_busy
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || self.direct_reader.is_some()
            || self.native.review.is_some()
            || self.native.removal_review.is_some()
            || self.native.export_review.is_some()
            || row.account() != id
        {
            return None;
        }
        let route = self
            .data
            .active_account(id, conclave::active_route::RouteUse::Direct)
            .ok()?;
        let account = route.account();
        let (expected, target) = self.native.selected.as_ref()?;
        if account != expected
            || NativeThreadTarget::new(account, row.thread()).ok().as_ref() != Some(target)
            || self.native.thread.read(cx).value().as_ref() != target.thread()
        {
            return None;
        }
        Some(NativeJournalRowPin {
            account: account.clone(),
            target: target.clone(),
            record: row.id(),
            revision: native_journal_row_revision(row)?,
            view_generation: self.native.view_generation,
            navigation_generation: self.profile_switch_route_generation,
            settings_generation: self.app_settings_scope_generation,
            credential_generation: self.credentials.generation(id),
            filter: self.native.journal_filter,
            page,
        })
    }
    fn native_tool_roster_current(&self, pin: &NativeJournalRowPin, cx: &App) -> bool {
        let page = journal_page(
            &self.data,
            pin.account.id,
            pin.target.thread(),
            self.native.journal_filter,
            self.native.journal_page,
        );
        page.rows
            .into_iter()
            .find(|row| row.id() == pin.record)
            .is_some_and(|row| {
                self.native_tool_roster_pin(pin.account.id, row, page.page, cx)
                    .as_ref()
                    == Some(pin)
            })
    }
    fn resolve_native_journal_row<'a>(
        &'a self,
        pin: &NativeJournalRowPin,
        cx: &App,
    ) -> Option<&'a NativeRecord> {
        let page = journal_page(
            &self.data,
            pin.account.id,
            pin.target.thread(),
            self.native.journal_filter,
            self.native.journal_page,
        );
        let row = page.rows.into_iter().find(|row| row.id() == pin.record)?;
        (self
            .native_journal_row_pin(pin.account.id, row, page.page, cx)
            .as_ref()
            == Some(pin))
        .then_some(row)
    }
    fn native_visible_item_page(&self, row: &NativeJournalRowPin) -> usize {
        self.native
            .item_page
            .as_ref()
            .filter(|selection| &selection.row == row)
            .map_or(0, |selection| selection.page)
    }
    fn native_change_item_page(
        &mut self,
        action: &NativeItemPageAction,
        next: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        use gpui_kit::component::WindowExt as _;
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || action.nonce != self.native.item_page_nonce
            || action.expected_page != self.native_visible_item_page(&action.row)
            || action.expected_page.abs_diff(next) != 1
        {
            return false;
        }
        let Some(row) = self.resolve_native_journal_row(&action.row, cx) else {
            return false;
        };
        if row.state() != NativeState::Completed
            || next >= row.messages().len().div_ceil(NATIVE_ITEM_PAGE_SIZE)
        {
            return false;
        }
        self.native.clear_item_page();
        if next > 0 {
            self.native.item_page = Some(NativeItemPage {
                row: action.row.clone(),
                page: next,
            });
        }
        cx.notify();
        true
    }
    fn native_resolve_item_text<'a>(
        &'a self,
        pin: &NativeItemReadPin,
        cx: &App,
    ) -> Option<&'a str> {
        if pin.view_nonce != self.native.item_page_nonce
            || pin.item_page != self.native_visible_item_page(&pin.row)
        {
            return None;
        }
        let row = self.resolve_native_journal_row(&pin.row, cx)?;
        if row.state() != NativeState::Completed {
            return None;
        }
        // Only an exactly painted item within this explicit, bounded page.
        // No adjacent items, hidden pages, prompt, or other threads.
        let mut exact = row
            .messages()
            .iter()
            .skip(pin.item_page.saturating_mul(NATIVE_ITEM_PAGE_SIZE))
            .take(NATIVE_ITEM_PAGE_SIZE)
            .filter(|m| m.item_id == pin.item_id);
        let item = exact.next()?;
        if exact.next().is_some() {
            return None;
        }
        Some(&item.text)
    }

    fn native_current_item_text<'a>(
        &'a self,
        pin: &NativeItemReadPin,
        cx: &App,
    ) -> Option<&'a str> {
        self.native_resolve_item_text(pin, cx)
            .filter(|text| text.chars().nth(NATIVE_ITEM_PREVIEW_CHARS).is_some())
    }

    fn native_copy_short_item(
        &mut self,
        pin: &NativeItemReadPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        use gpui_kit::component::WindowExt as _;
        if w.has_active_dialog(cx) || w.has_active_sheet(cx) {
            return false;
        }
        let Some(text) = self
            .native_resolve_item_text(pin, cx)
            .filter(|text| {
                !text.is_empty() && text.chars().nth(NATIVE_ITEM_PREVIEW_CHARS).is_none()
            })
            .map(str::to_owned)
        else {
            return false;
        };
        // Only the complete already displayed item. Longer items still
        // require their exact explicit full-reader dialog.
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.status = "Native assistant item copy requested locally".into();
        cx.notify();
        true
    }

    fn native_copy_item_reader(
        &mut self,
        handle: gpui_kit::component::dialog::DialogId,
        nonce: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        use gpui_kit::component::WindowExt as _;
        if !w.has_active_dialog(cx) || w.has_active_sheet(cx) {
            return false;
        }
        let Some(open) = self.native.item_reader.as_ref().filter(|reader| {
            reader.handle == handle && reader.nonce == nonce && reader.focus.contains_focused(w, cx)
        }) else {
            return false;
        };
        let Some(text) = self
            .native_current_item_text(&open.pin, cx)
            .map(str::to_owned)
        else {
            return false;
        };
        // Only the exact complete item shown in this local modal, never
        // neighboring journal items, prompt, path or remote data.
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.status = "Native assistant item copy requested locally".into();
        cx.notify();
        true
    }
    fn native_clear_item_reader(
        &mut self,
        handle: gpui_kit::component::dialog::DialogId,
        nonce: Id,
        cx: &mut Context<Self>,
    ) {
        if self
            .native
            .item_reader
            .as_ref()
            .is_some_and(|reader| reader.handle == handle && reader.nonce == nonce)
        {
            self.native.item_reader = None;
            cx.notify();
        }
    }
    fn native_open_item_reader(
        &mut self,
        pin: &NativeItemReadPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        use gpui_kit::component::WindowExt as _;
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.native_current_item_text(pin, cx).is_none()
        {
            return false;
        }
        let weak = cx.weak_entity();
        let expected_pin = pin.clone();
        let nonce = Id::new_v4();
        let previous_focus = w.focused(cx);
        let opening = std::rc::Rc::new(std::cell::Cell::new(None));
        let close = opening.clone();
        let handle =
            w.open_dialog(cx, move |dialog, window, app| {
                // Re-resolve the immutable local row for every render, never
                // capture a second copy of private output in the modal closure.
                let body =
                    weak.upgrade().and_then(|entity| {
                        let view = entity.read(app);
                        let session = view.native.item_reader.as_ref().filter(|open| {
                            Some(open.handle) == close.get() && open.nonce == nonce
                        })?;
                        view.native_current_item_text(&session.pin, app)
                            .map(|text| {
                                v_flex()
                                    .id("native-item-reader")
                                    .min_w_0()
                                    .gap_2()
                                    .child(div().text_xs().child(
                                        "Exact completed assistant item · local journal only",
                                    ))
                                    .child(
                                        div()
                                            .id("native-item-reader-scroll")
                                            .max_h(window.viewport_size().height * 0.56)
                                            .min_w_0()
                                            .overflow_y_scroll()
                                            .child(
                                                div().text_sm().child(
                                                    text.to_owned().test_text(text.to_owned()),
                                                ),
                                            )
                                            .test_support(),
                                    )
                                    .test_support()
                                    .into_any_element()
                            })
                    });
                let available = body.is_some();
                let close = close.clone();
                let copy_handle = close.clone();
                let on_close = close.clone();
                let copy_owner = weak.clone();
                let close_owner = weak.clone();
                let on_close_owner = weak.clone();
                dialog
                    .title("Native assistant item")
                    .width((window.viewport_size().width - px(48.)).clamp(px(300.), px(780.)))
                    .overlay_closable(false)
                    .child(body.unwrap_or_else(|| {
                        div()
                            .child("The exact local item is no longer available.")
                            .into_any_element()
                    }))
                    .footer(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .when_some(copy_handle.get().filter(|_| available), |footer, id| {
                                footer.child(Button::new("native-item-reader-copy")
                                .label("Copy full item")
                                .tooltip("Copy only the complete observed assistant item locally")
                                .on_click(move|_,w,app|{let _=copy_owner.update(app,|view,cx|{
                                    view.native_copy_item_reader(id,nonce,w,cx)
                                });}))
                            })
                            .child(
                                Button::new("native-item-reader-close")
                                    .label("Close")
                                    .on_click(move |_, w, app| {
                                        if let Some(id) = close.get() {
                                            let _ = close_owner.update(app, |view, cx| {
                                                view.native_clear_item_reader(id, nonce, cx)
                                            });
                                            w.close_dialog_by_id(id, app);
                                        }
                                    }),
                            ),
                    )
                    .on_close(move |_, _, app| {
                        if let Some(id) = on_close.get() {
                            let _ = on_close_owner.update(app, |view, cx| {
                                view.native_clear_item_reader(id, nonce, cx)
                            });
                        }
                    })
            });
        opening.set(Some(handle));
        // GPUI WindowState::open_dialog synchronously focuses the newly
        // allocated dialog shell. Capture that real focus scope, not a new
        // synthetic handle. A different/nested/closed dialog cannot copy.
        let Some(focus) = w
            .focused(cx)
            .filter(|focus| previous_focus.as_ref() != Some(focus))
        else {
            w.close_dialog_by_id(handle, cx);
            return false;
        };
        self.native.item_reader = Some(NativeItemReaderSession {
            handle,
            nonce,
            focus,
            pin: expected_pin,
        });
        cx.notify();
        true
    }
    fn native_toggle_tool_roster(
        &mut self,
        action: &ToolRosterAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        use gpui_kit::component::WindowExt as _;
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || action.nonce != self.native.tool_roster_nonce
            || !self.native_tool_roster_current(&action.pin, cx)
            || (self.native.expanded_tool_roster.as_ref() == Some(&action.pin))
                != action.expected_expanded
        {
            return false;
        }
        self.native.clear_tool_roster();
        if !action.expected_expanded {
            self.native.expanded_tool_roster = Some(action.pin.clone());
        }
        cx.notify();
        true
    }
    pub(super) fn invalidate_native_tool_roster(&mut self, cx: &App) {
        if self
            .native
            .expanded_tool_roster
            .as_ref()
            .is_some_and(|pin| !self.native_tool_roster_current(pin, cx))
        {
            self.native.clear_tool_roster();
        }
        if !self.native_item_page_current(cx) {
            self.native.clear_item_page();
        }
    }
    fn native_item_page_current(&self, cx: &App) -> bool {
        self.native.item_page.as_ref().is_none_or(|selection| {
            self.resolve_native_journal_row(&selection.row, cx)
                .is_some_and(|row| {
                    row.state() == NativeState::Completed
                        && selection.page < row.messages().len().div_ceil(NATIVE_ITEM_PAGE_SIZE)
                })
        })
    }
    fn native_journal_panel(
        &self,
        id: Id,
        supported: bool,
        blocked: bool,
        target: Option<&str>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut body = v_flex().w_full().min_w_0().gap_2();
        if !supported {
            return body.child(
                div()
                    .text_xs()
                    .child("Journal unavailable on this account route."),
            );
        }
        let Some(thread) = target else {
            let threads = journal_threads(&self.data, id);
            let total = threads.len();
            body=body.child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Private Native threads"))
                .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("{} local threads · select an exact thread to see its journal (up to {} recent IDs).",total,JOURNAL_THREAD_LIMIT)));
            if total == 0 {
                return body.child(div().text_sm().child("No local native journal records."));
            }
            return body.children(
                threads
                    .into_iter()
                    .take(JOURNAL_THREAD_LIMIT)
                    .enumerate()
                    .map(|(i, t)| {
                        let thread = t.thread.to_owned();
                        v_flex()
                            .id(SharedString::from(format!("native-thread-index-{i}")))
                            .gap_1()
                            .border_1()
                            .border_color(cx.theme().border)
                            .rounded_lg()
                            .p_3()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(thread.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!(
                                        "{} · updated {}",
                                        t.counts.label(),
                                        journal_time(t.latest)
                                    )),
                            )
                            .child(
                                Button::new(SharedString::from(format!("native-index-select-{i}")))
                                    .small()
                                    .label("View local thread journal")
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        this.native_select_journal_thread(id, thread.clone(), w, cx)
                                    })),
                            )
                            .test_support()
                    }),
            );
        };
        let page = journal_page(
            &self.data,
            id,
            thread,
            self.native.journal_filter,
            self.native.journal_page,
        );
        let total = page.counts.total();
        body = body
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .text_center()
                    .child(format!("Local Native journal · {thread}")),
            )
            .when(
                self.native.details_open || self.native.journal_filter != JournalFilter::All,
                |body| {
                    body.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(page.counts.label()),
                    )
                    .child(h_flex().gap_1().flex_wrap().children(
                        JournalFilter::ALL.into_iter().map(|filter| {
                            let btn = Button::new(SharedString::from(format!(
                                "native-journal-filter-{}",
                                filter.id()
                            )))
                            .small()
                            .label(filter.label());
                            let btn = if self.native.journal_filter == filter {
                                btn.primary()
                            } else {
                                btn
                            };
                            btn.on_click(cx.listener(move |this, _, _, cx| {
                                this.native_set_journal_filter(filter, cx)
                            }))
                        }),
                    ))
                },
            );
        if page.matching == 0 {
            return body.child(div().text_sm().child(if total == 0 {
                "No local records for this exact native thread."
            } else {
                "No records match this filter."
            }));
        }
        let start = page.page * JOURNAL_PAGE_SIZE + 1;
        let end = start + page.rows.len() - 1;
        let previous = page.page.saturating_sub(1);
        let next = page.page + 1;
        body = body.when(
            self.native.details_open || page.matching > JOURNAL_PAGE_SIZE,
            |body| {
                body.child(
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .items_center()
                        .child(
                            Button::new("native-journal-newer")
                                .small()
                                .label("Newer")
                                .disabled(page.page == 0)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.native_set_journal_page(previous, cx)
                                })),
                        )
                        .child(div().text_xs().child(format!(
                            "{start}–{end} of {} matching · chronological page",
                            page.matching
                        )))
                        .child(
                            Button::new("native-journal-older")
                                .small()
                                .label("Older")
                                .disabled(end >= page.matching)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.native_set_journal_page(next, cx)
                                })),
                        ),
                )
            },
        );
        let painted_page = page.page;
        // Only currently selected bounded pages of completed assistant items.
        // Share the ordinary direct transcript's 64-item/256KiB frame cap.
        // The journal page is newest-first here; the final map renders it
        // chronologically. Keep item indices rather than copying private text.
        let mut rich_budget = conclave_markdown::RichBudget::default();
        let mut rich_items = BTreeSet::new();
        'records: for r in &page.rows {
            if r.state() != NativeState::Completed {
                continue;
            }
            let start = self
                .native
                .item_page
                .as_ref()
                .filter(|selection| {
                    selection.row.record == r.id() && self.native_item_page_current(cx)
                })
                .map_or(0, |selection| {
                    selection.page.saturating_mul(NATIVE_ITEM_PAGE_SIZE)
                });
            let end = (start + NATIVE_ITEM_PAGE_SIZE).min(r.messages().len());
            for (index, m) in r.messages().iter().enumerate().take(end).skip(start).rev() {
                if m.text.is_empty() || m.text.chars().nth(NATIVE_ITEM_PREVIEW_CHARS).is_some() {
                    continue;
                }
                if !rich_budget.admit(m.text.len()) {
                    break 'records;
                }
                rich_items.insert((r.id(), index));
            }
        }
        body.children(page.rows.into_iter().rev().map(|r| {
            let rid = r.id();
            let final_items = r.state() == NativeState::Completed;
            let messages = r.messages();
            let reader_scope= (final_items && !messages.is_empty())
                .then(||self.native_journal_row_pin(id,r,painted_page,cx)).flatten();
            let item_page=reader_scope.as_ref().map_or(0,|row|self.native_visible_item_page(row));
            let item_start=item_page.saturating_mul(NATIVE_ITEM_PAGE_SIZE);
            let item_end=(item_start+NATIVE_ITEM_PAGE_SIZE).min(messages.len());
            let item_action=reader_scope.as_ref().filter(|_|messages.len()>NATIVE_ITEM_PAGE_SIZE).map(|row|NativeItemPageAction{
                row:row.clone(),nonce:self.native.item_page_nonce,expected_page:item_page,
            });
            let tools = r.tools();
            let tools_action=self.native_tool_roster_pin(id,r,painted_page,cx).map(|pin|ToolRosterAction{
                expected_expanded:self.native.expanded_tool_roster.as_ref()==Some(&pin),
                pin,nonce:self.native.tool_roster_nonce,
            });
            let tools_expanded=tools_action.as_ref().is_some_and(|action|action.expected_expanded);
            let visible_tools=if tools_expanded {tools.len()} else {TOOL_ROSTER_PREVIEW};
            let lease = self
                .native
                .turn_leases
                .get(&id)
                .filter(|l| l.matches_record(r) && self.native_lease_matches(id, &l.flag));
            let local_requested = lease.is_some_and(|l| l.local_requested);
            let signal = lease.is_some_and(|l| l.flag.load(Ordering::Acquire));
            let watch_action = self.native_watch_action(id, r, cx);
            let stop_target = self.native_stop_target(id, rid, cx);
            let can_stop = stop_target.is_some()
                && !signal
                && !local_requested
                && r.interrupt() == InterruptProgress::None;
            v_flex()
                .id(SharedString::from(format!("native-journal-record-{rid}")))
                .gap_2()
                .w_full()
                .min_w_0()
                .py_2()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(state_color(r.state(), cx.theme()))
                        .child(state_label(r.state())),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!(
                            "{} · {} / {}",
                            journal_time(r.created_at_ms()),
                            r.model(),
                            r.effort()
                        )),
                )
                .when_some(
                    stop_status_label(r.state(), r.interrupt(), local_requested, signal),
                    |card, label| {
                        card.child(
                            div()
                                .id(SharedString::from(format!("native-interrupt-status-{rid}")))
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(label)
                                .test_support(),
                        )
                    },
                )
                .when_some(watch_action, |card, action| {
                    let label=if action.expected_armed {"Cancel completion notice"} else {"Notify when finished"};
                    card.child(Button::new(SharedString::from(format!("native-watch-turn-{rid}")))
                        .small().ghost().label(label).accessibility_label(label)
                        .aria_selected(action.expected_armed)
                        .tooltip("One local notice for this exact Native turn while Conclave is unfocused")
                        .on_click(cx.listener(move |this,_,_,cx|this.native_toggle_watch(&action,cx))))
                })
                .when(stop_target.is_some(), |card| {
                    card.child(
                        Button::new(SharedString::from(format!("native-stop-turn-{rid}")))
                            .small()
                            .label(if local_requested {
                                "Stop requested locally"
                            } else if signal {
                                "Cancellation already signaled"
                            } else if r.interrupt() != InterruptProgress::None {
                                "Interrupt already observed"
                            } else {
                                "Request stop for this turn"
                            })
                            .disabled(!can_stop)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.native_stop_turn(id, rid, cx)
                            })),
                    )
                })
                .child(
                    h_flex().w_full().min_w_0().justify_end().child(
                        v_flex()
                            .max_w(relative(0.78))
                            .min_w_0()
                            .gap_1()
                            .items_end()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child("You · requested native prompt"),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .px(px(14.))
                                    .py_2()
                                    .rounded(px(18.))
                                    .border_1()
                                    .border_color(cx.theme().border)
                                    .bg(cx.theme().secondary)
                                    .text_color(cx.theme().secondary_foreground)
                                    .text_sm()
                                    .child(preview_text(r.prompt(), 4096)),
                            ),
                    ),
                )
                .when(!messages.is_empty(), |p| {
                    p.child(div().text_xs().font_weight(FontWeight::SEMIBOLD).child(
                        if final_items {
                            "Final observed assistant items"
                        } else {
                            "Observed assistant items (not confirmed final)"
                        },
                    ))
                })
                .when(messages.is_empty(), |p| {
                    p.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("No assistant text item observed."),
                    )
                })
                .when_some(item_action,|panel,action|{
                    let previous=action.clone();
                    panel.child(h_flex().gap_1().items_center().flex_wrap()
                        .child(Button::new(SharedString::from(format!("native-item-prev-{rid}"))).small().ghost().label("Previous items")
                            .disabled(item_page==0)
                            .on_click(cx.listener(move|this,_,w,cx|{this.native_change_item_page(&previous,item_page.saturating_sub(1),w,cx);})))
                        .child(div().id(SharedString::from(format!("native-item-page-{rid}"))).text_xs().child(format!("{}–{} of {} items",item_start+1,item_end,messages.len())).test_support())
                        .child(Button::new(SharedString::from(format!("native-item-next-{rid}"))).small().ghost().label("Next items")
                            .disabled(item_end>=messages.len())
                            .on_click(cx.listener(move|this,_,w,cx|{this.native_change_item_page(&action,item_page+1,w,cx);}))))
                })
                .children(messages.iter().enumerate().skip(item_start).take(NATIVE_ITEM_PAGE_SIZE).map(|(index,m)| {
                    let rendered=rich_items.contains(&(rid,index))
                        .then(||conclave_markdown::render_passive_if_parsed(&m.text,cx.theme().color_tokens(),cx.theme().foreground)).flatten();
                    let has_rendered=rendered.is_some();
                    h_flex()
                        .id(SharedString::from(format!("native-item-row-{rid}-{}",m.item_id)))
                        .w_full()
                        .min_w_0()
                        .gap(px(10.))
                        .items_start()
                        .child(
                            div()
                                .size(px(28.))
                                .flex_shrink_0()
                                .rounded_full()
                                .bg(cx.theme().primary)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_xs()
                                .text_color(cx.theme().primary_foreground)
                                .child("N"),
                        )
                        .child(
                            v_flex()
                                .max_w(relative(0.78))
                                .min_w_0()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(format!("Native · item {}", m.item_id)),
                                )
                                .when_some(reader_scope.as_ref().filter(|_|m.text.chars().nth(NATIVE_ITEM_PREVIEW_CHARS).is_some()), |item,row|{
                                    let pin=NativeItemReadPin{row:row.clone(),view_nonce:self.native.item_page_nonce,item_page,item_id:m.item_id.clone()};
                                    item.child(Button::new(SharedString::from(format!("native-item-read-{rid}-{}",m.item_id)))
                                        .small().ghost().label("Read full item").tooltip("Read the complete exact local observed assistant item")
                                        .on_click(cx.listener(move|this,_,w,cx|{this.native_open_item_reader(&pin,w,cx);})))
                                })
                                .child(
                                    div()
                                        .min_w_0()
                                        .px(px(14.))
                                        .py_2()
                                        .rounded(px(18.))
                                        .border_1()
                                        .border_color(cx.theme().border)
                                        .bg(cx.theme().background)
                                        .text_color(cx.theme().foreground)
                                        .text_sm()
                                        .when_some(rendered,|bubble,rendered|bubble.child(
                                            div().id(SharedString::from(format!("native-item-markdown-{rid}-{}",m.item_id)))
                                                .child(rendered).test_support()
                                        ))
                                        // Clipped, nonfinal, over-budget or unparseable
                                        // items preserve the existing literal preview.
                                        .when(!has_rendered,|bubble|bubble.child(preview_text(&m.text,NATIVE_ITEM_PREVIEW_CHARS))),
                                )
                                .when_some(reader_scope.as_ref().filter(|_|!m.text.is_empty()&&m.text.chars().nth(NATIVE_ITEM_PREVIEW_CHARS).is_none()), |item,row|{
                                    let pin=NativeItemReadPin{row:row.clone(),view_nonce:self.native.item_page_nonce,item_page,item_id:m.item_id.clone()};
                                    item.child(Button::new(SharedString::from(format!("native-item-copy-{rid}-{}",m.item_id)))
                                        .small().ghost().compact().icon(gpui_kit::assets::IconName::Copy)
                                        .tooltip("Copy exact assistant item").accessibility_label("Copy exact assistant item")
                                        .on_click(cx.listener(move|this,_,w,cx|{this.native_copy_short_item(&pin,w,cx);})))
                                }),
                        ).test_support()
                }))
                .when(messages.len() > NATIVE_ITEM_PAGE_SIZE && reader_scope.is_none(), |p| {
                    p.child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!(
                        "{} more assistant items retained in local journal (CLI exact view).",
                        messages.len() - NATIVE_ITEM_PAGE_SIZE
                    )))
                })
                .when(!tools.is_empty(), |p| {
                    p.child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Observed tool items · never executed locally"),
                    )
                })
                .when_some(tools_action, |p,action| {
                    let label=if tools_expanded {format!("Show first {TOOL_ROSTER_PREVIEW} tool items")} else {format!("Show all {} observed tool items",tools.len())};
                    p.child(Button::new(SharedString::from(format!("native-journal-tools-toggle-{rid}")))
                        .small().ghost().label(label.clone()).accessibility_label(label).aria_expanded(tools_expanded)
                        .on_click(cx.listener(move|this,_,w,cx|{this.native_toggle_tool_roster(&action,w,cx);})))
                })
                .children(tools.iter().take(visible_tools).enumerate().map(|(i, t)| {
                    v_flex()
                        .id(SharedString::from(format!("native-journal-tool-{rid}-{i}")))
                        .gap_1()
                        .border_1()
                        .border_color(cx.theme().border)
                        .p_2()
                        .rounded_md()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(t.name.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(format!(
                                    "Item {} · {}",
                                    t.item_id,
                                    if t.completed {
                                        "Item completed (not proof of tool success)"
                                    } else {
                                        "Item observed; completion not confirmed"
                                    }
                                )),
                        )
                        .test_support()
                }))
                .when(!tools_expanded && tools.len() > TOOL_ROSTER_PREVIEW, |p| {
                    p.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!(
                                "{} more tool observations retained.",
                                tools.len() - TOOL_ROSTER_PREVIEW
                            )),
                    )
                })
                .when(self.native.details_open, |card| {
                    card.child(
                        v_flex()
                            .gap_1()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!(
                                "Record {rid} · Accepted remote turn ID: {}",
                                r.remote_turn_id().unwrap_or("not observed")
                            ))
                            .child(format!(
                                "Updated {} · {:?} · Interrupt: {:?}",
                                journal_time(r.updated_at_ms()),
                                r.mode(),
                                r.interrupt()
                            )),
                    )
                })
                .child(
                    h_flex().w_full().justify_end().child(
                        Button::new(SharedString::from(format!(
                            "native-journal-review-remove-{rid}"
                        )))
                        .small()
                        .label("Review local removal")
                        .disabled(blocked || r.state().active())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.native_prepare_removal(id, rid, cx)
                        })),
                    ),
                )
                .test_support()
        }))
    }
    fn native_export_scope(&self, id: Id, cx: &App) -> Option<NativeExportScope> {
        if self.selection != Selection::Account(id)
            || self.dot_pane != DotPane::Native
            || self.workbench_page != WorkbenchPage::Chat
            || self.group_management
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.vault_busy
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || self.direct_reader.is_some()
        {
            return None;
        }
        let account = self
            .data
            .active_account(id, RouteUse::Direct)
            .ok()?
            .account();
        let target = reviewed_target(
            account,
            &self.native.thread.read(cx).value(),
            self.native.selected.as_ref(),
        )
        .ok()?;
        Some(NativeExportScope {
            account: account.clone(),
            target,
            view_generation: self.native.view_generation,
            navigation_generation: self.profile_switch_route_generation,
            settings_generation: self.app_settings_scope_generation,
            credential_generation: self.credentials.generation(id),
            lifecycle_revision: self.data.account_lifecycle_revision(id).ok()?,
            export_generation: self.native.export_generation,
            open: self.native.export_open,
            path: self.native.export_path.read(cx).value().to_string(),
        })
    }
    fn native_export_action_current(
        &self,
        scope: &NativeExportScope,
        w: &mut Window,
        cx: &mut App,
    ) -> bool {
        use gpui_kit::component::WindowExt as _;
        !w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
            && self.native_export_scope(scope.account.id, cx).as_ref() == Some(scope)
    }
    fn native_choose_export(
        &mut self,
        scope: &NativeExportScope,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.native_export_action_current(scope, w, cx)
            || self.native.export_chooser.as_ref() == Some(scope)
        {
            return;
        }
        self.native.invalidate_export_actions();
        self.native.export_open = true;
        self.native.remember_export_inputs(cx);
        let Some(dirs) = directories::BaseDirs::new() else {
            self.status =
                "No local home directory for the system Save chooser. Nothing saved.".into();
            cx.notify();
            return;
        };
        let Some(pin) = self.native_export_scope(scope.account.id, cx) else {
            return;
        };
        self.native.export_chooser = Some(pin.clone());
        self.status = "Choose a new local Markdown destination. Nothing saved.".into();
        let response = cx.prompt_for_new_path(dirs.home_dir(), Some("native-transcript.md"));
        cx.notify();
        cx.spawn_in(w, async move |weak, cx| {
            let result = match response.await {
                Ok(Ok(path)) => Ok(path),
                _ => Err(()),
            };
            let _ = weak.update_in(cx, |v, w, cx| {
                v.finish_native_export_choice(&pin, result, w, cx)
            });
        })
        .detach();
    }
    fn finish_native_export_choice(
        &mut self,
        pin: &NativeExportScope,
        result: std::result::Result<Option<std::path::PathBuf>, ()>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.native.export_chooser.as_ref() != Some(pin) {
            return;
        }
        let current = self.native_export_action_current(pin, w, cx);
        self.native.invalidate_export_actions();
        if !current {
            self.status = "Native export selection changed. Nothing saved.".into();
            cx.notify();
            return;
        }
        self.status = match result {
            Ok(Some(path)) => {
                use std::path::Component;
                let value = path.to_str().filter(|s| {
                    path.is_absolute()
                        && s.len() <= 4096
                        && !s.chars().any(char::is_control)
                        && path.extension().and_then(|s| s.to_str()) == Some("md")
                        && path.file_name().is_some()
                        && !path.components().any(|c| matches!(c, Component::ParentDir | Component::CurDir | Component::Prefix(_)))
                });
                if let Some(value) = value {
                    self.native.export_path.update(cx, |input, cx| input.set_value(value, w, cx));
                    if self.native.export_path.read(cx).value().as_ref() == value {
                        "Destination selected. Review before saving."
                    } else {
                        self.native.export_path.update(cx, |input, cx| input.set_value(&pin.path, w, cx));
                        "Choose a path that can be represented exactly. Nothing saved."
                    }
                } else {
                    "Choose a new absolute Markdown (.md) path. Nothing saved."
                }
            }
            Ok(None) => "Save chooser cancelled. Nothing saved.",
            Err(()) => {
                #[cfg(target_os = "linux")]
                { "System Save chooser unavailable. Check XDG desktop portal FileChooser support. Nothing saved." }
                #[cfg(not(target_os = "linux"))]
                { "System Save chooser unavailable. Nothing saved." }
            }
        }.into();
        self.native.remember_export_inputs(cx);
        cx.notify();
    }
    fn native_prepare_export(
        &mut self,
        scope: &NativeExportScope,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.native_export_action_current(scope, w, cx)
            || self.native.export_chooser.as_ref() == Some(scope)
        {
            return;
        }
        self.native.invalidate_export_actions();
        self.native.export_open = true;
        self.native.remember_export_inputs(cx);
        self.native.removal_review = None;
        self.native.review = None;
        let result = (|| {
            let scope = self
                .native_export_scope(scope.account.id, cx)
                .ok_or(Error::Conflict)?;
            let plan = conclave::dot_native_export::NativeExportPlan::prepare(
                &self.data,
                scope.account.id,
                scope.target.thread(),
                std::path::Path::new(&scope.path),
            )?;
            Ok::<_, Error>(NativeExportReview { scope, plan })
        })();
        self.status = match result {
            Ok(review) => {
                self.native.export_review = Some(review);
                "Review private local Native Markdown export. No provider request.".into()
            }
            Err(e) => e.to_string(),
        };
        cx.notify();
    }
    fn native_confirm_export(
        &mut self,
        scope: &NativeExportScope,
        approval: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A stale painted same-account confirm must not take a replacement
        // review: the old handler identifies the exact reviewed plan.
        if !self
            .native
            .export_review
            .as_ref()
            .is_some_and(|r| &r.scope == scope && r.plan.approval_sha256() == approval)
        {
            return;
        }
        let current =
            self.native_export_action_current(scope, w, cx) && self.native.export_chooser.is_none();
        let review = self.native.export_review.take().unwrap();
        self.native.invalidate_export_actions();
        let result = if current {
            review.plan.save_reviewed(&self.data, approval)
        } else {
            Err(Error::Conflict)
        };
        self.status = match result {
            Ok(()) => "Private native Markdown saved to new file; no remote action.".into(),
            Err(e) => format!("Native export not saved: {e}"),
        };
        cx.notify();
    }
    pub(super) fn native_view(
        &self,
        id: Id,
        a: &Account,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let supported = !self.group_management
            && self.data.require_direct_owner(id).is_ok()
            && a.proxy.is_none()
            && a.dot_account_id.is_none();
        let live_lease = self
            .dot_live
            .as_ref()
            .is_some_and(|(target, _)| target.id == id);
        let blocked = !supported
            || self.data.active_account_for(a, RouteUse::Direct).is_err()
            || live_lease
            || self.proxy_locked(id)
            || conclave::room_dispatch_fence::active_wire_claim(&self.data, id);
        let target = self
            .native
            .selected
            .as_ref()
            .filter(|(expected, t)| {
                expected == a && t.thread() == self.native.thread.read(cx).value().as_ref()
            })
            .map(|(_, t)| t.thread());
        let is_native_job = self.native.jobs.contains_key(&id);
        let worker = self
            .native
            .turn_leases
            .get(&id)
            .filter(|l| self.native_lease_matches(id, &l.flag));
        let export_scope = self.native_export_scope(id, cx).map(std::rc::Rc::new);
        let export_review = self
            .native
            .export_review
            .as_ref()
            .filter(|r| export_scope.as_deref() == Some(&r.scope));
        let removal_review = self
            .native
            .removal_review
            .as_ref()
            .filter(|r| &r.account == a && target == Some(r.target.thread()));
        let turn_review = self.native.review.as_ref().filter(|r| &r.account == a);
        let reviewing =
            export_review.is_some() || removal_review.is_some() || turn_review.is_some();
        let show_export = export_scope.is_some();
        let open_export = export_scope.clone();
        let chooser_pending = self
            .native
            .export_chooser
            .as_ref()
            .is_some_and(|pin| export_scope.as_deref() == Some(pin));
        // Keep the intrinsic text actions/focus rings outside the identity
        // capsule. The flexible left spacer yields at narrow widths.
        // Reserve the standard compact control lane, on the same rem axis.
        let native_action_min = rems(2. + 4.5 + 0.25 + if show_export { 4.75 + 0.25 } else { 0. });
        // Keep the native draft fixed below the scrollable journal/review.
        // All controls retain their exact route/owner gates and original IDs.
        v_flex().size_full().min_w_0().min_h_0()
            .child(h_flex().id("native-layout-header").h(px(52.)).flex_shrink_0().min_w_0().gap_1().px_4().items_center()
                .child(div().flex_1().min_w_0())
                .child(Button::new("native-details-toggle").outline().rounded_full().h(rems(2.5)).max_w(relative(0.50)).min_w_0()
                    .accessibility_label(format!("{}: {} Native thread details",a.name,if self.native.details_open{"Hide"}else{"Show"}))
                    .aria_expanded(self.native.details_open)
                    .on_click(cx.listener(move|this,_,_,cx|{
                        if this.selection!=Selection::Account(id)||this.dot_pane!=DotPane::Native||this.adding||this.app_settings_open||this.room_creating||this.group_management||this.workbench_tool.is_some(){return;}
                        this.native.details_open = !this.native.details_open;cx.notify();
                    }))
                    .child(h_flex().min_w_0().gap_2().items_center()
                        .child(div().size(rems(1.5)).flex_shrink_0().rounded_full().bg(cx.theme().primary).flex().items_center().justify_center().text_xs().text_color(cx.theme().primary_foreground).child("N"))
                        .child(v_flex().min_w_0().child(div().text_sm().font_weight(FontWeight::SEMIBOLD).truncate().child(a.name.clone()))
                            .child(div().text_xs().text_color(cx.theme().muted_foreground).truncate().child("Native App-Server")))
                        .child(div().text_xs().text_color(cx.theme().muted_foreground).child(if self.native.details_open {"⌃"} else {"›"}))))
                .child(h_flex().flex_1().min_w(native_action_min).justify_end().gap_1().items_center()
                    .when_some(open_export,|bar,scope|bar.child(Button::new("native-export-toggle").small().flex_shrink_0().min_w(rems(4.75)).label("Export…").on_click(cx.listener(move|this,_,w,cx|{
                        if this.native_export_action_current(&scope,w,cx) && !this.native.export_open {
                            this.native.invalidate_export_actions();this.native.export_open=true;cx.notify();
                        }
                    }))))
                    .child(Button::new("native-back-chat").small().flex_shrink_0().min_w(rems(4.5)).label("Calpico").on_click(cx.listener(move|this,_,w,cx|{if this.allow_dot_pane(id,DotPane::Chat,w,cx){this.dot_pane=DotPane::Chat;cx.notify();}})))
                    .child(self.inspector_toggle_button(cx)))
                .test_support())
            .child(div().id("native-journal").flex_1().min_w_0().min_h_0().overflow_y_scroll().px_6().py_2()
                .child(v_flex().w_full().items_center().child(v_flex().w_full().max_w(px(796.)).min_w_0().gap_3()
                    .when(self.native.details_open||target.is_none()||!supported||live_lease||is_native_job||self.native.observed.is_some(),|lane|lane.child(v_flex().min_w_0().gap_2().p_2().rounded_lg().border_1().border_color(cx.theme().border)
                .when(!supported,|v|v.child(div().text_xs().text_color(cx.theme().muted_foreground).child("Native unavailable for this route (default App-Server, direct owner only).")))
                .when(live_lease,|v|v.child(div().text_xs().text_color(cx.theme().muted_foreground).child("Waiting for Calpico live observer before Native operations.")))
                .child(h_flex().min_w_0().flex_wrap().gap_1().items_center()
                    .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(cx.theme().muted_foreground).child("Thread"))
                    .child(div().flex_1().min_w(px(115.)).child(Input::new(&self.native.thread).small()))
                    .child(Button::new("native-select-thread").small().label("Select").disabled(blocked).on_click(cx.listener(move|this,_,w,cx|this.native_select(id,w,cx,None))))
                    .child(Button::new("native-read-thread").small().label("Read").disabled(blocked||target.is_none()).on_click(cx.listener(move|this,_,_,cx|this.native_read(id,cx))))
                    .child(Button::new("native-review-start").small().label("New…").disabled(blocked).on_click(cx.listener(move|this,_,_,cx|this.native_review(id,Intent::Start,cx))))
                    .child(Button::new("native-review-resume").small().label("Resume…").disabled(blocked||target.is_none()).on_click(cx.listener(move|this,_,_,cx|this.native_review(id,Intent::Resume,cx))))
                    .when(is_native_job&&worker.is_none(),|bar|bar.child(Button::new("native-cancel-thread-operation").small().label("Cancel local operation").disabled(self.native.jobs.get(&id).is_some_and(|f|f.load(Ordering::Acquire))).on_click(cx.listener(move|this,_,_,cx|this.native_cancel_thread_operation(id,cx))))))
                .when(target.is_none(),|v|v.child(div().text_xs().text_color(cx.theme().muted_foreground).child("Select exact Native thread ID · direct owner only · no Calpico fallback.")))
                .child(h_flex().min_w_0().flex_wrap().gap_1().items_center()
                    .child(div().flex_1().min_w(px(100.)).child(Input::new(&self.native.model).small()))
                    .child(div().flex_1().min_w(px(80.)).child(Input::new(&self.native.effort).small()))
                    .child(Button::new("native-review-resumed-turn").small().label("Review resume + turn").disabled(blocked||target.is_none()).on_click(cx.listener(move|this,_,_,cx|this.native_review(id,Intent::Turn(NativeMode::ExplicitResume),cx)))))
                .when_some(self.native_preference_controls(id,cx),|v,controls|v.child(controls))
                .when_some(self.native.observed.as_ref().filter(|(expected,_)|expected==a),|v,(_,o)|{
                    let thread=o.target.thread().to_owned();
                    v.child(h_flex().min_w_0().flex_wrap().gap_1().items_center()
                        .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("Observed {} · {}",thread,o.status)))
                        .child(Button::new("native-use-observed").small().label("Select observed ID").disabled(blocked).on_click(cx.listener(move|this,_,w,cx|this.native_select(id,w,cx,Some(thread.clone()))))))
                })
                .when_some(worker,|v,lease|{
                    let thread=lease.target.thread().to_owned();
                    v.child(v_flex().min_w_0().gap_1().rounded_md().bg(cx.theme().muted).text_color(cx.theme().foreground).px_2().py_1()
                        .child(h_flex().min_w_0().flex_wrap().gap_1().items_center()
                            .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).child("Native worker active"))
                            .child(Button::new("native-open-worker-journal").small().label("View worker journal").on_click(cx.listener(move|this,_,w,cx|this.native_select_journal_thread(id,thread.clone(),w,cx)))))
                        .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("Pinned {} · {}. Stop only on exact journal row.",lease.target.thread(),lease.record))))
                })
                ))
                    .when_some(export_scope.filter(|scope|scope.open||!scope.path.trim().is_empty()||export_review.is_some()),|v,scope|{
                        let choose=scope.clone();let review=scope.clone();
                        v.child(h_flex().min_w_0().gap_1().items_center()
                        .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(cx.theme().muted_foreground).child("Local export"))
                        .child(div().flex_1().min_w_0().child(Input::new(&self.native.export_path).small()))
                        .child(Button::new("native-export-choose").small().label(if chooser_pending {"Choosing…"} else {"Choose…"}).disabled(chooser_pending).on_click(cx.listener(move|this,_,w,cx|this.native_choose_export(&choose,w,cx))))
                        .child(Button::new("native-export-review").small().label("Review").disabled(chooser_pending).on_click(cx.listener(move|this,_,w,cx|this.native_prepare_export(&review,w,cx))))
                        .child(Button::new("native-export-hide").small().label("Close").on_click(cx.listener(move|this,_,w,cx|{
                            if this.native_export_action_current(&scope,w,cx) {
                                this.native.export_open=false;this.native.invalidate_export_actions();this.native.export_path.update(cx,|i,cx|i.set_value("",w,cx));this.native.remember_export_inputs(cx);cx.notify();
                            }
                        }))))
                    })
                    .when_some(export_review,|v,r|{
                        let summary=r.plan.summary();
                        let scope=r.scope.clone();let cancel=scope.clone();let approval=r.plan.approval_sha256().to_owned();
                        v.child(v_flex().min_w_0().gap_2().p_3().rounded_lg().border_1().border_color(cx.theme().primary)
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Review private Markdown export"))
                            .child(div().text_xs().child(format!("{} records · {} accepted · {} terminal · {} unknown · {} redacted tokens · {} bytes",summary.records,summary.accepted,summary.remote_terminal,summary.unknown,summary.redacted_tokens,summary.bytes)))
                            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Exact local thread only. URLs and known credential-like tokens redacted; private text may remain. No remote fetch/import. Preview may be clipped; CLI shows complete redacted Markdown."))
                            .child(div().id("native-export-preview").max_h(px(140.)).overflow_y_scroll().p_2().rounded_md().bg(cx.theme().muted).text_color(cx.theme().foreground).child(div().text_xs().child(r.plan.markdown().chars().take(8192).collect::<String>())).test_support())
                            .child(h_flex().flex_wrap().gap_2()
                                .child(Button::new("native-export-confirm").small().primary().label("Save new private Markdown").on_click(cx.listener(move|this,_,w,cx|this.native_confirm_export(&scope,&approval,w,cx))))
                                .child(Button::new("native-export-cancel").small().label("Cancel").on_click(cx.listener(move|this,_,w,cx|{
                                    if this.native_export_action_current(&cancel,w,cx) && this.native.export_review.as_ref().is_some_and(|r|r.scope==cancel){this.native.invalidate_export_actions();cx.notify();}
                                })))))
                    })
                    .when_some(removal_review,|v,r|{
                        v.child(v_flex().id("native-journal-removal-review").min_w_0().gap_2().p_3().rounded_lg().border_1().border_color(cx.theme().danger)
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Remove this local journal record?"))
                            .child(div().text_xs().child(format!("Thread {} · record {} · {}",r.target.thread(),r.record.id(),state_label(r.record.state()))))
                            .child(div().text_xs().child(format!("{} assistant items · {} tool observations",r.record.messages().len(),r.record.tools().len())))
                            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Only local evidence is removed, irreversibly. Remote thread/turn, Calpico and schedules stay unchanged. Unknown remains unknown; removal is not permission to resend."))
                            .child(h_flex().flex_wrap().gap_2().child(Button::new("native-journal-confirm-remove").small().label("Confirm local-only removal").disabled(blocked).on_click(cx.listener(move|this,_,_,cx|this.native_confirm_removal(id,cx))))
                                .child(Button::new("native-journal-cancel-remove").small().label("Cancel").on_click(cx.listener(|this,_,_,cx|{this.native.removal_review=None;cx.notify();}))))
                            .test_support())
                    })
                    .when_some(turn_review,|v,r|{
                        let action=match r.intent{Intent::Start=>"Create new native thread (lost ack may leave an orphan)",Intent::Resume=>"Resume exact existing native thread",Intent::Turn(NativeMode::ExistingThread)=>"Send one native text turn",Intent::Turn(NativeMode::ExplicitResume)=>"Resume and send one native text turn"};
                        v.child(v_flex().min_w_0().gap_2().p_3().rounded_lg().border_1().border_color(cx.theme().primary)
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(action))
                            .child(div().text_xs().child(format!("Account: {} ({}) · Thread: {} · Model: {} · Effort: {}",a.name,a.id,r.target.as_ref().map_or("new",|t|t.thread()),r.model,r.effort)))
                            .when(!r.prompt.is_empty(),|p|p.child(div().id("native-review-exact-prompt").max_h(px(140.)).overflow_y_scroll().p_2().rounded_md().bg(cx.theme().muted).text_color(cx.theme().foreground).child(div().text_sm().child(r.prompt.clone()))))
                            .child(h_flex().flex_wrap().gap_2().child(Button::new("native-confirm-reviewed").small().primary().label("Confirm exact operation").disabled(blocked).on_click(cx.listener(move|this,_,w,cx|this.native_confirm(id,w,cx))))
                                .child(Button::new("native-cancel-review").small().label("Cancel review").on_click(cx.listener(|this,_,_,cx|{this.native.review=None;cx.notify();})))))
                    })
                    .when(!reviewing,|v|v.child(self.native_journal_panel(id,supported,blocked,target,cx)))))
                .test_support())
            .child(v_flex().id("native-layout-composer").w_full().min_w_0().flex_shrink_0().items_center().px_6().pb(px(20.)).pt_2()
                .child(h_flex().id("native-composer-frame").w_full().max_w(px(796.)).min_w_0().gap_1().p(px(7.)).rounded(px(22.)).border_1().border_color(cx.theme().border).items_end()
                    .child(Button::new("native-clear-draft").small().label("Clear").on_click(cx.listener(|this,_,w,cx|{this.native.prompt.update(cx,|i,cx|i.set_value("",w,cx));this.native.review=None;cx.notify();})))
                    .child(div().flex_1().min_w_0().child(Textarea::new(&self.native.prompt).appearance(false).bordered(false).text_size(px(14.)).line_height(px(22.))))
                    .child(Button::new("native-review-turn").primary().small().label("Review turn").disabled(blocked||target.is_none()).on_click(cx.listener(move|this,_,_,cx|this.native_review(id,Intent::Turn(NativeMode::ExistingThread),cx)))).test_support())
                .test_support())
    }
}

#[cfg(test)]
mod tests {
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    use super::{DotPane, Selection, View};
    use super::{
        JOURNAL_PAGE_SIZE, JournalFilter, journal_page, journal_threads, prepare_removal,
        removal_candidate, reviewed_target, supported_account,
    };
    use conclave::{
        dot_native::{
            NativeMessageObservation, NativeToolObservation, NativeTurnEvent, NativeTurnObservation,
        },
        dot_native_journal::{NativeMode, NativeState},
    };

    use conclave::{Account, Id, Provider, RoomMode, Snapshot, dot_native::NativeThreadTarget};
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    use conclave::{Store, local_settings::AppearancePreference};
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    use gpui_kit::{
        AppContext as _, Bounds, Entity, SharedString, WindowBounds, WindowOptions,
        component::{ActiveTheme as _, Theme, ThemeMode},
        px, size,
    };
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    use std::sync::Arc;
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[test]
    fn native_thread_challenge_current_exact_callback_pauses_only_local_account() {
        for mode in 0..8u8 {
            std::thread::Builder::new()
                .name(format!("native-thread-challenge-{mode}"))
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise_thread_challenge(mode))
                .unwrap()
                .join()
                .unwrap();
        }
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    fn exercise_thread_challenge(mode: u8) {
        use super::NavigationMode;
        use conclave::{
            Error,
            active_route::{RouteUse, WorkerRoutePin},
            schedule::Schedule,
        };
        use gpui_kit::test::TestWindowExt;
        use std::{
            cell::RefCell,
            rc::Rc,
            sync::atomic::{AtomicBool, Ordering},
        };
        let (mut data, one, two) = fixture();
        let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        proxy.set_nonblocking(true).unwrap();
        for a in &mut data.accounts {
            a.proxy = Some(format!("http://{}", proxy.local_addr().unwrap()));
        }
        let now = conclave::now_ms();
        let sid = data
            .add_schedule(
                Schedule::new(
                    data.account(one).unwrap().clone(),
                    "future",
                    "synthetic",
                    now,
                    120,
                    Some(120),
                )
                .unwrap(),
            )
            .unwrap();
        let other = data
            .add_schedule(
                Schedule::new(
                    data.account(two).unwrap().clone(),
                    "other",
                    "synthetic",
                    now,
                    120,
                    Some(120),
                )
                .unwrap(),
            )
            .unwrap();
        let schedules_before = data.schedules.clone();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        store.save(&data).unwrap();
        let cell = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = cell.clone();
        let mut app = gpui_kit::HeadlessAppContext::with_platform(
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
                        size: if mode == 0 {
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
                    *capture.borrow_mut() = Some(view.clone());
                    view
                },
            )
        });
        app.run_until_parked();
        let handle = app.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        app.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate_inner_with_mode(
                    Selection::Account(one),
                    false,
                    NavigationMode::LocalHistory,
                    w,
                    cx,
                );
                v.dot_pane = DotPane::Native;
                v.stop_dot_watch();
                v.set_group_watch(None);
                v.credentials
                    .set(one, "synthetic-native-thread-token".into())
                    .unwrap();
                let pin = WorkerRoutePin::capture(&v.data, &v.credentials, one, RouteUse::Direct)
                    .unwrap();
                let flag = v.native_register_lease(one, pin.cancellation());
                let view_generation = v.native.view_generation;
                let credential_generation = v.credentials.generation(one);
                let replacement = Arc::new(AtomicBool::new(false));
                v.status = "unchanged fixture status".into();
                match mode {
                    3 => {
                        v.native.view_generation = Id::new_v4();
                    }
                    4 => {
                        v.native_register_lease(one, replacement.clone());
                    }
                    5 => {
                        flag.store(true, Ordering::Release);
                    }
                    6 => {
                        let mut newer = v.data.clone();
                        newer
                            .accounts
                            .iter_mut()
                            .find(|a| a.id == two)
                            .unwrap()
                            .name = "newer fixture".into();
                        v.store.save(&newer).unwrap();
                    }
                    7 => {
                        v.credentials
                            .set(one, "synthetic-rotated-token".into())
                            .unwrap();
                    }
                    _ => {}
                }
                let raw = std::fs::read(&path).unwrap();
                // Actual GUI callback, with a synthetic typed transport result.
                // Core WebSocket loopback tests cover exact marker classification.
                // This fixture never constructs an Adapter or contacts any server.
                v.finish_native_thread_operation(
                    &pin,
                    view_generation,
                    credential_generation,
                    Err(if mode == 2 {
                        Error::Http(403)
                    } else {
                        Error::DotChallenge
                    }),
                    cx,
                );
                assert!(v.native.observed.is_none());
                assert!(v.native.selected.is_none());
                assert!(v.data.messages(one).is_empty() && v.data.messages(two).is_empty());
                assert!(v.data.native_journal.records().is_empty());
                assert!(!v.dot_challenge_holds.blocks_automatic(two));
                assert_eq!(
                    v.data.schedules.iter().find(|s| s.id == other),
                    schedules_before.iter().find(|s| s.id == other)
                );
                if mode <= 1 {
                    assert!(v.dot_challenge_holds.blocks_automatic(one));
                    assert!(!v.dot_challenge_holds.schedule_pause_pending(one));
                    assert!(
                        v.data
                            .schedules
                            .iter()
                            .find(|s| s.id == sid)
                            .unwrap()
                            .next_at_ms
                            .is_none()
                    );
                    assert!(v.status.contains("No retry"));
                    let disk: Snapshot =
                        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                    assert_eq!(disk.schedules, v.data.schedules);
                } else if mode == 6 {
                    assert!(v.dot_challenge_holds.blocks_automatic(one));
                    assert!(v.dot_challenge_holds.schedule_pause_pending(one));
                    assert!(v.status.contains("before closing or restarting Conclave"));
                    assert_eq!(v.data.schedules, schedules_before);
                    assert_eq!(std::fs::read(&path).unwrap(), raw);
                } else {
                    assert!(!v.dot_challenge_holds.blocks_schedule(one));
                    assert_eq!(v.data.schedules, schedules_before);
                    assert_eq!(std::fs::read(&path).unwrap(), raw);
                    if matches!(mode, 3 | 4 | 7) {
                        assert_eq!(v.status, "unchanged fixture status");
                    }
                }
                if mode == 4 {
                    assert!(v.native_lease_matches(one, &replacement));
                    assert!(!replacement.load(Ordering::Acquire));
                } else {
                    assert!(v.busy.is_empty() && v.native.jobs.is_empty());
                }
                v.credentials.remove(one);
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
        assert_eq!(
            proxy.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
    fn fixture() -> (Snapshot, Id, Id) {
        let mut state = Snapshot::default();
        let mut ids = vec![];
        for n in ["one", "two"] {
            let mut a = Account::new(n, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("profile-{n}"));
            a.remote_room = Some(format!("room-{n}"));
            ids.push(a.id);
            state.add_account(a).unwrap();
        }
        (state, ids[0], ids[1])
    }
    #[test]
    fn native_target_is_explicit_and_route_bound() {
        let (mut state, one, two) = fixture();
        let a = supported_account(&state, one).unwrap();
        let b = supported_account(&state, two).unwrap();
        let target = NativeThreadTarget::new(&a, "native-one").unwrap();
        let pinned = (a.clone(), target.clone());
        assert_eq!(
            reviewed_target(&a, "native-one", Some(&pinned)).unwrap(),
            target
        );
        assert!(reviewed_target(&a, "native-other", Some(&pinned)).is_err());
        assert!(reviewed_target(&b, "native-one", Some(&pinned)).is_err());
        assert!(reviewed_target(&a, "room-one", Some(&pinned)).is_err());
        assert!(reviewed_target(&a, "native-one", None).is_err());
        state
            .create_owned_room("fixture group", vec![one], RoomMode::Manual)
            .unwrap();
        assert!(supported_account(&state, one).is_err());
        assert!(supported_account(&state, two).is_ok());
    }
    fn record(
        state: &mut Snapshot,
        a: &Account,
        thread: &str,
        terminal: NativeState,
        now: u64,
    ) -> Id {
        let claim = state
            .native_journal
            .claim(
                a,
                thread,
                NativeMode::ExistingThread,
                "fixture-model",
                "medium",
                "synthetic prompt",
                now,
            )
            .unwrap();
        let id = claim.id();
        let target = claim.draft().target();
        let turn = id.to_string();
        state
            .native_journal
            .event(
                id,
                target,
                NativeTurnEvent::Accepted {
                    turn_id: turn.clone(),
                },
                now + 1,
            )
            .unwrap();
        if terminal == NativeState::Completed {
            state
                .native_journal
                .finish(
                    id,
                    target,
                    Ok(NativeTurnObservation {
                        target: target.clone(),
                        turn_id: turn,
                        messages: vec![NativeMessageObservation {
                            item_id: "fixture-message".into(),
                            text: "synthetic observed answer".into(),
                        }],
                        tools: vec![NativeToolObservation {
                            item_id: "fixture-tool".into(),
                            name: "fixture read-only observation".into(),
                            completed: true,
                        }],
                    }),
                    now + 2,
                )
                .unwrap();
        } else if terminal == NativeState::Unknown {
            state
                .native_journal
                .finish(id, target, Err(conclave::Error::Transport), now + 2)
                .unwrap();
        }
        id
    }
    #[test]
    fn journal_scope_filters_pages_and_exact_removal_review() {
        let (mut state, one, two) = fixture();
        let a = state.account(one).unwrap().clone();
        let b = state.account(two).unwrap().clone();
        let completed = record(&mut state, &a, "native-one", NativeState::Completed, 10);
        let unknown = record(&mut state, &a, "native-one", NativeState::Unknown, 20);
        let other_thread = record(&mut state, &a, "native-other", NativeState::Completed, 30);
        let foreign = record(&mut state, &b, "native-one", NativeState::Completed, 40);
        for n in 0..JOURNAL_PAGE_SIZE {
            record(
                &mut state,
                &a,
                "native-one",
                NativeState::Completed,
                50 + n as u64 * 3,
            );
        }
        let threads = journal_threads(&state, one);
        assert_eq!(threads.len(), 2);
        assert_eq!(threads[0].thread, "native-one");
        assert_eq!(threads[0].counts.total(), JOURNAL_PAGE_SIZE + 2);
        let page = journal_page(&state, one, "native-one", JournalFilter::All, 0);
        assert_eq!(page.rows.len(), JOURNAL_PAGE_SIZE);
        assert_eq!(page.counts.terminal, JOURNAL_PAGE_SIZE + 1);
        assert_eq!(page.counts.unknown, 1);
        assert!(
            page.rows
                .iter()
                .all(|r| r.account() == one && r.thread() == "native-one")
        );
        let older = journal_page(&state, one, "native-one", JournalFilter::All, 9999);
        assert_eq!(older.page, 1);
        assert_eq!(
            older.rows.iter().map(|r| r.id()).collect::<Vec<_>>(),
            vec![unknown, completed]
        );
        let unknown_page = journal_page(&state, one, "native-one", JournalFilter::Unknown, 0);
        assert_eq!(unknown_page.rows[0].id(), unknown);
        let target = NativeThreadTarget::new(&a, "native-one").unwrap();
        let generation = Id::new_v4();
        assert!(prepare_removal(&state, &a, &target, other_thread, generation).is_err());
        assert!(prepare_removal(&state, &a, &target, foreign, generation).is_err());
        let review = prepare_removal(&state, &a, &target, unknown, generation).unwrap();
        assert_eq!(
            state.native_journal.get(unknown).unwrap().state(),
            NativeState::Unknown
        );
        assert!(removal_candidate(&state, &review, &a, &target, Id::new_v4()).is_err());
        let mut changed = a.clone();
        changed.name = "changed account metadata".into();
        assert!(removal_candidate(&state, &review, &changed, &target, generation).is_err());
        let candidate = removal_candidate(&state, &review, &a, &target, generation).unwrap();
        assert!(candidate.native_journal.get(unknown).is_err());
        assert!(candidate.native_journal.get(completed).is_ok());
        assert!(candidate.native_journal.get(other_thread).is_ok());
        assert!(candidate.native_journal.get(foreign).is_ok());
        assert!(
            state.native_journal.get(unknown).is_ok(),
            "review and candidate do not mutate original"
        );
        let active = record(&mut state, &a, "native-one", NativeState::Accepted, 100);
        let active_page = journal_page(&state, one, "native-one", JournalFilter::Active, 0);
        assert_eq!(active_page.rows[0].id(), active);
        assert_eq!(active_page.counts.accepted, 1);
        assert!(prepare_removal(&state, &a, &target, active, generation).is_err());
        assert!(
            removal_candidate(&state, &review, &a, &target, generation).is_err(),
            "busy native account is not locally removed"
        );
    }
    #[test]
    fn native_stop_status_evidence_is_not_inferred_from_local_intent() {
        use super::stop_status_label;
        use conclave::dot_native_journal::InterruptProgress as P;
        assert_eq!(
            stop_status_label(NativeState::Claimed, P::None, false, false),
            None
        );
        assert!(
            stop_status_label(NativeState::Claimed, P::None, true, true)
                .unwrap()
                .contains("Local stop requested")
        );
        assert!(
            stop_status_label(NativeState::Accepted, P::None, false, true)
                .unwrap()
                .contains("no explicit stop request")
        );
        assert!(
            stop_status_label(NativeState::Accepted, P::RequestSent, true, true)
                .unwrap()
                .contains("acknowledgement and terminal result not confirmed")
        );
        assert!(
            stop_status_label(NativeState::Accepted, P::Acknowledged, true, true)
                .unwrap()
                .contains("terminal result not confirmed")
        );
        assert!(
            stop_status_label(NativeState::Unknown, P::Acknowledged, false, false)
                .unwrap()
                .contains("stop not confirmed")
        );
        assert!(
            stop_status_label(NativeState::Unknown, P::None, false, false)
                .unwrap()
                .contains("no remote interruption evidence")
        );
        assert!(
            stop_status_label(
                NativeState::Interrupted,
                P::ConfirmedInterrupted,
                false,
                false
            )
            .unwrap()
            .contains("interruption confirmed")
        );
        assert!(
            stop_status_label(
                NativeState::RemoteCompletedWithoutResult,
                P::RemoteCompleted,
                false,
                false
            )
            .unwrap()
            .contains("not an interruption")
        );
        assert!(
            stop_status_label(NativeState::RemoteFailed, P::RemoteFailed, false, false)
                .unwrap()
                .contains("not an interruption")
        );
        assert_eq!(
            stop_status_label(NativeState::Completed, P::None, false, false),
            None
        );
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[::core::prelude::v1::test]
    fn native_completion_notice_backend_only_remote_terminal_generic_payloads() {
        let mut cx = gpui::TestAppContext::single();
        cx.update(|app| {
            app.set_app_identity(super::super::live_notices::APP_ID, "Conclave");
            assert!(app.active_window().is_none());
            for state in [
                NativeState::Claimed,
                NativeState::Accepted,
                NativeState::Unknown,
                NativeState::Completed,
                NativeState::Interrupted,
                NativeState::RemoteCompletedWithoutResult,
                NativeState::RemoteFailed,
            ] {
                super::request_native_completion_notice(state, app);
            }
        });
        // The actual test platform focused-window route suppresses even a
        // terminal result; no later replay is scheduled by this function.
        cx.add_empty_window().update(|window, app| {
            window.activate_window();
            assert!(app.active_window().is_some());
            super::request_native_completion_notice(NativeState::Completed, app);
        });
        let observed = cx.shown_system_notifications();
        let expected = [
            NativeState::Completed,
            NativeState::Interrupted,
            NativeState::RemoteCompletedWithoutResult,
            NativeState::RemoteFailed,
        ]
        .into_iter()
        .map(|state| super::native_completion_notice(state).unwrap())
        .collect::<Vec<_>>();
        assert_eq!(observed, expected);
        assert!(observed.iter().all(|notice| notice.actions.is_empty()
            && notice.title.as_ref() == "Conclave"
            && notice.tag.as_ref() == "conclave-native-turn"));
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[test]
    fn native_exact_stop_offscreen_fixture() {
        std::thread::Builder::new()
            .name("native-exact-stop-fixture".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise_native_exact_stop)
            .unwrap()
            .join()
            .unwrap();
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    fn exercise_native_exact_stop() {
        use super::stop_status_label;
        use conclave::{
            dot_native::NativeInterruptStatus as S, dot_native_commit::NativeClaimSpec,
            dot_native_journal::InterruptProgress as P,
        };
        use gpui_kit::test::TestWindowExt;
        use std::{cell::RefCell, rc::Rc, sync::atomic::Ordering};
        let (mut data, one, _) = fixture();
        let a = data.account(one).unwrap().clone();
        let other = record(&mut data, &a, "native-other", NativeState::Completed, 5);
        let worker = record(&mut data, &a, "native-worker", NativeState::Accepted, 10);
        let target = NativeThreadTarget::new(&a, "native-worker").unwrap();
        let remote = data
            .native_journal
            .get(worker)
            .unwrap()
            .remote_turn_id()
            .unwrap()
            .to_owned();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        store.save(&data).unwrap();
        let cell = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = cell.clone();
        let mut cx = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        cx.update(|cx| Theme::change(ThemeMode::Light, None, cx));
        let opening = cx.update(move |cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(px(1400.), px(1000.)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |window, cx| {
                    let view = cx.new(move |cx| View::new(store, data, window, cx));
                    *capture.borrow_mut() = Some(view.clone());
                    view
                },
            )
        });
        cx.run_until_parked();
        let handle = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        let button = |id: Id| SharedString::from(format!("native-stop-turn-{id}"));
        let watch = |id: Id| SharedString::from(format!("native-watch-turn-{id}"));
        let status = |id: Id| SharedString::from(format!("native-interrupt-status-{id}"));
        let mut unknown_id = None;
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click(SharedString::from(format!("account-{one}")), cx);
            let flag = view.update(cx, |v, _cx| {
                // In-memory fixture credential only, installed after selecting
                // the account; no Adapter is constructed in this fixture.
                v.credentials
                    .set(one, "fixture-not-a-real-token".into())
                    .unwrap();
                v.native_begin_turn_lease(
                    &a,
                    worker,
                    target.clone(),
                    Arc::new(std::sync::atomic::AtomicBool::new(false)),
                )
            });
            w.render_frame(cx);
            // Calpico generic Stop cannot cross into the Native turn.
            assert!(w.try_find("stop").is_none());
            assert!(w.try_find("native-open-from-chat").is_some());
            view.update(cx, |v, cx| v.stop(one, cx));
            assert!(!flag.load(Ordering::Acquire));
            w.click("native-open-from-chat", cx);
            w.render_frame(cx);
            let index = super::journal_threads(&view.read(cx).data, one)
                .iter()
                .position(|t| t.thread == "native-other")
                .unwrap();
            w.click(
                SharedString::from(format!("native-index-select-{index}")),
                cx,
            );
            w.render_frame(cx);
            assert_eq!(
                view.read(cx).native.selected.as_ref().unwrap().1.thread(),
                "native-other"
            );
            assert!(w.try_find(button(worker)).is_none());
            view.update(cx, |v, cx| v.native_stop_turn(one, worker, cx));
            assert!(!flag.load(Ordering::Acquire));
            assert!(view.read(cx).native_lease_matches(one, &flag));
            // Explicitly navigate to the pinned worker journal, then stop its
            // exact row. No Adapter was created; this only flips the lease.
            w.click("native-open-worker-journal", cx);
            w.render_frame(cx);
            assert_eq!(
                view.read(cx).native.selected.as_ref().unwrap().1.thread(),
                "native-worker"
            );
            assert!(w.try_find(button(worker)).is_some());
            let stale_action = view.update(cx, |v, cx| {
                v.native_watch_action(one, v.data.native_journal.get(worker).unwrap(), cx)
                    .unwrap()
            });
            assert_eq!(w.find(watch(worker)).label(), Some("Notify when finished"));
            w.click(watch(worker), cx);
            w.render_frame(cx);
            assert!(view.read(cx).native.completion_watch.is_some());
            assert_eq!(
                w.find(watch(worker)).label(),
                Some("Cancel completion notice")
            );
            // Replayed arm cannot toggle a newer watch off.
            view.update(cx, |v, cx| v.native_toggle_watch(&stale_action, cx));
            assert!(view.read(cx).native.completion_watch.is_some());
            w.click(watch(worker), cx);
            assert!(view.read(cx).native.completion_watch.is_none());
            w.render_frame(cx);
            w.click(watch(worker), cx);
            assert!(view.read(cx).native.completion_watch.is_some());
            // Switching the exact local native thread disarms; the old action
            // cannot resurrect the watch even after returning to the worker.
            view.update(cx, |v, cx| {
                v.native_select_journal_thread(one, "native-other".into(), w, cx)
            });
            assert!(view.read(cx).native.completion_watch.is_none());
            view.update(cx, |v, cx| {
                v.native_select_journal_thread(one, "native-worker".into(), w, cx)
            });
            view.update(cx, |v, cx| v.native_toggle_watch(&stale_action, cx));
            assert!(view.read(cx).native.completion_watch.is_none());
            w.render_frame(cx);
            w.click(watch(worker), cx);
            assert!(view.read(cx).native.completion_watch.is_some());
            w.click(button(worker), cx);
            w.render_frame(cx);
            assert!(flag.load(Ordering::Acquire));
            view.update(cx, |v, _| {
                // A user Stop may still yield exact remote interrupt or
                // terminal evidence. Cancellation is not stale identity.
                assert!(v.native_turn_route_current(&a, worker, &target, &flag));
                assert!(!v.native_turn_route_current(
                    &a,
                    worker,
                    &target,
                    &Arc::new(std::sync::atomic::AtomicBool::new(false))
                ));
                let previous = v.credentials.clone();
                v.credentials
                    .set(one, "replacement-synthetic-only".into())
                    .unwrap();
                assert!(!v.native_turn_route_current(&a, worker, &target, &flag));
                // Fixture restores exact previous in-memory map so the
                // original real native journal assertions below continue.
                v.credentials = previous;
                assert!(v.native_turn_route_current(&a, worker, &target, &flag));
            });
            {
                let v = view.read(cx);
                let l = v.native.turn_leases.get(&one).unwrap();
                assert!(l.local_requested);
                assert_eq!(l.record, worker);
                assert_eq!(l.target, target);
                let row = v.data.native_journal.get(worker).unwrap();
                assert_eq!(row.state(), NativeState::Accepted);
                assert_eq!(row.interrupt(), P::None);
                assert!(
                    stop_status_label(row.state(), row.interrupt(), l.local_requested, true)
                        .unwrap()
                        .contains("Local stop requested")
                );
            }
            assert!(w.try_find(status(worker)).is_some());
            // Each remote step is a synthetic exact event through the actual
            // durable API, not inferred from clicking the local stop control.
            for (step, progress) in [
                (S::RequestSent, P::RequestSent),
                (S::Acknowledged, P::Acknowledged),
            ] {
                view.update(cx, |v, cx| {
                    v.store
                        .commit_native_event(
                            &mut v.data,
                            &a,
                            worker,
                            &target,
                            NativeTurnEvent::InterruptStatus {
                                turn_id: remote.clone(),
                                status: step,
                            },
                            20,
                        )
                        .unwrap();
                    v.native_watch_after_commit(
                        &a,
                        worker,
                        &target,
                        &flag,
                        NativeState::Accepted,
                        cx,
                    );
                    assert!(
                        v.native.completion_watch.is_some(),
                        "ACK/active state must not consume"
                    );
                });
                w.render_frame(cx);
                let v = view.read(cx);
                let row = v.data.native_journal.get(worker).unwrap();
                assert_eq!(row.state(), NativeState::Accepted);
                assert_eq!(row.interrupt(), progress);
                assert!(
                    stop_status_label(row.state(), row.interrupt(), true, true)
                        .unwrap()
                        .contains("not confirmed")
                );
                assert!(w.try_find(status(worker)).is_some());
            }
            view.update(cx, |v, cx| {
                v.store
                    .commit_native_event(
                        &mut v.data,
                        &a,
                        worker,
                        &target,
                        NativeTurnEvent::InterruptStatus {
                            turn_id: remote.clone(),
                            status: S::ConfirmedInterrupted,
                        },
                        21,
                    )
                    .unwrap();
                // Wrong callback cannot consume a real current watch; the
                // exact worker then consumes once after durable transition.
                v.native_watch_after_commit(
                    &a,
                    worker,
                    &target,
                    &Arc::new(std::sync::atomic::AtomicBool::new(false)),
                    NativeState::Accepted,
                    cx,
                );
                assert!(v.native.completion_watch.is_some());
                v.native_watch_after_commit(&a, worker, &target, &flag, NativeState::Accepted, cx);
                assert!(v.native.completion_watch.is_none());
                v.native_watch_after_commit(&a, worker, &target, &flag, NativeState::Accepted, cx);
                assert!(v.native.completion_watch.is_none());
            });
            w.render_frame(cx);
            assert_eq!(
                view.read(cx)
                    .data
                    .native_journal
                    .get(worker)
                    .unwrap()
                    .state(),
                NativeState::Interrupted
            );
            assert!(w.try_find(status(worker)).is_some());
            assert!(
                w.try_find(button(worker)).is_none(),
                "terminal row cannot stop"
            );
            view.update(cx, |v, _cx| {
                v.store
                    .commit_native_finish(
                        &mut v.data,
                        &a,
                        worker,
                        &target,
                        Err(conclave::Error::Cancelled),
                        22,
                    )
                    .unwrap();
                v.native_end_lease(one, &flag);
            });
            // A second explicit local stop, remote acknowledgement only,
            // then lost terminal outcome remains Unknown in the journal.
            let (second, second_target, second_flag) = view.update(cx, |v, _cx| {
                let claim = v
                    .store
                    .claim_native_turn(
                        &mut v.data,
                        NativeClaimSpec {
                            account: &a,
                            thread: "native-worker",
                            mode: NativeMode::ExistingThread,
                            model: "m",
                            effort: "medium",
                            prompt: "second fixture",
                        },
                        30,
                    )
                    .unwrap();
                let id = claim.id();
                let target = claim.draft().target().clone();
                v.store
                    .commit_native_event(
                        &mut v.data,
                        &a,
                        id,
                        &target,
                        NativeTurnEvent::Accepted {
                            turn_id: "second-remote".into(),
                        },
                        31,
                    )
                    .unwrap();
                let flag = v.native_begin_turn_lease(
                    &a,
                    id,
                    target.clone(),
                    Arc::new(std::sync::atomic::AtomicBool::new(false)),
                );
                (id, target, flag)
            });
            unknown_id = Some(second);
            w.render_frame(cx);
            w.click(watch(second), cx);
            assert!(view.read(cx).native.completion_watch.is_some());
            w.click(button(second), cx);
            assert!(second_flag.load(Ordering::Acquire));
            view.update(cx, |v, cx| {
                for step in [S::RequestSent, S::Acknowledged] {
                    v.store
                        .commit_native_event(
                            &mut v.data,
                            &a,
                            second,
                            &second_target,
                            NativeTurnEvent::InterruptStatus {
                                turn_id: "second-remote".into(),
                                status: step,
                            },
                            32,
                        )
                        .unwrap();
                }
                v.store
                    .mark_native_unknown(&mut v.data, second, &second_target, 33)
                    .unwrap();
                v.native_watch_after_commit(
                    &a,
                    second,
                    &second_target,
                    &second_flag,
                    NativeState::Accepted,
                    cx,
                );
                assert!(
                    v.native.completion_watch.is_none(),
                    "unknown retires silently"
                );
                v.native_end_lease(one, &second_flag);
                // Remove the explicit synthetic credential before the original
                // fixture's end-of-lifecycle credential assertion.
                v.credentials.remove(one);
            });
            w.render_frame(cx);
            let v = view.read(cx);
            let row = v.data.native_journal.get(second).unwrap();
            assert_eq!(row.state(), NativeState::Unknown);
            assert_eq!(row.interrupt(), P::Acknowledged);
            assert!(
                stop_status_label(row.state(), row.interrupt(), false, false)
                    .unwrap()
                    .contains("stop not confirmed")
            );
            assert!(w.try_find(status(second)).is_some());
            assert!(w.try_find(button(second)).is_none());
            assert!(v.data.native_journal.get(other).is_ok());
            assert_eq!(
                v.data.native_journal.get(worker).unwrap().state(),
                NativeState::Interrupted
            );
            assert!(v.native.jobs.is_empty());
            assert!(v.native.turn_leases.is_empty());
            assert!(v.credentials.get(one).is_none());
            assert!(v.data.schedules.is_empty());
        })
        .unwrap();
        cx.run_until_parked();
        let state: Snapshot = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(
            state.native_journal.get(worker).unwrap().state(),
            NativeState::Interrupted
        );
        assert_eq!(
            state
                .native_journal
                .get(unknown_id.unwrap())
                .unwrap()
                .state(),
            NativeState::Unknown
        );
        assert_eq!(
            state
                .native_journal
                .get(unknown_id.unwrap())
                .unwrap()
                .interrupt(),
            P::Acknowledged
        );
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[::core::prelude::v1::test]
    fn native_read_full_completed_item_offscreen_fixture() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            std::thread::Builder::new()
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise_native_read_full(width, height))
                .unwrap()
                .join()
                .unwrap();
        }
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    fn exercise_native_read_full(width: f32, height: f32) {
        use gpui_kit::{ScrollDelta, base::test_support::texts, point, test::TestWindowExt};
        use std::{cell::RefCell, rc::Rc};
        let (mut data, one, two) = fixture();
        let account = data.account(one).unwrap().clone();
        let text = format!("{}\nEXACT END Ω", "Local item line. ".repeat(300));
        let claim = data
            .native_journal
            .claim(
                &account,
                "fixture-full-item",
                NativeMode::ExistingThread,
                "fixture-model",
                "medium",
                "PROMPT NOT PART OF ITEM",
                10,
            )
            .unwrap();
        let rid = claim.id();
        let target = claim.draft().target();
        let turn = rid.to_string();
        data.native_journal
            .event(
                rid,
                target,
                NativeTurnEvent::Accepted {
                    turn_id: turn.clone(),
                },
                11,
            )
            .unwrap();
        data.native_journal
            .finish(
                rid,
                target,
                Ok(NativeTurnObservation {
                    target: target.clone(),
                    turn_id: turn,
                    messages: vec![
                        NativeMessageObservation {
                            item_id: "fixture-full".into(),
                            text: text.clone(),
                        },
                        NativeMessageObservation {
                            item_id: "fixture-adjacent".into(),
                            text: "ADJACENT ITEM NOT PART OF READER".into(),
                        },
                    ],
                    tools: vec![],
                }),
                12,
            )
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        store.save(&data).unwrap();
        let baseline = std::fs::read(&path).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
        let mut cx = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        let opening = cx.update(move |cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(px(width), px(height)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |w, cx| {
                    let v = cx.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        cx.run_until_parked();
        let window = cx.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate(Selection::Account(one), w, cx);
                assert!(v.open_inspector_pane(one, DotPane::Native, w, cx));
            });
            w.render_frame(cx);
            w.click("native-index-select-0", cx);
        })
        .unwrap();
        cx.run_until_parked();
        let (old, old_handle, old_nonce) = cx
            .update_window(window, |_, w, cx| {
                w.render_frame(cx);
                let read = SharedString::from(format!("native-item-read-{rid}-fixture-full"));
                for _ in 0..12 {
                    if w.try_find(read.clone()).is_some_and(|r| r.visible()) {
                        break;
                    }
                    w.scroll(
                        "native-journal",
                        ScrollDelta::Pixels(point(px(0.), px(-160.))),
                        cx,
                    );
                }
                assert!(w.find(read.clone()).visible());
                assert!(
                    w.try_find(SharedString::from(format!(
                        "native-item-copy-{rid}-fixture-full"
                    )))
                    .is_none()
                );
                assert!(
                    w.try_find(SharedString::from(format!(
                        "native-item-read-{rid}-fixture-adjacent"
                    )))
                    .is_none()
                );
                let pin = view.update(cx, |v, cx| super::NativeItemReadPin {
                    row: v
                        .native_journal_row_pin(one, v.data.native_journal.get(rid).unwrap(), 0, cx)
                        .unwrap(),
                    view_nonce: v.native.item_page_nonce,
                    item_page: 0,
                    item_id: "fixture-full".into(),
                });
                assert_eq!(
                    view.read(cx).native_current_item_text(&pin, cx),
                    Some(text.as_str())
                );
                w.click(read, cx);
                w.render_frame(cx);
                assert!(w.find("native-item-reader").visible());
                assert!(texts(w).iter().any(|t| t.text() == text.as_str()));
                assert!(w.find("native-item-reader-scroll").visible());
                let (old_handle, old_nonce) = {
                    let open = view.read(cx).native.item_reader.as_ref().unwrap();
                    (open.handle, open.nonce)
                };
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("SENTINEL".into()));
                w.click("native-item-reader-copy", cx);
                assert_eq!(
                    cx.read_from_clipboard().and_then(|c| c.text()).as_deref(),
                    Some(text.as_str())
                );
                w.click("native-item-reader-close", cx);
                assert!(view.read(cx).native.item_reader.is_none());
                (pin, old_handle, old_nonce)
            })
            .unwrap();
        cx.advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                assert!(!v.native_copy_item_reader(old_handle, old_nonce, w, cx));
                assert!(v.native_open_item_reader(&old, w, cx));
            });
            w.render_frame(cx);
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("NEW SENTINEL".into()));
            view.update(cx, |v, cx| {
                assert!(!v.native_copy_item_reader(old_handle, old_nonce, w, cx))
            });
            assert_eq!(
                cx.read_from_clipboard().and_then(|c| c.text()).as_deref(),
                Some("NEW SENTINEL")
            );
            w.click("native-item-reader-copy", cx);
            assert_eq!(
                cx.read_from_clipboard().and_then(|c| c.text()).as_deref(),
                Some(text.as_str())
            );
            w.click("native-item-reader-close", cx);
        })
        .unwrap();
        cx.advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.native_set_journal_filter(JournalFilter::Terminal, cx);
                v.native_set_journal_filter(JournalFilter::All, cx);
                assert!(!v.native_open_item_reader(&old, w, cx));
                let fresh = super::NativeItemReadPin {
                    view_nonce: v.native.item_page_nonce,
                    ..old.clone()
                };
                assert_eq!(v.native_current_item_text(&fresh, cx), Some(text.as_str()));
                v.navigate(Selection::Account(two), w, cx);
                assert!(!v.native_open_item_reader(&fresh, w, cx));
                assert!(v.credentials.is_empty() && v.native.jobs.is_empty());
            });
            w.render_frame(cx);
            assert!(w.try_find("native-item-reader").is_none());
        })
        .unwrap();
        assert_eq!(std::fs::read(path).unwrap(), baseline);
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[::core::prelude::v1::test]
    fn native_completed_item_pages_are_explicit_and_reader_pinned() {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise_native_item_pages)
            .unwrap()
            .join()
            .unwrap();
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    fn exercise_native_item_pages() {
        use gpui_kit::{ScrollDelta, base::test_support::texts, point, test::TestWindowExt};
        use std::{cell::RefCell, rc::Rc};
        let (mut data, one, _) = fixture();
        let account = data.account(one).unwrap().clone();
        let first = format!("{} FIRST", "Fixture first. ".repeat(320));
        let last = format!("{} LAST Ω", "Fixture last. ".repeat(320));
        let claim = data
            .native_journal
            .claim(
                &account,
                "fixture-item-pages",
                NativeMode::ExistingThread,
                "fixture-model",
                "medium",
                "local prompt",
                10,
            )
            .unwrap();
        let rid = claim.id();
        let target = claim.draft().target();
        let turn = rid.to_string();
        data.native_journal
            .event(
                rid,
                target,
                NativeTurnEvent::Accepted {
                    turn_id: turn.clone(),
                },
                11,
            )
            .unwrap();
        let messages = (0..18)
            .map(|index| NativeMessageObservation {
                item_id: format!("fixture-{index}"),
                text: match index {
                    0 => first.clone(),
                    16 => last.clone(),
                    _ => format!("Item {index}"),
                },
            })
            .collect();
        data.native_journal
            .finish(
                rid,
                target,
                Ok(NativeTurnObservation {
                    target: target.clone(),
                    turn_id: turn,
                    messages,
                    tools: vec![],
                }),
                12,
            )
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        store.save(&data).unwrap();
        let baseline = std::fs::read(&path).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
        let mut cx = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        let opening = cx.update(move |cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(px(1024.), px(768.)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |w, cx| {
                    let v = cx.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        cx.run_until_parked();
        let window = cx.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate(Selection::Account(one), w, cx);
                assert!(v.open_inspector_pane(one, DotPane::Native, w, cx));
            });
            w.render_frame(cx);
            w.click("native-index-select-0", cx);
        })
        .unwrap();
        cx.run_until_parked();
        let (old, action) = cx
            .update_window(window, |_, w, cx| {
                w.render_frame(cx);
                let next = SharedString::from(format!("native-item-next-{rid}"));
                let previous = SharedString::from(format!("native-item-prev-{rid}"));
                let row = |i| SharedString::from(format!("native-item-row-{rid}-fixture-{i}"));
                for _ in 0..12 {
                    if w.try_find(next.clone()).is_some_and(|r| r.visible()) {
                        break;
                    }
                    w.scroll(
                        "native-journal",
                        ScrollDelta::Pixels(point(px(0.), px(-160.))),
                        cx,
                    );
                }
                assert!(w.find(next.clone()).visible());
                assert_eq!(w.find(previous.clone()).disabled(), Some(true));
                assert!(w.try_find(row(0)).is_some() && w.try_find(row(15)).is_some());
                assert!(w.try_find(row(16)).is_none());
                let pin = view.update(cx, |v, cx| {
                    v.native_journal_row_pin(one, v.data.native_journal.get(rid).unwrap(), 0, cx)
                        .unwrap()
                });
                let old = super::NativeItemReadPin {
                    row: pin.clone(),
                    view_nonce: view.read(cx).native.item_page_nonce,
                    item_page: 0,
                    item_id: "fixture-0".into(),
                };
                let action = super::NativeItemPageAction {
                    row: pin,
                    nonce: old.view_nonce,
                    expected_page: 0,
                };
                let old_short = super::NativeItemReadPin {
                    item_id: "fixture-1".into(),
                    ..old.clone()
                };
                assert_eq!(
                    view.read(cx).native_resolve_item_text(&old_short, cx),
                    Some("Item 1")
                );
                assert_eq!(
                    view.read(cx).native_current_item_text(&old, cx),
                    Some(first.as_str())
                );
                w.click(next.clone(), cx);
                w.render_frame(cx);
                assert!(w.try_find(row(0)).is_none() && w.try_find(row(15)).is_none());
                assert!(w.try_find(row(16)).is_some() && w.try_find(row(17)).is_some());
                assert_eq!(w.find(next.clone()).disabled(), Some(true));
                // GPUI's observed accessibility snapshot records the
                // disabled bit only when set (enabled = None). The actual
                // Previous pointer click below additionally proves activation.
                assert_eq!(w.find(previous).disabled(), None);
                view.update(cx, |v, cx| {
                    assert!(!v.native_change_item_page(&action, 1, w, cx));
                    assert!(!v.native_open_item_reader(&old, w, cx));
                    assert!(!v.native_copy_short_item(&old_short, w, cx));
                });
                let read = SharedString::from(format!("native-item-read-{rid}-fixture-16"));
                for _ in 0..12 {
                    if w.try_find(read.clone()).is_some_and(|r| r.visible()) {
                        break;
                    }
                    w.scroll(
                        "native-journal",
                        ScrollDelta::Pixels(point(px(0.), px(-160.))),
                        cx,
                    );
                }
                assert!(w.find(read.clone()).visible());
                w.click(read, cx);
                w.render_frame(cx);
                assert!(w.find("native-item-reader").visible());
                assert!(texts(w).iter().any(|t| t.text() == last.as_str()));
                w.click("native-item-reader-copy", cx);
                assert_eq!(
                    cx.read_from_clipboard().and_then(|c| c.text()).as_deref(),
                    Some(last.as_str())
                );
                w.click("native-item-reader-close", cx);
                (old, action)
            })
            .unwrap();
        cx.advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            let previous = SharedString::from(format!("native-item-prev-{rid}"));
            for _ in 0..12 {
                if w.try_find(previous.clone()).is_some_and(|r| r.visible()) {
                    break;
                }
                w.scroll(
                    "native-journal",
                    ScrollDelta::Pixels(point(px(0.), px(160.))),
                    cx,
                );
            }
            assert!(w.find(previous.clone()).visible());
            w.click(previous, cx);
            w.render_frame(cx);
            assert!(
                w.try_find(SharedString::from(format!(
                    "native-item-row-{rid}-fixture-0"
                )))
                .is_some()
            );
            assert!(
                w.try_find(SharedString::from(format!(
                    "native-item-row-{rid}-fixture-16"
                )))
                .is_none()
            );
            view.update(cx, |v, cx| {
                assert!(!v.native_change_item_page(&action, 1, w, cx));
                assert!(!v.native_open_item_reader(&old, w, cx));
                assert!(v.native.item_page.is_none());
                assert!(v.credentials.is_empty() && v.native.jobs.is_empty());
            });
        })
        .unwrap();
        assert_eq!(std::fs::read(path).unwrap(), baseline);
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[::core::prelude::v1::test]
    fn native_turn_composer_fits_real_wrap_and_shrinks_without_claim() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            std::thread::Builder::new()
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise_native_composer_grow(width, height))
                .unwrap()
                .join()
                .unwrap();
        }
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    fn exercise_native_composer_grow(width: f32, height: f32) {
        use gpui_kit::test::TestWindowExt;
        use std::{cell::RefCell, rc::Rc};
        let (data, id, _) = fixture();
        let account = data.account(id).unwrap().clone();
        let target = NativeThreadTarget::new(&account, "fixture-native-compose").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        store.save(&data).unwrap();
        let baseline = std::fs::read(&path).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
        let mut cx = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        let opening = cx.update(move |cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(px(width), px(height)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |w, cx| {
                    let v = cx.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        cx.run_until_parked();
        let window = cx.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate(Selection::Account(id), w, cx);
                assert!(v.open_inspector_pane(id, DotPane::Native, w, cx));
                // Local synthetic selection only. Never read/resume/create
                // a remote thread or install credentials in this fixture.
                v.native
                    .thread
                    .update(cx, |input, cx| input.set_value(target.thread(), w, cx));
                v.native.selected = Some((account.clone(), target.clone()));
                cx.notify();
            });
        })
        .unwrap();
        cx.run_until_parked();
        let drafts = [
            String::new(),
            "A\n".into(),
            "W".repeat(96),
            "line\n".repeat(30),
            String::new(),
        ];
        let mut measurements = Vec::new();
        for draft in &drafts {
            cx.update_window(window, |_, w, cx| {
                view.update(cx, |v, cx| {
                    v.native
                        .prompt
                        .update(cx, |input, cx| input.set_value(draft.as_str(), w, cx))
                });
            })
            .unwrap();
            cx.run_until_parked();
            measurements.push(
                cx.update_window(window, |_, w, cx| {
                    w.render_frame(cx);
                    let v = view.read(cx);
                    let input = v.native.prompt.read(cx);
                    let rows = input.display_map().wrap_row_count();
                    let content = input.text_bounds().unwrap().size.height;
                    let line = input.line_height().unwrap();
                    let frame = w.find("native-composer-frame").bounds().size.height;
                    assert_eq!(input.value().as_ref(), draft);
                    assert!(w.find("native-review-turn").visible());
                    assert!(content >= line * rows.min(8) as f32 - px(1.));
                    assert!(content <= line * 8. + px(18.));
                    assert!(frame <= px(220.), "capped Native composer: {frame:?}");
                    assert!(w.find("native-journal").bounds().size.height > px(100.));
                    assert_eq!(
                        v.native.selected.as_ref(),
                        Some(&(account.clone(), target.clone()))
                    );
                    assert!(
                        v.native.review.is_none()
                            && v.native.jobs.is_empty()
                            && v.credentials.is_empty()
                    );
                    assert!(
                        v.data.native_journal.records().is_empty()
                            && v.data.messages(id).is_empty()
                    );
                    (rows, frame)
                })
                .unwrap(),
            );
        }
        let [
            (empty_rows, empty),
            (newline_rows, newline),
            (wrap_rows, wrap),
            (long_rows, capped),
            (clear_rows, cleared),
        ] = measurements.as_slice()
        else {
            panic!("all draft measurements required");
        };
        assert_eq!((*empty_rows, *clear_rows), (1, 1));
        assert_eq!(*newline_rows, 2);
        assert!(*wrap_rows > 1 && *long_rows > 8);
        assert!(*newline > *empty && *wrap > *empty && *capped > *newline);
        assert!((*cleared - *empty).abs() <= px(1.));
        assert_eq!(std::fs::read(path).unwrap(), baseline);
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[::core::prelude::v1::test]
    fn native_short_completed_item_copy_exact_visible_literal() {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise_native_short_copy)
            .unwrap()
            .join()
            .unwrap();
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    fn exercise_native_short_copy() {
        use gpui_kit::{
            ClipboardItem, ParentElement as _, ScrollDelta, component::WindowExt as _, point,
            test::TestWindowExt,
        };
        use std::{cell::RefCell, rc::Rc};
        let (mut data, one, two) = fixture();
        let account = data.account(one).unwrap().clone();
        let literal = "## Exact literal 日本語 Ω\n\n**Bold** and [inert](https://example.invalid/no-fetch).\n\n```txt\n  keep this indentation\n``` ";
        let rejected = "*".repeat(513);
        let boundary = "Ω".repeat(super::NATIVE_ITEM_PREVIEW_CHARS);
        let too_long = format!("{boundary}x");
        let claim = data
            .native_journal
            .claim(
                &account,
                "fixture-short-copy",
                NativeMode::ExistingThread,
                "fixture-model",
                "medium",
                "PRIVATE PROMPT",
                10,
            )
            .unwrap();
        let rid = claim.id();
        let target = claim.draft().target();
        let turn = rid.to_string();
        data.native_journal
            .event(
                rid,
                target,
                NativeTurnEvent::Accepted {
                    turn_id: turn.clone(),
                },
                11,
            )
            .unwrap();
        data.native_journal
            .finish(
                rid,
                target,
                Ok(NativeTurnObservation {
                    target: target.clone(),
                    turn_id: turn,
                    messages: vec![
                        NativeMessageObservation {
                            item_id: "visible-short".into(),
                            text: literal.into(),
                        },
                        NativeMessageObservation {
                            item_id: "boundary".into(),
                            text: boundary.clone(),
                        },
                        NativeMessageObservation {
                            item_id: "too-long".into(),
                            text: too_long.clone(),
                        },
                        NativeMessageObservation {
                            item_id: "parser-fallback".into(),
                            text: rejected,
                        },
                    ],
                    tools: vec![],
                }),
                12,
            )
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        store.save(&data).unwrap();
        let baseline = std::fs::read(&path).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
        let mut cx = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        let opening = cx.update(move |cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(px(1024.), px(768.)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |w, cx| {
                    let v = cx.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        cx.run_until_parked();
        let window = cx.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate(Selection::Account(one), w, cx);
                assert!(v.open_inspector_pane(one, DotPane::Native, w, cx));
            });
            w.render_frame(cx);
            w.click("native-index-select-0", cx);
        })
        .unwrap();
        cx.run_until_parked();
        let pin = cx
            .update_window(window, |_, w, cx| {
                w.render_frame(cx);
                let copy = SharedString::from(format!("native-item-copy-{rid}-visible-short"));
                for _ in 0..12 {
                    if w.try_find(copy.clone()).is_some_and(|r| r.visible()) {
                        break;
                    }
                    w.scroll(
                        "native-journal",
                        ScrollDelta::Pixels(point(px(0.), px(-160.))),
                        cx,
                    );
                }
                assert!(w.find(copy.clone()).visible());
                let rich =
                    |id: &str| SharedString::from(format!("native-item-markdown-{rid}-{id}"));
                assert!(w.try_find(rich("visible-short")).is_some());
                assert!(w.try_find(rich("too-long")).is_none());
                assert!(w.try_find(rich("parser-fallback")).is_none());
                // Passive native Markdown never supplies the direct/group
                // interactive code-copy button builder.
                assert!(
                    w.try_find(SharedString::from(format!("direct-copy-code-{rid}-0")))
                        .is_none()
                );
                assert!(
                    w.try_find(SharedString::from(format!(
                        "native-item-copy-{rid}-boundary"
                    )))
                    .is_some()
                );
                assert!(
                    w.try_find(SharedString::from(format!(
                        "native-item-copy-{rid}-too-long"
                    )))
                    .is_none()
                );
                let pin = view.update(cx, |v, cx| super::NativeItemReadPin {
                    row: v
                        .native_journal_row_pin(one, v.data.native_journal.get(rid).unwrap(), 0, cx)
                        .unwrap(),
                    view_nonce: v.native.item_page_nonce,
                    item_page: 0,
                    item_id: "visible-short".into(),
                });
                cx.write_to_clipboard(ClipboardItem::new_string("SENTINEL".into()));
                w.click(copy, cx);
                assert_eq!(
                    cx.read_from_clipboard().and_then(|c| c.text()).as_deref(),
                    Some(literal)
                );
                view.update(cx, |v, cx| {
                    let long = super::NativeItemReadPin {
                        item_id: "too-long".into(),
                        ..pin.clone()
                    };
                    assert!(!v.native_copy_short_item(&long, w, cx));
                    let limit = super::NativeItemReadPin {
                        item_id: "boundary".into(),
                        ..pin.clone()
                    };
                    assert_eq!(
                        v.native_resolve_item_text(&limit, cx),
                        Some(boundary.as_str())
                    );
                    assert!(v.native_current_item_text(&limit, cx).is_none());
                });
                assert_eq!(
                    cx.read_from_clipboard().and_then(|c| c.text()).as_deref(),
                    Some(literal)
                );
                let modal = w.open_dialog(cx, |d, _, _| {
                    d.title("Synthetic unrelated dialog").child("No copying")
                });
                view.update(cx, |v, cx| assert!(!v.native_copy_short_item(&pin, w, cx)));
                w.close_dialog_by_id(modal, cx);
                pin
            })
            .unwrap();
        cx.advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.native_set_journal_filter(JournalFilter::Terminal, cx);
                v.native_set_journal_filter(JournalFilter::All, cx);
                assert!(!v.native_copy_short_item(&pin, w, cx));
                let fresh = super::NativeItemReadPin {
                    view_nonce: v.native.item_page_nonce,
                    ..pin.clone()
                };
                v.navigate(Selection::Account(two), w, cx);
                assert!(!v.native_copy_short_item(&fresh, w, cx));
                assert!(v.credentials.is_empty() && v.native.jobs.is_empty());
            });
            assert_eq!(
                cx.read_from_clipboard().and_then(|c| c.text()).as_deref(),
                Some(literal)
            );
        })
        .unwrap();
        assert_eq!(std::fs::read(path).unwrap(), baseline);
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    fn fixture_many_tools(
        state: &mut Snapshot,
        a: &Account,
        thread: &str,
        now: u64,
        terminal: bool,
    ) -> Id {
        let claim = state
            .native_journal
            .claim(
                a,
                thread,
                NativeMode::ExistingThread,
                "fixture-model",
                "medium",
                "fixture tool roster prompt",
                now,
            )
            .unwrap();
        let record = claim.id();
        let target = claim.draft().target();
        let turn = record.to_string();
        state
            .native_journal
            .event(
                record,
                target,
                NativeTurnEvent::Accepted {
                    turn_id: turn.clone(),
                },
                now,
            )
            .unwrap();
        let tools = (0..20)
            .map(|i| NativeToolObservation {
                item_id: format!("fixture-item-{i}"),
                name: format!("Fixture tool {i}"),
                completed: i % 2 == 0,
            })
            .collect::<Vec<_>>();
        for tool in &tools {
            state
                .native_journal
                .event(record, target, NativeTurnEvent::Tool(tool.clone()), now)
                .unwrap();
        }
        if terminal {
            state
                .native_journal
                .finish(
                    record,
                    target,
                    Ok(NativeTurnObservation {
                        target: target.clone(),
                        turn_id: turn,
                        messages: vec![],
                        tools,
                    }),
                    now,
                )
                .unwrap();
        }
        record
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[::core::prelude::v1::test]
    fn native_complete_tool_roster_offscreen_fixture() {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise_complete_tool_roster)
            .unwrap()
            .join()
            .unwrap();
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    fn exercise_complete_tool_roster() {
        use gpui_kit::{ScrollDelta, point, test::TestWindowExt};
        use std::{cell::RefCell, rc::Rc};
        let (mut data, one, _) = fixture();
        let a = data.account(one).unwrap().clone();
        let older = fixture_many_tools(&mut data, &a, "fixture-older-tools", 10, true);
        let current = fixture_many_tools(&mut data, &a, "fixture-current-tools", 20, false);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        store.save(&data).unwrap();
        let baseline = std::fs::read(&path).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
        let mut cx = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        let opening = cx.update(move |cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(px(1440.), px(900.)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |w, cx| {
                    let v = cx.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        cx.run_until_parked();
        let window = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        let toggle = |id: Id| SharedString::from(format!("native-journal-tools-toggle-{id}"));
        let item = |id: Id, i: usize| SharedString::from(format!("native-journal-tool-{id}-{i}"));
        let action = |v: &View, id: Id, app: &gpui_kit::App| super::ToolRosterAction {
            pin: v
                .native_tool_roster_pin(one, v.data.native_journal.get(id).unwrap(), 0, app)
                .unwrap(),
            nonce: v.native.tool_roster_nonce,
            expected_expanded: v
                .native
                .expanded_tool_roster
                .as_ref()
                .is_some_and(|pin| pin.record == id),
        };
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            w.click(SharedString::from(format!("account-{one}")), cx);
            view.update(cx, |v, cx| {
                assert!(v.open_inspector_pane(one, DotPane::Native, w, cx));
            });
            w.render_frame(cx);
            w.click("native-index-select-0", cx);
            w.render_frame(cx);
            assert_eq!(
                view.read(cx).native.selected.as_ref().unwrap().1.thread(),
                "fixture-current-tools"
            );
            assert_eq!(
                w.find(toggle(current)).label(),
                Some("Show all 20 observed tool items")
            );
            assert!(w.try_find(item(current, 0)).is_some());
            assert!(w.try_find(item(current, 16)).is_none());
            assert!(w.try_find(toggle(older)).is_none());
            let before = action(view.read(cx), current, cx);
            w.click(toggle(current), cx);
            w.render_frame(cx);
            assert_eq!(
                w.find(toggle(current)).label(),
                Some("Show first 16 tool items")
            );
            assert_eq!(
                view.read(cx)
                    .native
                    .expanded_tool_roster
                    .as_ref()
                    .unwrap()
                    .record,
                current
            );
            view.update(cx, |v, cx| {
                assert!(!v.native_toggle_tool_roster(&before, w, cx))
            });
            assert!(view.read(cx).native.expanded_tool_roster.is_some());
            // Real journal scroll reaches the final retained observation. No
            // fetch/paging/model or command execution is involved.
            w.scroll(
                "native-journal",
                ScrollDelta::Pixels(point(px(0.), px(-6000.))),
                cx,
            );
            w.render_frame(cx);
            assert!(w.try_find(item(current, 19)).is_some());
            assert!(w.try_find(item(current, 20)).is_none());
            let row = view.read(cx).data.native_journal.get(current).unwrap();
            assert_eq!(
                row.tools()
                    .iter()
                    .map(|t| t.item_id.as_str())
                    .collect::<Vec<_>>(),
                (0..20)
                    .map(|i| format!("fixture-item-{i}"))
                    .collect::<Vec<_>>()
            );
            assert!(row.tools()[18].completed && !row.tools()[19].completed);
            w.scroll(
                "native-journal",
                ScrollDelta::Pixels(point(px(0.), px(6000.))),
                cx,
            );
            w.render_frame(cx);
            w.click(toggle(current), cx);
            w.render_frame(cx);
            assert!(view.read(cx).native.expanded_tool_roster.is_none());
            assert!(w.try_find(item(current, 16)).is_none());
            let stale_revision = action(view.read(cx), current, cx);
            // Same row ID and timestamp, changed observed completion. Exact
            // content digest rejects the earlier painted action.
            view.update(cx, |v, cx| {
                let target = NativeThreadTarget::new(&a, "fixture-current-tools").unwrap();
                v.data
                    .native_journal
                    .event(
                        current,
                        &target,
                        NativeTurnEvent::Tool(NativeToolObservation {
                            item_id: "fixture-item-19".into(),
                            name: "Fixture tool 19".into(),
                            completed: true,
                        }),
                        20,
                    )
                    .unwrap();
                assert!(!v.native_toggle_tool_roster(&stale_revision, w, cx));
                assert!(v.native.expanded_tool_roster.is_none());
                let now = action(v, current, cx);
                assert!(v.native_toggle_tool_roster(&now, w, cx));
                // Filtering away and back rotates the local action nonce;
                // earlier exact rows cannot reopen a replacement scope.
                v.native_set_journal_filter(JournalFilter::Terminal, cx);
                v.native_set_journal_filter(JournalFilter::All, cx);
                assert!(!v.native_toggle_tool_roster(&now, w, cx));
                assert!(v.native.expanded_tool_roster.is_none());
                v.native_select_journal_thread(one, "fixture-older-tools".into(), w, cx);
                assert!(!v.native_toggle_tool_roster(&now, w, cx));
            });
            w.render_frame(cx);
            assert!(w.try_find(toggle(current)).is_none());
            let old = action(view.read(cx), older, cx);
            w.click(toggle(older), cx);
            assert_eq!(
                view.read(cx)
                    .native
                    .expanded_tool_roster
                    .as_ref()
                    .unwrap()
                    .record,
                older
            );
            view.update(cx, |v, cx| {
                v.native_select_journal_thread(one, "fixture-current-tools".into(), w, cx);
                assert!(v.native.expanded_tool_roster.is_none());
                v.native_select_journal_thread(one, "fixture-older-tools".into(), w, cx);
                assert!(!v.native_toggle_tool_roster(&old, w, cx));
                assert!(v.native.expanded_tool_roster.is_none());
                assert!(v.native.jobs.is_empty() && v.credentials.get(one).is_none());
            });
        })
        .unwrap();
        cx.run_until_parked();
        // The synthetic same-ID event was in-memory only. Every expansion,
        // collapse, filter and thread action leaves the durable store intact.
        assert_eq!(std::fs::read(path).unwrap(), baseline);
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[test]
    fn native_journal_timeline_offscreen_fixture() {
        std::thread::Builder::new()
            .name("native-journal-timeline-fixture".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise_journal_timeline)
            .unwrap()
            .join()
            .unwrap();
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    fn exercise_journal_timeline() {
        use gpui_kit::test::TestWindowExt;
        use std::{cell::RefCell, rc::Rc};
        let (mut data, one, two) = fixture();
        let a = data.account(one).unwrap().clone();
        let b = data.account(two).unwrap().clone();
        let other_thread = record(&mut data, &a, "native-other", NativeState::Completed, 5);
        let completed = record(&mut data, &a, "native-one", NativeState::Completed, 10);
        let unknown = record(&mut data, &a, "native-one", NativeState::Unknown, 20);
        let foreign = record(&mut data, &b, "native-one", NativeState::Completed, 30);
        data.append(
            one,
            conclave::Message::new(
                conclave::Role::User,
                "separate Calpico fixture".into(),
                None,
                conclave::Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        store.save(&data).unwrap();
        let cell = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = cell.clone();
        let mut cx = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        cx.update(|cx| Theme::change(ThemeMode::Light, None, cx));
        let opening = cx.update(move |cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(px(1400.), px(1000.)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |window, cx| {
                    let view = cx.new(move |cx| View::new(store, data, window, cx));
                    *capture.borrow_mut() = Some(view.clone());
                    view
                },
            )
        });
        cx.run_until_parked();
        let handle = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        let row = |id: Id| SharedString::from(format!("native-journal-record-{id}"));
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click(SharedString::from(format!("account-{one}")), cx);
            w.render_frame(cx);
            if w.try_find("dot-pane-Native").is_none() {
                w.click("workbench-category-Overview", cx);
            }
            crate::reveal_inspector_section(w, "dot-pane-Native", cx);
            crate::open_inspector_section(w, "dot-pane-Native", cx);
            w.render_frame(cx);
            assert!(w.try_find("native-thread-index-0").is_some());
            assert!(
                w.try_find(row(completed)).is_none(),
                "no mixed turns before selecting an exact thread"
            );
            w.click("native-index-select-0", cx);
            w.render_frame(cx);
            assert_eq!(
                view.read(cx).native.selected.as_ref().unwrap().1.thread(),
                "native-one"
            );
            assert!(w.try_find(row(unknown)).is_some());
            assert!(w.try_find(row(other_thread)).is_none());
            assert!(w.try_find(row(foreign)).is_none());
            w.click("native-details-toggle", cx);
            w.render_frame(cx);
            w.click("native-journal-filter-terminal", cx);
            w.render_frame(cx);
            assert!(w.try_find(row(completed)).is_some());
            assert!(w.try_find(row(unknown)).is_none());
            assert!(
                w.try_find(SharedString::from(format!(
                    "native-journal-tool-{completed}-0"
                )))
                .is_some()
            );
            w.click("native-journal-filter-unknown", cx);
            w.render_frame(cx);
            assert!(w.try_find(row(unknown)).is_some());
            assert!(w.try_find(row(completed)).is_none());
            let review = SharedString::from(format!("native-journal-review-remove-{unknown}"));
            w.click(review.clone(), cx);
            w.render_frame(cx);
            assert!(w.try_find("native-journal-removal-review").is_some());
            assert_eq!(
                view.read(cx)
                    .native
                    .removal_review
                    .as_ref()
                    .unwrap()
                    .record
                    .id(),
                unknown
            );
            assert!(view.read(cx).data.native_journal.get(unknown).is_ok());
            w.click("native-journal-cancel-remove", cx);
            w.render_frame(cx);
            assert!(view.read(cx).native.removal_review.is_none());
            assert!(view.read(cx).data.native_journal.get(unknown).is_ok());
            w.click(review, cx);
            w.render_frame(cx);
            w.click("native-journal-confirm-remove", cx);
            w.render_frame(cx);
            let v = view.read(cx);
            assert!(v.data.native_journal.get(unknown).is_err());
            assert!(v.data.native_journal.get(completed).is_ok());
            assert!(v.data.native_journal.get(other_thread).is_ok());
            assert!(v.data.native_journal.get(foreign).is_ok());
            assert_eq!(v.data.messages(one)[0].text, "separate Calpico fixture");
            assert!(v.credentials.get(one).is_none());
            assert!(v.native.jobs.is_empty());
            assert!(v.data.schedules.is_empty());
        })
        .unwrap();
        cx.run_until_parked();
        let persisted: Snapshot = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert!(persisted.native_journal.get(unknown).is_err());
        assert!(persisted.native_journal.get(completed).is_ok());
        assert!(persisted.native_journal.get(other_thread).is_ok());
        assert!(persisted.native_journal.get(foreign).is_ok());
        assert_eq!(persisted.messages(one)[0].text, "separate Calpico fixture");
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[test]
    fn native_export_system_save_chooser_exact_scope() {
        std::thread::Builder::new()
            .name("native-export-save-chooser-fixture".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                let dispatcher = gpui_kit::TestDispatcher::new(0);
                let mut cx =
                    gpui_kit::TestAppContext::build(dispatcher, Some("native-export-save-chooser"));
                exercise_native_export_chooser(&mut cx);
                cx.run_until_parked();
                cx.quit();
                cx.run_until_parked();
            })
            .unwrap()
            .join()
            .unwrap();
    }

    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    fn exercise_native_export_chooser(cx: &mut gpui_kit::TestAppContext) {
        use conclave::account_lifecycle::{LifecycleReview, LifecycleState};
        use gpui_kit::test::TestWindowExt;
        use std::{cell::RefCell, path::PathBuf, rc::Rc};
        let (mut data, one, two) = fixture();
        let a = data.account(one).unwrap().clone();
        record(&mut data, &a, "native-one", NativeState::Completed, 10);
        record(&mut data, &a, "native-other", NativeState::Unknown, 20);
        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().join("workspace.json");
        let store = Store::new(workspace.clone()).lock().unwrap();
        store.save(&data).unwrap();
        let baseline = std::fs::read(&workspace).unwrap();
        let destination = dir.path().join("native.md");
        let stale = dir.path().join("stale.md");
        let edited = dir.path().join("edited.md");
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
        cx.update(gpui_kit::init);
        let opening = cx.update(move |cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(px(1440.), px(900.)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |w, cx| {
                    let view = cx.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(view.clone());
                    view
                },
            )
        });
        cx.run_until_parked();
        let window = cx.update(|app| app.windows().last().copied()).unwrap();
        let view = slot.borrow_mut().take().unwrap();
        drop(opening);
        let open_native = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window, |_, w, app| {
                view.update(app, |v, cx| {
                    v.navigate(Selection::Account(one), w, cx);
                    assert!(v.allow_dot_pane(one, DotPane::Native, w, cx));
                    v.dot_pane = DotPane::Native;
                    v.native_select_journal_thread(one, "native-one".into(), w, cx);
                    cx.notify();
                });
                w.render_frame(app);
                if w.try_find("native-export-choose").is_none() {
                    w.click("native-export-toggle", app);
                    w.render_frame(app);
                }
            })
            .unwrap();
            cx.run_until_parked();
        };
        open_native(cx);
        let choose = |cx: &mut gpui_kit::TestAppContext| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                assert!(w.find("native-export-choose").visible());
                w.click("native-export-choose", app);
                assert!(view.read(app).native.export_chooser.is_some());
                w.render_frame(app);
                assert_eq!(w.find("native-export-review").disabled(), Some(true));
                assert_eq!(w.find("native-export-choose").disabled(), Some(true));
            })
            .unwrap();
            assert!(cx.did_prompt_for_new_path());
        };
        let answer = |cx: &mut gpui_kit::TestAppContext, path: Option<PathBuf>| {
            cx.simulate_new_path_selection(|_| path);
            cx.run_until_parked();
        };
        let assert_empty = |cx: &mut gpui_kit::TestAppContext| {
            cx.update(|app| {
                let v = view.read(app);
                assert!(v.native.export_chooser.is_none() && v.native.export_review.is_none());
                assert!(v.native.export_path.read(app).value().is_empty());
                assert!(!destination.exists() && !stale.exists() && !edited.exists());
                assert!(v.busy.is_empty() && v.native.jobs.is_empty() && v.dot_live.is_none());
                assert_eq!(std::fs::read(&workspace).unwrap(), baseline);
            });
        };
        choose(cx);
        answer(cx, None);
        assert_empty(cx);
        cx.update(|app| assert!(view.read(app).status.contains("chooser cancelled")));
        // Simulated unavailable platform result; a later completion of the
        // retired actual chooser must not replace that state or destination.
        choose(cx);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                let pin = v.native.export_chooser.clone().unwrap();
                v.finish_native_export_choice(&pin, Err(()), w, cx);
                assert!(v.status.contains("FileChooser support"));
            });
        })
        .unwrap();
        answer(cx, Some(stale.clone()));
        assert_empty(cx);
        choose(cx);
        answer(cx, Some(PathBuf::from("relative.md")));
        assert_empty(cx);
        // Path edit ABA: two actual entity edit notification turns; the
        // original chooser never regains authority over the new text.
        choose(cx);
        for value in [edited.to_str().unwrap(), ""] {
            cx.update_window(window, |_, w, app| {
                view.update(app, |v, cx| {
                    v.native
                        .export_path
                        .update(cx, |i, cx| i.set_value(value, w, cx))
                });
            })
            .unwrap();
            cx.run_until_parked();
        }
        answer(cx, Some(stale.clone()));
        assert_empty(cx);
        choose(cx);
        for thread in ["native-other", "native-one"] {
            cx.update_window(window, |_, w, app| {
                view.update(app, |v, cx| {
                    v.native
                        .thread
                        .update(cx, |i, cx| i.set_value(thread, w, cx))
                });
            })
            .unwrap();
            cx.run_until_parked();
        }
        answer(cx, Some(stale.clone()));
        assert_empty(cx);
        choose(cx);
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click("native-export-hide", app);
            w.render_frame(app);
            w.click("native-export-toggle", app);
        })
        .unwrap();
        answer(cx, Some(stale.clone()));
        assert_empty(cx);
        choose(cx);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                v.native_select_journal_thread(one, "native-other".into(), w, cx);
                v.native_select_journal_thread(one, "native-one".into(), w, cx);
            });
        })
        .unwrap();
        answer(cx, Some(stale.clone()));
        assert_empty(cx);
        open_native(cx);
        choose(cx);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                v.open_app_settings(w, cx);
                v.leave_app_settings(w, cx);
                cx.notify();
            });
        })
        .unwrap();
        answer(cx, Some(stale.clone()));
        assert_empty(cx);
        choose(cx);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                assert!(v.allow_dot_pane(one, DotPane::Chat, w, cx));
                v.dot_pane = DotPane::Chat;
                assert!(v.allow_dot_pane(one, DotPane::Native, w, cx));
                v.dot_pane = DotPane::Native;
                cx.notify();
            });
        })
        .unwrap();
        answer(cx, Some(stale.clone()));
        assert_empty(cx);
        choose(cx);
        cx.update_window(window, |_, _, app| {
            view.update(app, |v, _| {
                v.credentials
                    .set(one, "synthetic-export-only".into())
                    .unwrap()
            });
        })
        .unwrap();
        answer(cx, Some(stale.clone()));
        assert_empty(cx);
        cx.update(|app| view.update(app, |v, _| v.credentials.remove(one)));
        choose(cx);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| v.navigate(Selection::Account(two), w, cx));
        })
        .unwrap();
        open_native(cx);
        answer(cx, Some(stale.clone()));
        assert_empty(cx);

        // Lifecycle ABA in a separate synthetic snapshot: actual archive
        // + restore changes the persisted revision even if the account and
        // typed Native thread are unchanged. No mutation of the live Store.
        choose(cx);
        cx.update_window(window, |_, _, app| {
            view.update(app, |v, _| {
                let temp = tempfile::tempdir().unwrap();
                let store = Store::new(temp.path().join("lifecycle.json"))
                    .lock()
                    .unwrap();
                let mut next = v.data.clone();
                store.save(&next).unwrap();
                for state in [LifecycleState::Archived, LifecycleState::Active] {
                    let protected = Default::default();
                    let review =
                        LifecycleReview::prepare(&next, &v.credentials, one, state, &protected)
                            .unwrap();
                    let approval = review.id();
                    store
                        .confirm_account_lifecycle(
                            &mut next,
                            &v.credentials,
                            review,
                            approval,
                            &protected,
                        )
                        .unwrap();
                }
                assert_ne!(
                    next.account_lifecycle_revision(one).unwrap(),
                    v.data.account_lifecycle_revision(one).unwrap()
                );
                v.data = next;
            });
        })
        .unwrap();
        answer(cx, Some(stale.clone()));
        assert_empty(cx);
        // No credential required, even with a locally claimed journal row.
        // The synthetic claim stays in memory; no adapter or worker starts.
        cx.update(|app| {
            view.update(app, |v, cx| {
                v.data
                    .native_journal
                    .claim(
                        &a,
                        "native-one",
                        NativeMode::ExistingThread,
                        "fixture-model",
                        "medium",
                        "synthetic active local claim",
                        30,
                    )
                    .unwrap();
                assert!(v.data.native_journal.active_account(one));
                cx.notify();
            })
        });
        // A fresh selection only populates the path; even a reviewed source
        // does not write until the real Save button.
        choose(cx);
        answer(cx, Some(destination.clone()));
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            let v = view.read(app);
            assert!(v.credentials.is_empty());
            assert_eq!(
                v.native.export_path.read(app).value().as_ref(),
                destination.to_str().unwrap()
            );
            assert!(v.native.export_review.is_none() && !destination.exists());
            w.click("native-export-review", app);
            w.render_frame(app);
            let plan = &view.read(app).native.export_review.as_ref().unwrap().plan;
            assert_eq!(plan.summary().claimed, 1);
            let preview = plan.markdown().to_owned();
            assert!(!destination.exists());
            w.click("native-export-confirm", app);
            assert_eq!(std::fs::read_to_string(&destination).unwrap(), preview);
            assert!(view.read(app).native.export_review.is_none());
        })
        .unwrap();
        assert_eq!(std::fs::read(&workspace).unwrap(), baseline);
        assert!(!edited.exists() && !stale.exists());
    }

    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[test]
    fn native_export_review_offscreen_fixture() {
        std::thread::Builder::new()
            .name("native-export-review-fixture".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise_native_export_review)
            .unwrap()
            .join()
            .unwrap();
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    fn exercise_native_export_review() {
        use conclave::dot_native::NativeThreadObservation;
        use conclave::dot_native_commit::NativeClaimSpec;
        use gpui_kit::test::TestWindowExt;
        use std::{cell::RefCell, rc::Rc};
        let (mut data, one, two) = fixture();
        let a = data.account(one).unwrap().clone();
        let b = data.account(two).unwrap().clone();
        let other = record(&mut data, &a, "native-other", NativeState::Completed, 5);
        let claim=data.native_journal.claim(&a,"native-one",NativeMode::ExistingThread,"fixture-model","medium",
            "private preview fixture https://signed.invalid/path?token=RAW_URL Authorization: Bearer RAW_CREDENTIAL",10).unwrap();
        let completed = claim.id();
        let target = claim.draft().target();
        data.native_journal
            .event(
                completed,
                target,
                NativeTurnEvent::Accepted {
                    turn_id: "PRIVATE-REMOTE-ID".into(),
                },
                11,
            )
            .unwrap();
        data.native_journal
            .finish(
                completed,
                target,
                Ok(NativeTurnObservation {
                    target: target.clone(),
                    turn_id: "PRIVATE-REMOTE-ID".into(),
                    messages: vec![NativeMessageObservation {
                        item_id: "PRIVATE-ITEM-ID".into(),
                        text: "observed answer\n# fake heading https://private.invalid/signed"
                            .into(),
                    }],
                    tools: vec![NativeToolObservation {
                        item_id: "PRIVATE-TOOL-ID".into(),
                        name: "read_file".into(),
                        completed: true,
                    }],
                }),
                12,
            )
            .unwrap();
        let unknown = record(&mut data, &a, "native-one", NativeState::Unknown, 20);
        let foreign_claim = data
            .native_journal
            .claim(
                &b,
                "native-one",
                NativeMode::ExistingThread,
                "fixture-model",
                "medium",
                "FOREIGN ACCOUNT CONTENT",
                30,
            )
            .unwrap();
        let foreign = foreign_claim.id();
        data.native_journal
            .finish(
                foreign,
                foreign_claim.draft().target(),
                Err(conclave::Error::Transport),
                31,
            )
            .unwrap();
        data.append(
            one,
            conclave::Message::new(
                conclave::Role::User,
                "PRIVATE CALPICO CONTENT".into(),
                None,
                conclave::Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().join("workspace.json");
        let cancelled_path = dir.path().join("cancelled.md");
        let stale_path = dir.path().join("stale.md");
        let changed_path = dir.path().join("changed.md");
        let account_path = dir.path().join("account.md");
        let final_path = dir.path().join("final.md");
        let store = Store::new(workspace.clone()).lock().unwrap();
        store.save(&data).unwrap();
        let cell = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = cell.clone();
        let mut cx = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        cx.update(|cx| Theme::change(ThemeMode::Light, None, cx));
        let opening = cx.update(move |cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(px(1400.), px(1000.)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |window, cx| {
                    let view = cx.new(move |cx| View::new(store, data, window, cx));
                    *capture.borrow_mut() = Some(view.clone());
                    view
                },
            )
        });
        cx.run_until_parked();
        let handle = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        let mut saved_preview = String::new();
        let mut worker_id = None;
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click(SharedString::from(format!("account-{one}")), cx);
            w.render_frame(cx);
            if w.try_find("dot-pane-Native").is_none() {
                w.click("workbench-category-Overview", cx);
            }
            crate::reveal_inspector_section(w, "dot-pane-Native", cx);
            crate::open_inspector_section(w, "dot-pane-Native", cx);
            w.render_frame(cx);
            assert!(
                w.try_find("native-export-review").is_none(),
                "no export until exact local thread selection"
            );
            w.click("native-index-select-0", cx);
            w.render_frame(cx);
            assert_eq!(
                view.read(cx).native.selected.as_ref().unwrap().1.thread(),
                "native-one"
            );
            view.update(cx, |v, cx| {
                v.native.export_path.update(cx, |i, cx| {
                    i.set_value(cancelled_path.to_str().unwrap(), w, cx)
                })
            });
            w.render_frame(cx);
            w.click("native-export-review", cx);
            w.render_frame(cx);
            assert!(w.try_find("native-export-preview").is_some());
            assert!(w.try_find("native-export-confirm").is_some());
            {
                let v = view.read(cx);
                let plan = &v.native.export_review.as_ref().unwrap().plan;
                assert_eq!(plan.account_id(), one);
                assert_eq!(plan.thread(), "native-one");
                assert_eq!(plan.destination(), cancelled_path.as_path());
                assert_eq!(plan.summary().records, 2);
                assert_eq!(plan.summary().remote_terminal, 1);
                assert_eq!(plan.summary().unknown, 1);
                assert!(plan.summary().redacted_tokens >= 3);
                let md = plan.markdown();
                assert!(md.contains("private preview fixture"));
                assert!(md.contains("Local turn 1 — Completed"));
                assert!(md.contains("Local turn 2 — Unknown"));
                assert!(md.contains("read_file"));
                for absent in [
                    "https://",
                    "RAW_URL",
                    "RAW_CREDENTIAL",
                    "PRIVATE-REMOTE-ID",
                    "PRIVATE-ITEM-ID",
                    "PRIVATE-TOOL-ID",
                    "FOREIGN ACCOUNT CONTENT",
                    "PRIVATE CALPICO CONTENT",
                    "\n# fake heading",
                ] {
                    assert!(!md.contains(absent), "unexpected preview leak: {absent}");
                }
                assert!(
                    !cancelled_path.exists(),
                    "review alone cannot create output"
                );
            }
            w.click("native-export-cancel", cx);
            w.render_frame(cx);
            assert!(view.read(cx).native.export_review.is_none());
            assert!(!cancelled_path.exists());

            // Changing the reviewed destination invalidates even a stale
            // queued confirm handler. Neither path may be created.
            w.click("native-export-review", cx);
            w.render_frame(cx);
            let (old_scope, old_approval) = {
                let r = view.read(cx).native.export_review.as_ref().unwrap();
                (r.scope.clone(), r.plan.approval_sha256().to_owned())
            };
            view.update(cx, |v, cx| {
                v.native.export_path.update(cx, |i, cx| {
                    i.set_value(changed_path.to_str().unwrap(), w, cx)
                })
            });
            w.render_frame(cx);
            // GPUI may defer the input observer until the event batch
            // finishes. A still-visible confirmation must nevertheless
            // reject the changed path even before that observer runs.
            if w.try_find("native-export-confirm").is_some() {
                w.click("native-export-confirm", cx);
            } else {
                view.update(cx, |v, cx| {
                    v.native_confirm_export(&old_scope, &old_approval, w, cx)
                });
            }
            assert!(view.read(cx).native.export_review.is_none());
            assert!(!changed_path.exists());
            assert!(!cancelled_path.exists());

            // A same-account stale painted confirm used to take whichever
            // latest plan was present (the old handler carried only `one`).
            // Re-review the edited path, then invoke the earlier action.
            w.click("native-export-review", cx);
            w.render_frame(cx);
            assert!(view.read(cx).native.export_review.is_some());
            view.update(cx, |v, cx| {
                v.native_confirm_export(&old_scope, &old_approval, w, cx)
            });
            assert!(view.read(cx).native.export_review.is_some());
            assert!(!changed_path.exists() && !cancelled_path.exists());
            w.click("native-export-cancel", cx);

            // Source evidence changes after the exact review. Keep the old
            // approval on screen and click real confirm; digest must reject.
            view.update(cx, |v, cx| {
                v.native
                    .export_path
                    .update(cx, |i, cx| i.set_value(stale_path.to_str().unwrap(), w, cx))
            });
            w.render_frame(cx);
            w.click("native-export-review", cx);
            w.render_frame(cx);
            assert_eq!(
                view.read(cx)
                    .native
                    .export_review
                    .as_ref()
                    .unwrap()
                    .plan
                    .summary()
                    .records,
                2
            );
            view.update(cx, |v, _cx| {
                let mut next = v.data.clone();
                record(&mut next, &a, "native-one", NativeState::Unknown, 40);
                v.store.save(&next).unwrap();
                v.data = next;
            });
            w.render_frame(cx);
            assert!(w.try_find("native-export-confirm").is_some());
            w.click("native-export-confirm", cx);
            w.render_frame(cx);
            assert!(!stale_path.exists());
            assert!(view.read(cx).status.contains("Native export not saved"));

            // Switching accounts clears the exact review/path and cannot
            // reuse an old queued confirmation for the previous account.
            view.update(cx, |v, cx| {
                v.native.export_path.update(cx, |i, cx| {
                    i.set_value(account_path.to_str().unwrap(), w, cx)
                })
            });
            w.render_frame(cx);
            w.click("native-export-review", cx);
            w.render_frame(cx);
            let (account_scope, account_approval) = {
                let r = view.read(cx).native.export_review.as_ref().unwrap();
                (r.scope.clone(), r.plan.approval_sha256().to_owned())
            };
            w.click(SharedString::from(format!("account-{two}")), cx);
            w.render_frame(cx);
            assert!(view.read(cx).selection == Selection::Account(two));
            assert!(view.read(cx).native.export_review.is_none());
            view.update(cx, |v, cx| {
                v.native_confirm_export(&account_scope, &account_approval, w, cx)
            });
            assert!(!account_path.exists());

            // Return, select same exact source anew, explicitly confirm.
            w.click(SharedString::from(format!("account-{one}")), cx);
            w.render_frame(cx);
            if w.try_find("dot-pane-Native").is_none() {
                w.click("workbench-category-Overview", cx);
            }
            crate::reveal_inspector_section(w, "dot-pane-Native", cx);
            crate::open_inspector_section(w, "dot-pane-Native", cx);
            w.render_frame(cx);
            w.click("native-index-select-0", cx);
            w.render_frame(cx);
            view.update(cx, |v, cx| {
                v.native
                    .export_path
                    .update(cx, |i, cx| i.set_value(final_path.to_str().unwrap(), w, cx))
            });
            w.render_frame(cx);
            w.click("native-export-review", cx);
            w.render_frame(cx);
            {
                let v = view.read(cx);
                let plan = &v.native.export_review.as_ref().unwrap().plan;
                assert_eq!(plan.summary().records, 3);
                saved_preview = plan.markdown().to_owned();
            }
            assert!(!final_path.exists());
            w.click("native-export-confirm", cx);
            w.render_frame(cx);
            assert_eq!(std::fs::read_to_string(&final_path).unwrap(), saved_preview);
            assert!(
                view.read(cx)
                    .status
                    .contains("Private native Markdown saved")
            );
            w.click("native-export-review", cx);
            w.render_frame(cx);
            assert!(
                view.read(cx).native.export_review.is_none(),
                "existing destination cannot be approved"
            );
            assert_eq!(std::fs::read_to_string(&final_path).unwrap(), saved_preview);

            // Model a live Native worker with a durable claim and transient
            // exact lease, but deliberately never spawn any adapter. Browse a
            // different local thread while busy, then project one synthetic
            // event only through the original captured native target.
            let (local_id, worker_target, flag, generation) = view.update(cx, |v, cx| {
                let claim = v
                    .store
                    .claim_native_turn(
                        &mut v.data,
                        NativeClaimSpec {
                            account: &a,
                            thread: "native-worker",
                            mode: NativeMode::ExistingThread,
                            model: "fixture-model",
                            effort: "medium",
                            prompt: "worker fixture",
                        },
                        100,
                    )
                    .unwrap();
                let target = claim.draft().target().clone();
                let flag = v.native_begin_turn_lease(
                    &a,
                    claim.id(),
                    target.clone(),
                    Arc::new(std::sync::atomic::AtomicBool::new(false)),
                );
                v.native.observed = Some((
                    a.clone(),
                    NativeThreadObservation {
                        target: target.clone(),
                        status: "fixture".into(),
                    },
                ));
                let generation = v.native.view_generation;
                // Empty typed input returns the local index; no dispatch.
                v.native.thread.update(cx, |i, cx| i.set_value("", w, cx));
                (claim.id(), target, flag, generation)
            });
            worker_id = Some(local_id);
            w.render_frame(cx);
            let index = super::journal_threads(&view.read(cx).data, one)
                .iter()
                .position(|t| t.thread == "native-one")
                .unwrap();
            w.click(
                SharedString::from(format!("native-index-select-{index}")),
                cx,
            );
            w.render_frame(cx);
            {
                let v = view.read(cx);
                assert_eq!(v.native.selected.as_ref().unwrap().1.thread(), "native-one");
                assert_ne!(v.native.view_generation, generation);
                assert!(v.native.observed.is_none());
                assert!(v.native_lease_matches(one, &flag));
                assert!(v.data.native_journal.active_account(one));
                assert_eq!(
                    v.data.native_journal.get(local_id).unwrap().thread(),
                    "native-worker"
                );
            }
            view.update(cx, |v, _cx| {
                v.store
                    .commit_native_event(
                        &mut v.data,
                        &a,
                        local_id,
                        &worker_target,
                        NativeTurnEvent::Accepted {
                            turn_id: "fixture-worker-turn".into(),
                        },
                        101,
                    )
                    .unwrap();
                assert!(v.native_lease_matches(one, &flag));
            });
            w.render_frame(cx);
            assert!(
                w.try_find(SharedString::from(format!(
                    "native-journal-record-{local_id}"
                )))
                .is_none(),
                "active worker record must not leak into a different selected thread timeline"
            );
            view.update(cx, |v, _cx| {
                v.store
                    .mark_native_unknown(&mut v.data, local_id, &worker_target, 102)
                    .unwrap();
                v.native_end_lease(one, &flag);
            });
            let v = view.read(cx);
            assert!(v.credentials.get(one).is_none());
            assert!(v.credentials.get(two).is_none());
            assert!(v.native.jobs.is_empty());
            assert!(v.busy.is_empty());
            assert!(v.data.schedules.is_empty());
            assert_eq!(v.data.messages(one)[0].text, "PRIVATE CALPICO CONTENT");
            assert_eq!(
                v.data.native_journal.get(local_id).unwrap().state(),
                NativeState::Unknown
            );
        })
        .unwrap();
        cx.run_until_parked();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&final_path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        assert_eq!(std::fs::read_to_string(&final_path).unwrap(), saved_preview);
        assert!(
            !cancelled_path.exists()
                && !stale_path.exists()
                && !changed_path.exists()
                && !account_path.exists()
        );
        let persisted: Snapshot =
            serde_json::from_slice(&std::fs::read(workspace).unwrap()).unwrap();
        assert!(persisted.native_journal.get(completed).is_ok());
        assert!(persisted.native_journal.get(unknown).is_ok());
        assert!(persisted.native_journal.get(other).is_ok());
        assert!(persisted.native_journal.get(foreign).is_ok());
        assert_eq!(
            persisted
                .native_journal
                .get(worker_id.unwrap())
                .unwrap()
                .remote_turn_id(),
            Some("fixture-worker-turn")
        );
        assert_eq!(persisted.messages(one)[0].text, "PRIVATE CALPICO CONTENT");
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[test]
    fn native_layout_screenshot_fixture() {
        std::thread::Builder::new()
            .name("native-layout-fixture".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                for mode in [ThemeMode::Light, ThemeMode::Dark] {
                    render_native_layout(1440., 900., mode);
                    render_native_layout(1024., 768., mode);
                }
            })
            .unwrap()
            .join()
            .unwrap();
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    fn render_native_layout(width: f32, height: f32, mode: ThemeMode) {
        use gpui_kit::test::TestWindowExt;
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut data = Snapshot::default();
        data.local_settings.appearance = if mode.is_dark() {
            AppearancePreference::Dark
        } else {
            AppearancePreference::Light
        };
        let mut a = Account::new(
            "Design assistant",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        a.remote_profile = Some("fixture-profile".into());
        a.remote_room = Some("fixture-room".into());
        let id = a.id;
        data.add_account(a.clone()).unwrap();
        let claim=data.native_journal.claim(&a,"native-design-review",NativeMode::ExistingThread,"gpt-6-astra","medium",
            "Review the release notes and summarize the important changes. Separate confirmed results from anything that still needs verification.",1_767_521_060_000).unwrap();
        let target = claim.draft().target().clone();
        let rid = claim.id();
        data.native_journal
            .event(
                rid,
                &target,
                NativeTurnEvent::Accepted {
                    turn_id: "fixture-review-turn".into(),
                },
                1_767_521_061_000,
            )
            .unwrap();
        data.native_journal.finish(rid,&target,Ok(NativeTurnObservation{target:target.clone(),turn_id:"fixture-review-turn".into(),
            messages:vec![NativeMessageObservation{item_id:"fixture-answer".into(),text:"The release notes are ready for review.\n\nConfirmed: the local journal records acceptance separately from completion. The new export flow preserves that distinction.\n\nNext: review the remaining platform-specific checks before announcing readiness.".into()}],
            tools:vec![NativeToolObservation{item_id:"fixture-tool".into(),name:"Read release notes".into(),completed:true}]}),1_767_521_063_000).unwrap();
        record(
            &mut data,
            &a,
            "native-design-review",
            NativeState::Unknown,
            1_767_521_120_000,
        );
        store.save(&data).unwrap();
        let mut cx = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        cx.update(|cx| Theme::change(mode, None, cx));
        let opening = cx.update(move |cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(px(width), px(height)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |window, cx| {
                    cx.new(move |cx| {
                        let mut view = View::new(store, data, window, cx);
                        view.selection = Selection::Account(id);
                        view.dot_pane = DotPane::Native;
                        view.native
                            .thread
                            .update(cx, |i, cx| i.set_value("native-design-review", window, cx));
                        view.native
                            .model
                            .update(cx, |i, cx| i.set_value("gpt-6-astra", window, cx));
                        view.native
                            .effort
                            .update(cx, |i, cx| i.set_value("medium", window, cx));
                        view.native.prompt.update(cx, |i, cx| {
                            i.set_value(
                                "Compare the remaining checks and write the next steps.",
                                window,
                                cx,
                            )
                        });
                        view.native.selected = Some((a, target));
                        view
                    })
                },
            )
        });
        cx.run_until_parked();
        let handle = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let scale=cx.update_window(handle,|_,w,cx|{
            assert_eq!(cx.theme().is_dark(), mode.is_dark());
            w.render_frame(cx);
            let header=w.find("native-layout-header").bounds();
            let journal=w.find("native-journal").bounds();
            let composer=w.find("native-layout-composer").bounds();
            assert_eq!(header.size.height,px(52.));
            // The existing short sample may wrap into two real lines at
            // compact width now that Native uses the stock auto-grow field.
            assert!(composer.size.height<=px(120.));
            assert!(journal.size.height>px(120.),"journal should retain useful height: {:?}",journal);
            assert!(header.origin.y+header.size.height<=journal.origin.y+px(2.));
            assert!(journal.origin.y+journal.size.height<=composer.origin.y+px(2.));
            assert!(composer.origin.y+composer.size.height<=px(height)+px(2.));
            assert!(w.try_find("native-review-turn").is_some());
            assert!(w.try_find("native-export-toggle").is_some());
            let identity=w.find("native-details-toggle").bounds();
            for control in ["native-export-toggle","native-back-chat","toggle-inspector"] {
                let action=w.find(control);
                let bounds=action.bounds();
                assert!(action.visible(),"selected Native header action must be visible at {width}: {control}");
                assert!(bounds.origin.x>=identity.origin.x+identity.size.width,"no Native capsule/action overlap at {width}: {control}, identity={identity:?}, action={bounds:?}");
                assert!(bounds.origin.x+bounds.size.width<=header.origin.x+header.size.width);
                assert!(bounds.origin.y>=header.origin.y&&bounds.origin.y+bounds.size.height<=header.origin.y+header.size.height);
            }

            println!("Native layout logical {width}x{height} {mode:?}: header {:?}, journal {:?}, composer {:?}",header,journal,composer);
            w.scale_factor()
        }).unwrap();
        cx.run_until_parked();
        let image = cx
            .capture_screenshot(handle)
            .expect("actual offscreen WGPU screenshot");
        assert_eq!(
            image.dimensions(),
            (
                (width * scale).round() as u32,
                (height * scale).round() as u32
            )
        );
        assert!(image.pixels().any(|p| p.0 != image.get_pixel(0, 0).0));
        if let Some(folder) = std::env::var_os("CONCLAVE_NATIVE_LAYOUT_SCREENSHOTS") {
            let folder = std::path::PathBuf::from(folder);
            std::fs::create_dir_all(&folder).unwrap();
            image
                .save(folder.join(format!(
                    "native-{}{}x{}.png",
                    if mode.is_dark() { "dark-" } else { "" },
                    width as u32,
                    height as u32
                )))
                .unwrap();
        }
        // A real unsent Native draft is already present in this fixture.
        // Both pointer and native roving keyboard activation must ask the
        // exact route owner, which refuses leaving until the draft is cleared.
        cx.update_window(handle, |_, w, cx| {
            w.click("workbench-category-Memory", cx);
            assert_eq!(
                w.within("workbench-tabs").find(0usize).selected(),
                Some(true)
            );
            assert!(w.find("native-layout-header").visible());
            assert!(w.try_find("dot-memory-count").is_none());
            w.click("workbench-category-Overview", cx);
            w.press("right", cx);
            assert_eq!(
                w.within("workbench-tabs").find(1usize).focused(),
                Some(true)
            );
            w.press("enter", cx);
            assert_eq!(
                w.within("workbench-tabs").find(0usize).selected(),
                Some(true)
            );
            assert!(w.find("native-layout-composer").visible());
            assert!(w.try_find("dot-memory-count").is_none());
            // The actual controlled disclosure cannot bypass the same draft guard.
            crate::reveal_inspector_section(w, "dot-pane-Settings", cx);
            w.click("dot-pane-Settings", cx);
            assert_eq!(w.find("dot-pane-Settings").expanded(), Some(false));
            assert_eq!(w.find("dot-pane-Native").expanded(), Some(true));
            assert!(w.find("native-layout-composer").visible());
            assert!(w.try_find("unlock").is_none());
        })
        .unwrap();
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[test]
    fn native_mode_offscreen_fixture() {
        std::thread::Builder::new()
            .name("native-mode-fixture".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise_native_mode)
            .unwrap()
            .join()
            .unwrap();
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    fn exercise_native_mode() {
        use gpui_kit::test::TestWindowExt;
        use std::{cell::RefCell, rc::Rc};
        let (mut data, one, two) = fixture();
        let a = data.account(one).unwrap().clone();
        data.native_journal
            .claim(
                &a,
                "native-one",
                NativeMode::ExistingThread,
                "fixture-model",
                "medium",
                "synthetic local journal",
                0,
            )
            .unwrap();
        data.native_journal.recover_after_restart(1);
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        store.save(&data).unwrap();
        let cell = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = cell.clone();
        let mut cx = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        cx.update(|cx| Theme::change(ThemeMode::Light, None, cx));
        let opening = cx.update(move |cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: size(px(1400.), px(1000.)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |window, cx| {
                    let view = cx.new(move |cx| View::new(store, data, window, cx));
                    *capture.borrow_mut() = Some(view.clone());
                    view
                },
            )
        });
        cx.run_until_parked();
        let handle = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click(SharedString::from(format!("account-{one}")), cx);
            w.render_frame(cx);
            if w.try_find("dot-pane-Native").is_none() {
                w.click("workbench-category-Overview", cx);
            }
            crate::reveal_inspector_section(w, "dot-pane-Native", cx);
            crate::open_inspector_section(w, "dot-pane-Native", cx);
            w.render_frame(cx);
            assert!(view.read(cx).dot_pane == DotPane::Native);
            assert!(w.try_find("native-select-thread").is_some());
            assert!(
                w.try_find("send").is_none(),
                "Calpico send absent in native view"
            );
            view.update(cx, |v, cx| {
                v.native
                    .thread
                    .update(cx, |i, cx| i.set_value("native-one", w, cx));
                v.native
                    .model
                    .update(cx, |i, cx| i.set_value("fixture-model", w, cx));
                v.native
                    .effort
                    .update(cx, |i, cx| i.set_value("medium", w, cx));
                v.native.prompt.update(cx, |i, cx| {
                    i.set_value("unsent fixture native draft", w, cx)
                });
            });
            w.render_frame(cx);
            w.click("native-select-thread", cx);
            w.render_frame(cx);
            w.click("native-review-turn", cx);
            w.render_frame(cx);
            assert!(w.try_find("native-confirm-reviewed").is_some());
            assert_eq!(
                view.read(cx).native.review.as_ref().unwrap().prompt,
                "unsent fixture native draft"
            );
            assert_eq!(view.read(cx).data.native_journal.records().len(), 1);
            // No confirmation or adapter call in this test. A synthetic
            // local credential and synthetic live lease exercise UI fences.
            view.update(cx, |v, cx| {
                let a = v.data.account(one).unwrap().clone();
                v.credentials.set(one, "fixture-not-real".into()).unwrap();
                let generation = v.native.view_generation;
                v.dot_live = Some((
                    a.clone(),
                    Arc::new(std::sync::atomic::AtomicBool::new(true)),
                ));
                assert!(
                    v.native_account(one).is_err(),
                    "stopping Calpico socket still owns its lease"
                );
                assert!(v.clear_credentials_blocked());
                v.clear_session_credentials(cx);
                assert!(v.credentials.contains(one));
                v.dot_live = None; // synthetic worker completion
                assert!(v.native_account(one).is_ok());
                v.clear_session_credentials(cx);
                assert!(!v.credentials.contains(one));
                assert!(v.native.selected.is_none());
                assert!(v.native.observed.is_none());
                assert!(v.native.review.is_none());
                assert_ne!(v.native.view_generation, generation);
                assert_eq!(
                    v.native.prompt.read(cx).value().as_ref(),
                    "unsent fixture native draft"
                );
                let mut restored = v.credentials.clone();
                restored.set(one, "fixture-not-real".into()).unwrap();
                v.install_credential_map(restored, &[a]).unwrap();
                assert!(v.native.selected.is_none());
                assert!(
                    v.native.review.is_none(),
                    "same-key restore must not revive prior approval"
                );
                assert_eq!(v.data.native_journal.records().len(), 1);
            });
            w.render_frame(cx);
            assert!(w.try_find("native-confirm-reviewed").is_none());
            w.click(SharedString::from(format!("account-{two}")), cx);
            assert!(view.read(cx).selection == Selection::Account(one));
            w.click("native-clear-draft", cx);
            w.render_frame(cx);
            w.click(SharedString::from(format!("account-{two}")), cx);
            assert!(view.read(cx).selection == Selection::Account(two));
            assert!(view.read(cx).native.selected.is_none());
            assert!(view.read(cx).native.review.is_none());
        })
        .unwrap();
        cx.run_until_parked();
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../../gui_tests/conclave_model_roster_smoke.rs"]
mod model_roster_smoke;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../../gui_tests/conclave_profile_switch_smoke.rs"]
mod profile_switch_smoke;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "native_turn_challenge_tests.rs"]
mod turn_challenge_tests;

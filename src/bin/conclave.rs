extern crate gpui_kit as gpui;

#[path = "conclave/account_create.rs"]
mod account_create;
#[path = "conclave/credential_paste.rs"]
mod credential_paste;

#[path = "conclave/account_install.rs"]
mod account_install;

#[path = "conclave/app_settings.rs"]
mod app_settings;
#[path = "conclave/artifact_author.rs"]
mod artifact_author;
#[path = "conclave/details_shortcut.rs"]
mod details_shortcut;
#[path = "conclave/dot_batch_dialog.rs"]
mod dot_batch_dialog;
#[path = "conclave/dot_delete_ui.rs"]
mod dot_delete_ui;
#[path = "conclave/dot_starters.rs"]
mod dot_starters;
#[path = "conclave/find_shortcut.rs"]
mod find_shortcut;
#[path = "conclave/group_notice_ui.rs"]
mod group_notice_ui;
#[path = "conclave/group_observed_unread_ui.rs"]
mod group_observed_unread_ui;
#[path = "conclave/live_notices.rs"]
mod live_notices;
#[path = "conclave/live_runs.rs"]
mod live_runs;
#[path = "conclave/new_bot_shortcut.rs"]
mod new_bot_shortcut;
#[path = "conclave/observed_unread_ui.rs"]
mod observed_unread_ui;
#[path = "conclave/quick_brief.rs"]
mod quick_brief;
#[path = "conclave/workspace_accounts.rs"]
mod workspace_accounts;
#[path = "conclave/workspace_context.rs"]
mod workspace_context;
#[path = "conclave/workspace_jump_shortcut.rs"]
mod workspace_jump_shortcut;
#[path = "conclave/workspace_metadata_dialog.rs"]
mod workspace_metadata_dialog;
#[path = "conclave/workspace_quota.rs"]
mod workspace_quota;
#[path = "conclave/workspace_rooms.rs"]
mod workspace_rooms;

#[path = "conclave/account_clear.rs"]
mod account_clear;

#[path = "conclave/account_avatar_ui.rs"]
mod account_avatar_ui;
#[path = "conclave/account_facts.rs"]
mod account_facts;
#[path = "conclave/account_lifecycle_runtime.rs"]
mod account_lifecycle_runtime;
#[path = "conclave/account_lifecycle_ui.rs"]
mod account_lifecycle_ui;
#[path = "conclave/account_notes.rs"]
mod account_notes;
#[path = "conclave/account_remove_unused.rs"]
mod account_remove_unused;
#[path = "conclave/account_rename.rs"]
mod account_rename;
#[path = "conclave/sections_dialog.rs"]
mod sections_dialog;

#[path = "conclave/composer_attachments.rs"]
mod composer_attachments;
#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "conclave/composer_grow.rs"]
mod composer_grow;
#[path = "conclave/goal_editor.rs"]
mod goal_editor;
#[path = "conclave/group_brief.rs"]
mod group_brief;
#[path = "conclave/group_find.rs"]
mod group_find;
#[path = "conclave/group_goal_ui.rs"]
mod group_goal_ui;
#[path = "conclave/group_links.rs"]
mod group_links;
#[path = "conclave/group_mention.rs"]
mod group_mention;
#[path = "conclave/group_reference_display.rs"]
mod group_reference_display;
#[path = "conclave/group_reply.rs"]
mod group_reply;
#[path = "conclave/group_text_reference.rs"]
mod group_text_reference;
#[path = "conclave/image_review.rs"]
mod image_review;
#[path = "conclave/mcp_import_dialog.rs"]
mod mcp_import_dialog;
#[path = "conclave/mcp_remove_dialog.rs"]
mod mcp_remove_dialog;
#[path = "conclave/memory_fast_export.rs"]
mod memory_fast_export;
#[path = "conclave/memory_local_chooser.rs"]
mod memory_local_chooser;
#[path = "conclave/memory_migration.rs"]
mod memory_migration;
#[path = "conclave/memory_organize.rs"]
mod memory_organize;
#[path = "conclave/memory_sealed_draft.rs"]
mod memory_sealed_draft;
#[path = "conclave/memory_verified_export.rs"]
mod memory_verified_export;
#[path = "conclave/mixed_attachment.rs"]
mod mixed_attachment;
#[path = "conclave/other_profile_runtime.rs"]
mod other_profile_runtime;
#[path = "conclave/page_create.rs"]
mod page_create;
#[path = "conclave/profile_create.rs"]
mod profile_create;
#[path = "conclave/selected_runtime.rs"]
mod selected_runtime;

#[path = "conclave/account_file_save.rs"]
mod account_file_save;
#[path = "conclave/markdown.rs"]
mod conclave_markdown;
#[path = "conclave/native.rs"]
mod conclave_native;
#[path = "conclave/direct_article.rs"]
mod direct_article;
#[path = "conclave/direct_copy.rs"]
mod direct_copy;
#[path = "conclave/direct_dot_text.rs"]
mod direct_dot_text;
#[path = "conclave/direct_option_inspect.rs"]
mod direct_option_inspect;
#[path = "conclave/direct_option_send.rs"]
mod direct_option_send;
#[path = "conclave/direct_reader.rs"]
mod direct_reader;
#[path = "conclave/direct_tail_badge.rs"]
mod direct_tail_badge;
#[path = "conclave/direct_task_inspect.rs"]
mod direct_task_inspect;
#[path = "conclave/dot_challenge_hold.rs"]
mod dot_challenge_hold;
#[path = "conclave/dot_file_challenge.rs"]
mod dot_file_challenge;
#[path = "conclave/group_dispatch_challenge.rs"]
mod group_dispatch_challenge;
#[path = "conclave/group_queue_removal.rs"]
mod group_queue_removal;
#[path = "conclave/group_queue_resume.rs"]
mod group_queue_resume;
#[path = "conclave/group_transcript_rows.rs"]
mod group_transcript_rows;
#[path = "conclave/history_part_save.rs"]
mod history_part_save;
#[path = "conclave/library_url_save.rs"]
mod library_url_save;
#[path = "conclave/manual_history.rs"]
mod manual_history;
#[path = "conclave/media_paint_rows.rs"]
mod media_paint_rows;
#[path = "conclave/member_actions.rs"]
mod member_actions;
#[path = "conclave/older_history.rs"]
mod older_history;
#[path = "conclave/palette_focus.rs"]
mod palette_focus;
#[path = "conclave/palette_roster.rs"]
mod palette_roster;
#[path = "conclave/prompt_actions.rs"]
mod prompt_actions;
#[path = "conclave/prompt_slash.rs"]
mod prompt_slash;
#[path = "conclave/prompt_variables.rs"]
mod prompt_variables;
#[path = "conclave/quarantine.rs"]
mod quarantine;
#[path = "conclave/remote_preview.rs"]
mod remote_preview;
#[path = "conclave/reply_files.rs"]
mod reply_files;
#[path = "conclave/reply_send.rs"]
mod reply_send;
#[path = "conclave/room_caps.rs"]
mod room_caps;
#[path = "conclave/room_member_move.rs"]
mod room_member_move;
#[path = "conclave/room_note_prompt.rs"]
mod room_note_prompt;
#[path = "conclave/room_notes.rs"]
mod room_notes;
#[path = "conclave/room_remove_empty.rs"]
mod room_remove_empty;
#[path = "conclave/room_rename.rs"]
mod room_rename;
#[path = "conclave/saved_document.rs"]
mod saved_document;
#[path = "conclave/schedule_calendar.rs"]
mod schedule_calendar;
#[path = "conclave/schedule_delete.rs"]
mod schedule_delete;
#[path = "conclave/schedule_name_edit.rs"]
mod schedule_name_edit;
#[path = "conclave/schedule_paused_run.rs"]
mod schedule_paused_run;
#[path = "conclave/schedule_retarget.rs"]
mod schedule_retarget;
#[path = "conclave/schedule_row_action.rs"]
mod schedule_row_action;
#[path = "conclave/search_jump.rs"]
mod search_jump;
#[path = "conclave/selected_export.rs"]
mod selected_export;
#[path = "conclave/short_direct_jump.rs"]
mod short_direct_jump;
#[path = "conclave/sidebar_keyboard.rs"]
mod sidebar_keyboard;
#[path = "conclave/sidebar_pin_menu.rs"]
mod sidebar_pin_menu;
#[path = "conclave/sidebar_preview.rs"]
mod sidebar_preview;
#[path = "conclave/signed_files.rs"]
mod signed_files;
#[path = "conclave/unsent.rs"]
mod unsent;

#[path = "conclave/virtual_direct.rs"]
mod virtual_direct;
#[path = "conclave/virtual_group.rs"]
mod virtual_group;
use conclave::{
    Account, Adapter, Credentials, Delivery, Error, Id, Message, Provider, RemoteDot, Role,
    RoomMode, SendOutcome, Snapshot, Store,
    cue::Agent as CueAgent,
    dsbot::Target as DsTarget,
    grok::Agent as GrokAgent,
    hark::Project as HarkProject,
    hermes::{Approval, Event as HermesEvent, Session as HermesSession},
    local_settings::AppearancePreference,
    mcp::{Server as McpServer, Session as McpSession, Tool as McpTool},
};
use gpui_kit::{
    base::{Disableable as _, TestSupportExt as _, TestTextExt as _},
    component::{
        ActiveTheme as _, Sizable, Theme, ThemeMode,
        button::{Button, ButtonVariants},
        h_flex,
        input::{Input, InputState, Textarea, TextareaState},
        v_flex,
    },
    prelude::FluentBuilder as _,
    *,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

gpui_kit::actions!(
    conclave_nav,
    [
        OpenPalette,
        OpenSearch,
        ToggleDetails,
        FindTranscript,
        OpenNewBot
    ]
);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Selection {
    Workspace,
    LiveRuns,
    Account(Id),
    Room(Id),
    Mcp,
    Search,
    Schedules,
    Slack,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum NavigationMode {
    Normal,
    LocalHistory,
}
// A Dot receipt establishes user-message delivery only. It cannot prove
// completion or authorize a bot-to-bot relay, even in autonomous mode.
const DOT_GROUP_MODE_HINT: &str =
    "Dot: reviewed handoffs only. Delivery is not a reply; no automatic relay.";
// The reader header uses the same actual shell lane widths to choose
// its composition. Keep these as the existing layout widths, not new limits.
fn sidebar_lane_width(collapsed: bool) -> Pixels {
    px(if collapsed { 60. } else { 248. })
}
fn details_lane_width(narrow: bool) -> Pixels {
    px(if narrow { 270. } else { 320. })
}

fn group_has_dot(data: &Snapshot, members: impl IntoIterator<Item = Id>) -> bool {
    members
        .into_iter()
        .any(|id| data.account(id).is_ok_and(|a| a.provider == Provider::Dot))
}
fn group_mode_label(mode: RoomMode, has_dot: bool) -> &'static str {
    match (mode, has_dot) {
        (RoomMode::Manual, _) => "Manual",
        (RoomMode::Autonomous, true) => "Bounded relay (sync only)",
        (RoomMode::Autonomous, false) => "Autonomous",
    }
}
fn route_chat_selection(data: &Snapshot, selection: Selection) -> conclave::Result<Selection> {
    match selection {
        Selection::Account(account) => match data
            .active_account(account, conclave::active_route::RouteUse::Management)?
            .owner()
        {
            conclave::room_ownership::RoomOwner::Direct => Ok(selection),
            conclave::room_ownership::RoomOwner::Group(room) => Ok(Selection::Room(room)),
        },
        _ => Ok(selection),
    }
}
#[cfg(test)]
mod group_navigation_tests {
    use super::{Selection, route_chat_selection};
    use conclave::{Account, Provider, RoomMode, Snapshot};
    #[test]
    fn group_composer_uuid_selection_and_mentions_fail_closed() {
        use super::{GroupRecipients, composer_group_targets};
        let mut data = Snapshot::default();
        let mut members = Vec::new();
        for (value, name) in [(3, "Same Bot"), (1, "Same_Bot"), (2, "Unique")] {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.id = conclave::Id::from_u128(value);
            let id = a.id;
            data.add_account(a).unwrap();
            members.push(id);
        }
        let room = data
            .create_owned_room("fixture", members.clone(), RoomMode::Manual)
            .unwrap();
        let [a, b, c] = [members[0], members[1], members[2]];
        assert!(composer_group_targets(&data, room, "no address", None).is_err());
        let mut chosen = GroupRecipients::capture(&data, room).unwrap();
        assert!(composer_group_targets(&data, room, "no address", Some(&chosen)).is_err());
        chosen.toggle(a).unwrap();
        assert_eq!(
            composer_group_targets(&data, room, "email a@b.invalid", Some(&chosen)).unwrap(),
            vec![a]
        );
        assert_eq!(
            composer_group_targets(&data, room, "(@Unique)", Some(&chosen)).unwrap(),
            vec![c]
        );
        for text in ["@unknown", "@Same_Bot", "@Unique @missing", "@"] {
            assert!(
                composer_group_targets(&data, room, text, Some(&chosen)).is_err(),
                "{text}"
            );
        }
        chosen.select_all();
        assert_eq!(
            composer_group_targets(&data, room, "all selected", Some(&chosen)).unwrap(),
            vec![a, b, c]
        );
        data.remove_owned_member(room, b).unwrap();
        assert!(composer_group_targets(&data, room, "stale membership", Some(&chosen)).is_err());
        assert_eq!(
            composer_group_targets(&data, room, "@Unique", Some(&chosen)).unwrap(),
            vec![c]
        );
        data.remove_owned_member(room, c).unwrap();
        assert!(composer_group_targets(&data, room, "sole member still explicit", None).is_err());
        assert_eq!(
            composer_group_targets(&data, room, "@Same_Bot", None).unwrap(),
            vec![a]
        );
        assert!(data.rooms[0].messages.is_empty() && data.rooms[0].queue.is_empty());
    }
    #[test]
    fn group_composer_active_gate_refuses_invalid_legacy_route_before_queueing() {
        use super::{GroupRecipients, composer_group_targets};
        let mut data = Snapshot::default();
        let account =
            Account::new("Fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        let id = account.id;
        data.add_account(account.clone()).unwrap();
        let room = data
            .create_owned_room("Fixture group", vec![id], RoomMode::Manual)
            .unwrap();
        let mut chosen = GroupRecipients::capture(&data, room).unwrap();
        chosen.toggle(id).unwrap();
        assert_eq!(
            composer_group_targets(&data, room, "literal", Some(&chosen)).unwrap(),
            vec![id]
        );

        // An ambiguous UUID remains historical owner-readable but cannot
        // receive a composer, mention, or queue authorization.
        data.accounts.push(account);
        assert!(data.require_group_owner(room, id).is_ok());
        assert!(GroupRecipients::capture(&data, room).is_err());
        assert!(composer_group_targets(&data, room, "literal", Some(&chosen)).is_err());
        assert!(composer_group_targets(&data, room, "@Fixture", Some(&chosen)).is_err());
        assert!(data.rooms[0].messages.is_empty() && data.rooms[0].queue.is_empty());
    }
    #[test]
    fn next_group_target_pin_rejects_changed_head_route_and_credential() {
        use super::GroupNextTurnPin;
        use conclave::{Credentials, Id};
        let mut data = Snapshot::default();
        let mut members = Vec::new();
        for (i, name) in [(3, "Third"), (1, "First")] {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.id = Id::from_u128(i);
            a.remote_profile = Some(format!("profile-{i}"));
            a.remote_room = Some(format!("room-{i}"));
            members.push(a.id);
            data.add_account(a).unwrap();
        }
        let room = data
            .create_owned_room("ordered", members.clone(), RoomMode::Manual)
            .unwrap();
        data.rooms[0]
            .submit("reviewed prompt".into(), &members)
            .unwrap();
        let mut credentials = Credentials::default();
        let pin = GroupNextTurnPin::capture(&data, &credentials, room).unwrap();
        assert_eq!(pin.turn.member, members[0]);
        assert_eq!(pin.account.name, "Third");
        assert!(pin.current(&data, &credentials));
        let mut changed = data.clone();
        changed.rooms[0].queue.front_mut().unwrap().prompt.push('!');
        assert!(!pin.current(&changed, &credentials));
        changed = data.clone();
        changed.rooms[0].queue.pop_front();
        assert!(!pin.current(&changed, &credentials));
        changed = data.clone();
        changed
            .accounts
            .iter_mut()
            .find(|a| a.id == members[0])
            .unwrap()
            .remote_room = Some("other-room".into());
        assert!(!pin.current(&changed, &credentials));
        credentials
            .set(members[0], "synthetic-not-used".into())
            .unwrap();
        assert!(!pin.current(&data, &credentials));
        assert_eq!(data.rooms[0].queue.len(), 2);
        assert!(data.rooms[0].active.is_none());
    }
    #[test]
    fn group_owned_route_resolves_and_restores() {
        let mut data = Snapshot::default();
        let a = Account::new(
            "Fixture Dot",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let id = a.id;
        data.add_account(a).unwrap();
        assert!(
            route_chat_selection(&data, Selection::Account(id)).unwrap() == Selection::Account(id)
        );
        let room = data
            .create_owned_room("Fixture group", vec![id], RoomMode::Manual)
            .unwrap();
        assert!(
            route_chat_selection(&data, Selection::Account(id)).unwrap() == Selection::Room(room)
        );
        data.remove_owned_member(room, id).unwrap();
        assert!(
            route_chat_selection(&data, Selection::Account(id)).unwrap() == Selection::Account(id)
        );
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum DotPane {
    Chat,
    Native,
    Profiles,
    Media,
    Library,
    Goals,
    Usage,
    Runtime,
    Settings,
}
impl DotPane {
    fn label(self) -> &'static str {
        match self {
            Self::Chat => "Chat",
            Self::Native => "Native",
            Self::Profiles => "Dots",
            Self::Media => "Media",
            Self::Library => "Library",
            Self::Goals => "Goals",
            Self::Usage => "Usage",
            Self::Runtime => "Runtime",
            Self::Settings => "Settings",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AppSettingsPage {
    Overview,
    Connections,
    DotAccounts,
    Vault,
    General,
    McpWorkspace,
    Schedules,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WorkbenchPage {
    Chat,
    Prompts,
    Context,
    Export,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TranscriptExportMode {
    Markdown,
    Json,
    Html,
}
impl TranscriptExportMode {
    fn suggested_filename(self) -> &'static str {
        match self {
            Self::Markdown => "conversation.md",
            Self::Json => "conversation.json",
            Self::Html => "conversation.html",
        }
    }
    fn path_placeholder(self) -> &'static str {
        match self {
            Self::Markdown => "New absolute .md export path",
            Self::Json => "New absolute .json export path",
            Self::Html => "New absolute .html export path",
        }
    }
}
#[derive(Clone, PartialEq, Eq)]
enum TranscriptExportScope {
    Direct(Box<Account>),
    Group {
        id: Id,
        name: String,
        members: Vec<Id>,
    },
}
impl TranscriptExportScope {
    fn capture(data: &Snapshot, selection: Selection) -> conclave::Result<Self> {
        match selection {
            Selection::Account(id) => {
                data.require_direct_owner(id)?;
                Ok(Self::Direct(Box::new(data.account(id)?.clone())))
            }
            Selection::Room(id) => {
                let room = data
                    .rooms
                    .iter()
                    .find(|room| room.id == id)
                    .ok_or(Error::NotFound)?;
                Ok(Self::Group {
                    id,
                    name: room.name.clone(),
                    members: room.members.clone(),
                })
            }
            _ => Err(Error::Invalid("select an account or room")),
        }
    }
    fn selection(&self) -> Selection {
        match self {
            Self::Direct(account) => Selection::Account(account.id),
            Self::Group { id, .. } => Selection::Room(*id),
        }
    }
    fn matches(&self, data: &Snapshot, selection: Selection) -> bool {
        Self::capture(data, selection).is_ok_and(|current| current == *self)
    }
    fn html_target(&self) -> conclave::export_html::TranscriptTarget {
        match self {
            Self::Direct(account) => {
                conclave::export_html::TranscriptTarget::DirectAccount(account.id)
            }
            Self::Group { id, .. } => conclave::export_html::TranscriptTarget::Group(*id),
        }
    }
}
// File chooser callbacks can outlive the dialog or its current destination.
// Pin only local identity/route state; never capture transcript text or
// credentials in the chooser itself.
#[derive(Clone, PartialEq, Eq)]
enum TranscriptExportOwnerPin {
    Direct(Option<Id>),
    Group(BTreeMap<Id, conclave::MemberEpoch>),
}
impl TranscriptExportOwnerPin {
    fn capture(data: &Snapshot, scope: &TranscriptExportScope) -> Option<Self> {
        match scope {
            TranscriptExportScope::Direct(account) => data
                .account_lifecycle_revision(account.id)
                .ok()
                .map(Self::Direct),
            TranscriptExportScope::Group { id, .. } => data
                .rooms
                .iter()
                .find(|room| room.id == *id)
                .map(|room| Self::Group(room.member_epochs.clone())),
        }
    }
}
#[derive(Clone, PartialEq, Eq)]
struct TranscriptExportChooser {
    token: Id,
    handle: gpui_kit::component::dialog::DialogId,
    scope: TranscriptExportScope,
    mode: TranscriptExportMode,
    owner: TranscriptExportOwnerPin,
    route_generation: Id,
    settings_generation: Id,
    path_generation: Id,
    path: String,
}

#[cfg(test)]
mod transcript_export_scope_tests {
    use super::{Selection, TranscriptExportScope};
    use conclave::{Account, Provider, RoomMode, Snapshot};
    #[test]
    fn exact_export_scope_refuses_route_owner_and_membership_change() {
        let mut data = Snapshot::default();
        let mut ids = Vec::new();
        for name in ["Direct", "Member"] {
            let mut account =
                Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            account.remote_room = Some(format!("fixture-room-{name}"));
            account.remote_profile = Some(format!("fixture-profile-{name}"));
            ids.push(account.id);
            data.add_account(account).unwrap();
        }
        let [direct, member] = [ids[0], ids[1]];
        let scope = TranscriptExportScope::capture(&data, Selection::Account(direct)).unwrap();
        assert!(scope.matches(&data, Selection::Account(direct)));
        assert!(!scope.matches(&data, Selection::Account(member)));
        data.account_mut(direct).unwrap().remote_room = Some("different-room".into());
        assert!(!scope.matches(&data, Selection::Account(direct)));
        let current = TranscriptExportScope::capture(&data, Selection::Account(direct)).unwrap();
        let group = data
            .create_owned_room("Group", vec![member], RoomMode::Manual)
            .unwrap();
        let group_scope = TranscriptExportScope::capture(&data, Selection::Room(group)).unwrap();
        assert!(TranscriptExportScope::capture(&data, Selection::Account(member)).is_err());
        data.add_owned_member(group, direct).unwrap();
        assert!(!current.matches(&data, Selection::Account(direct)));
        assert!(!group_scope.matches(&data, Selection::Room(group)));
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum InspectorCategory {
    Overview,
    Memory,
    Pages,
    Workspace,
}
impl InspectorCategory {
    fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Memory => "Memory",
            Self::Pages => "Pages",
            Self::Workspace => "Workspace",
        }
    }
    fn for_dot(pane: DotPane) -> Self {
        match pane {
            DotPane::Chat
            | DotPane::Profiles
            | DotPane::Usage
            | DotPane::Settings
            | DotPane::Runtime
            | DotPane::Native => Self::Overview,
            DotPane::Goals => Self::Memory,
            DotPane::Library | DotPane::Media => Self::Pages,
        }
    }
}
#[derive(Clone, Copy)]
enum DotUsageRead {
    Limits,
    Models,
}
enum DotUsageResult {
    Limits(conclave::dot_goal::DotRateLimits),
    Models(conclave::dot_goal::DotModelRoster),
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum DotLiveMode {
    Sse,
    Celsius,
}
impl DotLiveMode {
    fn label(self) -> &'static str {
        match self {
            Self::Sse => "Dot SSE",
            Self::Celsius => "Celsius WS",
        }
    }
}
enum DotLiveEvent {
    Sse(conclave::dot::LiveObservation),
    Celsius(conclave::dot_celsius::CelsiusObservation),
}

/// Exact painted source account/credential/roster and requested profile.
#[derive(Clone, PartialEq, Eq)]
struct ProfileSwitchUiPin {
    plan: conclave::dot_profile_switch::ProfileSwitchPlan,
    generation: Id,
    route_generation: Id,
    settings_generation: Id,
    roster: Vec<RemoteDot>,
    target: RemoteDot,
}
/// Exact locally painted Connect route, never a remote connection request.
#[derive(Clone, PartialEq, Eq)]
struct DotChatConnectPin {
    account: Account,
    pane: DotPane,
    destination: DotPane,
    credential_generation: Option<Id>,
    route_generation: Id,
    settings_generation: Id,
}
/// A local-only shortcut into the existing explicit verified history controls.
#[derive(Clone, PartialEq, Eq)]
struct DotEmptyHistoryPin {
    account: Account,
    pane: DotPane,
    credential_generation: Id,
    route_generation: Id,
    settings_generation: Id,
}
struct DotImageDraft {
    target: Account,
    source: image_review::ImageSourcePin,
    image: Arc<conclave::attachment::PreparedImage>,
    preview: Arc<Image>,
}
// Keep the system chooser's unavailable state distinct from normal
// cancellation. Never surface raw platform/service error payloads or infer a
// packaging mode; on Linux the shared GPUI chooser uses the XDG FileChooser.
#[derive(Clone, Copy)]
enum SystemChooserFailure {
    Select,
    Read,
    Save { paused_group: bool },
}
fn system_chooser_failure_status(failure: SystemChooserFailure) -> String {
    let (kind, outcome) = match failure {
        SystemChooserFailure::Select => ("file", "Nothing selected."),
        SystemChooserFailure::Read => ("file", "No file read."),
        SystemChooserFailure::Save {
            paused_group: false,
        } => ("Save", "Nothing downloaded."),
        SystemChooserFailure::Save { paused_group: true } => (
            "Save",
            "Group observation remains stopped; nothing downloaded.",
        ),
    };
    #[cfg(target_os = "linux")]
    let guidance = " Check XDG desktop portal FileChooser support.";
    #[cfg(not(target_os = "linux"))]
    let guidance = "";
    format!("System {kind} chooser unavailable.{guidance} {outcome}")
}

/// Session-only exact paths returned by the native picker, never a parent
/// folder grant. The editable row text may change name/MIME, not path.
#[derive(Clone, PartialEq, Eq)]
struct PickedDotFiles {
    target: Account,
    paths: Vec<std::path::PathBuf>,
    image: bool,
}
enum PickedDotSelection {
    Generic(PickedDotFiles, String),
    Image(PickedDotFiles),
    Mixed(mixed_attachment::Choice),
}
impl PickedDotFiles {
    fn classify(
        target: Account,
        paths: Vec<std::path::PathBuf>,
    ) -> conclave::Result<PickedDotSelection> {
        let is_image = |p: &std::path::Path| {
            let ext = p
                .extension()
                .and_then(|v| v.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            matches!(
                ext.as_str(),
                "png"
                    | "jpg"
                    | "jpeg"
                    | "gif"
                    | "webp"
                    | "bmp"
                    | "tiff"
                    | "svg"
                    | "ico"
                    | "heic"
                    | "heif"
                    | "avif"
            )
        };
        if paths.iter().any(|p| is_image(p)) {
            if paths.len() != 1 {
                return mixed_attachment::Choice::from_paths(&target, paths)
                    .map(PickedDotSelection::Mixed);
            }
            let path = &paths[0];
            let ext = path
                .extension()
                .and_then(|v| v.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if !matches!(ext.as_str(), "png" | "jpg" | "jpeg") {
                return Err(Error::Invalid("only one PNG/JPEG image is supported"));
            }
            let text = path.to_str().ok_or(Error::Invalid("UTF-8 image path"))?;
            if !path.is_absolute()
                || text.len() > 4096
                || text.chars().any(char::is_control)
                || path.file_name().is_none()
                || path.components().any(|c| {
                    matches!(
                        c,
                        std::path::Component::ParentDir | std::path::Component::CurDir
                    )
                })
            {
                return Err(Error::Invalid("absolute bounded chooser image path"));
            }
            return Ok(PickedDotSelection::Image(Self {
                target,
                paths,
                image: true,
            }));
        }
        let (picked, rows) = Self::prepare(target, paths)?;
        Ok(PickedDotSelection::Generic(picked, rows))
    }
    fn prepare(
        target: Account,
        paths: Vec<std::path::PathBuf>,
    ) -> conclave::Result<(Self, String)> {
        if paths.is_empty() || paths.len() > conclave::dot_upload::MAX_FILES {
            return Err(Error::Limit);
        }
        let mut unique_paths = std::collections::BTreeSet::new();
        let mut names = std::collections::BTreeSet::new();
        let mut rows = Vec::new();
        for path in &paths {
            let text = path.to_str().ok_or(Error::Invalid("UTF-8 file path"))?;
            if !path.is_absolute()
                || text.trim() != text
                || text.contains('|')
                || text.chars().any(char::is_control)
                || path.components().any(|c| {
                    matches!(
                        c,
                        std::path::Component::ParentDir | std::path::Component::CurDir
                    )
                })
                || !unique_paths.insert(path)
            {
                return Err(Error::Invalid("absolute unique chooser file paths"));
            }
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or(Error::Invalid("upload filename"))?;
            let extension = path
                .extension()
                .and_then(|v| v.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let mime = match extension.as_str() {
                "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tiff" | "svg" | "ico" => {
                    return Err(Error::Invalid("use the separate image preview for images"));
                }
                "txt" | "log" => "text/plain",
                "md" | "markdown" => "text/markdown",
                "csv" => "text/csv",
                "tsv" => "text/tab-separated-values",
                "json" => "application/json",
                "xml" => "application/xml",
                "html" | "htm" => "text/html",
                "pdf" => "application/pdf",
                "zip" => "application/zip",
                "gz" => "application/gzip",
                "tar" => "application/x-tar",
                "7z" => "application/x-7z-compressed",
                "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
                "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
                "pptx" => {
                    "application/vnd.openxmlformats-officedocument.presentationml.presentation"
                }
                "odt" => "application/vnd.oasis.opendocument.text",
                "ods" => "application/vnd.oasis.opendocument.spreadsheet",
                "mp3" => "audio/mpeg",
                "wav" => "audio/wav",
                "m4a" => "audio/mp4",
                "aac" => "audio/aac",
                "ogg" | "oga" => "audio/ogg",
                "flac" => "audio/flac",
                "mp4" | "m4v" => "video/mp4",
                "webm" => "video/webm",
                "mov" => "video/quicktime",
                "mkv" => "video/x-matroska",
                "avi" => "video/x-msvideo",
                _ => "application/octet-stream",
            };
            conclave::dot_upload::validate_selection_metadata(name, mime)?;
            if !names.insert(name) {
                return Err(Error::Conflict);
            }
            rows.push(format!("{text} | {name} | {mime}"));
        }
        let rows = rows.join("\n");
        if rows.len() > 16 * 1024 {
            return Err(Error::Limit);
        }
        Ok((
            Self {
                target,
                paths,
                image: false,
            },
            rows,
        ))
    }
}
/// Session-only reviewed bytes. Only the journal is persisted, never paths or bytes.
struct DotFilesDraft {
    review_id: Id,
    root: String,
    selection: String,
    prompt: String,
    prepared: conclave::dot_upload::PreparedFiles,
    journal: conclave::DotFileJournal,
}
impl DotFilesDraft {
    #[cfg(test)]
    fn open(
        account: &Account,
        root: String,
        selection: String,
        prompt: String,
    ) -> conclave::Result<Self> {
        Self::open_mode(account, root, selection, prompt, None)
    }
    fn open_mode(
        account: &Account,
        root: String,
        selection: String,
        prompt: String,
        picker: Option<PickedDotFiles>,
    ) -> conclave::Result<Self> {
        if prompt.len() > conclave::MAX_TEXT {
            return Err(Error::Invalid("bounded optional file caption"));
        }
        if (picker.is_none()
            && (!std::path::Path::new(&root).is_absolute() || root.chars().any(char::is_control)))
            || selection.len() > 16 * 1024
        {
            return Err(Error::Invalid(
                "absolute approved folder and bounded file list",
            ));
        }
        let selected = Self::parse_rows(&selection)?;
        let prepared = if let Some(picker) = picker {
            if picker.target != *account || picker.image {
                return Err(Error::Conflict);
            }
            conclave::dot_upload::PreparedFiles::open_picker_selection(
                account,
                &selected,
                &picker.paths,
                true,
            )?
        } else {
            let scope = conclave::workspace::Scope::new(&[std::path::PathBuf::from(&root)])?;
            conclave::dot_upload::PreparedFiles::open(&scope, account, &selected, true)?
        };
        let journal = conclave::DotFileJournal::new(account, &prompt, prepared.receipts())?;
        Ok(Self {
            review_id: Id::new_v4(),
            root,
            selection,
            prompt,
            prepared,
            journal,
        })
    }
    fn parse_rows(
        selection: &str,
    ) -> conclave::Result<Vec<conclave::dot_upload::FileSelection<'_>>> {
        if selection.len() > 16 * 1024 {
            return Err(Error::Limit);
        }
        let mut selected = Vec::new();
        for line in selection.lines().filter(|line| !line.trim().is_empty()) {
            let parts: Vec<_> = line.split('|').map(str::trim).collect();
            let [path, name, mime] = parts.as_slice() else {
                return Err(Error::Invalid(
                    "each file line needs path | upload name | MIME",
                ));
            };
            let (path, name, mime) = (*path, *name, *mime);
            if !std::path::Path::new(path).is_absolute() || path.chars().any(char::is_control) {
                return Err(Error::Invalid("absolute file path"));
            }
            if selected.len() == conclave::dot_upload::MAX_FILES {
                return Err(Error::Limit);
            }
            conclave::dot_upload::validate_selection_metadata(name, mime)?;
            selected.push(conclave::dot_upload::FileSelection {
                path: std::path::Path::new(path),
                name,
                mime_type: mime,
            });
        }
        if selected.is_empty() {
            return Err(Error::Invalid("select 1–8 generic files"));
        }
        Ok(selected)
    }
    fn matches(&self, account: &Account, root: &str, selection: &str, prompt: &str) -> bool {
        self.prepared.target() == account
            && self.root == root
            && self.selection == selection
            && self.prompt == prompt
    }
    fn approve(
        self,
        account: &Account,
    ) -> conclave::Result<(Message, conclave::dot_upload::ApprovedFiles)> {
        let message = Message::new_dot_file(account, self.prompt, self.journal.clone())?;
        let approved = self
            .prepared
            .approve(account, &message, &self.journal.files, true)?;
        Ok((message, approved))
    }
}
#[cfg(test)]
mod dot_file_gui_tests {
    use super::DotFilesDraft;
    use conclave::{Account, Provider};
    fn target() -> Account {
        let mut a = Account::new("Dot", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some("profile-fixture".into());
        a.remote_room = Some("room-fixture".into());
        a
    }
    #[test]
    fn system_chooser_unavailable_guidance_is_local_and_scope_specific() {
        use super::{SystemChooserFailure as Failure, system_chooser_failure_status as status};
        #[cfg(target_os = "linux")]
        let guidance = " Check XDG desktop portal FileChooser support.";
        #[cfg(not(target_os = "linux"))]
        let guidance = "";
        for (failure, kind, outcome) in [
            (Failure::Select, "file", "Nothing selected."),
            (Failure::Read, "file", "No file read."),
            (
                Failure::Save {
                    paused_group: false,
                },
                "Save",
                "Nothing downloaded.",
            ),
            (
                Failure::Save { paused_group: true },
                "Save",
                "Group observation remains stopped; nothing downloaded.",
            ),
        ] {
            assert_eq!(
                status(failure),
                format!("System {kind} chooser unavailable.{guidance} {outcome}")
            );
        }
    }

    #[test]
    fn native_picker_row_metadata_and_exact_paths() {
        let a = target();
        let one = tempfile::tempdir().unwrap();
        let two = tempfile::tempdir().unwrap();
        let p = one.path().join("document.pdf");
        let q = two.path().join("table.csv");
        let paths = vec![p.clone(), q.clone()];
        // Choosing paths does not read bytes or require the file to exist.
        let (picked, rows) = super::PickedDotFiles::prepare(a.clone(), paths).unwrap();
        assert!(rows.contains("document.pdf | application/pdf"));
        assert!(rows.contains("table.csv | text/csv"));
        std::fs::write(&p, b"synthetic pdf-like generic bytes").unwrap();
        std::fs::write(&q, b"a,b\n1,2").unwrap();
        let renamed = rows.replace(" | document.pdf | ", " | reviewed.pdf | ");
        let review = DotFilesDraft::open_mode(
            &a,
            "".into(),
            renamed.clone(),
            "".into(),
            Some(picked.clone()),
        )
        .unwrap();
        assert_eq!(review.journal.files[0].name, "reviewed.pdf");
        let changed = renamed.replace(q.to_str().unwrap(), p.to_str().unwrap());
        assert!(
            DotFilesDraft::open_mode(&a, "/".into(), changed, "".into(), Some(picked.clone()))
                .is_err()
        );
        let mut different = a.clone();
        different.remote_room = Some("other-room".into());
        assert!(
            DotFilesDraft::open_mode(&different, "".into(), renamed, "".into(), Some(picked))
                .is_err()
        );
        for file in ["picture.png", "bad|name.txt", "relative.txt"] {
            let path = if file == "relative.txt" {
                std::path::PathBuf::from(file)
            } else {
                one.path().join(file)
            };
            assert!(super::PickedDotFiles::prepare(a.clone(), vec![path]).is_err());
        }
    }
    #[test]
    fn native_picker_uses_source_backed_audio_video_mime_hints() {
        let a = target();
        let dir = tempfile::tempdir().unwrap();
        // BotArk mediaMime.ts filename hints. Choosing paths never reads
        // or claims decoded media; the user still reviews exact MIME/bytes.
        for (name, mime) in [
            ("recording.M4A", "audio/mp4"),
            ("audio.aac", "audio/aac"),
            ("note.ogg", "audio/ogg"),
            ("note.oga", "audio/ogg"),
            ("lossless.flac", "audio/flac"),
            ("clip.m4v", "video/mp4"),
            ("clip.mov", "video/quicktime"),
            ("clip.mkv", "video/x-matroska"),
            ("clip.avi", "video/x-msvideo"),
            ("unknown.xyz", "application/octet-stream"),
        ] {
            let path = dir.path().join(name);
            let (picked, rows) =
                super::PickedDotFiles::prepare(a.clone(), vec![path.clone()]).unwrap();
            assert!(!path.exists());
            let selected = DotFilesDraft::parse_rows(&rows).unwrap();
            assert_eq!(selected[0].path, path);
            assert_eq!(selected[0].name, name);
            assert_eq!(selected[0].mime_type, mime);
            // Synthetic opaque bytes prove the displayed hint survives
            // review without rewriting the file or silently inferring MIME.
            std::fs::write(&path, b"synthetic reviewed media payload").unwrap();
            let draft =
                DotFilesDraft::open_mode(&a, "".into(), rows, "".into(), Some(picked)).unwrap();
            assert_eq!(draft.journal.files[0].name, name);
            assert_eq!(draft.journal.files[0].mime_type, mime);
        }
        // Images still go through the existing independent classifier.
        assert!(matches!(
            super::PickedDotFiles::classify(a.clone(), vec![dir.path().join("photo.JPG")]).unwrap(),
            super::PickedDotSelection::Image(_)
        ));
        assert!(super::PickedDotFiles::classify(a, vec![dir.path().join("photo.avif")]).is_err());
    }
    #[test]
    fn reviewed_batch_pins_prompt_target_names_and_metadata_only() {
        let temp = tempfile::tempdir().unwrap();
        let first = temp.path().join("local-private-a.txt");
        let second = temp.path().join("local-private-b.txt");
        std::fs::write(&first, b"fixture private payload A").unwrap();
        std::fs::write(&second, b"fixture private payload B").unwrap();
        let root = temp.path().display().to_string();
        let selection = format!(
            "{} | a.txt | text/plain\n{} | b.txt | text/plain",
            first.display(),
            second.display()
        );
        let a = target();
        let review =
            DotFilesDraft::open(&a, root.clone(), selection.clone(), "exact prompt".into())
                .unwrap();
        assert_eq!(review.journal.files.len(), 2);
        assert_eq!(review.journal.files[0].name, "a.txt");
        assert_eq!(review.journal.files[1].bytes, 25);
        assert!(review.matches(&a, &root, &selection, "exact prompt"));
        assert!(!review.matches(&a, &root, &selection, "changed prompt"));
        assert!(!review.matches(
            &a,
            &root,
            &selection.replace("a.txt", "new.txt"),
            "exact prompt"
        ));
        let mut other = a.clone();
        other.remote_room = Some("other-room".into());
        assert!(!review.matches(&other, &root, &selection, "exact prompt"));
        // A changed disk file does not replace the already reviewed immutable bytes.
        std::fs::write(&first, b"changed bytes").unwrap();
        let manifest = review.journal.clone();
        assert_eq!(review.prepared.receipts()[0], manifest.files[0]);
        let (message, approved) = review.approve(&a).unwrap();
        drop(approved); // No remote call.
        let stored = serde_json::to_string(&message).unwrap();
        assert!(!stored.contains(&root));
        assert!(!stored.contains("local-private-a"));
        assert!(!stored.contains("fixture private payload"));
        assert_eq!(message.dot_file_upload.unwrap(), manifest);
    }
    #[test]
    fn malformed_relative_outside_or_image_selection_never_prepares() {
        let dir = tempfile::tempdir().unwrap();
        let outsider = tempfile::tempdir().unwrap();
        let a = target();
        let root = dir.path().display().to_string();
        let outside = outsider.path().join("file.txt");
        std::fs::write(&outside, b"outside").unwrap();
        let png = dir.path().join("tiny.png");
        image::RgbImage::from_pixel(1, 1, image::Rgb([1, 2, 3]))
            .save(&png)
            .unwrap();
        for input in [
            "relative.txt | f.txt | text/plain".into(),
            "missing fields".into(),
            format!("{} | f.txt | text/plain", outside.display()),
            format!("{} | f.txt | application/octet-stream", png.display()),
        ] {
            assert!(DotFilesDraft::open(&a, root.clone(), input, "prompt".into()).is_err());
        }
    }
}
#[cfg(target_os = "linux")]
fn save_with_media_candidate(
    download: &conclave::dot::Downloaded,
    destination: &conclave::export::PinnedOutput,
    scope: Option<conclave::download_preview::SavedMediaScope>,
) -> conclave::Result<Option<conclave::download_preview::SavedPreview>> {
    use conclave::download_preview::SavedPreview;
    match (download.receipt().mime_type.as_deref(), scope) {
        (Some("audio/wav" | "audio/x-wav"), Some(scope)) => download
            .save_pinned_with_scoped_audio_candidate(destination, scope)
            .map(|candidate| candidate.map(|audio| SavedPreview::Audio(Box::new(audio)))),
        #[cfg(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64"))]
        (Some("application/pdf"), Some(scope)) => download
            .save_pinned_with_pdf_candidate(destination, scope)
            .map(|candidate| candidate.map(|pdf| SavedPreview::Pdf(Box::new(pdf)))),
        _ => download.save_pinned_with_preview(destination),
    }
}

struct DotSavedPreview {
    snapshot_id: Id,
    target: Account,
    snapshot: conclave::download_preview::SavedPreview,
    transient: Option<remote_preview::PreviewPin>,
    visible: bool,
    image: Option<Arc<Image>>,
}
impl DotSavedPreview {
    fn new(target: Account, snapshot: conclave::download_preview::SavedPreview) -> Self {
        Self {
            snapshot_id: Id::new_v4(),
            target,
            snapshot,
            transient: None,
            visible: false,
            image: None,
        }
    }
    fn toggle(&mut self) {
        if self.visible {
            self.visible = false;
            self.image = None;
        } else {
            if let conclave::download_preview::SavedPreview::Image(snapshot) = &self.snapshot {
                // Only the normalized, bounded PNG byte snapshot enters GPUI.
                // No disk reread, URL, or local upload approval is involved.
                self.image = Some(Arc::new(Image::from_bytes(
                    ImageFormat::Png,
                    snapshot.png().to_vec(),
                )));
            }
            self.visible = true;
        }
    }
}
/// In-memory composer selection, scoped to one exact group membership roster.
/// Never saved, used for retries, or treated as authorization for a changed
/// profile, remote room, account identity or later membership epoch.
#[derive(PartialEq, Eq)]
struct GroupRecipients {
    room: Id,
    roster: BTreeMap<Id, (Account, conclave::MemberEpoch)>,
    selected: BTreeSet<Id>,
    // The visible row order is part of the exact presentation.
    order: Vec<Id>,
}
impl GroupRecipients {
    fn capture(data: &Snapshot, room: Id) -> conclave::Result<Self> {
        let r = data
            .rooms
            .iter()
            .find(|r| r.id == room)
            .ok_or(Error::NotFound)?;
        let mut roster = BTreeMap::new();
        for member in &r.members {
            let account = data
                .active_account(*member, conclave::active_route::RouteUse::Group(room))?
                .account()
                .clone();
            let epoch = r.member_epoch(*member)?;
            if roster.insert(*member, (account, epoch)).is_some() {
                return Err(Error::Conflict);
            }
        }
        if roster.is_empty() {
            return Err(Error::Invalid("no group members"));
        }
        Ok(Self {
            room,
            roster,
            selected: BTreeSet::new(),
            order: r.members.clone(),
        })
    }
    fn matches(&self, data: &Snapshot, room: Id) -> bool {
        self.room == room
            && Self::capture(data, room)
                .is_ok_and(|fresh| fresh.roster == self.roster && fresh.order == self.order)
    }
    /// Exact roster and selected chips shown in one frame. A stale retained
    /// selection is not displayed, but is never silently replaced by a
    /// callback captured for an earlier roster or earlier selected set.
    fn presented(data: &Snapshot, room: Id, selection: Option<&Self>) -> conclave::Result<Self> {
        let mut pin = Self::capture(data, room)?;
        if let Some(previous) =
            selection.filter(|s| s.room == room && s.roster == pin.roster && s.order == pin.order)
        {
            pin.selected = previous.selected.clone();
        }
        Ok(pin)
    }
    fn toggle(&mut self, member: Id) -> conclave::Result<()> {
        if !self.roster.contains_key(&member) {
            return Err(Error::Conflict);
        }
        if !self.selected.remove(&member) {
            self.selected.insert(member);
        }
        Ok(())
    }
    fn select_all(&mut self) {
        self.selected = self.roster.keys().copied().collect();
    }
}
// Exact token-start grammar mirrors group_address's public user resolver.
// A recognized explicit @ must be validated by that core resolver, never
// rescued by a checkbox selection. Embedded email addresses are not mentions.
fn group_text_has_explicit_recipient(text: &str) -> bool {
    const LEADING: &[char] = &['(', '[', '{', '<', '"', '\''];
    text.split_whitespace()
        .any(|raw| raw.trim_start_matches(LEADING).starts_with('@'))
}
fn composer_group_targets(
    data: &Snapshot,
    room: Id,
    text: &str,
    selection: Option<&GroupRecipients>,
) -> conclave::Result<Vec<Id>> {
    if group_text_has_explicit_recipient(text) {
        return conclave::group_address::group_user_targets(data, room, text);
    }
    let selection = selection.ok_or(Error::Invalid("choose group recipients or exact @aliases"))?;
    if !selection.matches(data, room) {
        return Err(Error::Conflict);
    }
    if selection.selected.is_empty() {
        return Err(Error::Invalid("choose group recipients or exact @aliases"));
    }
    for member in &selection.selected {
        data.active_account(*member, conclave::active_route::RouteUse::Group(room))?;
    }
    Ok(selection
        .order
        .iter()
        .copied()
        .filter(|id| selection.selected.contains(id))
        .collect())
}
/// One exact painted queue head; never dispatch a replacement turn through
/// a stale button. This local pin includes the owning membership and account
/// route and current credential generation, never credential bytes.
#[derive(PartialEq, Eq)]
struct GroupNextTurnPin {
    room: Id,
    turn: conclave::room::RoomTurn,
    account: Account,
    epoch: conclave::MemberEpoch,
    credential_generation: Option<Id>,
}
impl GroupNextTurnPin {
    fn capture(data: &Snapshot, credentials: &Credentials, room: Id) -> conclave::Result<Self> {
        let r = data
            .rooms
            .iter()
            .find(|r| r.id == room)
            .ok_or(Error::NotFound)?;
        if r.active.is_some() || r.paused.is_some() {
            return Err(Error::Conflict);
        }
        let turn = r.queue.front().ok_or(Error::NotFound)?.clone();
        let account = data
            .active_account(turn.member, conclave::active_route::RouteUse::Group(room))?
            .account()
            .clone();
        let epoch = r.member_epoch(turn.member)?;
        let credential_generation = credentials.generation(turn.member);
        Ok(Self {
            room,
            turn,
            account,
            epoch,
            credential_generation,
        })
    }
    fn current(&self, data: &Snapshot, credentials: &Credentials) -> bool {
        Self::capture(data, credentials, self.room).is_ok_and(|fresh| fresh == *self)
    }
}
/// BotArk TranscriptSearchBar / findMessageMatchIds local direct transcript
/// search. Match only the currently selected account's visible transcript.
struct DirectTranscriptSearch {
    account: Account,
    session: Id,
    last_query: String,
    selected: Option<Id>,
    filter: bool,
}
/// Borrow the common undeleted path without copying large chat histories.
fn current_chat_rows<'a>(
    data: &Snapshot,
    target: conclave::export_html::TranscriptTarget,
    messages: &'a [Message],
) -> std::borrow::Cow<'a, [Message]> {
    if let conclave::export_html::TranscriptTarget::DirectAccount(id) = target {
        let index = data.dot_direct_deletion_index(id);
        if messages.iter().any(|m| {
            m.remote_id
                .as_deref()
                .is_some_and(|remote| index.contains(remote))
        }) {
            return std::borrow::Cow::Owned(
                messages
                    .iter()
                    .map(|m| {
                        conclave::export::current_direct_transcript_row(&index, m).into_owned()
                    })
                    .collect(),
            );
        }
        return std::borrow::Cow::Borrowed(messages);
    }
    if messages
        .iter()
        .any(|m| conclave::export::is_remote_deleted(data, target, m))
    {
        std::borrow::Cow::Owned(
            messages
                .iter()
                .map(|m| conclave::export::current_transcript_row(data, target, m).into_owned())
                .collect(),
        )
    } else {
        std::borrow::Cow::Borrowed(messages)
    }
}
fn direct_message_hits(messages: &[Message], query: &str) -> Vec<Id> {
    direct_message_hits_from(
        messages
            .iter()
            .map(|m| (m.id, m.created_at_ms, m.text.as_str())),
        query,
    )
}
fn current_direct_message_hits(data: &Snapshot, id: Id, query: &str) -> Vec<Id> {
    let index = data.dot_direct_deletion_index(id);
    direct_message_hits_from(
        data.messages(id).iter().map(|m| {
            let text = if m
                .remote_id
                .as_deref()
                .is_some_and(|remote| index.contains(remote))
            {
                conclave::export::REMOTE_DELETED_NOTICE
            } else {
                &m.text
            };
            (m.id, m.created_at_ms, text)
        }),
        query,
    )
}
fn direct_message_hits_from<'a>(
    messages: impl Iterator<Item = (Id, u64, &'a str)>,
    query: &str,
) -> Vec<Id> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() || needle.len() > 4096 {
        return vec![];
    }
    let mut last_stamp = 0;
    let mut hits = Vec::new();
    for (id, stamp, text) in messages {
        if stamp != 0 {
            last_stamp = stamp;
        }
        if text.to_lowercase().contains(&needle) {
            hits.push((last_stamp, id));
        }
    }
    hits.sort_by_key(|(stamp, _)| *stamp);
    hits.into_iter().map(|(_, id)| id).collect()
}
fn direct_hit_step(hits: &[Id], selected: Option<Id>, direction: i32) -> Option<Id> {
    if hits.is_empty() {
        return None;
    }
    let index = selected
        .and_then(|id| hits.iter().position(|m| *m == id))
        .unwrap_or(0);
    let next = (index as i64 + direction as i64).rem_euclid(hits.len() as i64) as usize;
    Some(hits[next])
}
#[cfg(test)]
mod direct_transcript_search_tests {
    use super::{direct_hit_step, direct_message_hits};
    use conclave::{Delivery, Message, Role};
    #[test]
    fn direct_transcript_exact_local_ids_unicode_and_wrap() {
        let mut late = Message::new(
            Role::Assistant,
            "Needle ДАННЫЕ".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        late.created_at_ms = 20;
        let mut first =
            Message::new(Role::User, "needle данные".into(), None, Delivery::Accepted).unwrap();
        first.created_at_ms = 10;
        let mut unrelated = Message::new(
            Role::Assistant,
            "other text".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        unrelated.created_at_ms = 0;
        let ids = direct_message_hits(&[late.clone(), first.clone(), unrelated], "  ДаНнЫе ");
        assert_eq!(ids, vec![first.id, late.id]);
        assert_eq!(direct_hit_step(&ids, Some(first.id), -1), Some(late.id));
        assert_eq!(direct_hit_step(&ids, Some(late.id), 1), Some(first.id));
        assert!(direct_message_hits(&[late.clone()], "  ").is_empty());
        assert!(direct_message_hits(&[late], "unknown").is_empty());
        assert_eq!(direct_hit_step(&[], None, 1), None);
    }
}
/// One explicit, in-memory fill form bound to the exact direct conversation
/// and template revisions. It never writes values to the prompt library.
enum PromptFillTarget {
    Empty {
        account: Box<Account>,
        generation: Option<Id>,
    },
    Slash(Box<prompt_slash::SlashPin>),
}
/// One exact reviewed expansion. Re-reviewing even identical values creates
/// a new presentation identity; an old confirmation cannot authorize it.
struct ReviewedPromptExpansion {
    id: Id,
    expanded: prompt_variables::Expanded,
}
struct PromptFill {
    id: Id,
    dialog: gpui_kit::component::dialog::DialogId,
    target: PromptFillTarget,
    focus: FocusHandle,
    template: conclave::prompts::PromptTemplate,
    parsed: prompt_variables::Template,
    fields: Vec<(String, Entity<InputState>)>,
    reviewed: Option<ReviewedPromptExpansion>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum PromptTransferKind {
    Import,
    Export,
}
enum PromptTransferReview {
    Import(conclave::prompts::PromptImportReview),
    Export(conclave::prompts::PromptExportReview),
}
impl PromptTransferReview {
    fn approval(&self) -> &str {
        match self {
            Self::Import(review) => &review.summary().approval_sha256,
            Self::Export(review) => &review.summary().approval_sha256,
        }
    }
}
#[derive(Clone, PartialEq, Eq)]
struct PromptTransferScope {
    dialog: gpui_kit::component::dialog::DialogId,
    selection: Selection,
    settings: Option<app_settings::SettingsScopePin>,
    route_generation: Id,
}
#[derive(Clone, PartialEq, Eq)]
struct PromptTransferPin {
    scope: PromptTransferScope,
    transfer: Id,
    generation: Id,
    kind: PromptTransferKind,
    path: String,
}
enum PromptChooserFailure {
    SelectionCount,
    Unavailable,
}
struct PromptTransfer {
    id: Id,
    scope: PromptTransferScope,
    generation: Id,
    kind: PromptTransferKind,
    path_value: String,
    chooser: Option<PromptTransferPin>,
    reviewed: Option<(String, PromptTransferReview)>,
    preview_index: usize,
    feedback: Option<(String, bool)>,
}
/// Direct auto-observation keeps its credential epoch even between polls.
struct DirectWatch {
    watch: conclave::dot::Watch,
    credential_generation: Id,
}
impl DirectWatch {
    fn account(&self) -> Id {
        self.watch.account()
    }
    fn matches(&self, account: &Account) -> bool {
        self.watch.matches(account)
    }
    fn claim(&mut self, now: u64) -> bool {
        self.watch.claim(now)
    }
}
/// Only automatic direct reads are cancelled here; their busy leases survive
/// until exact worker completion. A manual history read has no watch lease.
fn cancel_direct_watch_leases(leases: &BTreeMap<Id, Arc<AtomicBool>>) {
    for flag in leases.values() {
        flag.store(true, Ordering::Release);
    }
}
#[cfg(test)]
mod direct_watch_lease_tests {
    use super::cancel_direct_watch_leases;
    use conclave::Id;
    use std::{
        collections::BTreeMap,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
    };
    #[test]
    fn direct_watch_stop_preserves_busy_until_worker_and_never_cancels_manual() {
        let auto = Id::new_v4();
        let manual = Id::new_v4();
        let automatic_flag = Arc::new(AtomicBool::new(false));
        let manual_flag = Arc::new(AtomicBool::new(false));
        let busy = BTreeMap::from([
            (auto, automatic_flag.clone()),
            (manual, manual_flag.clone()),
        ]);
        let leases = BTreeMap::from([(auto, automatic_flag.clone())]);
        cancel_direct_watch_leases(&leases);
        assert!(automatic_flag.load(Ordering::Acquire));
        assert!(!manual_flag.load(Ordering::Acquire));
        assert!(Arc::ptr_eq(&busy[&auto], &leases[&auto]));
        assert_eq!(busy.len(), 2);
        let restarted = Arc::new(AtomicBool::new(false));
        assert!(!Arc::ptr_eq(&leases[&auto], &restarted));
        assert!(!restarted.load(Ordering::Acquire));
    }
    #[cfg(all(feature = "desktop-smoke", target_os = "linux"))]
    #[test]
    fn native_direct_watch_stop_and_navigation_keep_auto_and_manual_busy() {
        use super::{Account, DirectWatch, DotPane, Provider, Selection, Snapshot, Store, View};
        use gpui_kit::{
            AppContext as _, Bounds, Entity, SharedString, WindowBounds, WindowOptions, px, size,
        };
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                use gpui_kit::test::TestWindowExt;
                let dir = tempfile::tempdir().unwrap();
                let store = Store::new(dir.path().join("state.json")).lock().unwrap();
                let mut state = Snapshot::default();
                let mut ids = Vec::new();
                for name in ["automatic", "manual"] {
                    let mut a =
                        Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
                    a.remote_profile = Some(format!("fixture-{name}"));
                    a.remote_room = Some(format!("fixture-room-{name}"));
                    ids.push(a.id);
                    state.add_account(a).unwrap();
                }
                store.save(&state).unwrap();
                let (auto, manual) = (ids[0], ids[1]);
                let view_cell = std::rc::Rc::new(std::cell::RefCell::new(None::<Entity<View>>));
                let capture = view_cell.clone();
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
                        move |window, cx| {
                            let view = cx.new(move |cx| {
                                let mut v = View::new(store, state, window, cx);
                                v.selection = Selection::Account(auto);
                                v.dot_pane = DotPane::Chat;
                                v.inspector = true;
                                v
                            });
                            *capture.borrow_mut() = Some(view.clone());
                            view
                        },
                    )
                });
                cx.run_until_parked();
                let window = cx.update(|app| app.windows().last().copied()).unwrap();
                drop(opening);
                let view = view_cell.borrow_mut().take().unwrap();
                cx.update_window(window, |_, window, cx| {
                    let seed = |v: &mut View| {
                        let flag = Arc::new(AtomicBool::new(false));
                        v.dot_watch = Some(DirectWatch {
                            watch: conclave::dot::Watch::new(
                                v.data.account(auto).unwrap(),
                                u64::MAX,
                            )
                            .unwrap(),
                            credential_generation: Id::new_v4(),
                        });
                        v.busy.insert(auto, flag.clone());
                        v.dot_watch_leases.insert(auto, flag.clone());
                        flag
                    };
                    let manual_flag = Arc::new(AtomicBool::new(false));
                    let first = view.update(cx, |v, cx| {
                        v.busy.insert(manual, manual_flag.clone());
                        let flag = seed(v);
                        v.toggle_dot_watch(auto, cx);
                        flag
                    });
                    assert!(first.load(Ordering::Acquire));
                    assert!(view.read(cx).dot_watch.is_none());
                    assert!(Arc::ptr_eq(&view.read(cx).busy[&auto], &first));
                    assert!(!manual_flag.load(Ordering::Acquire));
                    let second = view.update(cx, |v, _| {
                        // Simulate exact worker completion only to seed another
                        // entirely local synthetic lease; never start transport.
                        v.busy.remove(&auto);
                        v.dot_watch_leases.remove(&auto);
                        seed(v)
                    });
                    window.render_frame(cx);
                    window.click(SharedString::from(format!("account-{manual}")), cx);
                    let v = view.read(cx);
                    assert!(v.selection == Selection::Account(manual));
                    assert!(v.dot_watch.is_none());
                    assert!(second.load(Ordering::Acquire));
                    assert!(Arc::ptr_eq(&v.busy[&auto], &second));
                    assert!(Arc::ptr_eq(&v.busy[&manual], &manual_flag));
                    assert!(!manual_flag.load(Ordering::Acquire));
                    assert!(v.credentials.is_empty());
                    // Synthetic legacy owner change while a cancelling read
                    // lease still exists. No credentials or network fixture.
                    // A tick retires the local timer, not its actual worker.
                    view.update(cx, |v, cx| {
                        v.busy.remove(&auto);
                        v.dot_watch_leases.remove(&auto);
                        v.data
                            .create_owned_room(
                                "group fixture",
                                vec![auto],
                                conclave::RoomMode::Manual,
                            )
                            .unwrap();
                        v.selection = Selection::Account(auto);
                        v.dot_pane = DotPane::Chat;
                        let stale = seed(v);
                        // Exact synthetic key/generation, far-future timer,
                        // and held fake worker ensure no transport even if
                        // the route check were accidentally removed.
                        v.credentials
                            .set(auto, "synthetic-local-only".into())
                            .unwrap();
                        v.dot_watch.as_mut().unwrap().credential_generation =
                            v.credentials.generation(auto).unwrap();
                        v.dot_watch_tick(cx);
                        v.credentials.remove(auto);
                        assert!(v.dot_watch.is_none());
                        assert!(stale.load(Ordering::Acquire));
                        assert!(Arc::ptr_eq(&v.busy[&auto], &stale));
                        assert!(Arc::ptr_eq(&v.busy[&manual], &manual_flag));
                        assert!(!manual_flag.load(Ordering::Acquire));
                        // Stop can still signal an existing exact local
                        // timer even if its route is no longer operational.
                        v.busy.remove(&auto);
                        v.dot_watch_leases.remove(&auto);
                        let stale = seed(v);
                        v.toggle_dot_watch(auto, cx);
                        assert!(stale.load(Ordering::Acquire));
                        assert!(v.dot_watch.is_none());
                        assert!(Arc::ptr_eq(&v.busy[&auto], &stale));
                        v.busy.remove(&auto);
                        v.dot_watch_leases.remove(&auto);
                        v.toggle_dot_watch(auto, cx);
                        assert!(v.dot_watch.is_none());
                        assert!(v.credentials.is_empty());
                    });
                })
                .unwrap();
            })
            .unwrap()
            .join()
            .unwrap();
    }
}
/// A group read lease survives Stop/navigation until its actual worker
/// completes. Changing the watch generation cancels further GET pages but
/// never removes a busy worker or releases the member for another route.
struct GroupObservationLease {
    room: Id,
    generation: Id,
    flag: Arc<AtomicBool>,
}
impl GroupObservationLease {
    fn matches(&self, room: Id, generation: Id, flag: &Arc<AtomicBool>) -> bool {
        self.room == room && self.generation == generation && Arc::ptr_eq(&self.flag, flag)
    }
}
fn cancel_superseded_group_observations(
    leases: &BTreeMap<Id, GroupObservationLease>,
    next: Option<(Id, u64, usize, Id)>,
) {
    for lease in leases.values() {
        if !next.is_some_and(|(room, _, _, generation)| {
            room == lease.room && generation == lease.generation
        }) {
            lease.flag.store(true, Ordering::Release);
        }
    }
}
#[cfg(test)]
mod group_observation_lease_tests {
    use super::{GroupObservationLease, cancel_superseded_group_observations};
    use conclave::Id;
    use std::{
        collections::BTreeMap,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
    };
    #[test]
    fn watch_stop_cancels_chain_without_releasing_worker_and_same_generation_does_not_cancel() {
        let member = Id::new_v4();
        let room = Id::new_v4();
        let generation = Id::new_v4();
        let flag = Arc::new(AtomicBool::new(false));
        let leases = BTreeMap::from([(
            member,
            GroupObservationLease {
                room,
                generation,
                flag: flag.clone(),
            },
        )]);
        cancel_superseded_group_observations(&leases, Some((room, 100, 2, generation)));
        assert!(!flag.load(Ordering::Acquire));
        cancel_superseded_group_observations(&leases, Some((room, 0, 0, Id::new_v4())));
        assert!(flag.load(Ordering::Acquire));
        assert!(leases.contains_key(&member));
        assert!(leases[&member].matches(room, generation, &flag));
        assert!(!leases[&member].matches(room, generation, &Arc::new(AtomicBool::new(false))));
        cancel_superseded_group_observations(&leases, None);
        assert!(leases.contains_key(&member));
    }
}
struct RoomlessRosterObservation {
    account: Account,
    generation: Id,
    rows: Vec<conclave::dot::RoomlessProfile>,
}
/// One exact painted final export action. The opening and review revision
/// exclude ABA even when a path or final is selected again.
#[derive(Clone, PartialEq, Eq)]
struct ArtifactFinalActionPin {
    opening: Id,
    revision: Id,
    key: conclave::artifact_gallery::Key,
    path: String,
    approval: Option<String>,
}

/// One outstanding system Save chooser bound to the exact current local
/// artifact review opening, revision, public source key and Workspace route.
#[derive(Clone, PartialEq, Eq)]
struct ArtifactFinalChooser {
    token: Id,
    action: ArtifactFinalActionPin,
    workspace: WorkspaceHeaderPin,
}

/// Paint-time Workspace canvas identity. Route/lens/source ABA cannot reuse
/// an earlier toolbar or overview command after navigation/review changes.
#[derive(Clone, Copy, PartialEq, Eq)]
struct WorkspaceHeaderPin {
    route_generation: Id,
    settings_generation: Id,
    gallery_opening: Id,
    artifacts: bool,
}

struct View {
    // The application shortcut scope is focusable but not an extra Tab stop.
    shortcut_focus: FocusHandle,
    _shortcut_focus_lost: Subscription,
    store: Store,
    data: Snapshot,
    credentials: Credentials,
    selection: Selection,
    group_management: bool,
    room_history_member: Option<Id>,
    room_history_limits: BTreeMap<Id, usize>,
    dot_pane: DotPane,
    native: conclave_native::NativeViewState,
    advanced_navigation: bool,
    sidebar_collapsed: bool,
    sidebar_toggle_focus: FocusHandle,
    sidebar_keyboard: sidebar_keyboard::Keyboard,
    sidebar_pin_menu_open: Option<Id>,
    adding: bool,
    add_dialog: Option<gpui_kit::component::dialog::DialogId>,
    add_origin: Option<account_create::AddOrigin>,
    add_review: Option<account_create::AddDotReview>,
    add_review_back_focus: FocusHandle,
    add_error: Option<String>,
    add_secret: Entity<InputState>,
    add_dot_workspace: Entity<InputState>,
    add_dot_advanced: bool,
    add_provider_expanded: bool,
    new_provider: Provider,
    name: Entity<InputState>,
    endpoint: Entity<InputState>,
    model: Entity<InputState>,
    new_proxy: Entity<InputState>,
    edit_proxy: Entity<InputState>,
    api_settings_target: Option<Id>,
    api_model: Entity<InputState>,
    session_name: Entity<InputState>,
    api_temperature: Entity<InputState>,
    api_system: Entity<TextareaState>,
    search_query: Entity<InputState>,
    workspace_artifacts: bool,
    quick_brief: quick_brief::QuickBriefState,
    artifact_query: Entity<InputState>,
    artifact_kind: Option<conclave::artifact_gallery::Kind>,
    artifact_author: artifact_author::AuthorFilter,
    artifact_open: Option<conclave::artifact_gallery::Key>,
    group_final_dialog: Option<group_reply::GroupFinalDialog>,
    group_links_dialog: Option<group_links::GroupLinksDialog>,
    group_links_open_generation: Id,
    #[cfg(all(
        test,
        feature = "desktop-smoke",
        target_os = "linux",
        feature = "portal-open"
    ))]
    group_open_test_pending: Option<group_links::group_link_open::GroupLinkOpenTestPending>,
    metadata_dialog: Option<workspace_metadata_dialog::MetadataDialog>,
    dot_batch_dialog: Option<dot_batch_dialog::DotBatchDialog>,
    room_caps_dialog: Option<room_caps::RoomCapsDialog>,
    room_rename_dialog: Option<room_rename::RoomRenameDialog>,
    room_move_dialog: Option<room_member_move::RoomMoveDialog>,
    room_notes_dialog: Option<room_notes::RoomNotesDialog>,
    account_notes_dialog: Option<account_notes::AccountNotesDialog>,
    account_facts_dialog: Option<account_facts::AccountFactsDialog>,
    account_fact_scope_generation: Id,
    room_note_prompt_dialog: Option<room_note_prompt::RoomNotePromptDialog>,
    room_remove_empty_dialog: Option<room_remove_empty::RemoveEmptyRoomDialog>,
    group_queue_removal_dialog: Option<group_queue_removal::GroupQueueRemovalDialog>,
    group_queue_resume_dialog: Option<group_queue_resume::GroupQueueResumeDialog>,
    artifact_final_path: Entity<InputState>,
    artifact_final_target: Option<conclave::artifact_gallery::Key>,
    artifact_final_review: Option<conclave::artifact_gallery::FinalExportReview>,
    artifact_final_opening: Id,
    artifact_final_revision: Id,
    artifact_final_observed_path: String,
    artifact_final_chooser: Option<ArtifactFinalChooser>,
    artifact_final_chooser_status: Option<&'static str>,
    direct_search_query: Entity<InputState>,
    direct_search: Option<DirectTranscriptSearch>,
    direct_search_scroll: ScrollHandle,
    direct_scroll_generation: Id,
    direct_initial_tail: Option<short_direct_jump::InitialTailPin>,
    direct_tail_badge: Option<direct_tail_badge::TailBadge>,
    direct_tail_layout: Option<direct_tail_badge::MeasuredTailLayout>,
    direct_tail_observer: Option<Subscription>,
    direct_reader: Option<direct_reader::DirectReader>,
    #[cfg(all(
        test,
        feature = "desktop-smoke",
        target_os = "linux",
        feature = "portal-open"
    ))]
    reader_open_test_pending: Option<direct_reader::reader_link_open::LinkOpenTestPending>,
    direct_article_expanded: BTreeMap<Id, direct_copy::DirectCopyPin>,
    selected_export_dialog: Option<selected_export::SelectedExportDialog>,
    direct_reader_compact: bool,
    group_find_query: Entity<InputState>,
    group_find: Option<group_find::GroupFind>,
    group_reference_expanded: BTreeMap<Id, group_reference_display::ReferenceExpansion>,
    group_reference_reveal: Option<group_reference_display::ReferenceFindReveal>,
    group_goal_expanded: Option<Id>,
    group_find_scroll: ScrollHandle,
    group_eager_follow: bool,
    group_scroll_intent: Id,
    group_viewport_owner_generation: Id,
    virtual_group: Option<virtual_group::GroupTimeline>,
    group_eager_map: Option<conclave::group_timeline::GroupItemMap>,
    group_scroll_request: Option<virtual_group::GroupScrollRequest>,
    virtual_direct: Option<virtual_direct::DirectTimeline>,
    direct_eager_map: Option<virtual_direct::EagerMap>,
    direct_settings_scroll: Option<virtual_direct::SettingsScrollPin>,
    virtual_direct_request: Option<virtual_direct::ScrollRequest>,
    #[cfg(test)]
    virtual_direct_disabled: bool,
    search_results: conclave::search::Results,
    search_revision: Id,
    search_query_observed: SharedString,
    search_result_query: Option<SharedString>,
    search_direct_reveal: Option<search_jump::DirectReveal>,
    search_open: Option<(conclave::search::Source, Id)>,
    search_busy: bool,
    command_palette: Option<(
        gpui_kit::component::dialog::DialogId,
        Entity<gpui_kit::component::command::CommandState>,
    )>,
    prompt_query: Entity<InputState>,
    prompt_title: Entity<InputState>,
    prompt_description: Entity<InputState>,
    prompt_alias: Entity<InputState>,
    prompt_category: Entity<InputState>,
    prompt_body: Entity<TextareaState>,
    prompt_edit: Option<Id>,
    prompt_edit_pin: Option<std::rc::Rc<prompt_actions::RowPin>>,
    prompt_editor_open: bool,
    prompt_editor_revision: Id,
    prompt_editor_observed: [SharedString; 5],
    prompt_editor_error: Option<String>,
    prompt_category_filter: Option<String>,
    prompt_delete_review: Option<prompt_actions::DeleteReview>,
    prompt_fill: Option<PromptFill>,
    slash_dismissed: Option<prompt_slash::SlashPin>,
    slash_keyboard: prompt_slash::SlashKeyboard,
    mention_dismissed: Option<group_mention::MentionPin>,
    mention_keyboard: group_mention::MentionKeyboard,
    prompt_transfer_path: Entity<InputState>,
    prompt_transfer: Option<PromptTransfer>,
    schedule_name: Entity<InputState>,
    schedule_delay: Entity<InputState>,
    schedule_repeat: Entity<InputState>,
    schedule_prompt: Entity<TextareaState>,
    schedule_target: Option<Id>,
    schedule_create_review: Option<conclave::schedule::ScheduleCreateReview>,
    schedule_calendar: Option<schedule_calendar::CalendarHelper>,
    schedule_edit: Option<schedule_name_edit::ScheduleNameEditSession>,
    schedule_name_edit_route_generation: Id,
    schedule_row_action_generation: Id,
    schedule_row_delay_observed: String,
    schedule_timing_edit: Option<Id>,
    schedule_timing_session: Option<Id>,
    schedule_timing_review: Option<conclave::schedule::ScheduleTimingEditReview>,
    schedule_delete_dialog: Option<schedule_delete::ScheduleDeleteDialog>,
    schedule_retarget_dialog: Option<schedule_retarget::ScheduleRetargetDialog>,
    paused_schedule_run_dialog: Option<schedule_paused_run::PausedScheduleRunDialog>,
    #[cfg(all(test, feature = "desktop-smoke"))]
    schedule_test_hold_worker: bool,
    #[cfg(all(test, feature = "desktop-smoke"))]
    schedule_test_worker: Option<conclave::schedule::ScheduleWorker>,
    schedule_history_expanded: BTreeSet<Id>,
    slack_app: Entity<InputState>,
    slack_bot: Entity<InputState>,
    slack_channel: Entity<InputState>,
    slack_thread: Entity<InputState>,
    slack_reply: Entity<TextareaState>,
    slack_room: Option<Id>,
    slack_inbox: Option<String>,
    slack_worker: Option<conclave::slack::Worker>,
    slack_online: bool,
    slack_posting: bool,
    slack_last_post: Option<(String, String)>,
    secret: Entity<InputState>,
    vault_pass: Entity<InputState>,
    vault_busy: bool,
    composer: Entity<TextareaState>,
    dot_starter_draft_revision: Id,
    dot_starter_draft_empty: bool,
    kept_drafts: conclave::local_drafts::DraftStore,
    kept_drafts_open: bool,
    restored_draft: Option<(conclave::local_drafts::RoutePin, bool)>,
    workspace_root: Entity<InputState>,
    workspace_file: Entity<InputState>,
    workspace_context_generation: Id,
    workspace_context_chooser: Option<std::rc::Rc<workspace_context::ContextChooserPin>>,
    workspace_line_range: Entity<InputState>,
    workspace_directory: Entity<InputState>,
    workspace_context_mode: workspace_context::ContextMode,
    dot_files_input: Entity<TextareaState>,
    attachment_metadata_open: Option<composer_attachments::MetadataDisclosureScope>,
    dot_workspace_id: Entity<InputState>,
    dot_memory_path: Entity<InputState>,
    fast_memory_path: memory_fast_export::PathState,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    fast_memory_fixture_hold: bool,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    fast_memory_fixture: Option<memory_fast_export::HeldFastMemory>,
    verified_memory_pending: Option<memory_verified_export::VerifiedMemoryPending>,
    verified_memory_review: Option<memory_verified_export::VerifiedMemoryReview>,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    verified_memory_fixture_hold: bool,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    verified_memory_fixture_plan: Option<(
        Id,
        Id,
        conclave::dot_memory_snapshot::VerifiedFastMemoryPlan,
    )>,
    local_memory_editor: memory_local_chooser::EditorUi,
    dot_memory_source_path: Entity<InputState>,
    dot_memory_edit_text: Entity<TextareaState>,
    dot_memory_draft_path: Entity<InputState>,
    dot_memory_source_review: Option<conclave::dot_memory_snapshot::LocalMemorySourceReview>,
    dot_memory_draft_origin: Option<conclave::dot_memory_snapshot::LocalMemoryDraftOrigin>,
    dot_memory_save_review: Option<conclave::dot_memory_snapshot::LocalMemorySaveReview>,
    sealed_memory: memory_sealed_draft::SealedMemoryUi,
    dot_memory_edit_feedback: Option<(String, bool)>,
    memory_migration_dialog: Option<memory_migration::MemoryMigrationDialog>,
    #[cfg(test)]
    memory_goal_restore_fixture: Option<memory_migration::GoalRestoreFixture>,
    export_path: Entity<InputState>,
    export_path_observed: String,
    export_path_generation: Id,
    transcript_export_chooser: Option<TranscriptExportChooser>,
    transcript_export_chooser_status: Option<&'static str>,
    html_export_review: Option<conclave::export_html::HtmlExportReview>,
    json_export_review: Option<conclave::export_json::JsonExportReview>,
    transcript_export: Option<(TranscriptExportScope, TranscriptExportMode)>,
    room_name: Entity<InputState>,
    mcp_name: Entity<InputState>,
    mcp_endpoint: Entity<InputState>,
    mcp_args: Entity<InputState>,
    mcp_selected: Option<Id>,
    mcp_sessions: BTreeMap<Id, McpSession>,
    mcp_tools: BTreeMap<Id, Vec<McpTool>>,
    mcp_tool: Option<String>,
    mcp_preview: Option<conclave::mcp::CallReview>,
    mcp_import_dialog: Option<mcp_import_dialog::McpImportDialog>,
    mcp_remove_dialog: Option<mcp_remove_dialog::McpRemovalDialog>,
    mcp_result: String,
    room_members: BTreeSet<Id>,
    room_mode: RoomMode,
    room_creating: bool,
    status: String,
    busy: BTreeMap<Id, Arc<AtomicBool>>,
    streaming: BTreeMap<Id, String>,
    dots: BTreeMap<Id, Vec<RemoteDot>>,
    roomless_dots: BTreeMap<Id, RoomlessRosterObservation>,
    profile_switch_route_generation: Id,
    // Session-only evidence of a completed verified read, not a claim of
    // complete server history or a durable empty-room flag.
    last_dot_history_read: Option<(Account, Id)>,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    profile_switch_fixture_no_transport: bool,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    profile_switch_fixture_response: Option<(serde_json::Value, serde_json::Value)>,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    profile_switch_fixture_attempts: usize,
    dot_primary_observed: Option<(Id, conclave::dot_primary::PrimaryObservation)>,
    dot_primary_pending: Option<(Account, Id, Arc<AtomicBool>)>,
    dot_image: Option<DotImageDraft>,
    dot_image_source_revision: Id,
    dot_reply_draft: Option<conclave::dot_reply_send::ReplyDraft>,
    dot_reply_blocked: bool,
    dot_reply_review: Option<Id>,
    reply_files_dialog: Option<reply_files::ReplyFilesDialog>,
    signed_files_dialog: Option<signed_files::SignedDialog>,
    signed_files_lease: Option<signed_files::SignedLease>,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    signed_files_fixture_cancel_send: bool,
    reply_files_read: Option<reply_files::ReplyFilesRead>,
    reply_files_lease: Option<reply_files::ReplyFilesLease>,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    reply_files_fixture_cancel_send: bool,
    #[cfg(test)]
    reply_test_forbid_dispatch: bool,
    dot_files: Option<DotFilesDraft>,
    picked_dot_files: Option<PickedDotFiles>,
    dot_picker_request: Option<Id>,
    dot_files_selection_revision: Id,
    dot_files_observed_rows: SharedString,
    mixed_attachment_dialog: Option<mixed_attachment::MixedDialog>,
    mixed_attachment_worker: Option<(Id, Id)>,
    mixed_send_lease: Option<mixed_attachment::MixedSendLease>,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    mixed_fixture_cancel_send: bool,
    dot_saved_preview: Option<DotSavedPreview>,
    saved_document: Option<saved_document::SavedDocumentDialog>,
    #[cfg(target_os = "linux")]
    audio_worker_lease: saved_document::AudioWorkerLease,
    #[cfg(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64"))]
    pdf_worker_lease: saved_document::PdfWorkerLease,
    dot_watch: Option<DirectWatch>,
    older_history_progress: Option<conclave::dot_history_older::OlderHistoryProgress>,
    older_history_generation: Id,
    dot_watch_leases: BTreeMap<Id, Arc<AtomicBool>>,
    group_watch: Option<(Id, u64, usize, Id)>,
    group_observed_unread: conclave::group_observed_unread::GroupObservedUnread,
    group_observation_leases: BTreeMap<Id, GroupObservationLease>,
    group_overlap: BTreeSet<Id>,
    group_history_gaps: BTreeMap<Id, String>,
    group_forward: Option<group_reply::GroupForwardReview>,
    group_forward_open_generation: Id,
    group_recipients: Option<GroupRecipients>,
    group_text_dialog: Option<group_text_reference::GroupTextDialog>,
    group_text_worker: Option<Id>,
    dot_live: Option<(Account, Arc<AtomicBool>)>,
    dot_live_mode: DotLiveMode,
    live_notice_gate: conclave::local_settings::LiveNoticeGate,
    live_bell: Option<live_notices::LiveBell>,
    live_activity: Option<live_notices::LiveActivity>,
    live_bell_nonce: Id,
    live_notice_toggle_nonce: Id,
    group_bell: Option<group_notice_ui::GroupBell>,
    group_bell_nonce: Id,
    group_notice_preference: Option<conclave::group_observed_unread::GroupNoticePreference>,
    group_notice_toggle_nonce: Id,
    observed_unread: conclave::observed_unread::ObservedUnread,
    dot_threads_observed: Option<(Account, conclave::dot::ThreadRoster)>,
    dot_goal_observed: Option<(Account, conclave::dot_goal::GoalObservation)>,
    dot_auth_hints_open: bool,
    unsent_ui: unsent::UnsentUi,
    unsent_edit_dialog: Option<unsent::unsent_edit::UnsentEditDialog>,
    unsent_edit_generation: Id,
    dot_challenge_holds: dot_challenge_hold::AccountChallengeHolds,
    quarantine_settings: quarantine::QuarantineSettings,
    unsent_dispatches: BTreeMap<Id, (Account, Arc<AtomicBool>)>,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    dot_text_test_hold_worker: bool,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    dot_text_test_worker: Option<direct_dot_text::TestClaim>,
    dot_outbox_open: bool,
    dot_outbox_offset: usize,
    dot_outbox_review: Option<(Account, Id)>,
    dot_outbox_archived: bool,
    dot_usage_limits: Option<(Account, conclave::dot_goal::DotRateLimits)>,
    workspace_quota: workspace_quota::WorkspaceQuota,
    dot_usage_models: Option<(Account, conclave::dot_goal::DotModelRoster)>,
    dot_goal_draft: Entity<TextareaState>,
    dot_goal_change: Option<(Account, conclave::dot_goal::GoalChange)>,
    goal_editor: goal_editor::GoalEditor,
    #[cfg(test)]
    goal_editor_fixture_read: Option<conclave::dot_goal::GoalObservation>,
    #[cfg(test)]
    goal_editor_fixture_attempts: usize,
    #[cfg(test)]
    goal_editor_fixture_last: Option<(conclave::dot_goal::GoalObservation, Option<String>)>,
    dot_library_observed: Option<conclave::dot::LibraryRoster>,
    library_url_picker: Option<library_url_save::LibraryUrlPicker>,
    library_url_review_dialog: Option<library_url_save::LibraryUrlReviewDialog>,
    library_url_worker: Option<library_url_save::LibraryUrlWorker>,
    account_file_picker: Option<account_file_save::AccountFilePicker>,
    account_file_review: Option<account_file_save::AccountFileReview>,
    history_part_review: Option<history_part_save::PartReview>,
    history_save_picker: Option<history_part_save::HistorySavePicker>,
    history_part_worker: Option<history_part_save::PartWorker>,
    group_preview_dialog: Option<history_part_save::GroupPreviewDialog>,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    group_preview_fixture_pending: Option<history_part_save::GroupPreviewTestCompletion>,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    history_part_fixture_transport: Option<Vec<u8>>,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    history_part_fixture_pending: Option<history_part_save::PartTestCompletion>,
    account_file_worker: Option<account_file_save::AccountFileWorker>,
    room_file_save_picker: Option<remote_preview::RoomFileSavePicker>,
    room_file_save_review: Option<remote_preview::RoomFileSaveReview>,
    room_file_save_worker: Option<remote_preview::RoomFileSaveWorker>,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    room_file_save_test_transport: Option<Vec<u8>>,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    room_file_save_test_pending: Option<remote_preview::RoomFileSaveTestCompletion>,
    remote_preview_review: Option<remote_preview::RemotePreviewReview>,
    remote_preview_worker: Option<remote_preview::RemotePreviewWorker>,
    direct_option_send: Option<direct_option_send::SendDialog>,
    direct_option_send_worker: Option<direct_option_send::SendWorker>,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    direct_option_send_test_root: Option<url::Url>,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    direct_option_send_test_pending: Option<direct_option_send::SendTestCompletion>,
    direct_option_inspect: Option<direct_option_inspect::OptionDialog>,
    direct_option_worker: Option<direct_option_inspect::OptionWorker>,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    direct_option_test_root: Option<url::Url>,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    direct_option_test_pending: Option<direct_option_inspect::OptionTestCompletion>,
    direct_task_inspect: Option<direct_task_inspect::TaskDialog>,
    direct_task_worker: Option<direct_task_inspect::TaskWorker>,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    direct_task_test_roots: Option<(url::Url, url::Url)>,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    direct_task_test_pending: Option<direct_task_inspect::TaskTestCompletion>,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    remote_preview_test_transport: Option<(String, Vec<u8>)>,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    remote_preview_test_pending: Option<remote_preview::RemotePreviewTestCompletion>,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    account_file_test_transport: Option<Vec<u8>>,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    account_file_test_pending: Option<account_file_save::AccountFileTestCompletion>,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    library_url_test_transport: Option<Vec<u8>>,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    library_url_test_pending: Option<library_url_save::LibraryUrlTestCompletion>,
    dot_create_name: Entity<InputState>,
    dot_create_color: Entity<InputState>,
    dot_create_draft: Option<profile_create::ProfileCreateReview>,
    profile_create_editor: profile_create::ProfileCreateEditor,
    #[cfg(all(test, feature = "desktop-smoke"))]
    profile_create_fixture_roster: Option<serde_json::Value>,
    #[cfg(all(test, feature = "desktop-smoke"))]
    profile_create_fixture_hold: bool,
    #[cfg(all(test, feature = "desktop-smoke"))]
    profile_create_fixture_held: Option<profile_create::ProfileCreatePreviewCompletion>,
    #[cfg(test)]
    profile_create_fixture_attempts: usize,
    #[cfg(test)]
    profile_create_fixture_last: Option<(String, Option<String>, usize)>,
    dot_delete_draft: Option<dot_delete_ui::DeleteUiReview>,
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    dot_delete_fixture: Option<dot_delete_ui::DeleteUiFixture>,
    dot_page_title: Entity<InputState>,
    dot_page_layout: conclave::dot::PageLayout,
    dot_page_draft: Option<page_create::PageReview>,
    page_editor: page_create::PageEditor,
    #[cfg(test)]
    page_editor_fixture_attempts: usize,
    #[cfg(test)]
    page_editor_fixture_last: Option<(String, conclave::dot::PageLayout)>,
    dot_runtime_status: Option<conclave::active_route::SelectedRuntimeObservation>,
    dot_runtime_change: Option<conclave::active_route::SelectedRuntimeReview>,
    selected_runtime_editor: selected_runtime::SelectedRuntimeEditor,
    #[cfg(test)]
    selected_runtime_fixture_read: Option<conclave::dot::RuntimeObservation>,
    #[cfg(test)]
    selected_runtime_fixture_attempts: usize,
    #[cfg(test)]
    selected_runtime_fixture_last: Option<(conclave::dot::RuntimeObservation, bool)>,
    other_profile_runtime_draft: Option<conclave::dot::OtherProfileRuntimeDraft>,
    other_profile_runtime_generation: Option<Id>,
    other_profile_runtime_action_generation: Id,
    other_profile_runtime_ui_pin: Option<other_profile_runtime::OtherRuntimeReviewPin>,
    other_profile_runtime_pending: Option<other_profile_runtime::OtherRuntimePending>,
    other_profile_runtime_in_flight: bool,
    #[cfg(test)]
    other_runtime_fixture_attempts: usize,
    #[cfg(test)]
    other_runtime_fixture_last: Option<(String, bool)>,
    hermes_sessions: BTreeMap<Id, Vec<HermesSession>>,
    hark_projects: BTreeMap<Id, Vec<HarkProject>>,
    grok_agents: BTreeMap<Id, Vec<GrokAgent>>,
    ds_targets: BTreeMap<Id, Vec<DsTarget>>,
    cue_agents: BTreeMap<Id, Vec<CueAgent>>,
    orca_bots: BTreeMap<Id, Vec<String>>,
    agy_conversations: BTreeMap<Id, Vec<conclave::antigravity::Conversation>>,
    gemweb_conversations: BTreeMap<Id, Vec<conclave::gemini_web::Conversation>>,
    orca_chats: BTreeMap<Id, Vec<conclave::orca::Chat>>,
    orca_transcripts: BTreeMap<Id, Vec<conclave::orca::Entry>>,
    model_catalogs: BTreeMap<Id, conclave::models::Catalog>,
    hermes_runs: BTreeMap<Id, String>,
    approvals: BTreeMap<Id, BTreeMap<String, Approval>>,
    approving: BTreeSet<(Id, String)>,
    dark: bool,
    inspector: bool,
    workbench_page: WorkbenchPage,
    workbench_tool: Option<(
        gpui_kit::component::dialog::DialogId,
        Selection,
        WorkbenchPage,
    )>,
    prompt_settings_scope: Option<app_settings::SettingsScopePin>,
    workbench_section_closed: Option<(Selection, DotPane, WorkbenchPage)>,
    room_dispatch_closed: Option<Id>,
    room_members_closed: Option<Id>,
    room_notes_closed: Option<Id>,
    app_settings_open: bool,
    app_settings_state: Entity<gpui_kit::component::setting::SettingsState>,
    app_settings_scope_observed: (AppSettingsPage, SharedString),
    app_settings_scope_generation: Id,
    rename_dialog: Option<account_rename::RenameDialog>,
    avatar_dialog: Option<account_avatar_ui::PhotoDialog>,
    avatar_cache: account_avatar_ui::AvatarCache,
    clear_account_dialog: Option<account_clear::ClearAccountDialog>,
    remove_unused_dialog: Option<account_remove_unused::RemoveUnusedAccountDialog>,
    account_lifecycle_dialog: Option<account_lifecycle_ui::AccountLifecycleDialog>,
    archived_history_dialog: Option<account_lifecycle_ui::ArchivedHistoryDialog>,
    sections_dialog: Option<sections_dialog::SectionsDialog>,
    install_account_dialog: Option<account_install::InstallAccountDialog>,
}
fn appearance_dark(preference: AppearancePreference, actual: WindowAppearance) -> bool {
    preference.is_dark(ThemeMode::from(actual).is_dark())
}
fn appearance_mode(dark: bool) -> ThemeMode {
    if dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    }
}
impl View {
    fn new(store: Store, data: Snapshot, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let shortcut_focus = cx.focus_handle();
        // Claim initial focus only once, never from render. A real input or
        // overlay that already owns focus keeps it.
        if window.focused(cx).is_none() {
            shortcut_focus.focus(window, cx);
        }
        let shortcut_focus_lost = cx.on_focus_lost(window, |this, window, cx| {
            use gpui_kit::component::WindowExt as _;
            // The Kit window Root owns modal focus and its deferred restore.
            // In particular, don't move focus out of a closing dialog: its
            // previous focus path belongs to the overlay sibling, not View.
            if window
                .focused(cx)
                .is_some_and(|focus| focus.is_rendered(window))
                || window.has_active_dialog(cx)
                || window.has_active_sheet(cx)
            {
                return;
            }
            if let Some(target) = window
                .focus_lost_restore_target(cx)
                .filter(|target| this.shortcut_focus.contains(target, window))
            {
                target.focus(window, cx);
                window.defer(cx, |window, _| window.refresh());
            }
        });
        let status = "Local workspace • ready".into();
        let dark = appearance_dark(data.local_settings.appearance, window.appearance());
        Theme::change(appearance_mode(dark), Some(&mut *window), cx);
        cx.observe_window_appearance(window, |this, window, cx| {
            if this.data.local_settings.appearance == AppearancePreference::System {
                this.sync_saved_appearance(window, cx);
            }
        })
        .detach();
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Account name"));
        let endpoint = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("HTTPS endpoint")
                .default_value(Provider::Dot.default_url())
        });
        let model = cx.new(|cx| InputState::new(window, cx).placeholder("Model"));
        let new_proxy = cx.new(|cx| InputState::new(window, cx).placeholder("Optional proxy URL"));
        let session_name =
            cx.new(|cx| InputState::new(window, cx).placeholder("New local chat name"));
        let api_model = cx.new(|cx| InputState::new(window, cx).placeholder("API model ID"));
        let api_temperature =
            cx.new(|cx| InputState::new(window, cx).placeholder("Temperature 0–2 (blank default)"));
        let api_system =
            cx.new(|cx| TextareaState::new(window, cx).placeholder("Optional system instruction"));
        let edit_proxy =
            cx.new(|cx| InputState::new(window, cx).placeholder("New proxy URL (blank = direct)"));
        let slack_app = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Slack App token (xapp-)")
                .masked(true)
        });
        let slack_bot = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Slack Bot token (xoxb-)")
                .masked(true)
        });
        let slack_channel = cx.new(|cx| InputState::new(window, cx).placeholder("Channel ID"));
        let slack_thread =
            cx.new(|cx| InputState::new(window, cx).placeholder("Thread timestamp (optional)"));
        let slack_reply = cx.new(|cx| {
            TextareaState::new(window, cx).placeholder("Review and type exact Slack reply")
        });
        let poll_timer = cx.background_executor().clone();
        cx.spawn(async move |weak, cx| {
            loop {
                poll_timer
                    .timer(std::time::Duration::from_millis(100))
                    .await;
                if weak
                    .update(cx, |this, cx| {
                        if this.slack_worker.is_some() {
                            this.slack_poll(cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let prompt_query =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search prompt library"));
        cx.observe(&prompt_query, |_, _, cx| cx.notify()).detach();
        let prompt_transfer_path =
            cx.new(|cx| InputState::new(window, cx).placeholder("Absolute .json file path"));
        cx.observe(&prompt_transfer_path, |this, _, cx| {
            let current = this.prompt_transfer_path.read(cx).value().to_string();
            if let Some(transfer) = this.prompt_transfer.as_mut()
                && transfer.path_value != current
            {
                transfer.path_value = current;
                transfer.generation = Id::new_v4();
                transfer.chooser = None;
                let was_reviewed = transfer.reviewed.take().is_some();
                transfer.preview_index = 0;
                transfer.feedback =
                    was_reviewed.then(|| ("File path changed. Review again.".into(), true));
            }
            cx.notify();
        })
        .detach();
        let prompt_title = cx.new(|cx| InputState::new(window, cx).placeholder("Template title"));
        let prompt_description =
            cx.new(|cx| InputState::new(window, cx).placeholder("Optional description"));
        let prompt_alias = cx.new(|cx| InputState::new(window, cx).placeholder("Optional /alias"));
        let prompt_category =
            cx.new(|cx| InputState::new(window, cx).placeholder("Optional category"));
        let prompt_body = cx
            .new(|cx| TextareaState::new(window, cx).placeholder("Plain-text prompt (no secrets)"));
        for field in [
            &prompt_title,
            &prompt_description,
            &prompt_alias,
            &prompt_category,
        ] {
            cx.observe(field, |this, _, cx| this.prompt_editor_changed(false, cx))
                .detach();
            cx.subscribe(field, |this, _, event, cx| {
                if matches!(event, gpui_kit::component::input::InputEvent::Change) {
                    this.prompt_editor_changed(true, cx);
                }
            })
            .detach();
        }
        cx.observe(&prompt_body, |this, _, cx| {
            this.prompt_editor_changed(false, cx)
        })
        .detach();
        cx.subscribe(&prompt_body, |this, _, event, cx| {
            if matches!(event, gpui_kit::component::input::InputEvent::Change) {
                this.prompt_editor_changed(true, cx);
            }
        })
        .detach();
        let schedule_name = cx.new(|cx| InputState::new(window, cx).placeholder("Schedule name"));
        cx.observe(&schedule_name, |this, _, cx| {
            this.schedule_name_edit_form_changed(cx);
            cx.notify();
        })
        .detach();
        let schedule_delay = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("First delay (minutes, relative only)")
                .default_value("5")
        });
        cx.observe(&schedule_delay, |this, _, cx| {
            let delay = this.schedule_delay.read(cx).value().to_string();
            if this.schedule_row_delay_observed != delay {
                this.schedule_row_delay_observed = delay;
                this.schedule_row_action_generation = Id::new_v4();
            }
            cx.notify();
        })
        .detach();
        let schedule_repeat = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Minutes or typed calendar/once/cron rule")
        });
        cx.observe(&schedule_repeat, |_, _, cx| cx.notify())
            .detach();
        let schedule_prompt = cx.new(|cx| {
            TextareaState::new(window, cx).placeholder("Exact prompt to send automatically")
        });
        cx.observe(&schedule_prompt, |this, _, cx| {
            this.schedule_name_edit_form_changed(cx);
            cx.notify();
        })
        .detach();
        let timer = cx.background_executor().clone();
        cx.spawn(async move |weak, cx| {
            loop {
                timer.timer(std::time::Duration::from_secs(5)).await;
                if weak
                    .update(cx, |this, cx| {
                        this.schedule_tick(cx);
                        this.dot_watch_tick(cx);
                        this.group_watch_tick(cx);
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        let search_query = cx
            .new(|cx| InputState::new(window, cx).placeholder("Find text, sender or conversation"));
        cx.observe(&search_query, |this, _, cx| {
            this.search_query_changed(false, cx)
        })
        .detach();
        cx.subscribe(&search_query, |this, _, event, cx| {
            if matches!(event, gpui_kit::component::input::InputEvent::Change) {
                this.search_query_changed(true, cx);
            }
        })
        .detach();
        let artifact_query =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search artifact summaries"));
        cx.observe(&artifact_query, |_, _, cx| cx.notify()).detach();
        let artifact_final_path =
            cx.new(|cx| InputState::new(window, cx).placeholder("/absolute/new-final.md"));
        cx.observe(&artifact_final_path, |this, _, cx| {
            let path = this.artifact_final_path.read(cx).value().to_string();
            if this.artifact_final_observed_path != path {
                this.artifact_final_path_edited(path);
                cx.notify();
            }
        })
        .detach();
        cx.subscribe(&artifact_final_path, |this, input, event, cx| {
            // Actual edit/undo events invalidate a held chooser even if
            // the final string equals its original destination again.
            if matches!(event, gpui_kit::component::input::InputEvent::Change) {
                this.artifact_final_path_edited(input.read(cx).value().to_string());
                cx.notify();
            }
        })
        .detach();
        let app_settings_state =
            cx.new(|cx| gpui_kit::component::setting::SettingsState::new(window, cx));
        cx.observe_in(&app_settings_state, window, |this, state, window, cx| {
            let current = state.read(cx);
            let scope = (
                AppSettingsPage::from_index(current.selected_index().page_ix),
                current.query(cx),
            );
            if this.app_settings_scope_observed != scope {
                let was_vault = this.app_settings_scope_observed.0 == AppSettingsPage::Vault;
                if was_vault && !this.vault_settings_visible(cx) {
                    this.discard_vault_passphrase(window, cx);
                }
                this.app_settings_scope_observed = scope;
                this.cancel_direct_task_scope(window, cx);
                this.cancel_direct_option_scope(window, cx);
                this.app_settings_scope_generation = Id::new_v4();
                this.clear_quarantine_settings();
                this.close_dot_batch_dialog(window, cx);
                this.close_remove_unused_review(window, cx);
                this.close_account_lifecycle_dialogs(window, cx);
                this.close_sections_review(window, cx);
                this.close_current_account_photo(window, cx);
                cx.notify();
            }
        })
        .detach();
        let direct_search_query =
            cx.new(|cx| InputState::new(window, cx).placeholder("Find in this conversation"));
        cx.observe(&direct_search_query, |this, _, cx| {
            this.direct_search_changed(cx)
        })
        .detach();

        let group_find_query =
            cx.new(|cx| InputState::new(window, cx).placeholder("Find in group conversation"));
        cx.observe(&group_find_query, |this, _, cx| {
            #[cfg(all(target_os = "linux", feature = "portal-open"))]
            this.cancel_group_link_if_find_changed(cx);
            cx.notify();
        })
        .detach();

        let secret = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Session credential")
                .masked(true)
        });
        cx.observe(&secret, |_, _, cx| cx.notify()).detach();
        let add_secret = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("New account session credential")
                .masked(true)
        });
        cx.observe(&add_secret, |_, _, cx| cx.notify()).detach();
        let add_dot_workspace =
            cx.new(|cx| InputState::new(window, cx).placeholder("Optional ChatGPT workspace ID"));
        let vault_pass = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Vault passphrase (12+ characters)")
                .masked(true)
        });
        // GPUI measures actual wrapped rows at the available width (including
        // wide glyphs and trailing newlines), unlike a fixed character count.
        // Eight 22px rows plus stock input padding stay below the 200px cap.
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 8)
                .placeholder("Write a message…")
        });
        cx.observe(&composer, |this, _, cx| {
            let empty = this.composer.read(cx).value().is_empty();
            if this.dot_starter_draft_empty != empty {
                this.dot_starter_draft_empty = empty;
                this.dot_starter_draft_revision = Id::new_v4();
            }
            this.invalidate_room_note_prompt_draft(cx);
            this.invalidate_reply_files_caption(cx);
            this.invalidate_signed_fields(cx);
            this.context_chooser_fields_changed(cx);
            if this.composer.read(cx).value().is_empty() {
                this.restored_draft = None;
            }
            if this
                .prompt_fill
                .as_ref()
                .is_some_and(|fill| !this.prompt_fill_scope_ok(fill, cx))
            {
                this.prompt_fill = None;
            }
            if this.slash_dismissed.is_some() && this.composer_slash_pin(cx) != this.slash_dismissed
            {
                this.slash_dismissed = None;
            }
            if this.mention_dismissed.is_some()
                && this.composer_mention_pin(cx).as_ref() != this.mention_dismissed.as_ref()
            {
                this.mention_dismissed = None;
            }
            this.invalidate_mention_keyboard_on_input(cx);
            this.invalidate_slash_keyboard_on_input(cx);
            cx.notify();
        })
        .detach();
        // BotArk's Ctrl/Cmd+Enter queues a follow-up. Here it is strictly
        // the existing local-only queue, never a remote send or auto-drain.
        // The composer action capture handles secondary Enter synchronously.
        // Input events remain for local edit/focus bookkeeping only.
        cx.subscribe_in(&composer, window, |this, _, event, _, cx| {
            use gpui_kit::component::input::InputEvent;
            if matches!(event, InputEvent::Change) {
                this.dot_starter_draft_revision = Id::new_v4();
                this.mention_keyboard.reset();
                this.slash_keyboard.reset();
                if this.retire_context_chooser_edit() {
                    cx.notify();
                }
                return;
            }
            if matches!(event, InputEvent::Blur) {
                this.slash_keyboard.reset();
                cx.notify();
            }
        })
        .detach();
        let workspace_root =
            cx.new(|cx| InputState::new(window, cx).placeholder("Approved absolute folder"));
        cx.observe(&workspace_root, |this, _, cx| {
            this.invalidate_signed_fields(cx);
            this.context_chooser_fields_changed(cx);
            cx.notify();
        })
        .detach();
        let workspace_file =
            cx.new(|cx| InputState::new(window, cx).placeholder("Absolute UTF-8 text file"));
        for input in [&workspace_root, &workspace_file] {
            cx.subscribe(input, |this, _, event, cx| {
                if matches!(event, gpui_kit::component::input::InputEvent::Change)
                    && this.picked_image().is_none()
                    && !this.clipboard_image_present()
                {
                    this.dot_image_source_revision = Id::new_v4();
                    cx.notify();
                }
            })
            .detach();
        }
        let workspace_line_range =
            cx.new(|cx| InputState::new(window, cx).placeholder("1-80 (optional)"));
        let workspace_directory =
            cx.new(|cx| InputState::new(window, cx).placeholder("Absolute directory"));
        for input in [&workspace_file, &workspace_line_range, &workspace_directory] {
            cx.observe(input, |this, _, cx| {
                this.context_chooser_fields_changed(cx);
                cx.notify();
            })
            .detach();
        }
        for input in [
            &workspace_root,
            &workspace_file,
            &workspace_line_range,
            &workspace_directory,
        ] {
            cx.subscribe(input, |this, _, event, cx| {
                if matches!(event, gpui_kit::component::input::InputEvent::Change)
                    && this.retire_context_chooser_edit()
                {
                    cx.notify();
                }
            })
            .detach();
        }
        let dot_files_input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("/absolute/file | report.pdf | application/pdf")
        });
        cx.observe(&dot_files_input, |this, _, cx| {
            this.attachment_rows_changed(false, cx);
            this.invalidate_signed_fields(cx);
            cx.notify();
        })
        .detach();
        cx.subscribe(&dot_files_input, |this, _, event, cx| {
            if matches!(event, gpui_kit::component::input::InputEvent::Change) {
                this.attachment_rows_changed(true, cx);
                cx.notify();
            }
        })
        .detach();
        let dot_create_name = cx.new(|cx| InputState::new(window, cx).placeholder("New Dot name"));
        let dot_create_color =
            cx.new(|cx| InputState::new(window, cx).placeholder("Optional color token"));
        cx.observe(&dot_create_name, |this, _, cx| {
            this.profile_create_form_changed(cx);
            cx.notify();
        })
        .detach();
        cx.observe(&dot_create_color, |this, _, cx| {
            this.profile_create_form_changed(cx);
            cx.notify();
        })
        .detach();
        let dot_page_title = cx.new(|cx| InputState::new(window, cx).placeholder("New page title"));
        cx.observe(&dot_page_title, |this, _, cx| {
            this.page_title_changed(cx);
            cx.notify();
        })
        .detach();
        let dot_goal_draft = cx.new(|cx| {
            TextareaState::new(window, cx).placeholder("New goal text; review before applying")
        });
        cx.observe(&dot_goal_draft, |this, _, cx| {
            this.goal_editor_form_changed(cx);
            cx.notify();
        })
        .detach();
        let dot_workspace_id =
            cx.new(|cx| InputState::new(window, cx).placeholder("Optional ChatGPT workspace ID"));
        let dot_memory_path =
            cx.new(|cx| InputState::new(window, cx).placeholder("New absolute private .md path"));
        cx.observe(&dot_memory_path, |this, _, cx| {
            this.reconcile_fast_memory_path(false, cx);
            this.reconcile_verified_memory_path(cx);
            cx.notify();
        })
        .detach();
        cx.subscribe(&dot_memory_path, |this, _, event, cx| {
            if matches!(event, gpui_kit::component::input::InputEvent::Change) {
                this.reconcile_fast_memory_path(true, cx);
                this.reconcile_verified_memory_path(cx);
                cx.notify();
            }
        })
        .detach();
        let dot_memory_source_path =
            cx.new(|cx| InputState::new(window, cx).placeholder("Existing fast snapshot .md path"));
        let dot_memory_edit_text =
            cx.new(|cx| TextareaState::new(window, cx).placeholder("Local edited snapshot text"));
        let dot_memory_draft_path =
            cx.new(|cx| InputState::new(window, cx).placeholder("New private draft .md path"));
        let sealed_memory = memory_sealed_draft::SealedMemoryUi::new(window, cx);
        cx.observe(&dot_memory_source_path, |this, _, cx| {
            this.reconcile_local_memory_fields(false, cx);
            let raw = this.dot_memory_source_path.read(cx).value().to_string();
            if this
                .dot_memory_source_review
                .as_ref()
                .is_some_and(|r| r.summary().source.to_str() != Some(raw.as_str()))
            {
                this.dot_memory_source_review = None;
                this.dot_memory_edit_feedback =
                    Some(("Source path changed. Review again.".into(), true));
            }
            this.reconcile_sealed_memory_form(cx);
            cx.notify();
        })
        .detach();
        cx.observe(&dot_memory_edit_text, |this, _, cx| {
            this.reconcile_local_memory_fields(false, cx);
            this.invalidate_dot_memory_save_review(cx);
            this.reconcile_sealed_memory_form(cx);
            cx.notify();
        })
        .detach();
        cx.observe(&dot_memory_draft_path, |this, _, cx| {
            this.reconcile_local_memory_fields(false, cx);
            this.invalidate_dot_memory_save_review(cx);
            cx.notify();
        })
        .detach();
        // User changes rotate the editor action even after an edit/undo ABA;
        // observers above also catch programmatic field updates.
        cx.subscribe(&dot_memory_source_path, |this, _, event, cx| {
            if matches!(event, gpui_kit::component::input::InputEvent::Change) {
                this.reconcile_local_memory_fields(true, cx);
                cx.notify();
            }
        })
        .detach();
        cx.subscribe(&dot_memory_draft_path, |this, _, event, cx| {
            if matches!(event, gpui_kit::component::input::InputEvent::Change) {
                this.reconcile_local_memory_fields(true, cx);
                cx.notify();
            }
        })
        .detach();
        cx.subscribe(&dot_memory_edit_text, |this, _, event, cx| {
            if matches!(event, gpui_kit::component::input::InputEvent::Change) {
                this.reconcile_local_memory_fields(true, cx);
                cx.notify();
            }
        })
        .detach();
        let export_path =
            cx.new(|cx| InputState::new(window, cx).placeholder("New absolute export path"));
        cx.observe(&export_path, |this, _, cx| {
            // Programmatic InputState::set_value does not emit Change.
            let current = this.export_path.read(cx).value().to_string();
            if this.export_path_observed != current {
                this.transcript_export_path_edited(current);
                cx.notify();
            }
        })
        .detach();
        cx.subscribe(&export_path, |this, input, event, cx| {
            // Actual user edits get a fresh generation even if the final
            // text is the original value (e.g. edit/undo ABA).
            if matches!(event, gpui_kit::component::input::InputEvent::Change) {
                this.transcript_export_path_edited(input.read(cx).value().to_string());
                cx.notify();
            }
        })
        .detach();
        let room_name = cx.new(|cx| InputState::new(window, cx).placeholder("Room name"));
        let mcp_name = cx.new(|cx| InputState::new(window, cx).placeholder("MCP server name"));
        let mcp_endpoint =
            cx.new(|cx| InputState::new(window, cx).placeholder("http://127.0.0.1:PORT/mcp"));
        let mcp_args = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value("{}")
                .placeholder("Tool arguments (JSON object)")
        });
        cx.observe(&mcp_args, |this, input, cx| {
            if this
                .mcp_preview
                .as_ref()
                .is_some_and(|review| !review.input_matches(input.read(cx).value().as_ref()))
            {
                this.mcp_preview = None;
            }
            cx.notify();
        })
        .detach();
        let group_notice_preference =
            conclave::group_observed_unread::GroupNoticePreference::from_committed(
                &data,
                conclave::now_ms(),
            );
        Self {
            shortcut_focus,
            _shortcut_focus_lost: shortcut_focus_lost,
            store,
            data,
            credentials: Credentials::default(),
            selection: Selection::Workspace,
            group_management: false,
            room_history_member: None,
            room_history_limits: BTreeMap::new(),
            dot_pane: DotPane::Chat,
            native: conclave_native::NativeViewState::new(window, cx),
            advanced_navigation: false,
            sidebar_collapsed: false,
            sidebar_toggle_focus: cx.focus_handle(),
            sidebar_keyboard: sidebar_keyboard::Keyboard::default(),
            sidebar_pin_menu_open: None,
            adding: false,
            add_dialog: None,
            add_origin: None,
            add_review: None,
            add_review_back_focus: cx.focus_handle().tab_stop(true),
            add_error: None,
            add_secret,
            add_dot_workspace,
            add_dot_advanced: false,
            add_provider_expanded: false,
            new_provider: Provider::Dot,
            name,
            endpoint,
            model,
            new_proxy,
            edit_proxy,
            api_settings_target: None,
            api_model,
            session_name,
            api_temperature,
            api_system,
            search_query,
            workspace_artifacts: false,
            quick_brief: quick_brief::QuickBriefState::new(window, cx),
            artifact_query,
            artifact_kind: None,
            artifact_author: artifact_author::AuthorFilter::new(),
            artifact_open: None,
            group_final_dialog: None,
            group_links_dialog: None,
            group_links_open_generation: Id::new_v4(),
            #[cfg(all(
                test,
                feature = "desktop-smoke",
                target_os = "linux",
                feature = "portal-open"
            ))]
            group_open_test_pending: None,
            metadata_dialog: None,
            dot_batch_dialog: None,
            room_caps_dialog: None,
            room_rename_dialog: None,
            room_move_dialog: None,
            room_notes_dialog: None,
            account_notes_dialog: None,
            account_facts_dialog: None,
            account_fact_scope_generation: Id::new_v4(),
            room_note_prompt_dialog: None,
            room_remove_empty_dialog: None,
            group_queue_removal_dialog: None,
            group_queue_resume_dialog: None,
            artifact_final_path,
            artifact_final_target: None,
            artifact_final_review: None,
            artifact_final_opening: Id::new_v4(),
            artifact_final_revision: Id::new_v4(),
            artifact_final_observed_path: String::new(),
            artifact_final_chooser: None,
            artifact_final_chooser_status: None,
            direct_search_query,
            direct_search: None,
            direct_search_scroll: ScrollHandle::new(),
            direct_scroll_generation: Id::new_v4(),
            direct_initial_tail: None,
            direct_tail_badge: None,
            direct_tail_layout: None,
            direct_tail_observer: None,
            direct_reader: None,
            #[cfg(all(
                test,
                feature = "desktop-smoke",
                target_os = "linux",
                feature = "portal-open"
            ))]
            reader_open_test_pending: None,
            direct_article_expanded: BTreeMap::new(),
            selected_export_dialog: None,
            direct_reader_compact: false,
            group_find_query,
            group_find: None,
            group_reference_expanded: BTreeMap::new(),
            group_reference_reveal: None,
            group_goal_expanded: None,
            group_find_scroll: ScrollHandle::new(),
            group_eager_follow: true,
            group_scroll_intent: Id::new_v4(),
            group_viewport_owner_generation: Id::new_v4(),
            virtual_group: None,
            group_eager_map: None,
            group_scroll_request: None,
            virtual_direct: None,
            direct_eager_map: None,
            direct_settings_scroll: None,
            virtual_direct_request: None,
            #[cfg(test)]
            virtual_direct_disabled: false,
            search_results: Default::default(),
            search_revision: Id::new_v4(),
            search_query_observed: Default::default(),
            search_result_query: None,
            search_direct_reveal: None,
            search_open: None,
            search_busy: false,
            command_palette: None,
            prompt_query,
            prompt_title,
            prompt_description,
            prompt_alias,
            prompt_category,
            prompt_body,
            prompt_edit: None,
            prompt_edit_pin: None,
            prompt_editor_open: false,
            prompt_editor_revision: Id::new_v4(),
            prompt_editor_observed: Default::default(),
            prompt_editor_error: None,
            prompt_category_filter: None,
            prompt_delete_review: None,
            prompt_fill: None,
            slash_dismissed: None,
            slash_keyboard: Default::default(),
            mention_dismissed: None,
            mention_keyboard: Default::default(),
            prompt_transfer_path,
            prompt_transfer: None,
            schedule_name,
            schedule_delay,
            schedule_repeat,
            schedule_prompt,
            schedule_target: None,
            schedule_create_review: None,
            schedule_calendar: None,
            schedule_edit: None,
            schedule_name_edit_route_generation: Id::new_v4(),
            schedule_row_action_generation: Id::new_v4(),
            schedule_row_delay_observed: "5".into(),
            schedule_timing_edit: None,
            schedule_timing_session: None,
            schedule_timing_review: None,
            schedule_delete_dialog: None,
            schedule_retarget_dialog: None,
            paused_schedule_run_dialog: None,
            #[cfg(all(test, feature = "desktop-smoke"))]
            schedule_test_hold_worker: false,
            #[cfg(all(test, feature = "desktop-smoke"))]
            schedule_test_worker: None,
            schedule_history_expanded: BTreeSet::new(),
            slack_app,
            slack_bot,
            slack_channel,
            slack_thread,
            slack_reply,
            slack_room: None,
            slack_inbox: None,
            slack_worker: None,
            slack_online: false,
            slack_posting: false,
            slack_last_post: None,
            secret,
            vault_pass,
            vault_busy: false,
            composer,
            dot_starter_draft_revision: Id::new_v4(),
            dot_starter_draft_empty: true,
            kept_drafts: Default::default(),
            kept_drafts_open: false,
            restored_draft: None,
            workspace_root,
            workspace_file,
            workspace_context_generation: Id::new_v4(),
            workspace_context_chooser: None,
            workspace_line_range,
            workspace_directory,
            workspace_context_mode: workspace_context::ContextMode::File,
            dot_files_input,
            attachment_metadata_open: None,
            dot_workspace_id,
            dot_memory_path,
            fast_memory_path: memory_fast_export::PathState::default(),
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            fast_memory_fixture_hold: false,
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            fast_memory_fixture: None,
            verified_memory_pending: None,
            verified_memory_review: None,
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            verified_memory_fixture_hold: false,
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            verified_memory_fixture_plan: None,
            local_memory_editor: memory_local_chooser::EditorUi::default(),
            dot_memory_source_path,
            dot_memory_edit_text,
            dot_memory_draft_path,
            dot_memory_source_review: None,
            dot_memory_draft_origin: None,
            dot_memory_save_review: None,
            sealed_memory,
            dot_memory_edit_feedback: None,
            memory_migration_dialog: None,
            #[cfg(test)]
            memory_goal_restore_fixture: None,
            export_path,
            export_path_observed: String::new(),
            export_path_generation: Id::new_v4(),
            transcript_export_chooser: None,
            transcript_export_chooser_status: None,
            html_export_review: None,
            json_export_review: None,
            transcript_export: None,
            room_name,
            mcp_name,
            mcp_endpoint,
            mcp_args,
            mcp_selected: None,
            mcp_sessions: BTreeMap::new(),
            mcp_tools: BTreeMap::new(),
            mcp_tool: None,
            mcp_preview: None,
            mcp_import_dialog: None,
            mcp_remove_dialog: None,
            mcp_result: String::new(),
            room_members: BTreeSet::new(),
            room_mode: RoomMode::Manual,
            room_creating: false,
            status,
            busy: BTreeMap::new(),
            streaming: BTreeMap::new(),
            dots: BTreeMap::new(),
            roomless_dots: BTreeMap::new(),
            profile_switch_route_generation: Id::new_v4(),
            last_dot_history_read: None,
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            profile_switch_fixture_no_transport: false,
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            profile_switch_fixture_response: None,
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            profile_switch_fixture_attempts: 0,
            dot_primary_observed: None,
            dot_primary_pending: None,
            dot_image: None,
            dot_image_source_revision: Id::new_v4(),
            dot_reply_draft: None,
            dot_reply_blocked: false,
            dot_reply_review: None,
            reply_files_dialog: None,
            signed_files_dialog: None,
            signed_files_lease: None,
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            signed_files_fixture_cancel_send: false,
            reply_files_read: None,
            reply_files_lease: None,
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            reply_files_fixture_cancel_send: false,
            #[cfg(test)]
            reply_test_forbid_dispatch: false,
            dot_files: None,
            picked_dot_files: None,
            dot_picker_request: None,
            dot_files_selection_revision: Id::new_v4(),
            dot_files_observed_rows: Default::default(),
            mixed_attachment_dialog: None,
            mixed_attachment_worker: None,
            mixed_send_lease: None,
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            mixed_fixture_cancel_send: false,
            dot_saved_preview: None,
            saved_document: None,
            #[cfg(target_os = "linux")]
            audio_worker_lease: saved_document::AudioWorkerLease::default(),
            #[cfg(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64"))]
            pdf_worker_lease: saved_document::PdfWorkerLease::default(),
            dot_watch: None,
            older_history_progress: None,
            older_history_generation: Id::new_v4(),
            dot_watch_leases: BTreeMap::new(),
            group_watch: None,
            group_observed_unread: Default::default(),
            group_observation_leases: BTreeMap::new(),
            group_overlap: BTreeSet::new(),
            group_history_gaps: BTreeMap::new(),
            group_forward: None,
            group_forward_open_generation: Id::new_v4(),
            group_recipients: None,
            group_text_dialog: None,
            group_text_worker: None,
            dot_live: None,
            dot_live_mode: DotLiveMode::Sse,
            live_notice_gate: Default::default(),
            live_bell: None,
            live_activity: None,
            live_bell_nonce: Id::new_v4(),
            live_notice_toggle_nonce: Id::new_v4(),
            group_bell: None,
            group_bell_nonce: Id::new_v4(),
            group_notice_preference,
            group_notice_toggle_nonce: Id::new_v4(),
            observed_unread: Default::default(),
            dot_threads_observed: None,
            dot_goal_observed: None,
            dot_auth_hints_open: false,
            unsent_ui: unsent::UnsentUi::default(),
            unsent_edit_dialog: None,
            unsent_edit_generation: Id::new_v4(),
            dot_challenge_holds: Default::default(),
            quarantine_settings: quarantine::QuarantineSettings::default(),
            unsent_dispatches: BTreeMap::new(),
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            dot_text_test_hold_worker: false,
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            dot_text_test_worker: None,
            dot_outbox_open: false,
            dot_outbox_offset: 0,
            dot_outbox_review: None,
            dot_outbox_archived: false,
            dot_usage_limits: None,
            workspace_quota: workspace_quota::WorkspaceQuota::default(),
            dot_usage_models: None,
            dot_goal_draft,
            dot_goal_change: None,
            goal_editor: goal_editor::GoalEditor::default(),
            #[cfg(test)]
            goal_editor_fixture_read: None,
            #[cfg(test)]
            goal_editor_fixture_attempts: 0,
            #[cfg(test)]
            goal_editor_fixture_last: None,
            dot_library_observed: None,
            library_url_picker: None,
            library_url_review_dialog: None,
            library_url_worker: None,
            account_file_picker: None,
            account_file_review: None,
            history_part_review: None,
            history_save_picker: None,
            history_part_worker: None,
            group_preview_dialog: None,
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            group_preview_fixture_pending: None,
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            history_part_fixture_transport: None,
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            history_part_fixture_pending: None,
            account_file_worker: None,
            room_file_save_picker: None,
            room_file_save_review: None,
            room_file_save_worker: None,
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            room_file_save_test_transport: None,
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            room_file_save_test_pending: None,
            remote_preview_review: None,
            remote_preview_worker: None,
            direct_option_send: None,
            direct_option_send_worker: None,
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            direct_option_send_test_root: None,
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            direct_option_send_test_pending: None,
            direct_option_inspect: None,
            direct_option_worker: None,
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            direct_option_test_root: None,
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            direct_option_test_pending: None,
            direct_task_inspect: None,
            direct_task_worker: None,
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            direct_task_test_roots: None,
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            direct_task_test_pending: None,
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            remote_preview_test_transport: None,
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            remote_preview_test_pending: None,
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            account_file_test_transport: None,
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            account_file_test_pending: None,
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            library_url_test_transport: None,
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            library_url_test_pending: None,
            dot_create_name,
            dot_create_color,
            dot_create_draft: None,
            profile_create_editor: profile_create::ProfileCreateEditor::default(),
            #[cfg(all(test, feature = "desktop-smoke"))]
            profile_create_fixture_roster: None,
            #[cfg(all(test, feature = "desktop-smoke"))]
            profile_create_fixture_hold: false,
            #[cfg(all(test, feature = "desktop-smoke"))]
            profile_create_fixture_held: None,
            #[cfg(test)]
            profile_create_fixture_attempts: 0,
            #[cfg(test)]
            profile_create_fixture_last: None,
            dot_delete_draft: None,
            #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
            dot_delete_fixture: None,
            dot_page_title,
            dot_page_layout: conclave::dot::PageLayout::Document,
            dot_page_draft: None,
            page_editor: page_create::PageEditor::default(),
            #[cfg(test)]
            page_editor_fixture_attempts: 0,
            #[cfg(test)]
            page_editor_fixture_last: None,
            dot_runtime_status: None,
            dot_runtime_change: None,
            selected_runtime_editor: selected_runtime::SelectedRuntimeEditor::default(),
            #[cfg(test)]
            selected_runtime_fixture_read: None,
            #[cfg(test)]
            selected_runtime_fixture_attempts: 0,
            #[cfg(test)]
            selected_runtime_fixture_last: None,
            other_profile_runtime_draft: None,
            other_profile_runtime_generation: None,
            other_profile_runtime_action_generation: Id::new_v4(),
            other_profile_runtime_ui_pin: None,
            other_profile_runtime_pending: None,
            other_profile_runtime_in_flight: false,
            #[cfg(test)]
            other_runtime_fixture_attempts: 0,
            #[cfg(test)]
            other_runtime_fixture_last: None,
            hermes_sessions: BTreeMap::new(),
            hark_projects: BTreeMap::new(),
            grok_agents: BTreeMap::new(),
            ds_targets: BTreeMap::new(),
            cue_agents: BTreeMap::new(),
            orca_bots: BTreeMap::new(),
            agy_conversations: BTreeMap::new(),
            gemweb_conversations: BTreeMap::new(),
            orca_chats: BTreeMap::new(),
            orca_transcripts: BTreeMap::new(),
            model_catalogs: BTreeMap::new(),
            hermes_runs: BTreeMap::new(),
            approvals: BTreeMap::new(),
            approving: BTreeSet::new(),
            dark,
            inspector: true,
            workbench_page: WorkbenchPage::Chat,
            workbench_tool: None,
            prompt_settings_scope: None,
            workbench_section_closed: None,
            room_dispatch_closed: None,
            room_members_closed: None,
            room_notes_closed: None,
            app_settings_open: false,
            app_settings_state,
            app_settings_scope_observed: (AppSettingsPage::Overview, SharedString::default()),
            app_settings_scope_generation: Id::new_v4(),
            rename_dialog: None,
            avatar_dialog: None,
            avatar_cache: Default::default(),
            clear_account_dialog: None,
            remove_unused_dialog: None,
            account_lifecycle_dialog: None,
            archived_history_dialog: None,
            sections_dialog: None,
            install_account_dialog: None,
        }
    }
    /// Match application surfaces and the GPUI component theme to the same
    /// effective platform color. System changes never rewrite the preference.
    fn sync_saved_appearance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dark = appearance_dark(self.data.local_settings.appearance, window.appearance());
        if dark != self.dark {
            self.dark = dark;
            Theme::change(appearance_mode(dark), Some(window), cx);
        }
        cx.notify();
    }
    fn set_appearance(
        &mut self,
        appearance: AppearancePreference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.vault_busy || self.data.local_settings.appearance == appearance {
            return;
        }
        let mut next = self.data.local_settings;
        next.appearance = appearance;
        self.status = match self.store.save_local_settings(&mut self.data, next) {
            Ok(()) => {
                self.sync_saved_appearance(window, cx);
                format!("Local appearance saved: {}", appearance.label())
            }
            Err(e) => format!("Appearance unchanged: {e}"),
        };
        cx.notify();
    }
    fn save(&mut self) {
        #[cfg(all(target_os = "linux", feature = "portal-open"))]
        {
            self.cancel_reader_link_if_source_changed();
            self.cancel_group_link_if_source_changed();
        }
        if let Err(e) = self.store.save(&self.data) {
            self.status = format!("Not saved: {e}");
        }
    }
    fn choose_provider(&mut self, p: Provider, w: &mut Window, cx: &mut Context<Self>) {
        self.new_provider = p;
        self.add_dot_advanced = false;
        self.add_provider_expanded = false;
        self.add_review = None;
        self.add_dot_workspace
            .update(cx, |i, cx| i.set_value("", w, cx));
        self.endpoint
            .update(cx, |i, cx| i.set_value(p.default_url(), w, cx));
        self.model
            .update(cx, |i, cx| i.set_value(p.default_model(), w, cx));
        self.add_secret.update(cx, |i, cx| i.set_value("", w, cx));
        self.add_error = None;
        cx.notify();
    }
    fn clean_add_dialog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.adding = false;
        self.add_origin = None;
        self.add_review = None;
        self.add_error = None;
        self.name.update(cx, |i, cx| i.set_value("", w, cx));
        self.new_proxy.update(cx, |i, cx| i.set_value("", w, cx));
        self.add_secret.update(cx, |i, cx| i.set_value("", w, cx));
        self.choose_provider(Provider::Dot, w, cx);
        cx.notify();
    }
    fn close_add_dialog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::WindowExt as _;
        if let Some(id) = self.add_dialog.take() {
            self.clean_add_dialog(w, cx);
            w.close_dialog_by_id(id, cx);
        }
    }
    fn open_add_dialog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::WindowExt as _;
        if self.add_dialog.is_some()
            || self.dot_batch_dialog.is_some()
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || self.rename_dialog.is_some()
            || self.clear_account_dialog.is_some()
            || self.remove_unused_dialog.is_some()
            || self.account_lifecycle_dialog.is_some()
            || self.archived_history_dialog.is_some()
            || self.sections_dialog.is_some()
            || self.room_remove_empty_dialog.is_some()
            || self.group_queue_removal_dialog.is_some()
            || self.group_queue_resume_dialog.is_some()
            || self.room_note_prompt_dialog.is_some()
            || self.library_url_review_dialog.is_some()
            || self.account_file_picker.is_some()
            || self.account_file_review.is_some()
            || self.install_account_dialog.is_some()
            || self.vault_busy
        {
            return;
        }
        if self.app_settings_has_draft(cx) {
            self.status = "Finish or copy the current draft before adding an account.".into();
            cx.notify();
            return;
        }
        self.cancel_direct_task_scope(w, cx);
        self.cancel_direct_option_scope(w, cx);
        #[cfg(all(target_os = "linux", feature = "portal-open"))]
        self.cancel_reader_link_scope(w, cx);
        self.close_unsent_edit(w, cx);
        self.close_group_links(w, cx);
        self.close_workbench_tool(w, cx);
        self.clean_add_dialog(w, cx);
        self.stop_dot_watch();
        self.adding = true;
        self.add_origin = Some(self.current_add_origin(cx));
        self.room_creating = false;
        let weak = cx.weak_entity();
        let opening_id = std::rc::Rc::new(std::cell::Cell::new(None));
        let opening_id_for_dialog = opening_id.clone();
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let body = weak.upgrade().map(|entity| {
                entity.update(app, |view, cx| {
                    if opening_id_for_dialog.get().is_none()
                        || view.add_dialog != opening_id_for_dialog.get()
                    {
                        return div().into_any_element();
                    }
                    if view.add_review.is_some() {
                        view.add_dot_review_body(window.viewport_size().height * 0.60, cx)
                    } else {
                        view.add_form(window.viewport_size().height * 0.60, cx)
                            .into_any_element()
                    }
                })
            });
            let footer = weak.upgrade().map(|entity| {
                entity.update(app, |view, cx| {
                    let Some(handle) = opening_id_for_dialog.get() else {
                        return div().into_any_element();
                    };
                    let review_id = view.add_dot_review_id();
                    let provider = view.new_provider;
                    let review_credential =
                        provider == Provider::Dot && !view.add_secret.read(cx).value().is_empty();
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("cancel-add")
                                .label("Cancel")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    if this.add_dialog == Some(handle) {
                                        this.close_add_dialog(w, cx);
                                    }
                                })),
                        )
                        .when_some(review_id, |row, review_id| {
                            row.child(
                                Button::new("back-add-dot-review")
                                    .label("Back to form")
                                    .track_focus(&view.add_review_back_focus)
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        this.back_add_dot_review(handle, review_id, w, cx)
                                    })),
                            )
                            .child(
                                Button::new("confirm-add-dot")
                                    .primary()
                                    .label("Create reviewed Dot")
                                    .disabled(!view.add_review_current(handle, review_id, cx))
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        this.confirm_add_dot(handle, review_id, w, cx)
                                    })),
                            )
                        })
                        .when(review_id.is_none(), |row| {
                            row.child(
                                Button::new("save-account")
                                    .primary()
                                    .label(if review_credential {
                                        "Review new Dot"
                                    } else {
                                        "Save local account"
                                    })
                                    .disabled(view.vault_busy)
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        this.add_account(handle, provider, review_credential, w, cx)
                                    })),
                            )
                        })
                        .into_any_element()
                })
            });
            let on_close = weak.clone();
            let close_id = opening_id_for_dialog.clone();
            dialog
                .title("New bot")
                .width(px(560.))
                .overlay_closable(false)
                .footer(footer.unwrap_or_else(|| div().into_any_element()))
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, w, app| {
                    if let Some(entity) = on_close.upgrade() {
                        entity.update(app, |view, cx| {
                            if view.add_dialog.is_some() && view.add_dialog == close_id.get() {
                                view.add_dialog = None;
                                view.clean_add_dialog(w, cx);
                            }
                        });
                    }
                })
        });
        opening_id.set(Some(handle));
        self.add_dialog = Some(handle);
        cx.notify();
    }
    fn add_account(
        &mut self,
        handle: gpui_kit::component::dialog::DialogId,
        provider: Provider,
        review_credential: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.add_dialog != Some(handle)
            || self.add_review.is_some()
            || self.vault_busy
            || self.new_provider != provider
            || review_credential
                != (provider == Provider::Dot && !self.add_secret.read(cx).value().is_empty())
        {
            return;
        }
        let result = (|| -> conclave::Result<Option<Id>> {
            if !self.add_scope_current(handle, cx) {
                return Err(conclave::Error::Conflict);
            }
            let form = self.add_form_pin(cx);
            let account = form.account()?;
            let id = account.id;
            if account.provider == Provider::Dot && !self.add_secret.read(cx).value().is_empty() {
                let prepared = {
                    let raw = self.add_secret.read(cx).value();
                    conclave::dot_account_create::NewDotAccountReview::prepare_pasted(
                        &account,
                        raw.as_bytes(),
                    )
                };
                // Neither a failed parse nor a pending review leaves the
                // masked credential or its undo history in the form.
                self.add_secret
                    .update(cx, |input, cx| input.set_value("", w, cx));
                let prepared = match prepared {
                    Ok(prepared) => prepared,
                    Err(error) => {
                        self.add_error = Some(Self::add_dot_format_error(&error));
                        self.status =
                            "Account not saved. Review the credential format and workspace.".into();
                        return Ok(None);
                    }
                };
                let origin = self.add_origin.clone().ok_or(conclave::Error::Conflict)?;
                self.add_review = Some(account_create::AddDotReview::new(
                    handle, origin, form, prepared,
                ));
                self.add_error = None;
                // The Save control was unmounted; keep keyboard focus on
                // the safe Back action rather than default-confirming.
                self.add_review_back_focus.focus(w, cx);
                self.status = "Review the new Dot destination; nothing saved yet.".into();
                return Ok(None);
            }
            // Preserve the existing credential-less Dot path and non-Dot
            // configuration. A nonempty Dot credential MUST use the review.
            let mut credentials = Credentials::default();
            if account.provider != Provider::Dot {
                credentials.set(id, self.add_secret.read(cx).value().to_string())?;
            }
            let mut next = self.data.clone();
            next.add_account(account)?;
            self.store.save(&next)?;
            self.data = next;
            self.credentials.merge(credentials);
            Ok(Some(id))
        })();
        match result {
            Ok(Some(id)) => {
                self.close_add_dialog(w, cx);
                self.navigate_inner(Selection::Account(id), false, w, cx);
                self.inspector = true;
                self.status = "Account added locally. Credentials remain session-only.".into();
            }
            Ok(None) => {}
            Err(error) => {
                self.add_error = Some(format!("Account not saved: {error}"));
                self.status = "Account not saved. Review the local form.".into();
            }
        }
        cx.notify();
    }
    fn proxy_locked(&self, id: Id) -> bool {
        self.other_profile_runtime_in_flight
            || self.vault_busy
            || self.unsent_alias_lease(id)
            || conclave::room_dispatch_fence::active_wire_claim(&self.data, id)
            || self.busy.contains_key(&id)
            || self.data.rooms.iter().any(|r| {
                r.members.contains(&id)
                    && (self.busy.contains_key(&r.id) || r.active.is_some() || !r.queue.is_empty())
            })
    }
    fn change_local_session(
        &mut self,
        id: Id,
        session: Option<Id>,
        create: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selection != Selection::Account(id)
            || self.proxy_locked(id)
            || !self.composer.read(cx).value().trim().is_empty()
        {
            self.status =
                "Finish the current operation and clear or save your draft before switching chats."
                    .into();
            cx.notify();
            return;
        }
        let name = self.session_name.read(cx).value().to_string();
        let result = (|| -> conclave::Result<()> {
            let mut next = self.data.clone();
            if create {
                next.create_local_session(id, &name)?;
            } else {
                next.select_local_session(id, session)?;
            }
            self.store.save(&next)?;
            self.data = next;
            self.search_open = None;
            self.search_results = Default::default();
            Ok(())
        })();
        match result {
            Ok(()) => {
                self.session_name.update(cx, |i, cx| i.set_value("", w, cx));
                self.status = format!(
                    "Local chat: {}",
                    self.data.local_title(id).unwrap_or("Unknown")
                );
            }
            Err(e) => self.status = e.to_string(),
        }
        cx.notify();
    }
    fn edit_generation(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if self.proxy_locked(id) {
            return;
        }
        let Ok(a) = self.data.account(id).cloned() else {
            return;
        };
        self.api_settings_target = Some(id);
        self.api_model
            .update(cx, |i, cx| i.set_value(a.model, w, cx));
        let temp = a
            .temperature_milli
            .map_or(String::new(), |m| format!("{:.3}", f64::from(m) / 1000.0));
        self.api_temperature
            .update(cx, |i, cx| i.set_value(temp, w, cx));
        self.api_system.update(cx, |i, cx| {
            i.set_value(a.system_instruction.unwrap_or_default(), w, cx)
        });
        cx.notify();
    }
    fn save_generation(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.selection != Selection::Account(id)
            || self.api_settings_target != Some(id)
            || self.proxy_locked(id)
        {
            return;
        }
        let model = self.api_model.read(cx).value().to_string();
        let temp = self.api_temperature.read(cx).value().to_string();
        let system = self.api_system.read(cx).value().to_string();
        let result = (|| -> conclave::Result<()> {
            let mut next = self.data.clone();
            next.account_mut(id)?
                .set_generation(&model, &temp, &system)?;
            self.store.save(&next)?;
            self.data = next;
            Ok(())
        })();
        self.status = match result {
            Ok(()) => {
                self.api_settings_target = None;
                "API generation settings saved".into()
            }
            Err(e) => e.to_string(),
        };
        cx.notify();
    }
    fn save_proxy(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if self.selection != Selection::Account(id) || self.proxy_locked(id) {
            return;
        }
        self.dot_delete_draft = None;
        let previous = self.data.account(id).ok().map(|a| a.proxy.clone());
        let raw = self.edit_proxy.read(cx).value().to_string();
        let result = (|| -> conclave::Result<()> {
            let mut next = self.data.clone();
            next.account_mut(id)?.set_proxy(&raw)?;
            next.reconcile_unsent_routes();
            self.store.save(&next)?;
            self.data = next;
            self.reconcile_local_drafts();
            Ok(())
        })();
        self.status = match result {
            Ok(()) => {
                if self.data.account(id).ok().map(|a| a.proxy.clone()) != previous {
                    self.discard_dot_credential_draft(w, cx);
                }
                self.dot_saved_preview = None;
                self.invalidate_picker_grant(Some(id));
                self.native.invalidate_accounts(&BTreeSet::from([id]));
                self.group_forward = None;
                self.edit_proxy.update(cx, |i, cx| i.set_value("", w, cx));
                "Account network route saved".into()
            }
            Err(e) => e.to_string(),
        };
        cx.notify();
    }
    fn install_credential_map(
        &mut self,
        next: Credentials,
        expected: &[Account],
    ) -> conclave::Result<conclave::credential_fence::FenceReport> {
        let mut blocked: BTreeSet<Id> = self
            .data
            .accounts
            .iter()
            .filter(|a| self.proxy_locked(a.id))
            .map(|a| a.id)
            .collect();
        if let Some((target, _)) = &self.dot_live {
            blocked.insert(target.id);
        }
        let report = self.store.replace_credentials_fenced(
            &mut self.data,
            &mut self.credentials,
            next,
            expected,
            &blocked,
        )?;
        self.reconcile_local_drafts();
        self.native.invalidate_accounts(&report.changed_accounts);
        for id in &report.changed_accounts {
            self.invalidate_picker_grant(Some(*id));
        }
        if self.group_forward.as_ref().is_some_and(|d| {
            report.changed_accounts.contains(&d.draft().author().id)
                || report.changed_accounts.contains(&d.draft().target().id)
        }) {
            self.group_forward = None;
        }
        Ok(report)
    }
    fn clear_credentials_blocked(&self) -> bool {
        self.vault_busy
            || self.native.has_jobs()
            || self.dot_live.is_some()
            || !self.busy.is_empty()
            || self.data.accounts.iter().any(|a| self.proxy_locked(a.id))
    }
    fn clear_session_credentials(&mut self, cx: &mut Context<Self>) {
        if self.clear_credentials_blocked() {
            self.status = "Stop active requests, observers and queued group work before clearing credentials.".into();
            cx.notify();
            return;
        }
        let expected = self.data.accounts.clone();
        let result = self.install_credential_map(Credentials::default(), &expected);
        self.status = match result {
            Ok(report) => {
                // Clear account-scoped remote observations and reviewed actions,
                // not local transcripts, prompt input or the encrypted vault.
                self.native.invalidate_all();
                self.group_forward = None;
                self.set_group_watch(None);
                self.stop_dot_watch();
                self.dots.clear();
                self.roomless_dots.clear();
                self.dot_threads_observed = None;
                self.dot_goal_observed = None;
                self.dot_usage_limits = None;
                self.dot_usage_models = None;
                self.invalidate_goal_editor_registration();
                self.dot_library_observed = None;
                self.invalidate_page_editor_scope();
                self.invalidate_profile_create_scope();
                self.dot_delete_draft = None;
                self.invalidate_selected_runtime_scope();
                self.dot_image = None;
                self.invalidate_picker_grant(None);
                self.dot_files = None;
                self.dot_saved_preview = None;
                format!(
                    "Session credentials cleared; {} schedules paused for review. Encrypted vault unchanged.",
                    report.paused_schedules
                )
            }
            Err(e) => format!("Session credentials unchanged: {e}"),
        };
        cx.notify();
    }
    fn unlock(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if self.selection != Selection::Account(id) || self.proxy_locked(id) || self.vault_busy {
            return;
        }
        if self
            .data
            .account(id)
            .is_ok_and(|a| a.provider == Provider::Dot)
        {
            self.open_account_install(id, w, cx);
            return;
        }
        // Empty input is not a credential removal command.
        if self.secret.read(cx).value().trim().is_empty() {
            self.status = "Enter a nonempty session credential. Nothing changed.".into();
            cx.notify();
            return;
        }
        if self
            .dot_watch
            .as_ref()
            .is_some_and(|watch| watch.account() == id)
        {
            self.stop_dot_watch();
        }
        if let Some((target, flag)) = &self.dot_live
            && target.id == id
        {
            flag.store(true, Ordering::Release);
        }
        self.dot_threads_observed = None;
        self.dot_goal_observed = None;
        self.dot_usage_limits = None;
        self.dot_usage_models = None;
        self.dot_outbox_review = None;
        self.invalidate_goal_editor_registration();
        self.dot_library_observed = None;
        self.invalidate_page_editor_scope();
        self.invalidate_profile_create_scope();
        self.dot_delete_draft = None;
        self.invalidate_selected_runtime_scope();
        self.dot_image = None;
        self.invalidate_picker_grant(Some(id));
        self.dot_files = None;
        self.dot_saved_preview = None;
        self.dots.remove(&id);
        self.roomless_dots.remove(&id);
        let pass = self.secret.read(cx).value().to_string();
        let result = (|| -> conclave::Result<_> {
            let pin = [self.data.account(id)?.clone()];
            let mut candidate = self.credentials.clone();
            candidate.set(id, pass)?;
            self.install_credential_map(candidate, &pin)
        })();
        self.status = match result {
            Ok(report) => format!(
                "Session credential updated; {} schedules paused for review",
                report.paused_schedules
            ),
            Err(e) => e.to_string(),
        };
        self.secret.update(cx, |i, cx| i.set_value("", w, cx));
        cx.notify();
    }
    fn vault_action(&mut self, save: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.vault_busy
            || !self.busy.is_empty()
            || self.data.accounts.iter().any(|a| self.proxy_locked(a.id))
        {
            return;
        }
        // Acquire the sibling lease from the actual live workspace before
        // asynchronous crypto starts. A moved workspace must never select a
        // new directory's vault by re-resolving its former filename.
        let vault_lease = match self.store.lock_vault_sibling() {
            Ok(lease) => lease,
            Err(error) => {
                self.status = format!("Vault: {error}");
                cx.notify();
                return;
            }
        };
        self.stop_dot_watch();
        if let Some((_, flag)) = &self.dot_live {
            flag.store(true, Ordering::Release);
        }
        self.dot_threads_observed = None;
        self.dot_goal_observed = None;
        self.dot_usage_limits = None;
        self.dot_usage_models = None;
        self.invalidate_goal_editor_registration();
        self.dot_library_observed = None;
        self.invalidate_page_editor_scope();
        self.invalidate_profile_create_scope();
        self.dot_delete_draft = None;
        self.invalidate_selected_runtime_scope();
        if save {
            // Saving the encrypted vault does not replace session credentials.
            // Retire an outstanding chooser, but preserve completed local
            // attachment grants and immutable reviews; their existing route
            // and credential fences still apply when the chat is reopened.
            self.dot_picker_request = None;
        } else {
            self.dot_image = None;
            self.invalidate_picker_grant(None);
            self.dot_files = None;
        }
        self.dot_saved_preview = None;
        self.dots.clear();
        self.roomless_dots.clear();
        let password = zeroize::Zeroizing::new(self.vault_pass.read(cx).value().to_string());
        self.vault_pass.update(cx, |i, cx| i.set_value("", w, cx));
        let current = self.credentials.clone();
        let expected = self.data.accounts.clone();
        let ids: BTreeSet<Id> = self.data.accounts.iter().map(|a| a.id).collect();
        self.vault_busy = true;
        self.status = if save {
            "Encrypting local vault…".into()
        } else {
            "Unlocking local vault…".into()
        };
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let vault = conclave::vault::Vault::new(vault_lease.path().to_owned());
            if save {
                vault.save_locked_session(&vault_lease, &password, current, &ids)?;
                Ok(Credentials::default())
            } else {
                vault.open_locked_session(&vault_lease, &password, &ids)
            }
        });
        cx.spawn(async move |weak, cx| {
            let result: conclave::Result<Credentials> = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.vault_busy = false;
                match result {
                    Ok(credentials) => {
                        if save {
                            // Saving merged disk vault entries is not consent to
                            // install dormant credentials into this session.
                            this.status =
                                "Encrypted vault saved; session credentials unchanged".into();
                        } else {
                            let mut candidate = this.credentials.clone();
                            candidate.merge(credentials);
                            this.status = match this.install_credential_map(candidate, &expected) {
                                Ok(report) => format!(
                                    "Vault unlocked into session; {} schedules paused for review",
                                    report.paused_schedules
                                ),
                                Err(e) => format!("Vault session unchanged: {e}"),
                            };
                        }
                    }
                    Err(e) => this.status = format!("Vault: {e}"),
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn refresh_models(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.proxy_locked(id) {
            return;
        }
        let Ok(pin) = conclave::active_route::WorkerRoutePin::capture(
            &self.data,
            &self.credentials,
            id,
            conclave::active_route::RouteUse::Management,
        ) else {
            return;
        };
        let Ok(secret) = pin.credential(&self.data, &self.credentials) else {
            return;
        };
        self.busy.insert(id, pin.cancellation());
        self.model_catalogs.remove(&id);
        self.status = "Discovering models…".into();
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let result = pin.adapter().and_then(|adapter| {
                adapter.models(pin.account(), secret.as_ref().map(|s| s.as_str()))
            });
            (pin, result)
        });
        cx.spawn(async move |weak, cx| {
            let (pin, result) = task.await;
            let _ = weak.update(cx, |this, cx| {
                let Some(current) =
                    pin.retire_callback(&this.data, &this.credentials, &mut this.busy)
                else {
                    return;
                };
                if current.is_err() {
                    cx.notify();
                    return;
                }
                match result {
                    Ok(catalog) => {
                        this.status = format!(
                            "{} advertised models{}",
                            catalog.models.len(),
                            if catalog.truncated {
                                " • partial list"
                            } else {
                                ""
                            }
                        );
                        this.model_catalogs.insert(id, catalog);
                    }
                    Err(e) => this.status = e.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn select_model(&mut self, id: Id, model: String, cx: &mut Context<Self>) {
        if self.selection != Selection::Account(id)
            || self.proxy_locked(id)
            || !self
                .model_catalogs
                .get(&id)
                .is_some_and(|c| c.models.iter().any(|m| m.id == model))
        {
            return;
        }
        let result = (|| -> conclave::Result<()> {
            let mut next = self.data.clone();
            let a = next.account_mut(id)?;
            a.model = model;
            a.validate()?;
            next.reconcile_unsent_routes();
            self.store.save(&next)?;
            self.data = next;
            self.reconcile_local_drafts();
            Ok(())
        })();
        self.status = match result {
            Ok(()) => "Selected model saved for future requests".into(),
            Err(e) => e.to_string(),
        };
        cx.notify();
    }
    fn primary_observation_allowed(&self, id: Id) -> bool {
        self.other_profile_runtime_route(id)
            && !self.proxy_locked(id)
            && self.dot_live.is_none()
            && self.credentials.contains(id)
            && self
                .data
                .account(id)
                .is_ok_and(|a| a.provider == Provider::Dot)
    }
    fn primary_observation_current(
        &self,
        generation: Id,
        observation: &conclave::dot_primary::PrimaryObservation,
    ) -> bool {
        let id = observation.account_id();
        self.other_profile_runtime_route(id)
            && self.credentials.generation(id) == Some(generation)
            && self.data.account(id).is_ok_and(|a| {
                self.credentials
                    .get(id)
                    .is_some_and(|secret| observation.matches(a, secret.as_str()))
            })
    }
    fn clear_primary_observation(&mut self) {
        self.dot_primary_observed = None;
        if let Some((_, _, flag)) = self.dot_primary_pending.take() {
            flag.store(true, Ordering::Release);
        }
    }
    fn inspect_dot_primary(&mut self, id: Id, cx: &mut Context<Self>) {
        if !self.primary_observation_allowed(id) {
            return;
        }
        let Ok(pin) = conclave::active_route::WorkerRoutePin::capture(
            &self.data,
            &self.credentials,
            id,
            conclave::active_route::RouteUse::Direct,
        ) else {
            return;
        };
        let Ok(Some(secret)) = pin.credential(&self.data, &self.credentials) else {
            return;
        };
        let Some(generation) = self.credentials.generation(id) else {
            return;
        };
        self.clear_primary_observation();
        self.dot_primary_pending = Some((pin.account().clone(), generation, pin.cancellation()));
        let challenge_view = dot_challenge_hold::ManagementReadViewPin::capture(self);
        self.busy.insert(id, pin.cancellation());
        self.status = "Reading account primary Dot, profile and exact room…".into();
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let result = pin.adapter().and_then(|adapter| {
                adapter.dot_primary_observation(
                    pin.account(),
                    Some(secret.as_str()),
                    &pin.cancellation(),
                )
            });
            (pin, result)
        });
        cx.spawn(async move|weak,cx|{
            let (pin,result)=task.await;
            let _=weak.update(cx,|this,cx|{
                if this.finish_primary_read_challenge(&pin,&challenge_view,generation,&result,cx){return;}
                let Some(current)=pin.retire_callback(&this.data,&this.credentials,&mut this.busy) else{return;};
                if !pin.owns_lease(this.dot_primary_pending.as_ref().map(|(_,_,flag)|flag)){
                    cx.notify();return;
                }
                this.dot_primary_pending=None;
                if current.is_err()||!this.other_profile_runtime_route(id){cx.notify();return;}
                match result{
                    Ok(observation) if this.primary_observation_current(generation,&observation)=>{
                        this.status=if matches!(observation.status(),conclave::dot_primary::PrimaryStatus::Unavailable){
                            "No available primary Dot reported. Roster and selection unchanged.".into()
                        }else{
                            "Primary Dot verified as an observation only. Roster and selection unchanged.".into()
                        };
                        this.dot_primary_observed=Some((generation,observation));
                    }
                    Ok(_)=>this.status="Primary observation discarded: account or credential changed.".into(),
                    Err(e)=>this.status=format!("Primary Dot not observed: {e}. No fallback; roster and selection unchanged."),
                }
                cx.notify();
            });
        }).detach();
    }
    fn finish_primary_read_challenge<T>(
        &mut self,
        pin: &conclave::active_route::WorkerRoutePin,
        view_pin: &dot_challenge_hold::ManagementReadViewPin,
        generation: Id,
        result: &conclave::Result<T>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Err(error @ Error::DotChallenge) = result else {
            return false;
        };
        let id = pin.account().id;
        let lease = self.busy.get(&id).cloned();
        if !pin.owns_lease(lease.as_ref()) {
            return true;
        }
        let pending_current = self.dot_primary_pending.as_ref().is_some_and(
            |(account, observed_generation, flag)| {
                account == pin.account()
                    && *observed_generation == generation
                    && pin.owns_lease(Some(flag))
            },
        );
        if pending_current
            && view_pin.visible(self, id)
            && self.other_profile_runtime_route(id)
            && self.credentials.generation(id) == Some(generation)
            && self.record_dot_challenge(pin, lease.as_ref(), error)
        {
            self.status = if self.dot_challenge_holds.schedule_pause_pending(id) {
                "Dot challenge reported. Primary Dot not observed; schedule pause not saved. Automatic scheduled work stays blocked this session. Explicitly pause all enabled schedules for this account before closing or restarting Conclave. Complete verification on the official ChatGPT site if requested. No retry.".into()
            } else {
                "Dot challenge reported. Primary Dot not observed; automatic observation and schedules paused. Complete verification on the official ChatGPT site if requested. No retry.".into()
            };
        }
        if pending_current {
            self.dot_primary_pending = None;
        }
        let _ = pin.retire_callback(&self.data, &self.credentials, &mut self.busy);
        cx.notify();
        true
    }
    fn observed_roomless_profiles(&self, account: &Account) -> &[conclave::dot::RoomlessProfile] {
        self.roomless_dots
            .get(&account.id)
            .filter(|observed| {
                &observed.account == account
                    && self.credentials.generation(account.id) == Some(observed.generation)
                    && self.dots.contains_key(&account.id)
            })
            .map_or(&[], |observed| observed.rows.as_slice())
    }
    fn record_dot_roster(&mut self, account: &Account, roster: conclave::dot::ProfileRoster) {
        let id = account.id;
        self.status = format!(
            "{} Dot profiles with a room; {} without a reported room.",
            roster.profiles.len(),
            roster.roomless.len()
        );
        self.roomless_dots.remove(&id);
        if let Some(generation) = self.credentials.generation(id)
            && !roster.roomless.is_empty()
        {
            self.roomless_dots.insert(
                id,
                RoomlessRosterObservation {
                    account: account.clone(),
                    generation,
                    rows: roster.roomless,
                },
            );
        }
        self.dots.insert(id, roster.profiles);
    }
    fn refresh_dots(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.proxy_locked(id) {
            return;
        }
        let Ok(pin) = conclave::active_route::WorkerRoutePin::capture(
            &self.data,
            &self.credentials,
            id,
            conclave::active_route::RouteUse::Management,
        ) else {
            return;
        };
        let Ok(secret) = pin.credential(&self.data, &self.credentials) else {
            return;
        };
        self.dot_delete_draft = None;
        self.clear_other_profile_runtime_review();
        if self.selection == Selection::Account(id) {
            self.invalidate_profile_switch_route();
        }
        let challenge_view = dot_challenge_hold::ManagementReadViewPin::capture(self);
        self.busy.insert(id, pin.cancellation());
        self.status = "Loading available Dot profiles…".into();
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let res = pin.adapter().and_then(|adapter| {
                adapter.dot_profile_roster(pin.account(), secret.as_ref().map(|s| s.as_str()))
            });
            (pin, res)
        });
        cx.spawn(async move |weak, cx| {
            let (pin, res) = task.await;
            let _ = weak.update(cx, |this, cx| {
                if this.handle_management_read_challenge(&pin, &challenge_view, &res, cx) {
                    return;
                }
                let Some(current) =
                    pin.retire_callback(&this.data, &this.credentials, &mut this.busy)
                else {
                    return;
                };
                match current.and(res) {
                    Ok(d) => this.record_dot_roster(pin.account(), d),
                    Err(Error::Cancelled) => this.status = "Profile refresh stopped".into(),
                    Err(e) => this.status = format!("Profile roster unchanged: {e}"),
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn invalidate_profile_switch_route(&mut self) {
        #[cfg(all(target_os = "linux", feature = "portal-open"))]
        {
            self.cancel_reader_link_worker();
            self.cancel_group_link_worker();
        }
        self.cancel_direct_task_worker();
        self.cancel_direct_option_worker();
        self.profile_switch_route_generation = Id::new_v4();
        self.group_reference_expanded.clear();
        self.group_reference_reveal = None;
        self.direct_initial_tail = None;
        self.live_activity = None;
        self.clear_live_bell();
        self.clear_group_bell();
        self.invalidate_goal_editor_registration();
        self.invalidate_page_editor_scope();
        self.invalidate_profile_create_scope();
        self.invalidate_other_profile_runtime_scope();
        self.invalidate_selected_runtime_scope();
    }
    fn profile_switch_blocked_ids(&self) -> BTreeSet<Id> {
        self.data
            .accounts
            .iter()
            .filter(|a| {
                self.outbound_session_busy(a.id, false)
                    || self
                        .dot_watch
                        .as_ref()
                        .is_some_and(|watch| watch.account() == a.id)
            })
            .map(|a| a.id)
            .collect()
    }
    fn profile_switch_local_ready(&self, id: Id, cx: &App) -> bool {
        self.selection == Selection::Account(id)
            && !self.group_management
            && self.dot_pane == DotPane::Profiles
            && self.inspector
            && self.workbench_page == WorkbenchPage::Chat
            && self.workbench_section_closed.is_none()
            && !self.app_settings_open
            && !self.adding
            && !self.room_creating
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.saved_document.is_none()
            && self.direct_reader.is_none()
            && self.memory_migration_dialog.is_none()
            && self.install_account_dialog.is_none()
            && self.clear_account_dialog.is_none()
            && self.remove_unused_dialog.is_none()
            && self.account_lifecycle_dialog.is_none()
            && self.archived_history_dialog.is_none()
            && self.rename_dialog.is_none()
            && self.sections_dialog.is_none()
            && self.metadata_dialog.is_none()
            && self.dot_batch_dialog.is_none()
            && self.group_final_dialog.is_none()
            && self.room_caps_dialog.is_none()
            && self.room_rename_dialog.is_none()
            && self.room_move_dialog.is_none()
            && self.room_notes_dialog.is_none()
            && self.account_notes_dialog.is_none()
            && self.account_facts_dialog.is_none()
            && self.room_note_prompt_dialog.is_none()
            && self.room_remove_empty_dialog.is_none()
            && self.group_queue_removal_dialog.is_none()
            && self.group_queue_resume_dialog.is_none()
            && self.schedule_delete_dialog.is_none()
            && self.mcp_import_dialog.is_none()
            && self.mcp_remove_dialog.is_none()
            && self.dot_delete_draft.is_none()
            && self.dot_create_draft.is_none()
            && self.other_profile_runtime_draft.is_none()
            && self.dot_runtime_change.is_none()
            && self.dot_goal_change.is_none()
            && self.dot_page_draft.is_none()
            && self.dot_memory_save_review.is_none()
            && self.prompt_fill.is_none()
            && !self.reply_intent_pending()
            && !self.restored_draft_stale()
            && !self.native.has_draft(cx)
            && !self.attachment_draft_pending(cx)
            && !self.generic_files_pending(cx)
            && self.dot_picker_request.is_none()
            && !self.group_text_reference_active()
            && self.composer.read(cx).value().is_empty()
            && !self.vault_busy
    }
    fn profile_switch_ui_pin(
        &self,
        id: Id,
        target: &RemoteDot,
        cx: &App,
    ) -> Option<ProfileSwitchUiPin> {
        if !self.profile_switch_local_ready(id, cx) {
            return None;
        }
        let generation = self.credentials.generation(id)?;
        let roster = self.dots.get(&id)?;
        let mut matches = roster.iter().filter(|row| row.id == target.id);
        if matches.next() != Some(target) || matches.next().is_some() {
            return None;
        }
        let blocked = self.profile_switch_blocked_ids();
        let plan = conclave::dot_profile_switch::ProfileSwitchPlan::new(
            &self.data,
            id,
            &target.id,
            Some(&target.room),
            &blocked,
        )
        .ok()?;
        Some(ProfileSwitchUiPin {
            plan,
            generation,
            route_generation: self.profile_switch_route_generation,
            settings_generation: self.app_settings_scope_generation,
            roster: roster.clone(),
            target: target.clone(),
        })
    }
    fn set_dot(&mut self, expected: &ProfileSwitchUiPin, w: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::WindowExt as _;
        let id = expected.plan.account().id;
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self
                .profile_switch_ui_pin(id, &expected.target, cx)
                .as_ref()
                != Some(expected)
        {
            self.status="Profile switch blocked: finish or discard the current draft, attachments/reviews and active observers first; refresh profiles if changed.".into();
            cx.notify();
            return;
        }
        let Ok(pin) = conclave::active_route::WorkerRoutePin::capture(
            &self.data,
            &self.credentials,
            id,
            conclave::active_route::RouteUse::Direct,
        ) else {
            return;
        };
        let Ok(Some(secret)) = pin.credential(&self.data, &self.credentials) else {
            return;
        };
        let cancel = pin.cancellation();
        self.busy.insert(id, cancel.clone());
        self.status =
            "Verifying candidate Dot profile and exact DM membership before switching…".into();
        cx.notify();
        let plan = expected.plan.clone();
        let expected = expected.clone();
        #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
        let (fixture_no_transport, fixture_response) = {
            self.profile_switch_fixture_attempts += 1;
            (
                self.profile_switch_fixture_no_transport,
                self.profile_switch_fixture_response.take(),
            )
        };
        let task =
            cx.background_executor().spawn(async move {
                #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
                if fixture_no_transport {
                    let result = match fixture_response {
                    Some((profile,room)) if !cancel.load(Ordering::Acquire) => {
                        conclave::dot_profile_switch::verified_profile_switch_for_desktop_fixture(
                            plan, secret.as_str(), &profile, &room,
                        )
                    }
                    _ => Err(Error::Cancelled),
                };
                    return (pin, result);
                }
                let result = pin.adapter().and_then(|adapter| {
                    adapter.dot_verify_profile_switch(plan, Some(secret.as_str()), &cancel)
                });
                (pin, result)
            });
        cx.spawn_in(w,async move|weak,cx|{
            let (pin,result)=task.await;
            let _=weak.update_in(cx,|this,w,cx|{
                let Some(current)=pin.retire_callback(&this.data,&this.credentials,&mut this.busy) else{return;};
                let applied=(||->conclave::Result<String>{
                    current?;
                    if w.has_active_dialog(cx)||w.has_active_sheet(cx)
                        || this.profile_switch_ui_pin(id,&expected.target,cx).as_ref()!=Some(&expected)
                    {return Err(Error::Conflict);}
                    let verified=result?;
                    let secret=this.credentials.get(id).ok_or(Error::MissingCredential)?;
                    let blocked=this.profile_switch_blocked_ids();
                    let p=this.store.save_verified_dot_profile_switch(&mut this.data,verified,secret.as_str(),&blocked)?;
                    this.roomless_dots.remove(&id);
                    if this.last_dot_history_read.as_ref().is_some_and(|(a,_)| a.id==id) {
                        this.last_dot_history_read=None;
                    }
                    this.invalidate_profile_switch_route();
                    if this.data.account(id).is_ok_and(|current|
                        current.remote_profile != expected.plan.account().remote_profile
                            || current.remote_room != expected.plan.account().remote_room)
                        && this.direct_search.is_none()
                        && this.search_direct_reveal.is_none()
                        && this.virtual_direct_request.is_none()
                        && this.direct_settings_scroll.is_none()
                    {
                        this.reset_direct_scroll();
                        this.virtual_direct=None;
                        this.begin_fresh_direct_tail();
                    }
                    this.reconcile_local_drafts();
                    this.native.invalidate_accounts(&BTreeSet::from([id]));
                    this.dot_image=None;
                    this.invalidate_picker_grant(Some(id));
                    this.dot_files=None;
                    this.dot_saved_preview=None;
                    this.stop_dot_watch();
                    this.search_open=None;
                    this.search_results=Default::default();
                    Ok(p.name)
                })();
                this.status=match applied{
                    Ok(name)=>format!("Selected verified Dot: {name}"),
                    Err(e)=>format!("Profile not changed: {e}. Rediscover profiles if the room changed; current drafts preserved."),
                };
                cx.notify();
            });
        }).detach();
    }
    fn dot_memory_edit_route(&self, id: Id) -> bool {
        self.selection == Selection::Account(id)
            && self.dot_pane == DotPane::Goals
            && self.details_visible()
            && !self.group_management
            && !self.app_settings_open
            && !self.adding
            && self.data.require_direct_owner(id).is_ok()
            && self
                .data
                .account(id)
                .is_ok_and(|a| a.provider == Provider::Dot)
    }
    fn dot_memory_edit_allowed(&self, id: Id) -> bool {
        self.dot_memory_edit_route(id) && !self.proxy_locked(id) && !self.vault_busy
    }
    fn clear_dot_memory_edit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.retire_local_memory_action(cx);
        self.close_memory_migration(w, cx);
        self.clear_sealed_memory_scope(w, cx);
        self.dot_memory_source_review = None;
        self.dot_memory_draft_origin = None;
        self.dot_memory_save_review = None;
        self.dot_memory_edit_feedback = None;
        self.dot_memory_source_path
            .update(cx, |i, cx| i.set_value("", w, cx));
        self.dot_memory_edit_text
            .update(cx, |i, cx| i.set_value("", w, cx));
        self.dot_memory_draft_path
            .update(cx, |i, cx| i.set_value("", w, cx));
        cx.notify();
    }
    fn dot_memory_save_review_current(&self, cx: &Context<Self>) -> bool {
        self.dot_memory_save_review.as_ref().is_some_and(|r| {
            let summary = r.summary();
            let edited = self.dot_memory_edit_text.read(cx).value();
            let path = self.dot_memory_draft_path.read(cx).value();
            edited.len() == summary.edited_bytes
                && summary.destination.to_str() == Some(path.as_ref())
                && ring::digest::digest(&ring::digest::SHA256, edited.as_bytes())
                    .as_ref()
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>()
                    == summary.edited_sha256
        })
    }
    fn invalidate_dot_memory_save_review(&mut self, cx: &Context<Self>) {
        if self.dot_memory_save_review.is_some() && !self.dot_memory_save_review_current(cx) {
            self.dot_memory_save_review = None;
            self.dot_memory_edit_feedback = Some((
                "Draft text or destination changed. Review again.".into(),
                true,
            ));
        }
    }
    fn prepare_dot_memory_source(
        &mut self,
        pin: &memory_local_chooser::ActionPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.local_memory_action_current(pin, w, cx)
            || self.local_memory_editor.pending()
            || self.dot_memory_draft_origin.is_some()
        {
            return;
        }
        let id = pin.account_id();
        self.retire_local_memory_action(cx);
        self.dot_memory_source_review = None;
        let path =
            std::path::PathBuf::from(self.dot_memory_source_path.read(cx).value().to_string());
        self.dot_memory_edit_feedback = Some(
            match conclave::dot_memory_snapshot::LocalMemorySourceReview::prepare(
                &self.data, id, &path,
            ) {
                Ok(review) => {
                    self.dot_memory_source_review = Some(review);
                    (
                        "Source reviewed locally. Open only if this is the intended private file."
                            .into(),
                        false,
                    )
                }
                Err(e) => (format!("Source not reviewed: {e}"), true),
            },
        );
        cx.notify();
    }
    fn open_dot_memory_draft(
        &mut self,
        pin: &memory_local_chooser::ActionPin,
        approval: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = pin.account_id();
        if !self.local_memory_action_current(pin, w, cx)
            || self.local_memory_editor.pending()
            || self.dot_memory_draft_origin.is_some()
            || !self.dot_memory_source_review.as_ref().is_some_and(|r| {
                r.matches(&self.data, id)
                    && r.summary().approval_sha256 == approval
                    && r.summary().source.to_str()
                        == Some(self.dot_memory_source_path.read(cx).value().as_ref())
            })
        {
            return;
        }
        self.retire_local_memory_action(cx);
        let review = self.dot_memory_source_review.take().unwrap();
        let path =
            std::path::PathBuf::from(self.dot_memory_source_path.read(cx).value().to_string());
        self.dot_memory_edit_feedback = Some(match review.open(&self.data, id, &path, approval) {
            Ok((origin, text)) => {
                self.dot_memory_edit_text
                    .update(cx, |i, cx| i.set_value(text.as_str(), w, cx));
                self.dot_memory_draft_origin = Some(origin);
                self.dot_memory_edit_text.update(cx, |i, cx| i.focus(w, cx));
                (
                    "Local draft opened. No provider read, goal change or migration.".into(),
                    false,
                )
            }
            Err(e) => (format!("Draft not opened: {e}. Review source again."), true),
        });
        cx.notify();
    }
    fn prepare_dot_memory_draft_save(
        &mut self,
        pin: &memory_local_chooser::ActionPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.local_memory_action_current(pin, w, cx) || self.local_memory_editor.pending() {
            return;
        }
        let id = pin.account_id();
        self.retire_local_memory_action(cx);
        self.dot_memory_save_review = None;
        let Some(origin) = self.dot_memory_draft_origin.as_ref() else {
            return;
        };
        let edited = self.dot_memory_edit_text.read(cx).value();
        let path =
            std::path::PathBuf::from(self.dot_memory_draft_path.read(cx).value().to_string());
        self.dot_memory_edit_feedback =
            Some(match origin.prepare_save(&self.data, id, &edited, &path) {
                Ok(review) => {
                    self.dot_memory_save_review = Some(review);
                    (
                        "Exact local draft output reviewed. Nothing saved yet.".into(),
                        false,
                    )
                }
                Err(e) => (format!("Draft output not reviewed: {e}"), true),
            });
        cx.notify();
    }
    fn confirm_dot_memory_draft_save(
        &mut self,
        pin: &memory_local_chooser::ActionPin,
        approval: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.local_memory_action_current(pin, w, cx)
            || self.local_memory_editor.pending()
            || !self.dot_memory_save_review_current(cx)
            || !self
                .dot_memory_save_review
                .as_ref()
                .is_some_and(|r| r.summary().approval_sha256 == approval)
        {
            return;
        }
        let id = pin.account_id();
        self.retire_local_memory_action(cx);
        let review = self.dot_memory_save_review.take().unwrap();
        let Some(origin) = self.dot_memory_draft_origin.as_ref() else {
            return;
        };
        let edited = self.dot_memory_edit_text.read(cx).value();
        let path =
            std::path::PathBuf::from(self.dot_memory_draft_path.read(cx).value().to_string());
        self.dot_memory_edit_feedback = Some(
            match review.confirm(origin, &self.data, id, &edited, &path, approval) {
                Ok(()) => (
                    "New private Markdown draft saved locally. Nothing uploaded or migrated."
                        .into(),
                    false,
                ),
                Err(e) => (format!("Draft not saved: {e}. Review again."), true),
            },
        );
        cx.notify();
    }
    fn local_dot_memory_draft_panel(&self, id: Id, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::component::{
            form::{Field, Form},
            group_box::{GroupBox, GroupBoxVariants},
        };
        use memory_local_chooser::Choice;
        let pin = self.local_memory_action_pin(id, cx);
        let allowed = pin.is_some() && !self.local_memory_editor.pending();
        let muted = cx.theme().muted_foreground;
        let mut body=v_flex().gap_2().min_w_0()
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Edit saved memory snapshot locally"))
            .child(div().text_xs().text_color(muted).child(format!("Existing fast .md snapshot only, up to {} KiB. Matching local account/profile/room labels are not server authentication. No credentials, context or remote migration. Leaving this pane discards the in-memory draft.",conclave::dot_memory_snapshot::MAX_LOCAL_DRAFT_BYTES/1024)));
        if let Some(origin) = self
            .dot_memory_draft_origin
            .as_ref()
            .filter(|o| o.matches(&self.data, id))
        {
            let s = origin.summary();
            let edited = self.dot_memory_edit_text.read(cx).value();
            body = body
                .child(
                    div()
                        .text_xs()
                        .child(format!("Source account: {}", s.account_id)),
                )
                .child(
                    div()
                        .text_xs()
                        .child(format!("Source SHA-256: {}", s.source_sha256)),
                )
                .child(
                    Form::new()
                        .child(
                            Field::new()
                                .label("Edited local memory text")
                                .description(format!(
                                    "{} bytes, plain text. No automatic expansion or sending.",
                                    edited.len()
                                ))
                                .child(
                                    div()
                                        .id("dot-memory-edit-text")
                                        .child(
                                            Textarea::new(&self.dot_memory_edit_text)
                                                .h(px(156.))
                                                .accessibility_id("conclave.dot.memory-draft.text")
                                                .aria_label("Edited local memory text"),
                                        )
                                        .test_support(),
                                ),
                        )
                        .child(
                            Field::new()
                                .label("New private Markdown path")
                                .required(true)
                                .child(
                                    v_flex()
                                        .gap_1()
                                        .child(
                                            Button::new("dot-memory-choose-destination")
                                                .small()
                                                .label("Choose destination…")
                                                .disabled(!pin.as_ref().is_some_and(|pin| {
                                                    self.local_memory_choice_allowed(
                                                        pin,
                                                        Choice::Destination,
                                                        cx,
                                                    )
                                                }))
                                                .on_click(cx.listener({
                                                    let pin = pin.clone();
                                                    move |this, _, w, cx| {
                                                        if let Some(pin) = pin.as_ref() {
                                                            this.choose_local_memory_path(
                                                                pin,
                                                                Choice::Destination,
                                                                w,
                                                                cx,
                                                            )
                                                        }
                                                    }
                                                })),
                                        )
                                        .child(
                                            Input::new(&self.dot_memory_draft_path)
                                                .id("dot-memory-draft-path")
                                                .accessibility_id(
                                                    "conclave.dot.memory-draft.destination",
                                                )
                                                .aria_label("New private Markdown path"),
                                        ),
                                ),
                        ),
                )
                .child(
                    Button::new("dot-memory-review-save")
                        .label("Review new local draft file")
                        .disabled(
                            !allowed
                                || edited.trim().is_empty()
                                || edited.len()
                                    > conclave::dot_memory_snapshot::MAX_LOCAL_DRAFT_BYTES,
                        )
                        .on_click(cx.listener({
                            let pin = pin.clone();
                            move |this, _, w, cx| {
                                if let Some(pin) = pin.as_ref() {
                                    this.prepare_dot_memory_draft_save(pin, w, cx)
                                }
                            }
                        })),
                );
            body = body.child(
                Button::new("dot-memory-plan-migration")
                    .label("Plan offline migration")
                    .disabled(
                        !allowed
                            || edited.trim().is_empty()
                            || edited.len() > conclave::dot_memory_snapshot::MAX_LOCAL_DRAFT_BYTES,
                    )
                    .on_click(
                        cx.listener(move |this, _, w, cx| this.open_memory_migration(id, w, cx)),
                    ),
            );
            if let Some(review) = self.dot_memory_save_review.as_ref() {
                let s = review.summary();
                body = body
                    .child(
                        v_flex()
                            .id("dot-memory-save-summary")
                            .gap_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_xs()
                                    .child(format!("Destination: {}", s.destination.display())),
                            )
                            .child(div().text_xs().child(format!(
                                "Edited bytes: {} · output bytes: {}",
                                s.edited_bytes, s.output_bytes
                            )))
                            .child(
                                div()
                                    .text_xs()
                                    .child(format!("Edited SHA-256: {}", s.edited_sha256)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .child(format!("Output SHA-256: {}", s.output_sha256)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .child(format!("Review SHA-256: {}", s.approval_sha256)),
                            )
                            .test_support(),
                    )
                    .child(
                        Button::new("dot-memory-confirm-save")
                            .primary()
                            .label("Save reviewed draft")
                            .disabled(!allowed || !self.dot_memory_save_review_current(cx))
                            .on_click(cx.listener({
                                let pin = pin.clone();
                                let approval = s.approval_sha256.clone();
                                move |this, _, w, cx| {
                                    if let Some(pin) = pin.as_ref() {
                                        this.confirm_dot_memory_draft_save(pin, &approval, w, cx)
                                    }
                                }
                            })),
                    );
            }
        } else {
            body = body
                .child(
                    Form::new().child(
                        Field::new()
                            .label("Existing fast memory snapshot path")
                            .required(true)
                            .child(
                                v_flex()
                                    .gap_1()
                                    .child(
                                        Button::new("dot-memory-choose-source")
                                            .small()
                                            .label("Choose file…")
                                            .disabled(!pin.as_ref().is_some_and(|pin| {
                                                self.local_memory_choice_allowed(
                                                    pin,
                                                    Choice::Source,
                                                    cx,
                                                )
                                            }))
                                            .on_click(cx.listener({
                                                let pin = pin.clone();
                                                move |this, _, w, cx| {
                                                    if let Some(pin) = pin.as_ref() {
                                                        this.choose_local_memory_path(
                                                            pin,
                                                            Choice::Source,
                                                            w,
                                                            cx,
                                                        )
                                                    }
                                                }
                                            })),
                                    )
                                    .child(
                                        Input::new(&self.dot_memory_source_path)
                                            .id("dot-memory-source-path")
                                            .accessibility_id("conclave.dot.memory-draft.source")
                                            .aria_label("Existing fast memory snapshot path"),
                                    ),
                            ),
                    ),
                )
                .child(
                    Button::new("dot-memory-review-source")
                        .label("Review saved snapshot source")
                        .disabled(!allowed)
                        .on_click(cx.listener({
                            let pin = pin.clone();
                            move |this, _, w, cx| {
                                if let Some(pin) = pin.as_ref() {
                                    this.prepare_dot_memory_source(pin, w, cx)
                                }
                            }
                        })),
                );
            if let Some(review) = self
                .dot_memory_source_review
                .as_ref()
                .filter(|r| r.matches(&self.data, id))
            {
                let s = review.summary();
                body = body
                    .child(
                        v_flex()
                            .id("dot-memory-source-summary")
                            .gap_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_xs()
                                    .child(format!("Source: {}", s.source.display())),
                            )
                            .child(div().text_xs().child(format!(
                                "Local account: {} · {} bytes",
                                s.account_id, s.bytes
                            )))
                            .child(
                                div()
                                    .text_xs()
                                    .child(format!("Source SHA-256: {}", s.source_sha256)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .child(format!("Review SHA-256: {}", s.approval_sha256)),
                            )
                            .test_support(),
                    )
                    .child(
                        Button::new("dot-memory-open-draft")
                            .label("Open reviewed local draft")
                            .disabled(
                                !allowed
                                    || s.source.to_str()
                                        != Some(
                                            self.dot_memory_source_path.read(cx).value().as_ref(),
                                        ),
                            )
                            .on_click(cx.listener({
                                let pin = pin.clone();
                                let approval = s.approval_sha256.clone();
                                move |this, _, w, cx| {
                                    if let Some(pin) = pin.as_ref() {
                                        this.open_dot_memory_draft(pin, &approval, w, cx)
                                    }
                                }
                            })),
                    );
            }
        }
        GroupBox::new().outline().child(
            body.child(self.sealed_memory_panel(id, cx))
                .when(
                    self.dot_memory_source_review.is_some()
                        || self.dot_memory_draft_origin.is_some(),
                    |p| {
                        p.child(
                            Button::new("dot-memory-discard-draft")
                                .small()
                                .label("Discard local draft")
                                .on_click(cx.listener({
                                    let pin = pin.clone();
                                    move |this, _, w, cx| {
                                        if let Some(pin) = pin.as_ref()
                                            && this.local_memory_action_current(pin, w, cx)
                                        {
                                            this.clear_dot_memory_edit(w, cx);
                                        }
                                    }
                                })),
                        )
                    },
                )
                .when_some(
                    self.dot_memory_edit_feedback.as_ref(),
                    |p, (message, error)| {
                        p.child(
                            div()
                                .id("dot-memory-edit-feedback")
                                .text_xs()
                                .text_color(if *error { cx.theme().danger } else { muted })
                                .child(message.clone())
                                .test_support(),
                        )
                    },
                ),
        )
    }
    fn read_dot_memory_count(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.selection != Selection::Account(id) || self.proxy_locked(id) || self.vault_busy {
            return;
        }
        let Ok(pin) = conclave::active_route::WorkerRoutePin::capture(
            &self.data,
            &self.credentials,
            id,
            conclave::active_route::RouteUse::Management,
        ) else {
            return;
        };
        let Ok(Some(secret)) = pin.credential(&self.data, &self.credentials) else {
            self.status = "Enter session credential first".into();
            cx.notify();
            return;
        };
        let challenge_view = dot_challenge_hold::ManagementReadViewPin::capture(self);
        self.busy.insert(id, pin.cancellation());
        self.status = "Counting account-wide ChatGPT global memories…".into();
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let result = pin.adapter().and_then(|adapter| {
                let observed = adapter.dot_account_memories(
                    pin.account(),
                    Some(secret.as_str()),
                    &pin.cancellation(),
                )?;
                // The UI intentionally keeps no private memory content.
                Ok(observed.contents().len())
            });
            (pin, result)
        });
        cx.spawn(async move |weak,cx| {
            let (pin,result)=task.await;
            let _=weak.update(cx, |this,cx| {
                if this.handle_management_read_challenge(&pin, &challenge_view, &result, cx) {
                    return;
                }
                let Some(current)=pin.retire_callback(&this.data,&this.credentials,&mut this.busy) else{return;};
                if current.is_ok() && this.selection==Selection::Account(id) {
                    this.status=match result {
                        Ok(count)=>format!("Observed {count} global memories (account/workspace, not profile; completeness unknown)"),
                        Err(e)=>e.to_string(),
                    };
                }
                cx.notify();
            });
        }).detach();
    }
    fn other_profile_runtime_route(&self, id: Id) -> bool {
        self.selection == Selection::Account(id)
            && self.dot_pane == DotPane::Profiles
            && self.details_visible()
            && !self.group_management
            && !self.app_settings_open
            && !self.adding
            && !self.room_creating
            && self.command_palette.is_none()
            && self.workbench_tool.is_none()
            && self.rename_dialog.is_none()
            && self.saved_document.is_none()
            && self.data.require_direct_owner(id).is_ok()
    }
    fn read_dot_library(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.library_url_review_dialog.is_some()
            || self.account_file_picker.is_some()
            || self.account_file_review.is_some()
            || self.remote_preview_review.is_some()
            || self.selection != Selection::Account(id)
            || self.proxy_locked(id)
            || self.vault_busy
        {
            return;
        }
        self.dot_delete_draft = None;
        let Ok(pin) = conclave::active_route::WorkerRoutePin::capture(
            &self.data,
            &self.credentials,
            id,
            conclave::active_route::RouteUse::Management,
        ) else {
            return;
        };
        let Ok(Some(secret)) = pin.credential(&self.data, &self.credentials) else {
            self.status = "Enter session credential first".into();
            cx.notify();
            return;
        };
        let challenge_view = dot_challenge_hold::ManagementReadViewPin::capture(self);
        self.busy.insert(id, pin.cancellation());
        self.dot_library_observed = None;
        self.status = "Reading account-wide pages and files…".into();
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let result = pin
                .adapter()
                .and_then(|adapter| adapter.dot_library(pin.account(), Some(secret.as_str()), 25));
            (pin, result)
        });
        cx.spawn(async move |weak, cx| {
            let (pin, result) = task.await;
            let _ = weak.update(cx, |this, cx| {
                if this.handle_management_read_challenge(&pin, &challenge_view, &result, cx) {
                    return;
                }
                let Some(current) =
                    pin.retire_callback(&this.data, &this.credentials, &mut this.busy)
                else {
                    return;
                };
                if current.is_err() || this.selection != Selection::Account(id) {
                    cx.notify();
                    return;
                }
                this.status = match result {
                    Ok(roster) => {
                        let n = roster.items.len();
                        this.dot_library_observed = Some(roster);
                        format!("{n} account library nodes observed")
                    }
                    Err(e) => e.to_string(),
                };
                cx.notify();
            });
        })
        .detach();
    }
    fn read_dot_threads(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.selection != Selection::Account(id) || self.proxy_locked(id) || self.vault_busy {
            return;
        }
        let Ok(pin) = conclave::active_route::WorkerRoutePin::capture(
            &self.data,
            &self.credentials,
            id,
            conclave::active_route::RouteUse::Management,
        ) else {
            return;
        };
        let Ok(Some(secret)) = pin.credential(&self.data, &self.credentials) else {
            self.status = "Enter session credential first".into();
            cx.notify();
            return;
        };
        let challenge_view = dot_challenge_hold::ManagementReadViewPin::capture(self);
        self.busy.insert(id, pin.cancellation());
        self.dot_threads_observed = None;
        self.status = "Reading exact Dot thread roster…".into();
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let result = pin
                .adapter()
                .and_then(|adapter| adapter.dot_threads(pin.account(), Some(secret.as_str())));
            (pin, result)
        });
        cx.spawn(async move |weak, cx| {
            let (pin, result) = task.await;
            let _ = weak.update(cx, |this, cx| {
                if this.handle_management_read_challenge(&pin, &challenge_view, &result, cx) {
                    return;
                }
                let Some(current) =
                    pin.retire_callback(&this.data, &this.credentials, &mut this.busy)
                else {
                    return;
                };
                if current.is_err() || this.selection != Selection::Account(id) {
                    cx.notify();
                    return;
                }
                this.status = match result {
                    Ok(roster) => {
                        let n = roster.items.len();
                        this.dot_threads_observed = Some((pin.account().clone(), roster));
                        format!("{n} observed Dot threads")
                    }
                    Err(e) => e.to_string(),
                };
                cx.notify();
            });
        })
        .detach();
    }
    fn read_dot_usage(&mut self, id: Id, kind: DotUsageRead, cx: &mut Context<Self>) {
        if self.selection != Selection::Account(id)
            || self.dot_pane != DotPane::Usage
            || self.proxy_locked(id)
            || self.vault_busy
        {
            return;
        }
        let Ok(pin) = conclave::active_route::WorkerRoutePin::capture(
            &self.data,
            &self.credentials,
            id,
            conclave::active_route::RouteUse::Management,
        ) else {
            return;
        };
        let a = pin.account();
        if a.provider != Provider::Dot || a.proxy.is_some() || a.dot_account_id.is_some() {
            self.status =
                "Usage app-server route does not support explicit proxy/workspace; no fallback."
                    .into();
            cx.notify();
            return;
        }
        let Ok(Some(secret)) = pin.credential(&self.data, &self.credentials) else {
            self.status = "Enter session credential first".into();
            cx.notify();
            return;
        };
        let Some(credential_generation) = self.credentials.generation(id) else {
            return;
        };
        let route_generation = self.profile_switch_route_generation;
        let challenge_view = dot_challenge_hold::ManagementReadViewPin::capture(self);
        self.busy.insert(id, pin.cancellation());
        let quota_pin =
            workspace_quota::QuotaAccountPin::capture(&self.data, &self.credentials, id);
        self.status = match kind {
            DotUsageRead::Limits => {
                self.workspace_quota.forget(id);
                self.dot_usage_limits = None;
                "Reading account rate limits…".into()
            }
            DotUsageRead::Models => {
                self.dot_usage_models = None;
                self.native.clear_model_roster_observation();
                "Reading the first model roster page…".into()
            }
        };
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let result = pin.adapter().and_then(|adapter| match kind {
                DotUsageRead::Limits => adapter
                    .dot_rate_limits(pin.account(), Some(secret.as_str()), &pin.cancellation())
                    .map(DotUsageResult::Limits),
                DotUsageRead::Models => adapter
                    .dot_model_roster(pin.account(), Some(secret.as_str()), &pin.cancellation())
                    .map(DotUsageResult::Models),
            });
            (pin, result)
        });
        cx.spawn(async move |weak, cx| {
            let (pin, result) = task.await;
            let _ = weak.update(cx, |this, cx| {
                if this.handle_management_read_challenge(&pin, &challenge_view, &result, cx) {
                    return;
                }
                let Some(current) =
                    pin.retire_callback(&this.data, &this.credentials, &mut this.busy)
                else {
                    return;
                };
                if current.is_err()
                    || this.credentials.generation(id) != Some(credential_generation)
                    || this.profile_switch_route_generation != route_generation
                    || this.selection != Selection::Account(id)
                    || this.dot_pane != DotPane::Usage
                {
                    cx.notify();
                    return;
                }
                let expected = pin.account().clone();
                this.status = match result {
                    Ok(DotUsageResult::Limits(limits)) => {
                        if let Some(pin) = quota_pin {
                            this.workspace_quota.record(
                                &this.data,
                                &this.credentials,
                                pin,
                                limits.clone(),
                                conclave::now_ms(),
                            );
                        }
                        this.dot_usage_limits = Some((expected, limits));
                        "Account rate limits observed; values may change.".into()
                    }
                    Ok(DotUsageResult::Models(roster)) => {
                        this.native.record_model_roster_observation(
                            expected.clone(),
                            credential_generation,
                        );
                        this.dot_usage_models = Some((expected, roster));
                        "First model roster page observed; entitlement not confirmed.".into()
                    }
                    Err(e) => format!("Usage read failed: {e}"),
                };
                cx.notify();
            });
        })
        .detach();
    }
    fn toggle_dot_live(&mut self, id: Id, mode: DotLiveMode, cx: &mut Context<Self>) {
        if self.data.require_direct_owner(id).is_err() {
            self.status = "This bot has no direct chat route while it belongs to a group.".into();
            cx.notify();
            return;
        }
        if let Some((target, flag)) = &self.dot_live {
            if target.id == id && self.dot_live_mode == mode {
                flag.store(true, Ordering::Release);
                self.live_activity = None;
                self.clear_live_bell();
                self.status = format!("Stopping {} subscription (bounded timeout)", mode.label());
                cx.notify();
            }
            return;
        }
        if self.dot_challenge_holds.blocks_automatic(id) {
            self.status = "Automatic observation paused for this Dot. Complete any manual verification, then allow observation.".into();
            cx.notify();
            return;
        }
        if self.selection != Selection::Account(id)
            || self.dot_pane != DotPane::Chat
            || self.proxy_locked(id)
            || self.vault_busy
        {
            return;
        }
        let Ok(pin) = conclave::active_route::WorkerRoutePin::capture(
            &self.data,
            &self.credentials,
            id,
            conclave::active_route::RouteUse::Direct,
        ) else {
            return;
        };
        let a = pin.account().clone();
        if a.provider != Provider::Dot || a.remote_profile.is_none() || a.remote_room.is_none() {
            self.status = "Select exact Dot profile first".into();
            cx.notify();
            return;
        }
        if mode == DotLiveMode::Celsius && (a.proxy.is_some() || a.dot_account_id.is_some()) {
            self.status =
                "Celsius workspace/proxy routing is unsupported; no direct fallback.".into();
            cx.notify();
            return;
        }
        let Ok(Some(secret)) = pin.credential(&self.data, &self.credentials) else {
            self.status = "Enter session credential first".into();
            cx.notify();
            return;
        };
        let Some(generation) = self.credentials.generation(id) else {
            return;
        };
        // One observer at a time; all paths merge through the same scoped
        // history model. The manual history read remains available.
        self.stop_dot_watch();
        let flag = pin.cancellation();
        let pin = Arc::new(pin);
        self.clear_live_bell();
        self.live_activity = None;
        self.dot_live = Some((a.clone(), flag.clone()));
        self.dot_live_mode = mode;
        let activity_pin = self.live_bell_pin(id);
        let challenge_view =
            dot_challenge_hold::ObservationChallengeViewPin::capture_live(self, id);
        let live_started_ms = conclave::now_ms();
        self.status = format!(
            "Verifying selected Dot room and opening one bounded {} subscription…",
            mode.label()
        );
        cx.notify();
        let (tx, rx) = async_channel::bounded(32);
        let expected = a.clone();
        let worker_flag = flag.clone();
        let worker = pin.clone();
        let job = cx.background_executor().spawn(async move {
            let adapter = worker.adapter()?;
            let send = |event| {
                if worker_flag.load(Ordering::Acquire) {
                    return Err(Error::Cancelled);
                }
                tx.send_blocking(event).map_err(|_| Error::Cancelled)
            };
            match mode {
                DotLiveMode::Sse => adapter.dot_live(
                    worker.account(),
                    Some(secret.as_str()),
                    &worker_flag,
                    |event| send(DotLiveEvent::Sse(event)),
                ),
                DotLiveMode::Celsius => adapter.dot_celsius(
                    worker.account(),
                    Some(secret.as_str()),
                    &worker_flag,
                    |event| send(DotLiveEvent::Celsius(event)),
                ),
            }
        });
        cx.spawn(async move |weak, cx| {
            let mut merge_error = None;
            while let Ok(event) = rx.recv().await {
                let applied = weak.update(cx, |this, cx| -> conclave::Result<()> {
                    if this.selection != Selection::Account(id)
                        || this.dot_pane != DotPane::Chat
                        || pin.require_current_callback(&this.data, &this.credentials,
                            this.dot_live.as_ref().map(|(_, current)| current)).is_err()
                        || this.credentials.generation(id) != Some(generation)
                        || !this.dot_live.as_ref().is_some_and(|(target, _)| target == &expected)
                    {
                        return Err(Error::Cancelled);
                    }
                    let mut next = this.data.clone();
                    let (merged, activity, refresh_hint) = match event {
                        DotLiveEvent::Sse(conclave::dot::LiveObservation::Message(page)) => {
                            (next.merge_dot_page(id, *page)?, None,false)
                        }
                        DotLiveEvent::Sse(conclave::dot::LiveObservation::RefreshHint)=>{
                            (conclave::dot::Merge::default(),None,true)
                        }
                        DotLiveEvent::Sse(conclave::dot::LiveObservation::Activity {
                            busy,
                            label,
                        }) => (conclave::dot::Merge::default(), Some((busy, label)),false),
                        DotLiveEvent::Celsius(observation) => {
                            let activity = match &observation.event {
                                conclave::dot_celsius::CelsiusEvent::Activity { busy, label } => {
                                    Some((*busy, label.clone()))
                                }
                                _ => None,
                            };
                            let hint=matches!(&observation.event,conclave::dot_celsius::CelsiusEvent::RefreshHint);
                            (next.merge_celsius_observation(id, observation)?, activity,hint)
                        }
                    };
                    if merged.added > 0 || merged.updated > 0 {
                        // This callback already proved the exact current
                        // authenticated account, credential and live lease.
                        this.commit_live_observation(
                            next, merged.added > 0,
                            conclave::observed_unread::Observation {
                                account: &expected, generation,
                                started_ms: live_started_ms,
                                now_ms: conclave::now_ms(),
                                window_inactive: cx.active_window().is_none(),
                            },
                            cx,
                        )?;
                    }
                    if refresh_hint {
                        this.status=format!("{}: remote message change signal observed. Stop live, then explicitly refresh history; nothing fetched.",mode.label());
                    }
                    if let Some((busy, label)) = activity {
                        if let Some(activity_pin) = &activity_pin {
                            this.record_live_activity(activity_pin, busy, label.as_deref());
                        }
                        this.status = if busy {
                            format!(
                                "{}: {}",
                                mode.label(),
                                label.unwrap_or("Dot is responding…".into())
                            )
                        } else {
                            format!(
                                "{}: Dot reports idle (not a delivery guarantee)",
                                mode.label()
                            )
                        };
                    }
                    cx.notify();
                    Ok(())
                });
                match applied {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) => {
                        if !matches!(e, Error::Cancelled) {
                            merge_error = Some(e);
                        }
                        flag.store(true, Ordering::Release);
                        break;
                    }
                    Err(_) => {
                        flag.store(true, Ordering::Release);
                        break;
                    }
                }
            }
            drop(rx);
            let result = job.await;
            let _ = weak.update(cx, |this, cx| {
                if this
                    .dot_live
                    .as_ref()
                    .is_some_and(|(_, current)| Arc::ptr_eq(current, &flag))
                {
                    let marker = matches!(&result, Err(Error::DotChallenge));
                    if marker {
                        this.record_observation_challenge(&pin, &flag, &Error::DotChallenge, &challenge_view);
                    }
                    this.dot_live = None;
                    this.live_activity = None;
                    this.clear_live_bell();
                    if !marker && this.selection == Selection::Account(id)
                        && this.data.active_account_for(&expected, conclave::active_route::RouteUse::Direct).is_ok()
                        && !this.busy.contains_key(&id)
                        && this.dot_pane == DotPane::Chat
                        && this.credentials.generation(id) == Some(generation)
                    {
                        this.status = if let Some(e) = merge_error {
                            format!(
                                "{} merge stopped: {e}. Refresh history to reconcile.",
                                mode.label()
                            )
                        } else if flag.load(Ordering::Acquire) {
                            format!("{} stopped; refresh history to reconcile", mode.label())
                        } else {
                            match result {
                                Ok(n) => format!(
                                    "{} closed, {n} observations; refresh history to reconcile",
                                    mode.label()
                                ),
                                Err(e) => {
                                    format!("{} ended: {e}. No automatic reconnect.", mode.label())
                                }
                            }
                        };
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn stop_dot_watch(&mut self) {
        self.dot_watch = None;
        cancel_direct_watch_leases(&self.dot_watch_leases);
    }
    fn toggle_dot_watch(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.dot_live.is_some() {
            return;
        }
        if self.dot_watch.as_ref().is_some_and(|w| w.account() == id) {
            self.stop_dot_watch();
            self.status = if self.dot_watch_leases.contains_key(&id) {
                "Dot auto-refresh stopped; waiting for the cancelled read to finish"
            } else {
                "Dot auto-refresh stopped"
            }
            .into();
            cx.notify();
            return;
        }
        if self.dot_challenge_holds.blocks_automatic(id) {
            self.status = "Automatic observation paused for this Dot. Complete any manual verification, then allow observation.".into();
            cx.notify();
            return;
        }
        let Ok(active) = self
            .data
            .active_account(id, conclave::active_route::RouteUse::Direct)
        else {
            self.status = "This bot has no active direct route.".into();
            cx.notify();
            return;
        };
        if self.selection != Selection::Account(id)
            || self.dot_pane != DotPane::Chat
            || self.app_settings_open
            || self.group_management
            || self.adding
            || self.room_creating
            || self.proxy_locked(id)
            || self.vault_busy
            || !self.credentials.contains(id)
        {
            self.status = "Select a Dot and enter session credential first".into();
            cx.notify();
            return;
        }
        let a = active.account();
        let Some(credential_generation) = self.credentials.generation(id) else {
            return;
        };
        match conclave::dot::Watch::new(a, conclave::now_ms()) {
            Ok(watch) => {
                self.dot_watch = Some(DirectWatch {
                    watch,
                    credential_generation,
                });
                self.status = "Auto-refresh selected Dot every 10 seconds, read only".into();
            }
            Err(e) => self.status = e.to_string(),
        }
        cx.notify();
    }
    fn dot_watch_tick(&mut self, cx: &mut Context<Self>) {
        if let Some((target, flag)) = &self.dot_live {
            if self.selection != Selection::Account(target.id)
                || self.dot_pane != DotPane::Chat
                || self
                    .data
                    .active_account_for(target, conclave::active_route::RouteUse::Direct)
                    .is_err()
            {
                flag.store(true, Ordering::Release);
            }
            return;
        }
        let Some(watch) = self.dot_watch.as_ref() else {
            return;
        };
        let id = watch.account();
        if self.dot_challenge_holds.blocks_automatic(id) {
            self.stop_challenged_observations(id, None);
            cx.notify();
            return;
        }
        if self.selection != Selection::Account(id)
            || self.dot_pane != DotPane::Chat
            || self.group_management
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || !self
                .data
                .active_account(id, conclave::active_route::RouteUse::Direct)
                .is_ok_and(|active| watch.matches(active.account()))
            || self.credentials.generation(id) != Some(watch.credential_generation)
        {
            self.stop_dot_watch();
            cx.notify();
            return;
        }
        if self.proxy_locked(id) || self.vault_busy {
            return;
        }
        if self
            .dot_watch
            .as_mut()
            .is_some_and(|w| w.claim(conclave::now_ms()))
        {
            self.refresh_dot_page(id, None, true, cx);
        }
    }
    fn record_verified_history_read(&mut self, account: &Account) {
        // Only called after an exact credential/route-verified merge.
        if self
            .data
            .account(account.id)
            .is_ok_and(|current| current == account)
            && let Some(generation) = self.credentials.generation(account.id)
        {
            self.last_dot_history_read = Some((account.clone(), generation));
        }
    }
    fn dot_empty_history_label(&self, account: &Account) -> &'static str {
        if self
            .last_dot_history_read
            .as_ref()
            .is_some_and(|(observed, generation)| {
                observed == account && self.credentials.generation(account.id) == Some(*generation)
            })
        {
            "Profile active; recent history read. No local messages retained."
        } else if self.data.conversations.contains_key(&account.id) {
            "Profile active; local history empty. History not loaded for this selection."
        } else {
            "Profile active; history not loaded."
        }
    }
    fn verified_dot_read_allowed(&self, id: Id) -> bool {
        self.selection == Selection::Account(id)
            && self.dot_pane == DotPane::Chat
            && self.details_visible()
            && !self.group_management
            && !self.app_settings_open
            && !self.adding
            && !self.room_creating
            && self.dot_live.is_none()
            && !self.proxy_locked(id)
            && self.data.require_direct_owner(id).is_ok()
            && self.credentials.contains(id)
            && self.data.account(id).is_ok_and(|a| {
                a.provider == Provider::Dot && a.remote_profile.is_some() && a.remote_room.is_some()
            })
    }
    fn read_verified_dot_history(&mut self, id: Id, cx: &mut Context<Self>) {
        if !self.verified_dot_read_allowed(id) {
            return;
        }
        let Ok(pin) = conclave::active_route::WorkerRoutePin::capture(
            &self.data,
            &self.credentials,
            id,
            conclave::active_route::RouteUse::Direct,
        ) else {
            return;
        };
        let Ok(Some(secret)) = pin.credential(&self.data, &self.credentials) else {
            return;
        };
        // An explicit fresh history read ends the older cursor session.
        self.reset_older_history();
        let challenge_scope = manual_history::HistoryChallengePin::capture(self);
        // Explicit verified mode is independent of the legacy watcher. Do
        // not run a heuristic read alongside this exact participant read.
        self.stop_dot_watch();
        self.busy.insert(id, pin.cancellation());
        self.status = "Verifying selected Dot profile, DM room and its two members…".into();
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let result = pin.adapter().and_then(|adapter| {
                adapter.dot_verified_history_page(
                    pin.account(),
                    Some(secret.as_str()),
                    None,
                    32,
                    &pin.cancellation(),
                )
            });
            (pin, result)
        });
        cx.spawn(async move|weak,cx|{
            let (pin,result)=task.await;
            let _=weak.update(cx,|this,cx|{
                if this.finish_explicit_history_challenge(&pin,&challenge_scope,None,&result,cx){return;}
                if !pin.owns_lease(this.busy.get(&id)){return;}
                let current=pin.require_current_callback(&this.data,&this.credentials,this.busy.get(&id));
                this.busy.remove(&id);
                let merged=(||->conclave::Result<_>{
                    current?;
                    let verified=result?;
                    if this.selection!=Selection::Account(id)||this.dot_pane!=DotPane::Chat||this.app_settings_open
                        ||this.group_management||this.adding||this.room_creating{
                        return Err(Error::Conflict);
                    }
                    let secret=pin.credential(&this.data,&this.credentials)?.ok_or(Error::MissingCredential)?;
                    if !verified.proof().matches(pin.account(),secret.as_str()){return Err(Error::Conflict);}
                    let subject=verified.proof().subject_hint();
                    let more=verified.page().has_more();let skipped=verified.page().skipped();
                    let mut next=this.data.clone();
                    let count=verified.merge_direct(&mut next,&this.credentials)?;
                    if count.added>0||count.updated>0{this.store.save(&next)?;this.data=next;#[cfg(all(target_os="linux",feature="portal-open"))] {this.cancel_reader_link_if_source_changed();this.cancel_group_link_if_source_changed();}}
                    this.record_verified_history_read(pin.account());
                    Ok((count,more,skipped,subject))
                })();
                this.status=match merged{
                    Ok((count,more,skipped,subject))=>format!("Verified Dot DM participants: {} new, {} updated, {} skipped; more: {}. Local subject hint: {} (not an auth proof).",
                        count.added,count.updated,skipped,more,if subject==conclave::dot_room_proof::SubjectHint::Consistent{"consistent"}else{"unavailable"}),
                    Err(error)=>format!("Verified Dot history unchanged: {error}. No legacy fallback."),
                };
                cx.notify();
            });
        }).detach();
    }
    fn refresh_dot_page(
        &mut self,
        id: Id,
        after: Option<String>,
        auto: bool,
        cx: &mut Context<Self>,
    ) {
        if (auto && self.dot_challenge_holds.blocks_automatic(id))
            || self.data.require_direct_owner(id).is_err()
            || self.proxy_locked(id)
        {
            return;
        }
        let Ok(a) = self
            .data
            .active_account(id, conclave::active_route::RouteUse::Direct)
            .map(|a| a.account().clone())
        else {
            return;
        };
        if let Some(cursor) = &after
            && conclave::dot_history_cursor::check_direct_after_anchor(&self.data, id, cursor)
                .is_err()
        {
            self.status =
                "History cursor must be a unique live accepted message in this room".into();
            cx.notify();
            return;
        }
        let credential = match conclave::dot_history_cursor::HistoryCredential::capture(
            &self.data,
            &self.credentials,
            id,
            conclave::active_route::RouteUse::Direct,
        ) {
            Ok(credential) => credential,
            Err(e) => {
                self.status = format!("Dot history not read: {e}");
                self.stop_dot_watch();
                cx.notify();
                return;
            }
        };
        if auto
            && !self.dot_watch.as_ref().is_some_and(|w| {
                w.matches(&a) && self.credentials.generation(id) == Some(w.credential_generation)
            })
        {
            self.stop_dot_watch();
            return;
        }
        let Ok(challenge_pin) = conclave::active_route::WorkerRoutePin::capture(
            &self.data,
            &self.credentials,
            id,
            conclave::active_route::RouteUse::Direct,
        ) else {
            return;
        };
        let flag = challenge_pin.cancellation();
        self.busy.insert(id, flag.clone());
        if auto {
            self.dot_watch_leases.insert(id, flag.clone());
        }
        if !auto {
            self.reset_older_history();
            self.status =
                "Reading selected Dot room (verified participants, bounded catch-up)…".into();
        }
        cx.notify();
        let challenge_view =
            dot_challenge_hold::ObservationChallengeViewPin::capture(self, Selection::Account(id));
        let expected = a.clone();
        let worker_flag = flag.clone();
        let task = cx.background_executor().spawn(async move {
            Adapter::for_account(&a)?.dot_history_catch_up(
                &a,
                &credential,
                after.as_deref(),
                &worker_flag,
            )
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                if !this
                    .busy
                    .get(&id)
                    .is_some_and(|current| Arc::ptr_eq(current, &flag))
                {
                    return;
                }
                let auto_lease_current = !auto || this.dot_watch_leases.get(&id)
                    .is_some_and(|lease| Arc::ptr_eq(lease, &flag));
                let callback_current = auto_lease_current && !flag.load(Ordering::Acquire)
                    && (!auto || (this.selection == Selection::Account(id)
                        && this.dot_pane == DotPane::Chat
                        && !this.app_settings_open && !this.group_management && !this.adding && !this.room_creating
                        && this.dot_watch.as_ref().is_some_and(|w| w.matches(&expected)
                            && this.credentials.generation(id) == Some(w.credential_generation))));
                let marker = matches!(&result, Err(Error::DotChallenge));
                if callback_current && marker {
                    this.record_observation_challenge(&challenge_pin, &flag, &Error::DotChallenge, &challenge_view);
                }
                this.busy.remove(&id);
                if auto && auto_lease_current { this.dot_watch_leases.remove(&id); }
                if !callback_current || marker {
                    cx.notify();
                    return;
                }
                let merged = (|| -> conclave::Result<_> {
                    let scan = result?;
                    let report = scan.report().clone();
                    let mut next = this.data.clone();
                    let count = scan.merge_direct(&mut next, &this.credentials)?;
                    if count.added > 0 || count.updated > 0 {
                        this.store.save(&next)?;
                        this.data = next;
                        #[cfg(all(target_os="linux",feature="portal-open"))]
                        {this.cancel_reader_link_if_source_changed();this.cancel_group_link_if_source_changed();}
                    }
                    this.record_verified_history_read(&expected);
                    Ok((count, report))
                })();
                this.status = match merged {
                    Ok((count, report)) => format!(
                        "Verified Dot history: {} pages, {} new, {} updated, {} skipped, {} repeated; {}",
                        report.pages,
                        count.added,
                        count.updated,
                        report.skipped,
                        report.duplicate_ids,
                        if report.gaps.is_empty() {
                            "bounded window complete (not full server history)".into()
                        } else {
                            format!("incomplete: {:?}", report.gaps)
                        }
                    ),
                    Err(e) => {
                        this.stop_dot_watch();
                        format!("Dot history unchanged; auto-refresh stopped: {e}")
                    }
                };
                cx.notify();
            });
        })
        .detach();
    }
    fn refresh_history(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.data.require_direct_owner(id).is_err() {
            self.status = "This bot has no direct chat route while it belongs to a group.".into();
            cx.notify();
            return;
        }
        if self
            .data
            .account(id)
            .is_ok_and(|a| a.provider == Provider::Dot)
        {
            self.refresh_dot_page(id, None, false, cx);
            return;
        }
        if self.busy.contains_key(&id) {
            return;
        }
        let Ok(a) = self.data.account(id).cloned() else {
            return;
        };
        let secret = self.credentials.get(id);
        let flag = Arc::new(AtomicBool::new(false));
        self.busy.insert(id, flag.clone());
        self.status = "Refreshing remote room history…".into();
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            Adapter::for_account(&a).and_then(|c| {
                if a.provider == Provider::Hermes {
                    c.hermes_history(&a, secret.as_ref().map(|s| s.as_str()))
                } else if a.provider == Provider::Hark {
                    c.hark_history(&a, secret.as_ref().map(|s| s.as_str()))
                } else if a.provider == Provider::GeminiWeb {
                    c.gemweb_history(&a, secret.as_ref().map(|s| s.as_str()))
                } else if a.provider == Provider::Antigravity {
                    c.agy_history(&a, secret.as_ref().map(|s| s.as_str()))
                } else if a.provider == Provider::Cue {
                    c.cue_history(&a, secret.as_ref().map(|s| s.as_str()))
                } else if a.provider == Provider::DsBot {
                    c.ds_history(&a, secret.as_ref().map(|s| s.as_str()))
                } else if a.provider == Provider::GrokBot {
                    c.grok_history(&a, secret.as_ref().map(|s| s.as_str()))
                } else {
                    c.dot_history(&a, secret.as_ref().map(|s| s.as_str()))
                }
            })
        });
        cx.spawn(async move |weak, cx| {
            let res = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.busy.remove(&id);
                if !flag.load(Ordering::Acquire) {
                    match res {
                        Ok(messages) => {
                            let mut known: BTreeSet<String> = this
                                .data
                                .messages(id)
                                .iter()
                                .filter_map(|m| m.remote_id.clone())
                                .collect();
                            let mut count = 0;
                            for m in messages {
                                if m.remote_id
                                    .as_ref()
                                    .is_some_and(|r| known.insert(r.clone()))
                                    && this.data.append(id, m).is_ok()
                                {
                                    count += 1;
                                }
                            }
                            this.status = format!("History refreshed • {count} new messages");
                            this.save();
                        }
                        Err(e) => this.status = e.to_string(),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn hermes_sessions(&mut self, id: Id, create: bool, cx: &mut Context<Self>) {
        if self.busy.contains_key(&id) {
            return;
        }
        let Ok(a) = self.data.account(id).cloned() else {
            return;
        };
        let secret = self.credentials.get(id);
        let flag = Arc::new(AtomicBool::new(false));
        self.busy.insert(id, flag.clone());
        self.status = "Reading Hermes sessions…".into();
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let c = Adapter::for_account(&a)?;
            if create {
                let session =
                    c.hermes_create_session(&a, secret.as_ref().map(|s| s.as_str()), "Conclave")?;
                Ok::<_, Error>(vec![session])
            } else {
                c.hermes_sessions(&a, secret.as_ref().map(|s| s.as_str()))
            }
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.busy.remove(&id);
                match result {
                    Ok(s) => {
                        if !flag.load(Ordering::Acquire) {
                            if create && let Some(session) = s.first() {
                                this.select_hermes(id, session.clone(), cx);
                            }
                            this.hermes_sessions.insert(id, s);
                            this.status = "Hermes sessions updated".into();
                        }
                    }
                    Err(e) => this.status = e.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn select_hermes(&mut self, id: Id, session: HermesSession, cx: &mut Context<Self>) {
        if self.busy.contains_key(&id) {
            return;
        }
        let old = self
            .data
            .account(id)
            .ok()
            .and_then(|a| a.hermes_session.clone());
        if let Err(e) = self.data.switch_remote(id, old.as_deref(), &session.id) {
            self.status = e.to_string();
            cx.notify();
            return;
        }
        if let Ok(a) = self.data.account_mut(id) {
            a.hermes_session = Some(session.id);
            self.status = format!("Selected Hermes session: {}", session.title);
            self.save();
        }
        cx.notify();
    }
    fn decide_hermes(&mut self, id: Id, request: String, allow: bool, cx: &mut Context<Self>) {
        let Some(approval) = self
            .approvals
            .get(&id)
            .and_then(|a| a.get(&request))
            .cloned()
        else {
            return;
        };
        if self.hermes_runs.get(&id) != Some(&approval.run_id)
            || !self.busy.contains_key(&id)
            || !self.approving.insert((id, request.clone()))
        {
            return;
        }
        let Ok(a) = self.data.account(id).cloned() else {
            return;
        };
        let secret = self.credentials.get(id);
        let task = cx.background_executor().spawn(async move {
            Adapter::for_account(&a)?.hermes_approval(
                &a,
                secret.as_ref().map(|s| s.as_str()),
                &approval,
                allow,
            )
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.approving.remove(&(id, request.clone()));
                match result {
                    Ok(()) => {
                        if let Some(m) = this.approvals.get_mut(&id) {
                            m.remove(&request);
                        }
                        this.status = if allow {
                            "Hermes approval sent: once".into()
                        } else {
                            "Hermes denial sent".into()
                        };
                    }
                    Err(e) => this.status = e.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn hark_projects(&mut self, id: Id, create: bool, cx: &mut Context<Self>) {
        if self.busy.contains_key(&id) {
            return;
        }
        let Ok(a) = self.data.account(id).cloned() else {
            return;
        };
        let secret = self.credentials.get(id);
        let flag = Arc::new(AtomicBool::new(false));
        self.busy.insert(id, flag.clone());
        self.status = "Loading Hark projects…".into();
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let c = Adapter::for_account(&a)?;
            if create {
                Ok::<_, Error>(vec![c.hark_create_project(
                    &a,
                    secret.as_ref().map(|s| s.as_str()),
                    "Conclave",
                )?])
            } else {
                c.hark_projects(&a, secret.as_ref().map(|s| s.as_str()))
            }
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.busy.remove(&id);
                match result {
                    Ok(projects) => {
                        if !flag.load(Ordering::Acquire) {
                            if create && let Some(project) = projects.first() {
                                this.select_hark(id, project.clone(), cx);
                            }
                            this.hark_projects.insert(id, projects);
                            this.status = "Hark projects updated".into();
                        }
                    }
                    Err(e) => this.status = e.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn select_hark(&mut self, id: Id, project: HarkProject, cx: &mut Context<Self>) {
        if self.busy.contains_key(&id) {
            return;
        }
        let old = self
            .data
            .account(id)
            .ok()
            .and_then(|a| a.hark_project.clone());
        if let Err(e) = self.data.switch_remote(id, old.as_deref(), &project.id) {
            self.status = e.to_string();
            cx.notify();
            return;
        }
        if let Ok(a) = self.data.account_mut(id) {
            a.hark_project = Some(project.id);
            self.status = format!("Selected Hark project: {}", project.title);
            self.save();
        }
        cx.notify();
    }
    fn grok_agents(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.busy.contains_key(&id) {
            return;
        }
        let Ok(a) = self.data.account(id).cloned() else {
            return;
        };
        let secret = self.credentials.get(id);
        let stop = Arc::new(AtomicBool::new(false));
        self.busy.insert(id, stop.clone());
        self.status = "Loading Grok Bot agents…".into();
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            Adapter::for_account(&a)?.grok_agents(&a, secret.as_ref().map(|s| s.as_str()))
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.busy.remove(&id);
                match result {
                    Ok(agents) => {
                        if !stop.load(Ordering::Acquire) {
                            this.status = format!("{} Grok Bot agents", agents.len());
                            this.grok_agents.insert(id, agents);
                        }
                    }
                    Err(e) => this.status = e.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn select_grok(&mut self, id: Id, agent: GrokAgent, cx: &mut Context<Self>) {
        if self.busy.contains_key(&id) {
            return;
        }
        let old = self
            .data
            .account(id)
            .ok()
            .and_then(|a| a.grok_agent.clone());
        if let Err(e) = self.data.switch_remote(id, old.as_deref(), &agent.id) {
            self.status = e.to_string();
            cx.notify();
            return;
        }
        if let Ok(a) = self.data.account_mut(id) {
            a.grok_agent = Some(agent.id);
            self.status = format!("Selected Grok Bot: {}", agent.name);
            self.save();
        }
        cx.notify();
    }
    fn discover_ds(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.proxy_locked(id) {
            return;
        }
        let Ok(a) = self.data.account(id).cloned() else {
            return;
        };
        let secret = self.credentials.get(id);
        let flag = Arc::new(AtomicBool::new(false));
        self.busy.insert(id, flag.clone());
        self.ds_targets.remove(&id);
        self.status = "Loading DS Bot targets…".into();
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            Adapter::for_account(&a)?.ds_targets(&a, secret.as_ref().map(|s| s.as_str()))
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.busy.remove(&id);
                if !flag.load(Ordering::Acquire) {
                    match result {
                        Ok(targets) => {
                            this.status = format!("{} DS Bot targets", targets.len());
                            this.ds_targets.insert(id, targets);
                        }
                        Err(e) => this.status = e.to_string(),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn select_ds(&mut self, id: Id, target: DsTarget, cx: &mut Context<Self>) {
        if self.selection != Selection::Account(id)
            || self.proxy_locked(id)
            || !self
                .ds_targets
                .get(&id)
                .is_some_and(|ts| ts.contains(&target))
        {
            return;
        }
        let result = (|| -> conclave::Result<()> {
            let key = target.key()?;
            let mut next = self.data.clone();
            let old = next.account(id)?.ds_target.clone();
            next.switch_remote(id, old.as_deref(), &key)?;
            next.account_mut(id)?.ds_target = Some(key);
            self.store.save(&next)?;
            self.data = next;
            Ok(())
        })();
        self.status = match result {
            Ok(()) => format!("Selected DS Bot {}", target.name),
            Err(e) => e.to_string(),
        };
        cx.notify();
    }
    fn discover_cue(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.proxy_locked(id) {
            return;
        }
        let Ok(a) = self.data.account(id).cloned() else {
            return;
        };
        let secret = self.credentials.get(id);
        let flag = Arc::new(AtomicBool::new(false));
        self.busy.insert(id, flag.clone());
        self.cue_agents.remove(&id);
        self.status = "Loading Cue agents…".into();
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            Adapter::for_account(&a)?.cue_agents(&a, secret.as_ref().map(|s| s.as_str()))
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.busy.remove(&id);
                if !flag.load(Ordering::Acquire) {
                    match result {
                        Ok(agents) => {
                            this.status = format!("{} advertised Cue agents", agents.len());
                            this.cue_agents.insert(id, agents);
                        }
                        Err(e) => this.status = e.to_string(),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn select_cue(&mut self, id: Id, agent: CueAgent, cx: &mut Context<Self>) {
        if self.selection != Selection::Account(id)
            || self.proxy_locked(id)
            || !self
                .cue_agents
                .get(&id)
                .is_some_and(|ts| ts.contains(&agent))
        {
            return;
        }
        let result = (|| -> conclave::Result<()> {
            let mut next = self.data.clone();
            let old = next.account(id)?.cue_task.clone();
            next.switch_remote(id, old.as_deref(), &agent.task)?;
            let a = next.account_mut(id)?;
            a.cue_agent = Some(agent.id.clone());
            a.cue_task = Some(agent.task.clone());
            self.store.save(&next)?;
            self.data = next;
            Ok(())
        })();
        self.status = match result {
            Ok(()) => format!("Selected Cue {}", agent.name),
            Err(e) => e.to_string(),
        };
        cx.notify();
    }
    fn stop_cue(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.proxy_locked(id) {
            return;
        }
        let Ok(a) = self.data.account(id).cloned() else {
            return;
        };
        let secret = self.credentials.get(id);
        self.busy.insert(id, Arc::new(AtomicBool::new(false)));
        self.status = "Requesting stop for selected Cue task…".into();
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            Adapter::for_account(&a)?.cue_stop(&a, secret.as_ref().map(|s| s.as_str()))
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.busy.remove(&id);
                this.status = match result {
                    Ok(()) => "Cue accepted stop request".into(),
                    Err(e) => e.to_string(),
                };
                cx.notify();
            });
        })
        .detach();
    }
    fn discover_orca(&mut self, id: Id, bot: Option<String>, cx: &mut Context<Self>) {
        if self.proxy_locked(id) {
            return;
        }
        let Ok(a) = self.data.account(id).cloned() else {
            return;
        };
        let flag = Arc::new(AtomicBool::new(false));
        self.busy.insert(id, flag.clone());
        self.orca_chats.remove(&id);
        self.status = "Reading explicitly configured Orca CLI…".into();
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let adapter = Adapter::for_account(&a)?;
            match bot {
                Some(bot) => Ok::<_, Error>((None, Some(adapter.orca_chats(&a, &bot, &flag)?))),
                None => Ok((Some(adapter.orca_bots(&a, &flag)?), None)),
            }
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.busy.remove(&id);
                match result {
                    Ok((bots, chats)) => {
                        if let Some(b) = bots {
                            this.orca_bots.insert(id, b);
                        }
                        if let Some(c) = chats {
                            this.orca_chats.insert(id, c);
                        }
                        this.status = "Orca roster updated".into();
                    }
                    Err(e) => this.status = e.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn select_orca(&mut self, id: Id, chat: conclave::orca::Chat, cx: &mut Context<Self>) {
        if self.selection != Selection::Account(id)
            || self.proxy_locked(id)
            || !self
                .orca_chats
                .get(&id)
                .is_some_and(|cs| cs.contains(&chat))
        {
            return;
        }
        let result = (|| -> conclave::Result<()> {
            let mut next = self.data.clone();
            let old = next.account(id)?.orca_session.clone();
            next.switch_remote(id, old.as_deref(), &chat.session)?;
            let a = next.account_mut(id)?;
            a.orca_bot = Some(chat.bot.clone());
            a.orca_session = Some(chat.session.clone());
            self.store.save(&next)?;
            self.data = next;
            Ok(())
        })();
        self.status = match result {
            Ok(()) => {
                self.orca_transcripts.remove(&id);
                format!("Selected Orca session: {}", chat.title)
            }
            Err(e) => e.to_string(),
        };
        cx.notify();
    }
    fn read_orca(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.proxy_locked(id) {
            return;
        }
        let Ok(a) = self.data.account(id).cloned() else {
            return;
        };
        let flag = Arc::new(AtomicBool::new(false));
        self.busy.insert(id, flag.clone());
        self.status = "Reading Orca transcript snapshot…".into();
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { Adapter::for_account(&a)?.orca_read(&a, &flag) });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.busy.remove(&id);
                match result {
                    Ok(entries) => {
                        this.orca_transcripts.insert(id, entries);
                        this.status = "Orca read-only transcript refreshed".into();
                    }
                    Err(e) => this.status = e.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn discover_agy(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.proxy_locked(id) {
            return;
        }
        let Ok(a) = self.data.account(id).cloned() else {
            return;
        };
        let secret = self.credentials.get(id);
        let flag = Arc::new(AtomicBool::new(false));
        self.busy.insert(id, flag.clone());
        self.agy_conversations.remove(&id);
        self.status = "Loading Antigravity conversations…".into();
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            Adapter::for_account(&a)?.agy_conversations(&a, secret.as_ref().map(|s| s.as_str()))
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.busy.remove(&id);
                if !flag.load(Ordering::Acquire) {
                    match result {
                        Ok(rows) => {
                            this.status = format!("{} Antigravity conversations", rows.len());
                            this.agy_conversations.insert(id, rows);
                        }
                        Err(e) => this.status = e.to_string(),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn select_agy(
        &mut self,
        id: Id,
        row: conclave::antigravity::Conversation,
        cx: &mut Context<Self>,
    ) {
        if self.selection != Selection::Account(id)
            || self.proxy_locked(id)
            || !self
                .agy_conversations
                .get(&id)
                .is_some_and(|rows| rows.contains(&row))
        {
            return;
        }
        let result = (|| -> conclave::Result<()> {
            let mut next = self.data.clone();
            let old = next.account(id)?.antigravity_conversation.clone();
            next.switch_remote(id, old.as_deref(), &row.id)?;
            next.account_mut(id)?.antigravity_conversation = Some(row.id.clone());
            self.store.save(&next)?;
            self.data = next;
            Ok(())
        })();
        self.status = match result {
            Ok(()) => format!("Selected Antigravity {}", row.title),
            Err(e) => e.to_string(),
        };
        cx.notify();
    }
    fn discover_gemweb(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.proxy_locked(id) {
            return;
        }
        let Ok(a) = self.data.account(id).cloned() else {
            return;
        };
        let secret = self.credentials.get(id);
        let flag = Arc::new(AtomicBool::new(false));
        self.busy.insert(id, flag.clone());
        self.gemweb_conversations.remove(&id);
        self.status = "Loading Gemini Web conversations…".into();
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            Adapter::for_account(&a)?.gemweb_conversations(&a, secret.as_ref().map(|s| s.as_str()))
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.busy.remove(&id);
                if !flag.load(Ordering::Acquire) {
                    match result {
                        Ok(rows) => {
                            this.status = format!("{} Gemini Web conversations", rows.len());
                            this.gemweb_conversations.insert(id, rows);
                        }
                        Err(e) => this.status = e.to_string(),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn select_gemweb(
        &mut self,
        id: Id,
        row: conclave::gemini_web::Conversation,
        cx: &mut Context<Self>,
    ) {
        if self.selection != Selection::Account(id)
            || self.proxy_locked(id)
            || !self
                .gemweb_conversations
                .get(&id)
                .is_some_and(|rows| rows.contains(&row))
        {
            return;
        }
        let result = (|| -> conclave::Result<()> {
            let mut next = self.data.clone();
            let old = next.account(id)?.gemini_web_conversation.clone();
            next.switch_remote(id, old.as_deref(), &row.id)?;
            next.account_mut(id)?.gemini_web_conversation = Some(row.id.clone());
            self.store.save(&next)?;
            self.data = next;
            Ok(())
        })();
        self.status = match result {
            Ok(()) => format!("Selected Gemini Web {}", row.title),
            Err(e) => e.to_string(),
        };
        cx.notify();
    }
    fn save_dot_workspace(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if self.selection != Selection::Account(id) || self.proxy_locked(id) || self.vault_busy {
            return;
        }
        self.dot_delete_draft = None;
        let previous = self.data.account(id).ok().map(|a| a.dot_account_id.clone());
        let input = self.dot_workspace_id.read(cx).value().to_string();
        let r = (|| -> conclave::Result<()> {
            let mut next = self.data.clone();
            next.account_mut(id)?.set_dot_account_id(&input)?;
            next.reconcile_unsent_routes();
            self.store.save(&next)?;
            self.data = next;
            self.reconcile_local_drafts();
            self.native.invalidate_accounts(&BTreeSet::from([id]));
            self.dots.remove(&id);
            self.roomless_dots.remove(&id);
            self.stop_dot_watch();
            self.dot_image = None;
            self.invalidate_picker_grant(Some(id));
            self.dot_files = None;
            self.dot_saved_preview = None;
            Ok(())
        })();
        self.status = match r {
            Ok(()) => {
                if self.data.account(id).ok().map(|a| a.dot_account_id.clone()) != previous {
                    self.discard_dot_credential_draft(w, cx);
                }
                self.dot_workspace_id
                    .update(cx, |i, cx| i.set_value("", w, cx));
                "Exact ChatGPT workspace route saved".into()
            }
            Err(e) => format!(
                "Workspace unchanged: {e}. Create a separate account for a different workspace."
            ),
        };
        cx.notify();
    }
    // An invalidated picker keeps only an empty-path marker until Discard
    // clears its rows. Never fall back to manual-root mode for those rows.
    fn invalidate_picker_grant(&mut self, account: Option<Id>) {
        self.invalidate_mixed_picker(account);
        if account.is_none() || account.is_some_and(|id| self.selection == Selection::Account(id)) {
            self.dot_picker_request = None;
        }
        if let Some(picked) = self.picked_dot_files.as_mut()
            && account.is_none_or(|id| picked.target.id == id)
        {
            picked.paths.clear();
            self.dot_files_selection_revision = Id::new_v4();
            self.dot_files = None;
            if picked.image {
                self.dot_image_source_revision = Id::new_v4();
                self.dot_image = None;
            }
        }
    }
    fn picked_image(&self) -> Option<&PickedDotFiles> {
        self.picked_dot_files.as_ref().filter(|p| p.image)
    }
    fn nonimage_generic_files_pending(&self, cx: &App) -> bool {
        self.signed_files_dialog.is_some()
            || self.mixed_attachment_active()
            || self.dot_files.is_some()
            || self.picked_dot_files.as_ref().is_some_and(|p| !p.image)
            || self.dot_picker_request.is_some()
            || !self.dot_files_input.read(cx).value().trim().is_empty()
    }
    fn generic_files_pending(&self, cx: &App) -> bool {
        self.nonimage_generic_files_pending(cx) || self.picked_image().is_some()
    }
    /// Actual unsent attachment input, an exact chooser grant (including
    /// its invalidated marker), or reviewed bytes. A chooser-only request
    /// has no selected content and may still be cancelled by navigation.
    fn attachment_draft_pending(&self, cx: &App) -> bool {
        self.signed_files_dialog.is_some()
            || self.mixed_attachment_active()
            || self.dot_image.is_some()
            || self.dot_files.is_some()
            || self.picked_dot_files.is_some()
            || !self.dot_files_input.read(cx).value().trim().is_empty()
    }
    fn discard_dot_files(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.signed_files_dialog.is_some() {
            return;
        }
        self.dot_picker_request = None;
        self.attachment_metadata_open = None;
        self.dot_files_selection_revision = Id::new_v4();
        if self.picked_image().is_some() {
            self.dot_image_source_revision = Id::new_v4();
            self.dot_image = None;
        }
        self.picked_dot_files = None;
        self.dot_files = None;
        self.dot_files_input
            .update(cx, |i, cx| i.set_value("", w, cx));
        self.status = "Generic file selection discarded. Nothing uploaded.".into();
        cx.notify();
    }
    fn choose_dot_files(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::WindowExt as _;
        if let Some(reason) = self.attachment_choose_reason(id, cx) {
            self.status = reason.into();
            cx.notify();
            return;
        }
        let append_requested = self.attachment_append_pin(id, cx).is_some();
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.reply_files_local_active()
            || self.selection != Selection::Account(id)
            || self.group_management
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || self.install_account_dialog.is_some()
            || self.clear_account_dialog.is_some()
            || self.remove_unused_dialog.is_some()
            || self.account_lifecycle_dialog.is_some()
            || self.archived_history_dialog.is_some()
            || self.sections_dialog.is_some()
            || self.rename_dialog.is_some()
            || self.workbench_tool.is_some()
            || self
                .data
                .active_account(id, conclave::active_route::RouteUse::Direct)
                .is_err()
            || self.proxy_locked(id)
            || ((self.generic_files_pending(cx) || self.dot_image.is_some()) && !append_requested)
        {
            return;
        }
        let Ok(account) = self.data.account(id).cloned() else {
            return;
        };
        if account.provider != Provider::Dot
            || account.remote_profile.is_none()
            || account.remote_room.is_none()
        {
            return;
        }
        // Use the established pane transition: stop direct observers,
        // clear Primary observation, and respect Native draft guards.
        if !self.open_inspector_pane(id, DotPane::Media, w, cx) {
            return;
        }
        self.inspector = true;
        // Scope is captured after the intentional Media transition. The
        // asynchronous system picker must not survive a same-account
        // details/Settings round trip. Local selection still needs no secret.
        let route_generation = self.profile_switch_route_generation;
        let settings_generation = self.app_settings_scope_generation;
        let credential_generation = self.credentials.generation(id);
        let Ok(lifecycle_revision) = self.data.account_lifecycle_revision(id) else {
            return;
        };
        let append_pin = self.attachment_append_pin(id, cx);
        if append_requested && append_pin.is_none() {
            self.status = "Existing selection changed; no files added.".into();
            cx.notify();
            return;
        }
        let mixed_pin = self.mixed_picker_pin(id, cx);
        let token = Id::new_v4();
        self.dot_picker_request = Some(token);
        let response = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(
                if append_requested {
                    "Add more files"
                } else {
                    "Choose files"
                }
                .into(),
            ),
        });
        self.status = if append_requested {
            "Choose more generic files. Existing selection stays intact; no bytes read."
        } else {
            "Choose local files. No file content is read or uploaded yet."
        }
        .into();
        cx.notify();
        cx.spawn_in(w,async move |weak,cx| {
            let result=response.await;
            let _=weak.update_in(cx, |this,w,cx| {
                if this.dot_picker_request!=Some(token) {return;}
                this.dot_picker_request=None;
                if this.selection!=Selection::Account(id) || this.group_management || this.app_settings_open
                    || this.adding || this.room_creating || this.command_palette.is_some() || this.saved_document.is_some()
                    || w.has_active_dialog(cx) || w.has_active_sheet(cx)
                    || this.profile_switch_route_generation!=route_generation
                    || this.app_settings_scope_generation!=settings_generation
                    || this.credentials.generation(id)!=credential_generation
                    || this.data.account_lifecycle_revision(id).ok()!=Some(lifecycle_revision)
                    || this.dot_pane!=DotPane::Media || !this.inspector
                    || this.install_account_dialog.is_some() || this.clear_account_dialog.is_some() || this.remove_unused_dialog.is_some() || this.account_lifecycle_dialog.is_some() || this.archived_history_dialog.is_some() || this.sections_dialog.is_some() || this.rename_dialog.is_some()
                    || this.workbench_tool.is_some()
                    || this.data.active_account_for(&account,conclave::active_route::RouteUse::Direct).is_err()
                    || this.proxy_locked(id) || (append_pin.is_none() && (this.generic_files_pending(cx) || this.dot_image.is_some()))
                {
                    this.status="File chooser result discarded because the target or selection changed.".into();
                    cx.notify();
                    return;
                }
                if let Some(pin)=append_pin.as_ref(){
                    this.status=match result {
                        Ok(Ok(Some(paths)))=>this.append_attachment_paths(id,pin,paths,w,cx),
                        Ok(Ok(None))=>"Add files cancelled. Existing selection unchanged.".into(),
                        _=>format!("{} Existing selection unchanged.",system_chooser_failure_status(SystemChooserFailure::Select)),
                    };
                    cx.notify();
                    return;
                }
                this.status=match result {
                    Ok(Ok(Some(paths)))=>match PickedDotFiles::classify(account,paths) {
                        Ok(PickedDotSelection::Generic(picked,rows))=>{
                            this.dot_files_selection_revision=Id::new_v4();
                            this.picked_dot_files=Some(picked);
                            this.dot_files_input.update(cx,|i,cx|i.set_value(rows,w,cx));
                            "Files chosen. Review exact names, MIME and bytes before sending; nothing uploaded.".into()
                        }
                        Ok(PickedDotSelection::Image(picked))=>{
                            this.dot_image_source_revision=Id::new_v4();
                            this.picked_dot_files=Some(picked);
                            "Image chosen. Preview the sanitized image explicitly before sending; nothing read or uploaded.".into()
                        }
                        Ok(PickedDotSelection::Mixed(choice))=>this.open_mixed_attachment(choice,mixed_pin.as_ref(),w,cx),
                        Err(e)=>format!("No files selected: {e}. Use manual entry or the image preview if needed."),
                    },
                    Ok(Ok(None))=>"File chooser cancelled. Nothing selected.".into(),
                    _=>system_chooser_failure_status(SystemChooserFailure::Select),
                };
                cx.notify();
            });
        }).detach();
    }
    fn prepare_dot_files(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.signed_files_dialog.is_some()
            || self.reply_files_local_active()
            || self.mixed_attachment_active()
        {
            return;
        }
        if self.picked_image().is_some() {
            self.status = "Discard the chosen image before selecting generic files.".into();
            cx.notify();
            return;
        }
        if self.dot_picker_request.is_some() {
            return;
        }
        if self
            .picked_dot_files
            .as_ref()
            .is_some_and(|p| p.paths.is_empty())
        {
            self.status = "Native file selection invalidated; discard it and choose again.".into();
            cx.notify();
            return;
        }
        if self.selection != Selection::Account(id)
            || self.proxy_locked(id)
            || self.data.require_direct_owner(id).is_err()
        {
            self.status = "Only an idle direct Dot chat can review generic files.".into();
            cx.notify();
            return;
        }
        if self.dot_image.is_some() {
            self.status = "Discard the image review before selecting generic files.".into();
            cx.notify();
            return;
        }
        let Ok(a) = self.data.account(id).cloned() else {
            return;
        };
        if a.provider != Provider::Dot || a.remote_profile.is_none() || a.remote_room.is_none() {
            self.status = "Select an exact Dot profile first.".into();
            cx.notify();
            return;
        }
        let root = self.workspace_root.read(cx).value().to_string();
        let selection = self.dot_files_input.read(cx).value().to_string();
        let prompt = self.composer.read(cx).value().to_string();
        let expected = a.clone();
        let picked = self.picked_dot_files.clone();
        let flag = Arc::new(AtomicBool::new(false));
        self.busy.insert(id, flag.clone());
        self.dot_files = None;
        self.status = "Reading only explicitly selected local files for review; no upload…".into();
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { DotFilesDraft::open_mode(&a, root, selection, prompt, picked) });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.busy.remove(&id);
                if flag.load(Ordering::Acquire)
                    || this.selection != Selection::Account(id)
                    || this.data.require_direct_owner(id).is_err()
                    || this.data.account(id).ok() != Some(&expected)
                    || this.dot_image.is_some()
                    || this
                        .picked_dot_files
                        .as_ref()
                        .is_some_and(|p| p.paths.is_empty())
                {
                    cx.notify();
                    return;
                }
                this.status = match result {
                    Ok(review)
                        if review.matches(
                            &expected,
                            &this.workspace_root.read(cx).value(),
                            &this.dot_files_input.read(cx).value(),
                            &this.composer.read(cx).value(),
                        ) =>
                    {
                        this.dot_files = Some(review);
                        "Raw file batch ready for explicit review. No upload has occurred.".into()
                    }
                    Ok(_) => "File or prompt selection changed; review was discarded.".into(),
                    Err(e) => format!("No upload: {e}"),
                };
                cx.notify();
            });
        })
        .detach();
    }
    fn send_dot_files(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if self.signed_files_dialog.is_some() || self.mixed_attachment_active() {
            return;
        }
        if self.reply_intent_pending() {
            self.status =
                "Cancel reply selection or use Send reply; no ordinary send or upload.".into();
            cx.notify();
            return;
        }

        if !self.restored_draft_send_ok(cx) {
            return;
        }
        if self.selection != Selection::Account(id)
            || self.proxy_locked(id)
            || self.data.require_direct_owner(id).is_err()
            || self.dot_image.is_some()
            || self.picked_image().is_some()
            || self
                .picked_dot_files
                .as_ref()
                .is_some_and(|p| p.paths.is_empty())
        {
            self.status =
                "Generic file send blocked: only a direct idle Dot chat is supported.".into();
            cx.notify();
            return;
        }
        let Ok(a) = self.data.account(id).cloned() else {
            return;
        };
        if self.direct_dot_send_blocked(id) {
            self.status = "Finish the current Dot route or alias operation before sending files. Review preserved.".into();
            cx.notify();
            return;
        }
        if !self.dot_files.as_ref().is_some_and(|draft| {
            draft.matches(
                &a,
                &self.workspace_root.read(cx).value(),
                &self.dot_files_input.read(cx).value(),
                &self.composer.read(cx).value(),
            )
        }) {
            self.dot_files = None;
            self.status =
                "File inputs, prompt or exact Dot target changed. Review again; no upload.".into();
            cx.notify();
            return;
        }
        let Ok(pin) = conclave::active_route::WorkerRoutePin::capture(
            &self.data,
            &self.credentials,
            id,
            conclave::active_route::RouteUse::Direct,
        ) else {
            return;
        };
        if pin.account() != &a {
            return;
        }
        let Ok(Some(secret)) = pin.credential(&self.data, &self.credentials) else {
            self.status = "Enter session credential first. Review remains local.".into();
            cx.notify();
            return;
        };
        // Consume the exact reviewed immutable bytes once. Persist the exact
        // Sending journal before dispatch; if save fails, do not upload.
        let Some(draft) = self.dot_files.take() else {
            return;
        };
        let approved = (|| -> conclave::Result<_> {
            let (msg, approved) = draft.approve(&a)?;
            self.store
                .claim_dot_file_message(&mut self.data, id, msg.clone())?;
            Ok((msg, approved))
        })();
        let (msg, approved) = match approved {
            Ok(value) => value,
            Err(e) => {
                self.status = format!("No upload: {e}. Prepare and review again.");
                cx.notify();
                return;
            }
        };
        self.picked_dot_files = None;
        self.dot_picker_request = None;
        self.attachment_metadata_open = None;
        self.dot_files_input
            .update(cx, |i, cx| i.set_value("", w, cx));
        self.restored_draft = None;
        self.composer.update(cx, |i, cx| i.set_value("", w, cx));
        let expected = msg.clone();
        let flag = pin.cancellation();
        self.busy.insert(id, flag.clone());
        self.status = "Uploading exactly reviewed raw files to pinned Dot room…".into();
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { approved.send_report(&a, &msg, Some(secret.as_str()), &flag) });
        cx.spawn(async move |weak, cx| {
            let report = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.finish_raw_file_claim(&pin, &expected, report, cx);
            });
        })
        .detach();
    }
    fn prepare_dot_image(
        &mut self,
        expected: &image_review::ImagePreparePin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = expected.account.id;
        if expected.source.is_clipboard()
            || !Self::image_review_window_clear(w, cx)
            || self.proxy_locked(id)
            || self.image_prepare_pin(id, cx).as_ref() != Some(expected)
        {
            return;
        }
        let Ok(worker) = conclave::active_route::WorkerRoutePin::capture(
            &self.data,
            &self.credentials,
            id,
            conclave::active_route::RouteUse::Direct,
        ) else {
            return;
        };
        let flag = worker.cancellation();
        self.busy.insert(id, flag.clone());
        self.dot_image = None;
        self.status = "Preparing local image preview; no upload…".into();
        cx.notify();
        let source = expected.source.clone();
        let expected = expected.clone();
        let task = cx.background_executor().spawn(async move {
            if flag.load(Ordering::Acquire) {
                return Err(Error::Cancelled);
            }
            source.open()
        });
        cx.spawn_in(w, async move |weak, cx| {
            let res = task.await;
            let _ = weak.update_in(cx, |this, w, cx| {
                let Some(current) =
                    worker.retire_callback(&this.data, &this.credentials, &mut this.busy)
                else {
                    return; // never retire or alter a replacement worker
                };
                if current.is_err()
                    || !Self::image_review_window_clear(w, cx)
                    || this.proxy_locked(id)
                    || this.dot_image.is_some()
                    || this.image_prepare_pin(id, cx).as_ref() != Some(&expected)
                {
                    cx.notify();
                    return;
                }
                this.status = match res {
                    Ok(image) => {
                        let preview =
                            Arc::new(Image::from_bytes(ImageFormat::Png, image.png().to_vec()));
                        this.dot_image = Some(DotImageDraft {
                            target: expected.account,
                            source: expected.source,
                            image: Arc::new(image),
                            preview,
                        });
                        "Image ready for review. No upload has occurred.".into()
                    }
                    Err(e) => e.to_string(),
                };
                cx.notify();
            });
        })
        .detach();
    }
    fn send_dot_image(
        &mut self,
        review: &image_review::ImageSendPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = review.route.account.id;
        if !Self::image_review_window_clear(w, cx)
            || !self
                .image_send_pin(id, cx)
                .is_some_and(|current| review.matches(&current))
        {
            return;
        }
        if self.mixed_attachment_active() {
            return;
        }
        if self.reply_intent_pending() {
            self.status =
                "Cancel reply selection or use Send reply; no ordinary send or upload.".into();
            cx.notify();
            return;
        }

        if !self.restored_draft_send_ok(cx) {
            return;
        }
        if self.nonimage_generic_files_pending(cx) {
            self.status = "Discard generic file selection before sending an image.".into();
            cx.notify();
            return;
        }
        if self.data.require_direct_owner(id).is_err() {
            self.status = "This bot has no direct chat route while it belongs to a group.".into();
            cx.notify();
            return;
        }
        if self.selection != Selection::Account(id) || self.proxy_locked(id) || self.vault_busy {
            return;
        }
        if self.picked_image().is_some_and(|p| p.paths.len() != 1) {
            return;
        }
        let Some(d) = self.dot_image.as_ref() else {
            return;
        };
        let Ok(pin) = conclave::active_route::WorkerRoutePin::capture(
            &self.data,
            &self.credentials,
            id,
            conclave::active_route::RouteUse::Direct,
        ) else {
            return;
        };
        let a = pin.account().clone();
        if a != d.target
            || a.provider != Provider::Dot
            || self.picked_image().is_some_and(|p| p.target != a)
        {
            self.status = "Image preview belongs to another Dot target; prepare it again".into();
            cx.notify();
            return;
        }
        if self
            .data
            .active_account_for(&a, conclave::active_route::RouteUse::Direct)
            .is_err()
        {
            self.status = "Exact image destination changed; review again.".into();
            cx.notify();
            return;
        }
        if self.direct_dot_send_blocked(id) {
            self.status =
                "Finish the current Dot route or alias operation before sending the reviewed image. Review preserved.".into();
            cx.notify();
            return;
        }
        let Ok(Some(secret)) = pin.credential(&self.data, &self.credentials) else {
            self.status = "Enter session credential first".into();
            cx.notify();
            return;
        };
        #[cfg(test)]
        assert!(
            !self.reply_test_forbid_dispatch,
            "fixture must not dispatch an image"
        );
        // The current paint must prove the exact immutable bytes and caption,
        // not simply whichever preview happens to be present at activation.
        let text = review.caption.to_string();
        let image = review.image.clone();
        let prepared = (|| -> conclave::Result<Message> {
            image.confirm(&image.receipt().sha256)?;
            let message = Message::new_dot_image(&a, text, image.receipt().clone())?;
            if message.dot_image_approval.as_ref() != Some(&review.approval) {
                return Err(Error::Conflict);
            }
            self.store
                .claim_dot_image_message(&mut self.data, id, message.clone())?;
            Ok(message)
        })();
        let expected = match prepared {
            Ok(message) => message,
            Err(e) => {
                self.status = format!("No upload: {e}");
                cx.notify();
                return;
            }
        };
        let mid = expected.id;
        self.dot_image = None;
        if self.picked_image().is_some() {
            self.picked_dot_files = None;
        }
        self.restored_draft = None;
        self.composer.update(cx, |i, cx| i.set_value("", w, cx));
        let history = self.data.messages(id).to_vec();
        self.busy.insert(id, pin.cancellation());
        self.status = "Uploading reviewed image to selected Dot room…".into();
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let result = image.approve(&image.receipt().sha256).and_then(|approved| {
                pin.adapter()?.send_image(
                    pin.account(),
                    Some(secret.as_str()),
                    &history,
                    approved,
                    mid,
                    &pin.cancellation(),
                )
            });
            (pin, result)
        });
        cx.spawn(async move |weak, cx| {
            let (pin, res) = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.finish_dot_image_worker(&pin, &expected, res, cx);
            });
        })
        .detach();
    }
    fn send_account(&mut self, id: Id, window: &mut Window, cx: &mut Context<Self>) {
        if self.prompt_fill.is_some() {
            self.status = "Finish or cancel the prompt review before sending.".into();
            cx.notify();
            return;
        }
        if self.reply_intent_pending() {
            self.status =
                "Cancel reply selection or use Send reply; no ordinary send or upload.".into();
            cx.notify();
            return;
        }

        if !self.restored_draft_send_ok(cx) {
            return;
        }
        if self.selection != Selection::Account(id)
            || self.group_management
            || self.data.require_direct_owner(id).is_err()
        {
            self.status = "This bot has no direct chat route while it belongs to a group.".into();
            cx.notify();
            return;
        }
        if self.vault_busy {
            return;
        }

        if self.busy.contains_key(&id)
            || self.unsent_alias_lease(id)
            || conclave::room_dispatch_fence::active_wire_claim(&self.data, id)
        {
            return;
        }
        if self
            .data
            .account(id)
            .is_ok_and(|a| a.provider == Provider::Dot)
            && self.generic_files_pending(cx)
        {
            self.status="Generic files are selected. Review and send the exact file batch or explicitly discard it; text-only fallback is blocked.".into();
            cx.notify();
            return;
        }
        if self.dot_image.as_ref().is_some_and(|d| d.target.id == id) {
            self.status="An image preview is pending. Use Send reviewed image or discard the preview to send text only.".into();
            cx.notify();
            return;
        }
        let text = self.composer.read(cx).value().to_string();
        let Ok(a) = self.data.account(id).cloned() else {
            return;
        };
        if a.provider == Provider::Dot && self.direct_dot_text_send_blocked(id) {
            self.status =
                "Finish the current Dot route or alias operation before sending. Draft preserved."
                    .into();
            cx.notify();
            return;
        }
        if !a.provider.supported() {
            self.status = "Adapter not implemented".into();
            cx.notify();
            return;
        }
        if a.provider == Provider::Dot && !self.credentials.contains(id) {
            self.status = "Set the Dot session credential in Settings before sending.".into();
            cx.notify();
            return;
        }
        if a.provider == Provider::Dot && (a.remote_room.is_none() || a.remote_profile.is_none()) {
            self.status = "Select a Dot profile before sending.".into();
            cx.notify();
            return;
        }
        if a.provider == Provider::Hark && a.hark_project.is_none() {
            self.status = "Select a Hark project before sending.".into();
            cx.notify();
            return;
        }
        if a.provider == Provider::GeminiWeb && a.gemini_web_conversation.is_none() {
            self.status = "Select Gemini Web conversation first".into();
            cx.notify();
            return;
        }
        if a.provider == Provider::Antigravity && a.antigravity_conversation.is_none() {
            self.status = "Select an Antigravity conversation first".into();
            cx.notify();
            return;
        }
        if a.provider == Provider::Orca && a.orca_session.is_none() {
            self.status = "Select an explicit Orca chat first".into();
            cx.notify();
            return;
        }
        if a.provider == Provider::Cue && a.cue_task.is_none() {
            self.status = "Select a Cue agent/task first.".into();
            cx.notify();
            return;
        }
        if a.provider == Provider::DsBot && a.ds_target.is_none() {
            self.status = "Select a DS Bot target before sending.".into();
            cx.notify();
            return;
        }
        if a.provider == Provider::GrokBot && a.grok_agent.is_none() {
            self.status = "Select a Grok Bot agent first.".into();
            cx.notify();
            return;
        }
        if a.provider == Provider::Dot {
            self.send_plain_dot_text(id, text, window, cx);
            return;
        }
        let secret = self.credentials.get(id);
        let mid = match (|| -> conclave::Result<Id> {
            // Deferred providers retain their established send path.
            let mid = self
                .data
                .append(id, Message::new(Role::User, text, None, Delivery::Pending)?)?;
            self.data.transition(id, mid, Delivery::Sending)?;
            if let Err(e) = self.store.save(&self.data) {
                let _ = self.data.transition(id, mid, Delivery::Failed);
                return Err(e);
            }
            Ok(mid)
        })() {
            Ok(mid) => mid,
            Err(e) => {
                self.status = format!("Send blocked: {e}");
                cx.notify();
                return;
            }
        };
        let history = self.data.messages(id).to_vec();
        let flag = Arc::new(AtomicBool::new(false));
        self.busy.insert(id, flag.clone());
        self.restored_draft = None;
        self.composer
            .update(cx, |s, cx| s.set_value("", window, cx));
        self.status = "Sending • no automatic retries".into();
        cx.notify();
        let (tx, rx) = async_channel::bounded::<HermesEvent>(64);
        let task = cx.background_executor().spawn(async move {
            let adapter = Adapter::for_account(&a)?;
            if a.provider == Provider::Hermes && a.hermes_session.is_some() {
                let text = history
                    .iter()
                    .rev()
                    .find(|m| m.role == Role::User)
                    .ok_or(Error::Invalid("message"))?;
                adapter
                    .hermes_native_stream(
                        &a,
                        secret.as_ref().map(|s| s.as_str()),
                        &text.text,
                        &flag,
                        |event| {
                            let _ = tx.send_blocking(event);
                        },
                    )
                    .map(SendOutcome::Reply)
            } else {
                adapter.send_stream(
                    &a,
                    secret.as_ref().map(|s| s.as_str()),
                    &history,
                    mid,
                    &flag,
                    |text| {
                        let _ = tx.send_blocking(HermesEvent::Delta(text.to_owned()));
                    },
                )
            }
        });
        cx.spawn(async move |weak, cx| {
            while let Ok(event) = rx.recv().await {
                if weak
                    .update(cx, |this, cx| {
                        match event {
                            HermesEvent::Delta(delta) => {
                                this.streaming.entry(id).or_default().push_str(&delta);
                                this.status = "Streaming reply…".into();
                            }
                            HermesEvent::Activity(text) => this.status = text,
                            HermesEvent::Started(run) => {
                                this.hermes_runs.insert(id, run);
                            }
                            HermesEvent::Approval(approval) => {
                                this.approvals
                                    .entry(id)
                                    .or_default()
                                    .insert(approval.request_id.clone(), approval);
                                this.status = "Hermes requires your explicit approval".into();
                            }
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.busy.remove(&id);
                this.streaming.remove(&id);
                this.hermes_runs.remove(&id);
                this.approvals.remove(&id);
                this.approving.retain(|(a, _)| *a != id);
                match result {
                    Ok(SendOutcome::Reply(text)) => {
                        let _ = this.data.transition(id, mid, Delivery::Accepted);
                        if let Ok(m) =
                            Message::new(Role::Assistant, text, Some(id), Delivery::Accepted)
                        {
                            let _ = this.data.append(id, m);
                        }
                        this.status = "Reply received".into();
                    }
                    Ok(SendOutcome::Accepted { remote_id }) => {
                        let _ = this.data.transition(id, mid, Delivery::Accepted);
                        if let Some(m) = this
                            .data
                            .conversations
                            .get_mut(&id)
                            .and_then(|c| c.messages.iter_mut().find(|m| m.id == mid))
                        {
                            m.remote_id = remote_id;
                        }
                        this.status = "Accepted by provider. Refresh history for replies.".into();
                    }
                    Err(e) => {
                        let ambiguous = matches!(
                            e,
                            Error::Transport
                                | Error::Cancelled
                                | Error::Protocol
                                | Error::Limit
                                | Error::Http(500..=599)
                        );
                        let _ = this.data.transition(
                            id,
                            mid,
                            if ambiguous {
                                Delivery::Unknown
                            } else {
                                Delivery::Failed
                            },
                        );
                        this.status = e.to_string();
                    }
                }
                this.save();
                cx.notify();
            });
        })
        .detach();
    }
    fn group_member_available(&self, id: Id) -> bool {
        self.data
            .active_account(id, conclave::active_route::RouteUse::Direct)
            .is_ok_and(|active| {
                let a = active.account();
                a.provider.supported()
                    && (!a.provider.asynchronous()
                        || (a.provider == Provider::Dot
                            && a.remote_profile.is_some()
                            && a.remote_room.is_some()))
            })
            && !self.proxy_locked(id)
            && !self
                .dot_live
                .as_ref()
                .is_some_and(|(target, _)| target.id == id)
    }
    fn ownership_busy_ids(&self) -> BTreeSet<Id> {
        conclave::room_dispatch_fence::include_live_lease(
            self.busy.keys().copied(),
            self.dot_live.as_ref().map(|(target, _)| target.id),
        )
    }
    fn create_room(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.group_text_reference_active() || self.room_note_prompt_dialog.is_some() {
            self.status = "Close local text reference preparation and wait for its read before creating a group.".into();
            cx.notify();
            return;
        }
        if self.vault_busy {
            return;
        }
        if self.reply_intent_pending()
            || !self.composer.read(cx).value().trim().is_empty()
            || self.native.has_draft(cx)
            || self.attachment_draft_pending(cx)
        {
            self.status = "Finish or copy the current chat draft, cancel any reply, or explicitly discard selected attachments before creating a group.".into();
            cx.notify();
            return;
        }
        let name = self.room_name.read(cx).value().to_string();
        let ids: Vec<_> = self.room_members.iter().copied().collect();
        let result = (|| -> conclave::Result<Id> {
            if ids.iter().any(|id| !self.group_member_available(*id)) {
                return Err(Error::Conflict);
            }
            let mut next = self.data.clone();
            let busy = self.ownership_busy_ids();
            conclave::room_dispatch_fence::prepare_acquisition(&mut next, None, &ids, &busy)?;
            let id = next.create_owned_room(&name, ids, self.room_mode)?;
            self.store.save(&next)?;
            self.data = next;
            self.reconcile_local_drafts();
            Ok(id)
        })();
        self.status = match result {
            Ok(id) => {
                self.navigate(Selection::Room(id), w, cx);
                self.room_creating = false;
                self.room_members.clear();
                self.room_name.update(cx, |i, cx| i.set_value("", w, cx));
                "Group created. Members’ direct routes are now group-only; private histories remain local.".into()
            }
            Err(e) => format!("Group not created: {e}"),
        };
        cx.notify();
    }
    fn change_group_member(&mut self, room: Id, member: Id, add: bool, cx: &mut Context<Self>) {
        if self.group_text_reference_active() || self.room_note_prompt_dialog.is_some() {
            self.status = "Close local text reference preparation and wait for its read before changing membership.".into();
            cx.notify();
            return;
        }
        if self.selection != Selection::Room(room)
            || self.vault_busy
            || self.busy.contains_key(&room)
            || self.busy.contains_key(&member)
        {
            return;
        }
        if !self.composer.read(cx).value().trim().is_empty() {
            self.status = "Keep or clear the group draft before changing membership.".into();
            cx.notify();
            return;
        }
        let result = (|| -> conclave::Result<()> {
            if add && !self.group_member_available(member) {
                return Err(Error::Conflict);
            }
            let mut next = self.data.clone();
            let busy = self.room_caps_busy_ids();
            if add {
                conclave::room_dispatch_fence::prepare_acquisition(
                    &mut next,
                    Some(room),
                    &[member],
                    &busy,
                )?;
                next.add_owned_member(room, member)?;
            } else {
                conclave::room_dispatch_fence::prepare_release(&mut next, room, &[member], &busy)?;
                next.remove_owned_member(room, member)?;
            }
            self.store.save(&next)?;
            self.data = next;
            self.invalidate_profile_switch_route();
            self.reconcile_local_drafts();
            self.room_history_member = None;
            self.room_history_limits.clear();
            self.group_recipients = None;
            self.group_forward = None;
            Ok(())
        })();
        self.status=match result{
            Ok(()) if add=>"Member joined. Separate direct chat is now routed to this group; old messages are not sent.".into(),
            Ok(())=>"Member removed. Direct chat is visible again if no other group owns it; all histories retained.".into(),
            Err(e)=>format!("Membership unchanged: {e}"),
        };
        cx.notify();
    }
    fn choose_group_recipient(
        &mut self,
        presented: &GroupRecipients,
        member: Option<Id>,
        all: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::WindowExt as _;
        let room = presented.room;
        if self.selection != Selection::Room(room)
            || self.group_management
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.vault_busy
            || self.busy.contains_key(&room)
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
        {
            return;
        }
        let result = (|| -> conclave::Result<Option<GroupRecipients>> {
            let mut current =
                GroupRecipients::presented(&self.data, room, self.group_recipients.as_ref())?;
            if &current != presented {
                return Err(Error::Conflict);
            }
            if !all && member.is_none() {
                return Ok(None);
            }
            if all {
                current.select_all();
            } else {
                current.toggle(member.ok_or(Error::Conflict)?)?;
            }
            Ok(Some(current))
        })();
        self.status = match result {
            Ok(Some(selection)) => {
                let count = selection.selected.len();
                self.group_recipients = Some(selection);
                format!("{count} explicitly selected recipients. Valid @aliases in the draft take precedence.")
            }
            Ok(None) => {
                self.group_recipients = None;
                "Group recipients cleared.".into()
            }
            Err(_) => "Recipient choices changed; choose again from the current group. Draft and recipients unchanged.".into(),
        };
        cx.notify();
    }
    fn group_forward_action_visible(&self, room: Id, w: &mut Window, cx: &mut App) -> bool {
        use gpui_kit::component::WindowExt as _;
        self.selection == Selection::Room(room)
            && !self.group_management
            && !self.app_settings_open
            && !self.adding
            && !self.room_creating
            && !w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
    }
    fn confirm_group_forward(
        &mut self,
        room: Id,
        review_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.group_forward_action_visible(room, w, cx) {
            return;
        }
        // A confirmation is authorization for the exact painted review, not
        // for a replacement review that happens to be in the same group.
        if !self
            .group_forward
            .as_ref()
            .is_some_and(|review| review.matches(room, review_id) && review.current_scope(self))
        {
            self.status = "Forward review changed. Review again; nothing queued.".into();
            cx.notify();
            return;
        }
        if self.vault_busy || !self.composer.read(cx).value().trim().is_empty() {
            self.status = "Finish or copy the current composer draft first.".into();
            cx.notify();
            return;
        }
        let Some(review) = self.group_forward.take() else {
            return;
        };
        let busy = self.ownership_busy_ids();
        match self
            .store
            .queue_group_forward(&mut self.data, review.into_draft(), true, &busy)
        {
            Ok(_) => {
                self.status = "Reviewed group contribution queued exactly once.".into();
                self.set_group_watch(Some((room, 0, 0, Id::new_v4())));
                self.drive_room(room, cx);
            }
            Err(e) => self.status = format!("Forward not queued: {e}. Review again."),
        }
        cx.notify();
    }
    fn discard_group_forward(
        &mut self,
        room: Id,
        review_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.group_forward_action_visible(room, w, cx) {
            return;
        }
        if self
            .group_forward
            .as_ref()
            .is_some_and(|review| review.matches(room, review_id))
        {
            self.group_forward = None;
            self.status = "Forward review discarded. Nothing queued.".into();
        } else {
            self.status = "Forward review changed; current review preserved.".into();
        }
        cx.notify();
    }
    fn send_room(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if self.group_queue_resume_dialog.is_some() {
            self.status = "Finish or cancel the remaining queue resume review first.".into();
            cx.notify();
            return;
        }
        if self.room_note_prompt_dialog.is_some() {
            self.status = "Finish or cancel the pinned note prompt review first.".into();
            cx.notify();
            return;
        }
        if self.group_text_dialog.is_some() {
            self.status =
                "Discard or close local text reference preparation before sending.".into();
            cx.notify();
            return;
        }
        if self.prompt_fill.is_some() {
            self.status = "Finish or cancel the prompt review before sending.".into();
            cx.notify();
            return;
        }
        if self.reply_intent_pending() {
            self.status =
                "Cancel reply selection or use Send reply; no ordinary send or upload.".into();
            cx.notify();
            return;
        }

        if !self.restored_draft_send_ok(cx) {
            return;
        }
        if self.vault_busy {
            return;
        }

        if self.busy.contains_key(&id) {
            return;
        }
        let text = self.composer.read(cx).value().to_string();
        if self.selection != Selection::Room(id) {
            return;
        }
        if !group_text_has_explicit_recipient(&text)
            && self
                .group_recipients
                .as_ref()
                .is_some_and(|selection| !selection.matches(&self.data, id))
        {
            self.group_recipients = None;
            self.status = "Group targets changed. Choose recipients again; draft preserved.".into();
            cx.notify();
            return;
        }
        let result = (|| -> conclave::Result<()> {
            let targets =
                composer_group_targets(&self.data, id, &text, self.group_recipients.as_ref())?;
            for target in &targets {
                self.data
                    .active_account(*target, conclave::active_route::RouteUse::Group(id))?;
                if self.busy.contains_key(target) {
                    return Err(Error::Conflict);
                }
            }
            let mut next = self.data.clone();
            next.rooms
                .iter_mut()
                .find(|r| r.id == id)
                .ok_or(Error::NotFound)?
                .submit(text, &targets)?;
            self.store.save(&next)?;
            self.data = next;
            Ok(())
        })();
        if let Err(e) = result {
            self.status = e.to_string();
            cx.notify();
            return;
        }
        self.restored_draft = None;
        self.composer.update(cx, |i, cx| i.set_value("", w, cx));
        self.group_recipients = None;
        self.set_group_watch(Some((id, 0, 0, Id::new_v4())));
        self.drive_room(id, cx);
    }
    fn set_group_watch(&mut self, next: Option<(Id, u64, usize, Id)>) {
        cancel_superseded_group_observations(&self.group_observation_leases, next);
        let next_scope = next.map(|(room, _, _, generation)| (room, generation));
        if self.group_bell_watch() != next_scope {
            self.clear_group_bell();
        }
        self.group_observed_unread.set_watch(next_scope);
        self.group_watch = next;
    }
    /// Only the selected owning group is observed; no separate DM route.
    fn group_watch_tick(&mut self, cx: &mut Context<Self>) {
        let Some((room, due, offset, generation)) = self.group_watch else {
            return;
        };
        if self.selection != Selection::Room(room) {
            self.set_group_watch(None);
            return;
        }
        let now = conclave::now_ms();
        if self.vault_busy || now < due {
            return;
        }
        let Some(r) = self.data.rooms.iter().find(|r| r.id == room) else {
            self.set_group_watch(None);
            return;
        };
        let members: Vec<_> = r
            .members
            .iter()
            .copied()
            .filter(|member| {
                !self.dot_challenge_holds.blocks_automatic(*member)
                    && self
                        .data
                        .account(*member)
                        .is_ok_and(|a| a.provider == Provider::Dot)
            })
            .collect();
        if members.is_empty() {
            self.set_group_watch(Some((room, now.saturating_add(10_000), 0, generation)));
            return;
        }
        let count = members.len().min(4);
        self.set_group_watch(Some((
            room,
            now.saturating_add(10_000),
            (offset + count) % members.len(),
            generation,
        )));
        for i in 0..count {
            self.refresh_group_dot_member(
                room,
                members[(offset + i) % members.len()],
                generation,
                cx,
            );
        }
    }
    fn toggle_group_watch(&mut self, room: Id, cx: &mut Context<Self>) {
        if self.group_text_reference_active()
            || self.room_note_prompt_dialog.is_some()
            || self.group_preview_dialog.is_some()
            || self.group_queue_resume_dialog.is_some()
        {
            return;
        }
        if self.group_watch.is_some_and(|(id, _, _, _)| id == room) {
            self.set_group_watch(None);
            self.status = "Group observation stopped (read only).".into();
        } else {
            self.set_group_watch(Some((room, 0, 0, Id::new_v4())));
            self.group_watch_tick(cx);
            self.status = "Observing Dot members in this group (read only).".into();
        }
        cx.notify();
    }
    fn refresh_group_dot_member(
        &mut self,
        room: Id,
        member: Id,
        generation: Id,
        cx: &mut Context<Self>,
    ) {
        if self.dot_challenge_holds.blocks_automatic(member)
            || self.selection != Selection::Room(room)
            || self.vault_busy
            || self.busy.contains_key(&room)
            || self.busy.contains_key(&member)
            || self.group_observation_leases.contains_key(&member)
            || !self
                .group_watch
                .is_some_and(|(id, _, _, g)| id == room && g == generation)
            || !self.credentials.contains(member)
        {
            return;
        }
        let prefer_anchor = !self.group_overlap.contains(&member);
        let (scope, credential) = match conclave::dot_history_cursor::GroupHistoryScope::capture(
            &self.data,
            &self.credentials,
            room,
            member,
            prefer_anchor,
        ) {
            Ok(scope) => scope,
            Err(e) => {
                self.group_observed_unread
                    .discard_member_baseline(room, member, generation);
                self.group_history_gaps
                    .insert(member, format!("Group observation blocked: {e}"));
                cx.notify();
                return;
            }
        };
        self.group_overlap.remove(&member);
        let a = scope.account().clone();
        let after = scope.after().map(str::to_owned);
        let global_notice = self.capture_group_global_notice(room, generation);
        let unread_scan = conclave::group_observed_unread::ScanPin::capture(
            &self.data,
            &self.credentials,
            room,
            member,
            generation,
            &conclave::group_observed_unread::ScanBoundary {
                anchor: scope.after(),
                started_ms: conclave::now_ms(),
                normal: prefer_anchor,
            },
        )
        .ok();
        if unread_scan.is_none() {
            self.group_observed_unread
                .discard_member_baseline(room, member, generation);
        }
        let Ok(challenge_pin) = conclave::active_route::WorkerRoutePin::capture(
            &self.data,
            &self.credentials,
            member,
            conclave::active_route::RouteUse::Group(room),
        ) else {
            return;
        };
        let flag = challenge_pin.cancellation();
        self.busy.insert(member, flag.clone());
        self.group_observation_leases.insert(
            member,
            GroupObservationLease {
                room,
                generation,
                flag: flag.clone(),
            },
        );
        let challenge_view =
            dot_challenge_hold::ObservationChallengeViewPin::capture(self, Selection::Room(room));
        let worker_flag = flag.clone();
        let task = cx.background_executor().spawn(async move {
            Adapter::for_account(&a)?.dot_history_catch_up(
                &a,
                &credential,
                after.as_deref(),
                &worker_flag,
            )
        });
        cx.spawn(async move|weak,cx|{
            let result=task.await;
            let _=weak.update(cx,|this,cx|{
                if !this.group_observation_leases.get(&member).is_some_and(|lease|lease.matches(room,generation,&flag)){return;}
                this.group_observation_leases.remove(&member);
                if !this.busy.get(&member).is_some_and(|current|Arc::ptr_eq(current,&flag)){return;}
                let callback_current=!flag.load(Ordering::Acquire) && this.selection==Selection::Room(room) && this.group_watch.is_some_and(|(id,_,_,g)|id==room&&g==generation);
                let marker=matches!(&result,Err(Error::DotChallenge));
                if callback_current && marker {
                    this.record_observation_challenge(&challenge_pin,&flag,&Error::DotChallenge,&challenge_view);
                }
                this.busy.remove(&member);
                if !callback_current || marker {this.group_observed_unread.discard_member_baseline(room,member,generation);cx.notify();return;}
                let merged=(||->conclave::Result<_>{
                    let mut next=this.data.clone();
                    let scan=result?;
                    let report=scan.report().clone();
                    let observed_ids=scan.observed_ids().clone();
                    let sampled_ms=conclave::now_ms();
                    let batch=scan.merge_group(&mut next,&this.credentials,&scope,sampled_ms)?;
                    let pending=batch.pending;
                    let changed=pending.merged;
                    let changed_state=changed.history.added>0||changed.history.updated>0||changed.group.added>0||changed.group.updated>0||pending.newly_pending>0||pending.promoted>0||pending.retired>0;
                    this.commit_group_observation(
                        next, changed_state,
                        unread_scan.as_ref().map(|pin|group_notice_ui::GroupPollEvidence::new(pin,&report,&observed_ids,sampled_ms).with_global(global_notice.as_ref())),
                        cx,
                    )?;
                    Ok((batch,report))
                })();
                match merged{
                    Ok((batch,report))=>{
                        let count=batch.pending.merged;
                        let mut details=Vec::new();
                        if !report.gaps.is_empty(){
                            details.push(format!("History window incomplete: {:?}",report.gaps));
                            if report.has_more && scope.after().is_some(){this.group_overlap.insert(member);}
                        }
                        if batch.pending.pending_in_epoch>0 {details.push(format!("{} source observations await reliable ordering",batch.pending.pending_in_epoch));}
                        if batch.unknown_unanchored>0 {details.push(format!("{} timestamp-less observations without an accepted anchor",batch.unknown_unanchored));}
                        if !details.is_empty(){
                            this.group_history_gaps.insert(member,details.join(" • "));
                            this.status=format!("Group observation: {} pages, {} new, {} updated; ordering gaps remain.",report.pages,count.group.added,count.group.updated);
                        }else if count.group.added>0||count.group.updated>0{
                            this.status=format!("Group observation: {} pages, {} new, {} updated; remote messages, not inferred turn replies.",report.pages,count.group.added,count.group.updated);
                        }
                    },
                    Err(e)=>{
                        this.status=format!("Group member observation stopped: {e}");this.set_group_watch(None);
                    },
                }
                cx.notify();
            });
        }).detach();
    }
    fn drive_dot_room(&mut self, id: Id, member: Id, cx: &mut Context<Self>) {
        if self.dot_challenge_holds.blocks_automatic(member) {
            self.status = "This Dot member is paused for manual verification. The reviewed queue remains unsent.".into();
            cx.notify();
            return;
        }
        if self.busy.contains_key(&id) || self.busy.contains_key(&member) {
            return;
        }
        let front = {
            let mut rooms = self.data.rooms.iter().filter(|room| room.id == id);
            let first = rooms.next();
            first
                .filter(|_| rooms.next().is_none())
                .and_then(|room| room.queue.front())
                .filter(|turn| turn.member == member && id != member)
                .map(|turn| turn.id)
        };
        let Some(front) = front else {
            self.status = "Group Dot target changed; nothing sent.".into();
            cx.notify();
            return;
        };
        let Ok(challenge_pin) = conclave::active_route::WorkerRoutePin::capture(
            &self.data,
            &self.credentials,
            member,
            conclave::active_route::RouteUse::Group(id),
        ) else {
            return;
        };
        let Ok(Some(secret)) = challenge_pin.credential(&self.data, &self.credentials) else {
            self.status = "Group Dot dispatch not sent: missing current credential.".into();
            cx.notify();
            return;
        };
        let view_scope = (
            self.profile_switch_route_generation,
            self.app_settings_scope_generation,
        );
        let dispatch = match self.store.claim_dot_room_turn(&mut self.data, id, true) {
            Ok(Some(d)) => d,
            Ok(None) => {
                cx.notify();
                return;
            }
            Err(e) => {
                self.status = format!("Group Dot dispatch not sent: {e}");
                cx.notify();
                return;
            }
        };
        if dispatch.room() != id
            || dispatch.account() != challenge_pin.account()
            || dispatch.turn() != front
        {
            // An inconsistent durable claim must never use another
            // account's credential. Preserve it for normal local recovery.
            self.status =
                "Group Dot durable claim changed; nothing sent. Recovery is required; no retry."
                    .into();
            cx.notify();
            return;
        }
        let flag = challenge_pin.cancellation();
        self.busy.insert(id, flag.clone());
        self.busy.insert(member, flag.clone());
        self.status = "Sending exact group prompt to Dot…".into();
        cx.notify();
        let worker_flag = flag.clone();
        let task = cx
            .background_executor()
            .spawn(async move { dispatch.send(Some(secret.as_str()), &worker_flag) });
        cx.spawn(async move |weak, cx| {
            let completion = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.finish_dot_room_worker(id, member, &challenge_pin, view_scope, completion, cx);
            });
        })
        .detach();
    }
    fn dispatch_painted_group_target(
        &mut self,
        pin: &GroupNextTurnPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.group_forward_action_visible(pin.room, w, cx)
            || self.vault_busy
            || self.busy.contains_key(&pin.room)
            || self.busy.contains_key(&pin.turn.member)
            || !pin.current(&self.data, &self.credentials)
        {
            self.status="Queued target changed or is unavailable; review the current group queue. Nothing sent.".into();
            cx.notify();
            return;
        }
        self.drive_room(pin.room, cx);
    }
    fn drive_room(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.busy.contains_key(&id) {
            return;
        }
        let Some(member) = self
            .data
            .rooms
            .iter()
            .find(|r| r.id == id)
            .and_then(|r| r.queue.front())
            .map(|t| t.member)
        else {
            return;
        };
        if self.data.require_group_owner(id, member).is_err() || self.busy.contains_key(&member) {
            self.status = "Group ownership conflict or member busy.".into();
            cx.notify();
            return;
        }
        if self
            .data
            .account(member)
            .is_ok_and(|a| a.provider == Provider::Dot)
        {
            self.drive_dot_room(id, member, cx);
            return;
        }
        let secret = self.credentials.get(member);
        let dispatch = match self.store.claim_sync_room_turn(&mut self.data, id) {
            Ok(Some(dispatch)) => dispatch,
            Ok(None) => {
                cx.notify();
                return;
            }
            Err(e) => {
                self.status = format!("Group dispatch not sent: {e}");
                cx.notify();
                return;
            }
        };
        let flag = Arc::new(AtomicBool::new(false));
        self.busy.insert(id, flag.clone());
        self.busy.insert(member, flag.clone());
        self.status = "Group • sending exact claimed turn".into();
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { dispatch.send(secret.as_ref().map(|s| s.as_str()), &flag) });
        cx.spawn(async move |weak, cx| {
            let completion = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.busy.remove(&id);
                this.busy.remove(&member);
                let result = this
                    .store
                    .finish_sync_room_dispatch(&mut this.data, completion);
                let advance = result.is_ok();
                this.status = match result {
                    Ok(name) => format!("Room • {name} completed"),
                    Err(e) => format!("Group completion not confirmed: {e}. No retry."),
                };
                cx.notify();
                if advance {
                    this.drive_room(id, cx);
                }
            });
        })
        .detach();
    }
    fn stop(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.native.has_job_for(id) {
            self.status="Native worker is separate from Calpico. Open its exact Native turn to request stop.".into();
            cx.notify();
            return;
        }
        if let Some(flag) = self.busy.get(&id) {
            flag.store(true, Ordering::Release);
        }
        if let Some(run) = self.hermes_runs.get(&id).cloned()
            && let Ok(a) = self.data.account(id).cloned()
        {
            let secret = self.credentials.get(id);
            let task = cx.background_executor().spawn(async move {
                Adapter::for_account(&a)?.hermes_stop(&a, secret.as_ref().map(|s| s.as_str()), &run)
            });
            cx.spawn(async move |weak, cx| {
                let result = task.await;
                let _ = weak.update(cx, |this, cx| {
                    this.status = match result {
                        Ok(()) => "Hermes confirmed remote stop".into(),
                        Err(e) => format!("Remote stop not confirmed: {e}"),
                    };
                    cx.notify()
                });
            })
            .detach();
        }
        if self.data.rooms.iter().any(|r| r.id == id) {
            self.set_group_watch(None);
            if let Some(room) = self.data.rooms.iter_mut().find(|r| r.id == id) {
                room.stop();
            }
            self.save();
        }
        self.status =
            "Stopped locally. A previously submitted remote request may still finish.".into();
        cx.notify();
    }
    fn mcp_add(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let name = self.mcp_name.read(cx).value().to_string();
        let endpoint = self.mcp_endpoint.read(cx).value().to_string();
        match McpServer::new(&name, &endpoint) {
            Ok(s) => {
                if self.data.mcp_servers.len() >= 64 {
                    self.status = "MCP server limit".into();
                } else {
                    self.mcp_selected = Some(s.id);
                    self.data.mcp_servers.push(s);
                    self.mcp_name.update(cx, |i, cx| i.set_value("", w, cx));
                    self.mcp_endpoint.update(cx, |i, cx| i.set_value("", w, cx));
                    self.save();
                    self.status = "MCP server added; connect explicitly".into();
                }
            }
            Err(e) => self.status = e.to_string(),
        }
        cx.notify();
    }
    fn mcp_scope_ok(&self) -> bool {
        self.selection == Selection::Mcp
            && !self.app_settings_open
            && !self.adding
            && !self.room_creating
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.saved_document.is_none()
    }
    fn mcp_action_visible(&self, w: &mut Window, cx: &mut App) -> bool {
        use gpui_kit::component::WindowExt as _;
        self.mcp_scope_ok() && !w.has_active_dialog(cx) && !w.has_active_sheet(cx)
    }
    fn mcp_call_context(&self, id: Id, name: &str) -> Option<(&McpSession, &McpTool)> {
        if !self.mcp_scope_ok() || self.mcp_selected != Some(id) || self.busy.contains_key(&id) {
            return None;
        }
        let session = self.mcp_sessions.get(&id)?;
        let mut servers = self.data.mcp_servers.iter().filter(|s| s.id == id);
        if servers.next() != Some(session.server()) || servers.next().is_some() {
            return None;
        }
        let mut tools = self.mcp_tools.get(&id)?.iter().filter(|t| t.name() == name);
        let tool = tools.next()?;
        if tools.next().is_some() {
            return None;
        }
        Some((session, tool))
    }
    fn mcp_review_current(&self, review: &conclave::mcp::CallReview, cx: &App) -> bool {
        self.mcp_tool.as_deref() == Some(review.tool().name())
            && self
                .mcp_call_context(review.server().id, review.tool().name())
                .is_some_and(|(session, tool)| {
                    review.current(session, tool, self.mcp_args.read(cx).value().as_ref())
                })
    }
    fn mcp_connect(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if !self.mcp_action_visible(w, cx)
            || self.mcp_selected != Some(id)
            || self.busy.contains_key(&id)
        {
            return;
        }
        let Some(server) = self.data.mcp_servers.iter().find(|s| s.id == id).cloned() else {
            return;
        };
        // A reconnect is a new local generation, even if the server returns
        // the same protocol session ID. Old review and tool list are retired.
        self.mcp_preview = None;
        self.mcp_tool = None;
        self.mcp_sessions.remove(&id);
        self.mcp_tools.remove(&id);
        let flag = Arc::new(AtomicBool::new(false));
        self.busy.insert(id, flag.clone());
        self.status = "Connecting MCP and listing tools…".into();
        cx.notify();
        let expected = server.clone();
        let task = cx.background_executor().spawn(async move {
            let session = McpSession::connect(server)?;
            let tools = session.list_tools()?;
            Ok::<_, Error>((session, tools))
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                if !this
                    .busy
                    .get(&id)
                    .is_some_and(|current| Arc::ptr_eq(current, &flag))
                {
                    return;
                }
                this.busy.remove(&id);
                if flag.load(Ordering::Acquire)
                    || !this.data.mcp_servers.iter().any(|s| s == &expected)
                {
                    cx.notify();
                    return;
                }
                match result {
                    Ok((session, tools)) => {
                        this.status = format!("MCP: {} tools available", tools.len());
                        this.mcp_sessions.insert(id, session);
                        this.mcp_tools.insert(id, tools);
                    }
                    Err(e) => this.status = e.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn mcp_choose_tool(
        &mut self,
        id: Id,
        painted: &conclave::mcp::ToolPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.mcp_action_visible(w, cx)
            || !self
                .mcp_call_context(id, painted.name())
                .is_some_and(|(s, t)| painted.current(s, t))
        {
            return;
        }
        self.mcp_tool = Some(painted.name().to_owned());
        self.mcp_preview = None;
        cx.notify();
    }
    fn mcp_prepare(
        &mut self,
        id: Id,
        painted: &conclave::mcp::ToolPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.mcp_action_visible(w, cx) || self.mcp_tool.as_deref() != Some(painted.name()) {
            return;
        }
        let result = (|| -> conclave::Result<_> {
            let (session, tool) = self
                .mcp_call_context(id, painted.name())
                .ok_or(Error::Conflict)?;
            if !painted.current(session, tool) {
                return Err(Error::Conflict);
            }
            conclave::mcp::CallReview::prepare(
                session,
                tool,
                self.mcp_args.read(cx).value().as_ref(),
            )
        })();
        match result {
            Ok(review) => {
                self.mcp_preview = Some(review);
                self.status = "Review exact server, tool and arguments, then approve once".into();
            }
            Err(e) => self.status = format!("MCP review unavailable: {e}. Nothing run."),
        }
        cx.notify();
    }
    fn mcp_execute(&mut self, review_id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if !self.mcp_action_visible(w, cx)
            || !self.mcp_preview.as_ref().is_some_and(|review| {
                review.id() == review_id && self.mcp_review_current(review, cx)
            })
        {
            self.status = "MCP review changed or unavailable. Review again; nothing run.".into();
            cx.notify();
            return;
        }
        let review = self.mcp_preview.take().unwrap();
        let id = review.server().id;
        let Some((session, tool)) = self.mcp_call_context(id, review.tool().name()) else {
            return;
        };
        let session = session.clone();
        let generation = session.generation();
        let approved = match review.approve(
            &session,
            tool,
            self.mcp_args.read(cx).value().as_ref(),
            true,
        ) {
            Ok(approved) => approved,
            Err(e) => {
                self.status = e.to_string();
                cx.notify();
                return;
            }
        };
        let flag = Arc::new(AtomicBool::new(false));
        self.busy.insert(id, flag.clone());
        self.status = "Approved once • invoking MCP tool".into();
        self.mcp_result.clear();
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { session.call(approved) });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                if !this
                    .busy
                    .get(&id)
                    .is_some_and(|current| Arc::ptr_eq(current, &flag))
                {
                    return;
                }
                this.busy.remove(&id);
                if flag.load(Ordering::Acquire)
                    || this.mcp_selected != Some(id)
                    || !this
                        .mcp_sessions
                        .get(&id)
                        .is_some_and(|s| s.generation() == generation)
                {
                    cx.notify();
                    return;
                }
                match result {
                    Ok(v) => {
                        this.mcp_result = serde_json::to_string_pretty(&v).unwrap_or_default();
                        this.status =
                            "MCP result received; not automatically sent to any agent".into();
                    }
                    Err(e) => this.status = e.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn mcp_deny(&mut self, review_id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if self.mcp_action_visible(w, cx)
            && self
                .mcp_preview
                .as_ref()
                .is_some_and(|r| r.id() == review_id)
        {
            self.mcp_preview = None;
            cx.notify();
        }
    }
    fn mcp_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.mcp_selected;
        let mut panel=v_flex().size_full().p_6().gap_3().child(div().text_xl().font_weight(FontWeight::BOLD).child("MCP Workspace")).child(div().text_sm().text_color(cx.theme().muted_foreground).child("Explicit loopback Streamable HTTP servers. Every tool invocation requires an exact one-time approval.")).child(Input::new(&self.mcp_name)).child(Input::new(&self.mcp_endpoint)).child(h_flex().gap_2().flex_wrap()
            .child(Button::new("mcp-add").primary().label("Add MCP server").on_click(cx.listener(|this,_,w,cx|this.mcp_add(w,cx))))
            .child(Button::new("mcp-import-open").label("Import MCP JSON").on_click(cx.listener(|this,_,w,cx|this.open_mcp_import_dialog(w,cx)))))
        .child(h_flex().gap_2().children(self.data.mcp_servers.iter().map(|s|{let id=s.id;Button::new(SharedString::from(format!("mcp-{id}"))).label(s.name.clone()).when(selected==Some(id),|b|b.primary()).on_click(cx.listener(move|this,_,_,cx|{this.mcp_selected=Some(id);this.mcp_tool=None;this.mcp_preview=None;cx.notify()}))})));
        if let Some(id) = selected {
            panel = panel.child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        Button::new("mcp-connect")
                            .label("Connect / list tools")
                            .disabled(self.busy.contains_key(&id))
                            .on_click(
                                cx.listener(move |this, _, w, cx| this.mcp_connect(id, w, cx)),
                            ),
                    )
                    .when_some(self.mcp_remove_button(id, cx), |row, button| {
                        row.child(button)
                    }),
            );
            if let Some(tools) = self
                .mcp_tools
                .get(&id)
                .filter(|_| self.mcp_sessions.contains_key(&id))
            {
                panel = panel.child(
                    div()
                        .id("mcp-tool-list")
                        .max_h(px(180.))
                        .overflow_y_scroll()
                        .child(v_flex().gap_2().children(tools.iter().map(|t| {
                            let name = t.name().to_owned();
                            let painted = t.pin();
                            let selected = self.mcp_tool.as_ref() == Some(&name);
                            v_flex()
                                .child(
                                    Button::new(SharedString::from(format!("mcp-tool-{name}")))
                                        .label(name.clone())
                                        .when(selected, |b| b.primary())
                                        .on_click(cx.listener(move |this, _, w, cx| {
                                            this.mcp_choose_tool(id, &painted, w, cx);
                                        })),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(t.description().to_owned()),
                                )
                        }))),
                )
            }
            if let Some((_, tool)) = self
                .mcp_tool
                .as_deref()
                .and_then(|name| self.mcp_call_context(id, name))
            {
                let name = tool.name().to_owned();
                let painted = tool.pin();
                panel = panel
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("Tool: {name}")),
                    )
                    .child(Input::new(&self.mcp_args))
                    .child(Button::new("mcp-prepare").label("Prepare call").on_click(
                        cx.listener(move |this, _, w, cx| this.mcp_prepare(id, &painted, w, cx)),
                    ));
            }
            if let Some(review) = self
                .mcp_preview
                .as_ref()
                .filter(|review| review.server().id == id)
            {
                let review_id = review.id();
                let current = self.mcp_review_current(review, cx);
                panel = panel.child(
                    v_flex()
                        .border_1()
                        .border_color(cx.theme().primary)
                        .rounded_lg()
                        .p_3()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("Approve once: {}", review.tool().name())),
                        )
                        .child(div().text_xs().child(format!(
                            "Server: {} — {}",
                            review.server().name,
                            review.server().endpoint
                        )))
                        .child(
                            div()
                                .text_xs()
                                .child(review.tool().description().to_owned()),
                        )
                        .child(
                            div()
                                .id("mcp-reviewed-content")
                                .max_h(rems(8.))
                                .overflow_y_scroll()
                                .child(
                                    div()
                                        .text_xs()
                                        .child(format!("Input schema: {}", review.tool().schema())),
                                )
                                .child(div().text_sm().child(review.arguments().to_string())),
                        )
                        .when(!current, |p| {
                            p.child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child("Review changed; prepare again before running."),
                            )
                        })
                        .child(
                            h_flex()
                                .gap_2()
                                .child(
                                    Button::new("mcp-confirm")
                                        .primary()
                                        .label("Approve once & run")
                                        .disabled(!current)
                                        .on_click(cx.listener(move |this, _, w, cx| {
                                            this.mcp_execute(review_id, w, cx)
                                        })),
                                )
                                .child(Button::new("mcp-deny").label("Cancel").on_click(
                                    cx.listener(move |this, _, w, cx| {
                                        this.mcp_deny(review_id, w, cx);
                                    }),
                                )),
                        ),
                );
            }
        }
        panel.child(
            div()
                .id("mcp-result")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(div().text_sm().child(self.mcp_result.clone())),
        )
    }
    fn transcript_export_scope_ok(&self, scope: &TranscriptExportScope) -> bool {
        self.workbench_tool_route_ok(WorkbenchPage::Export, scope.selection())
            && scope.matches(&self.data, self.selection)
    }
    fn transcript_export_dialog_scope(
        &self,
        mode: TranscriptExportMode,
    ) -> Option<&TranscriptExportScope> {
        let (scope, active_mode) = self.transcript_export.as_ref()?;
        (*active_mode == mode && self.transcript_export_scope_ok(scope)).then_some(scope)
    }
    fn transcript_export_button(
        &self,
        id: Id,
        room: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        use gpui_kit::component::{
            IconName,
            menu::{DropdownMenu as _, PopupMenuItem},
        };
        let selection = if room {
            Selection::Room(id)
        } else {
            Selection::Account(id)
        };
        let scope = TranscriptExportScope::capture(&self.data, selection)
            .ok()
            .filter(|scope| self.transcript_export_scope_ok(scope));
        let owner = cx.weak_entity();
        Button::new("workbench-export")
            .icon(IconName::FileText)
            .ghost()
            .rounded_full()
            .w(rems(2.))
            .h(rems(2.))
            .tooltip("Export transcript")
            .accessibility_label("Export transcript")
            .disabled(scope.is_none())
            .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                let markdown_scope = scope.clone();
                let markdown_owner = owner.clone();
                let json_scope = scope.clone();
                let json_owner = owner.clone();
                let copy_scope = scope.clone();
                let copy_owner = owner.clone();
                let html_scope = scope.clone();
                let html_owner = owner.clone();
                menu.item(
                    PopupMenuItem::new("Export as Markdown (.md)")
                        .icon(IconName::FileText)
                        .on_click(move |_, w, app| {
                            if let (Some(entity), Some(scope)) =
                                (markdown_owner.upgrade(), markdown_scope.clone())
                            {
                                entity.update(app, |view, cx| {
                                    view.open_transcript_export(
                                        scope,
                                        TranscriptExportMode::Markdown,
                                        w,
                                        cx,
                                    )
                                });
                            }
                        }),
                )
                .item(
                    PopupMenuItem::new("Export as JSON (.json)")
                        .icon(IconName::FileText)
                        .on_click(move |_, w, app| {
                            if let (Some(entity), Some(scope)) =
                                (json_owner.upgrade(), json_scope.clone())
                            {
                                entity.update(app, |view, cx| {
                                    view.open_transcript_export(
                                        scope,
                                        TranscriptExportMode::Json,
                                        w,
                                        cx,
                                    )
                                });
                            }
                        }),
                )
                .item(
                    PopupMenuItem::new("Copy as Markdown")
                        .icon(IconName::Copy)
                        .on_click(move |_, _, app| {
                            if let (Some(entity), Some(scope)) =
                                (copy_owner.upgrade(), copy_scope.as_ref())
                            {
                                entity.update(app, |view, cx| view.copy_export(scope, false, cx));
                            }
                        }),
                )
                .separator()
                .item(
                    PopupMenuItem::new("Review private HTML export")
                        .icon(IconName::FileText)
                        .on_click(move |_, w, app| {
                            if let (Some(entity), Some(scope)) =
                                (html_owner.upgrade(), html_scope.clone())
                            {
                                entity.update(app, |view, cx| {
                                    view.open_transcript_export(
                                        scope,
                                        TranscriptExportMode::Html,
                                        w,
                                        cx,
                                    )
                                });
                            }
                        }),
                )
            })
    }
    fn open_transcript_export(
        &mut self,
        scope: TranscriptExportScope,
        mode: TranscriptExportMode,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.transcript_export_scope_ok(&scope) {
            self.status = "Export target changed. Open its menu again.".into();
            cx.notify();
            return;
        }
        if self.workbench_tool.is_some() {
            self.close_workbench_tool(w, cx);
        }
        self.retire_transcript_export_chooser();
        self.export_path.update(cx, |input, cx| {
            input.set_value("", w, cx);
            input.set_placeholder(mode.path_placeholder(), w, cx);
        });
        self.export_path_observed.clear();
        self.html_export_review = None;
        self.json_export_review = None;
        self.transcript_export = Some((scope, mode));
        self.open_workbench_tool(WorkbenchPage::Export, w, cx);
    }
    fn retire_transcript_export_chooser(&mut self) {
        self.transcript_export_chooser = None;
        self.transcript_export_chooser_status = None;
        self.export_path_generation = Id::new_v4();
    }
    fn transcript_export_path_edited(&mut self, current: String) {
        self.export_path_observed = current;
        self.export_path_generation = Id::new_v4();
        if self.transcript_export_chooser.take().is_some() {
            self.transcript_export_chooser_status = Some("Destination changed. Nothing saved.");
        } else if self.transcript_export_chooser_status
            != Some("Destination changed. Nothing saved.")
        {
            self.transcript_export_chooser_status = None;
        }
    }
    fn choose_transcript_export_destination(
        &mut self,
        mode: TranscriptExportMode,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((handle, selection, WorkbenchPage::Export)) = self.workbench_tool else {
            return;
        };
        if self.transcript_export_chooser.is_some()
            || self.export_path.read(cx).value().as_ref() != self.export_path_observed
        {
            return;
        }
        let Some(scope) = self.transcript_export_dialog_scope(mode).cloned() else {
            return;
        };
        if scope.selection() != selection {
            return;
        }
        let Some(owner) = TranscriptExportOwnerPin::capture(&self.data, &scope) else {
            return;
        };
        let Some(dirs) = directories::BaseDirs::new() else {
            self.transcript_export_chooser_status =
                Some("No local home directory for the system Save chooser. Nothing saved.");
            cx.notify();
            return;
        };
        // A newly requested destination cannot reuse a previously reviewed
        // output, even if the system chooser is cancelled.
        self.html_export_review = None;
        self.json_export_review = None;
        let pin = TranscriptExportChooser {
            token: Id::new_v4(),
            handle,
            scope,
            mode,
            owner,
            route_generation: self.profile_switch_route_generation,
            settings_generation: self.app_settings_scope_generation,
            path_generation: self.export_path_generation,
            path: self.export_path_observed.clone(),
        };
        self.transcript_export_chooser = Some(pin.clone());
        self.transcript_export_chooser_status = Some("Choose a new local file. Nothing saved.");
        let response = cx.prompt_for_new_path(dirs.home_dir(), Some(mode.suggested_filename()));
        cx.notify();
        cx.spawn_in(w, async move |weak, cx| {
            let result = match response.await {
                Ok(Ok(path)) => Ok(path),
                _ => Err(()),
            };
            let _ = weak.update_in(cx, |view, w, cx| {
                view.finish_transcript_export_destination(&pin, result, w, cx);
            });
        })
        .detach();
    }
    fn finish_transcript_export_destination(
        &mut self,
        pin: &TranscriptExportChooser,
        result: std::result::Result<Option<std::path::PathBuf>, ()>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.transcript_export_chooser.as_ref() != Some(pin) {
            return;
        }
        let current = self.workbench_tool
            == Some((pin.handle, pin.scope.selection(), WorkbenchPage::Export))
            && self.transcript_export_dialog_scope(pin.mode) == Some(&pin.scope)
            && TranscriptExportOwnerPin::capture(&self.data, &pin.scope).as_ref()
                == Some(&pin.owner)
            && self.profile_switch_route_generation == pin.route_generation
            && self.app_settings_scope_generation == pin.settings_generation
            && self.export_path_generation == pin.path_generation
            && self.export_path_observed == pin.path
            && self.export_path.read(cx).value().as_ref() == pin.path;
        self.transcript_export_chooser = None;
        self.export_path_generation = Id::new_v4();
        if !current {
            self.transcript_export_chooser_status =
                Some("Conversation or destination changed. Nothing saved.");
            cx.notify();
            return;
        }
        self.transcript_export_chooser_status = Some(match result {
            Ok(Some(path)) if path.is_absolute() && path.file_name().is_some() => {
                if let Some(value) = path
                    .to_str()
                    .filter(|s| s.len() <= 4096 && !s.chars().any(char::is_control))
                {
                    self.export_path
                        .update(cx, |input, cx| input.set_value(value, w, cx));
                    if self.export_path.read(cx).value().as_ref() == value {
                        self.export_path_observed = value.to_owned();
                        "Destination selected. Nothing saved."
                    } else {
                        self.export_path
                            .update(cx, |input, cx| input.set_value(&pin.path, w, cx));
                        self.export_path_observed = self.export_path.read(cx).value().to_string();
                        "Choose a path that can be represented exactly. Nothing saved."
                    }
                } else {
                    "Choose a path that can be represented exactly. Nothing saved."
                }
            }
            Ok(Some(_)) => "Choose an absolute local file path. Nothing saved.",
            Ok(None) => "Save chooser cancelled. Nothing saved.",
            Err(()) => {
                #[cfg(target_os = "linux")]
                {
                    "System Save chooser unavailable. Check XDG desktop portal FileChooser support. Nothing saved."
                }
                #[cfg(not(target_os = "linux"))]
                {
                    "System Save chooser unavailable. Nothing saved."
                }
            }
        });
        cx.notify();
    }
    fn transcript_export_destination_fields(
        &self,
        mode: TranscriptExportMode,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let pending = self.transcript_export_chooser.is_some();
        v_flex()
            .gap_1()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .id("transcript-export-path")
                            .test_support()
                            .flex_1()
                            .min_w_0()
                            .child(
                                Input::new(&self.export_path)
                                    .aria_label("New absolute output path"),
                            ),
                    )
                    .child(
                        Button::new("transcript-export-choose-destination")
                            .small()
                            .label(if pending {
                                "Choosing…"
                            } else {
                                "Choose destination…"
                            })
                            .disabled(pending)
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.choose_transcript_export_destination(mode, w, cx)
                            })),
                    ),
            )
            .when_some(self.transcript_export_chooser_status, |panel, status| {
                panel.child(
                    div()
                        .id("transcript-export-chooser-status")
                        .test_support()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(status.test_text(status)),
                )
            })
    }
    fn prepare_json_export(&mut self, cx: &mut Context<Self>) {
        if self.transcript_export_chooser.is_some() {
            return;
        }
        let Some(scope) = self.transcript_export_dialog_scope(TranscriptExportMode::Json) else {
            self.json_export_review = None;
            self.status = "Export target changed. Open its menu again.".into();
            cx.notify();
            return;
        };
        let target = scope.html_target();
        let path = std::path::PathBuf::from(self.export_path.read(cx).value().to_string());
        match conclave::export_json::JsonExportReview::prepare(&self.data, target, &path) {
            Ok(review) => {
                self.json_export_review = Some(review);
                self.status = "Review exact local JSON export. Nothing saved or shared yet.".into();
            }
            Err(e) => {
                self.json_export_review = None;
                self.status = format!("JSON export preview unavailable: {e}");
            }
        }
        cx.notify();
    }
    fn confirm_json_export(&mut self, cx: &mut Context<Self>) {
        if self.transcript_export_chooser.is_some() {
            return;
        }
        let Some(review) = self.json_export_review.take() else {
            return;
        };
        let Some(scope) = self.transcript_export_dialog_scope(TranscriptExportMode::Json) else {
            self.status = "JSON export target/path changed. Review again.".into();
            cx.notify();
            return;
        };
        let target = scope.html_target();
        let path = std::path::PathBuf::from(self.export_path.read(cx).value().to_string());
        if target != review.summary().target || path != review.summary().destination {
            self.status = "JSON export target/path changed. Review again.".into();
            cx.notify();
            return;
        }
        self.status = match review.save(&self.data, &review.summary().approval_sha256) {
            Ok(()) => "Private JSON transcript saved locally. Nothing uploaded.".into(),
            Err(e) => format!("JSON export not saved: {e}. Review again."),
        };
        cx.notify();
    }
    fn prepare_html_export(&mut self, cx: &mut Context<Self>) {
        if self.transcript_export_chooser.is_some() {
            return;
        }
        let Some(scope) = self.transcript_export_dialog_scope(TranscriptExportMode::Html) else {
            self.html_export_review = None;
            self.status = "Export target changed. Open its menu again.".into();
            cx.notify();
            return;
        };
        let target = scope.html_target();
        let path = std::path::PathBuf::from(self.export_path.read(cx).value().to_string());
        match conclave::export_html::HtmlExportReview::prepare(&self.data, target, &path) {
            Ok(review) => {
                self.html_export_review = Some(review);
                self.status = "Review exact local HTML export. Nothing saved or shared yet.".into();
            }
            Err(e) => {
                self.html_export_review = None;
                self.status = format!("HTML export preview unavailable: {e}");
            }
        }
        cx.notify();
    }
    fn confirm_html_export(&mut self, cx: &mut Context<Self>) {
        if self.transcript_export_chooser.is_some() {
            return;
        }
        let Some(review) = self.html_export_review.take() else {
            return;
        };
        let Some(scope) = self.transcript_export_dialog_scope(TranscriptExportMode::Html) else {
            self.status = "HTML export target/path changed. Review again.".into();
            cx.notify();
            return;
        };
        let target = scope.html_target();
        let path = std::path::PathBuf::from(self.export_path.read(cx).value().to_string());
        if target != review.summary().target || path != review.summary().destination {
            self.status = "HTML export target/path changed. Review again.".into();
            cx.notify();
            return;
        }
        self.status = match review.save(&self.data, &review.summary().approval_sha256) {
            Ok(()) => "Private HTML transcript saved locally. Nothing uploaded.".into(),
            Err(e) => format!("HTML export not saved: {e}. Review again."),
        };
        cx.notify();
    }
    fn save_markdown_export(&mut self, cx: &mut Context<Self>) {
        if self.transcript_export_chooser.is_some() {
            return;
        }
        let Some(scope) = self
            .transcript_export_dialog_scope(TranscriptExportMode::Markdown)
            .cloned()
        else {
            self.status = "Export target changed. Open its menu again.".into();
            cx.notify();
            return;
        };
        self.copy_export(&scope, true, cx);
    }
    fn copy_export(&mut self, scope: &TranscriptExportScope, save: bool, cx: &mut Context<Self>) {
        if !self.transcript_export_scope_ok(scope) {
            self.status = "Export target changed. Open its menu again.".into();
            cx.notify();
            return;
        }
        let names = self
            .data
            .accounts
            .iter()
            .map(|a| (a.id, a.name.clone()))
            .collect();
        let result = match scope {
            TranscriptExportScope::Direct(account) => conclave::export::markdown_current(
                &self.data,
                scope.html_target(),
                &account.name,
                self.data.messages(account.id),
                &names,
            ),
            TranscriptExportScope::Group { id, .. } => self
                .data
                .rooms
                .iter()
                .find(|r| r.id == *id)
                .ok_or(Error::NotFound)
                .and_then(|r| {
                    conclave::export::markdown_current(
                        &self.data,
                        scope.html_target(),
                        &r.name,
                        &r.messages,
                        &names,
                    )
                }),
        };
        match result {
            Ok(markdown) => {
                if save {
                    let path =
                        std::path::PathBuf::from(self.export_path.read(cx).value().to_string());
                    self.status = if !path.is_absolute() {
                        "Export path must be absolute".into()
                    } else {
                        match conclave::export::write_new(&path, &markdown) {
                            Ok(()) => "Markdown exported (new file)".into(),
                            Err(e) => e.to_string(),
                        }
                    };
                } else {
                    cx.write_to_clipboard(ClipboardItem::new_string(markdown));
                    self.status = "Transcript copied as Markdown".into();
                }
            }
            Err(e) => self.status = e.to_string(),
        }
        cx.notify();
    }
    fn slack_connect(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.slack_worker.is_some() {
            return;
        }
        let app = self.slack_app.read(cx).value().to_string();
        let bot = self.slack_bot.read(cx).value().to_string();
        match conclave::slack::Tokens::new(app, bot) {
            Ok(tokens) => {
                self.slack_app.update(cx, |i, cx| i.set_value("", w, cx));
                self.slack_bot.update(cx, |i, cx| i.set_value("", w, cx));
                self.slack_worker = Some(conclave::slack::Worker::start(tokens));
                self.status = "Connecting Slack Socket Mode…".into();
            }
            Err(e) => self.status = e.to_string(),
        }
        cx.notify();
    }
    fn slack_poll(&mut self, cx: &mut Context<Self>) {
        use conclave::slack::{Route, WorkerEvent};
        for _ in 0..8 {
            let result = match self.slack_worker.as_ref() {
                Some(w) => w.poll(),
                None => return,
            };
            let event = match result {
                Ok(Some(e)) => e,
                Ok(None) => return,
                Err(e) => {
                    self.slack_worker = None;
                    self.slack_online = false;
                    self.slack_posting = false;
                    self.status = format!("Slack disconnected: {e}");
                    cx.notify();
                    return;
                }
            };
            match event {
                WorkerEvent::Connected { identity, decision } => {
                    let result = (|| -> conclave::Result<()> {
                        if self.slack_worker.as_ref().is_none_or(|w| w.stopping()) {
                            return Err(Error::Cancelled);
                        }
                        let mut next = self.data.clone();
                        next.slack.attach_identity(identity)?;
                        self.store.save(&next)?;
                        self.data = next;
                        Ok(())
                    })();
                    let accepted = result.is_ok() && self.slack_worker.is_some();
                    let _ = decision.try_send(accepted);
                    self.slack_online = accepted;
                    self.status = match result {
                        Ok(()) => "Slack connected • incoming review only".into(),
                        Err(e) => format!("Slack identity not saved: {e}"),
                    };
                }
                WorkerEvent::Delivery {
                    identity,
                    event,
                    decision,
                } => {
                    if !self.slack_online {
                        let _ = decision.try_send(false);
                        continue;
                    }
                    match self.store.ingest_slack(
                        &mut self.data,
                        &identity,
                        &event,
                        conclave::now_ms(),
                    ) {
                        Ok(route) => {
                            let _ = decision.try_send(true);
                            if route == Route::Stored {
                                self.status = "Slack message saved for review".into();
                            }
                        }
                        Err(e) => {
                            let _ = decision.try_send(false);
                            self.status = format!("Slack delivery not acknowledged: {e}");
                        }
                    }
                }
                WorkerEvent::Posted(result) => {
                    self.slack_posting = false;
                    self.status = match result {
                        Ok(()) => "Slack accepted reviewed reply".into(),
                        Err(e) => format!("Slack reply failed or ambiguous: {e}"),
                    };
                }
                WorkerEvent::Finished(result) => {
                    self.slack_worker = None;
                    self.slack_online = false;
                    self.slack_posting = false;
                    self.status = match result {
                        Ok(()) => "Slack disconnected".into(),
                        Err(e) => format!("Slack disconnected: {e}"),
                    };
                    cx.notify();
                    return;
                }
            }
            cx.notify();
        }
    }
    fn slack_bind(&mut self, cx: &mut Context<Self>) {
        if !self.slack_online || self.slack_posting {
            return;
        }
        let result = (|| -> conclave::Result<()> {
            let room = self
                .slack_room
                .ok_or(Error::Invalid("select a local room"))?;
            let channel = self.slack_channel.read(cx).value().to_string();
            let raw = self.slack_thread.read(cx).value().to_string();
            let thread = (!raw.trim().is_empty()).then_some(raw.trim());
            let mut next = self.data.clone();
            next.slack_bind(room, channel.trim(), thread)?;
            self.store.save(&next)?;
            self.data = next;
            Ok(())
        })();
        self.status = match result {
            Ok(()) => "Slack room binding saved".into(),
            Err(e) => e.to_string(),
        };
        cx.notify();
    }
    fn slack_unbind(&mut self, room: Id, cx: &mut Context<Self>) {
        if self.slack_posting {
            return;
        }
        let mut next = self.data.clone();
        next.slack.unbind(room);
        self.status = match self.store.save(&next) {
            Ok(()) => {
                self.data = next;
                "Slack binding removed".into()
            }
            Err(e) => e.to_string(),
        };
        cx.notify();
    }
    fn slack_load(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.slack_inbox.as_deref() else {
            return;
        };
        if !self.composer.read(cx).value().trim().is_empty() {
            self.status =
                "Clear or send the current composer draft before loading Slack text.".into();
            cx.notify();
            return;
        }
        match self.data.slack.current(id).cloned() {
            Ok(item) => {
                self.navigate(Selection::Room(item.room), w, cx);
                self.composer
                    .update(cx, |i, cx| i.set_value(item.text, w, cx));
                self.status = "Slack message loaded as draft. Review before Send.".into();
            }
            Err(e) => self.status = e.to_string(),
        }
        cx.notify();
    }
    fn slack_dismiss(&mut self, cx: &mut Context<Self>) {
        if self.slack_posting {
            return;
        }
        let Some(id) = self.slack_inbox.clone() else {
            return;
        };
        let mut next = self.data.clone();
        self.status = match next.slack.dismiss(&id).and_then(|_| self.store.save(&next)) {
            Ok(()) => {
                self.data = next;
                self.slack_inbox = None;
                "Slack inbox item dismissed; dedup receipt retained".into()
            }
            Err(e) => e.to_string(),
        };
        cx.notify();
    }
    fn slack_post(&mut self, cx: &mut Context<Self>) {
        if !self.slack_online || self.slack_posting {
            return;
        }
        let Some(id) = self.slack_inbox.as_deref() else {
            return;
        };
        let Some(worker) = &self.slack_worker else {
            return;
        };
        let text = self.slack_reply.read(cx).value().to_string();
        if self
            .slack_last_post
            .as_ref()
            .is_some_and(|(previous, body)| previous == id && body == &text)
        {
            self.status =
                "This exact reviewed reply was already submitted; edit before sending again."
                    .into();
            cx.notify();
            return;
        }
        self.status = match worker.post(self.data.slack.clone(), id, text.clone()) {
            Ok(()) => {
                self.slack_posting = true;
                self.slack_last_post = Some((id.to_owned(), text));
                "Posting reviewed Slack reply…".into()
            }
            Err(e) => e.to_string(),
        };
        cx.notify();
    }
    fn slack_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut view=v_flex().p_4().gap_3().size_full().min_h_0()
            .child(div().text_xl().font_weight(FontWeight::BOLD).child("Slack Socket Mode"))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Explicit App/Bot tokens, session only. Bound messages are saved before ACK. Incoming Slack text cannot automatically run agents."))
            .child(Input::new(&self.slack_app)).child(Input::new(&self.slack_bot))
            .child(h_flex().gap_2().child(Button::new("slack-connect").label("Connect").disabled(self.slack_worker.is_some()).on_click(cx.listener(|this,_,w,cx|this.slack_connect(w,cx))))
                .child(Button::new("slack-disconnect").label("Disconnect").disabled(self.slack_worker.is_none()).on_click(cx.listener(|this,_,_,cx|{if let Some(w)=&this.slack_worker{w.stop();}this.slack_online=false;this.status="Disconnect requested".into();cx.notify();}))))
            .child(div().text_sm().child(format!("{} • {} inbox items",if self.slack_online{"Online"}else{"Offline"},self.data.slack.inbox.len())))
            .child(div().text_xs().child("Bind a local room to an exact Slack channel/thread"))
            .child(div().id("slack-room-list").max_h(px(90.)).overflow_y_scroll().child(v_flex().gap_1().children(self.data.rooms.iter().map(|r|{
                let id=r.id;Button::new(SharedString::from(format!("slack-room-{id}"))).label(r.name.clone()).when(self.slack_room==Some(id),|b|b.primary()).disabled(self.slack_posting).on_click(cx.listener(move |this,_,_,cx|{this.slack_room=Some(id);cx.notify();}))
            }))))
            .child(h_flex().gap_2().child(div().flex_1().child(Input::new(&self.slack_channel))).child(div().flex_1().child(Input::new(&self.slack_thread))))
            .child(Button::new("slack-bind").label("Bind selected room").disabled(!self.slack_online||self.slack_room.is_none()||self.slack_posting).on_click(cx.listener(|this,_,_,cx|this.slack_bind(cx))))
            .child(div().id("slack-bindings").max_h(px(75.)).overflow_y_scroll().child(v_flex().gap_1().children(self.data.slack.bindings.iter().map(|b|{
                let room=b.room;let label=format!("{} • {}",b.channel,b.thread.as_deref().unwrap_or("channel"));
                h_flex().justify_between().child(div().text_xs().child(label)).child(Button::new(SharedString::from(format!("unbind-{room}"))).label("Unbind").disabled(self.slack_posting).on_click(cx.listener(move |this,_,_,cx|this.slack_unbind(room,cx))))
            }))))
            .child(div().id("slack-inbox-list").flex_1().min_h_0().overflow_y_scroll().child(v_flex().gap_1().children(self.data.slack.inbox.iter().rev().map(|item|{
                let id=item.id.clone();let label=format!("{} • {}",item.user,item.text.chars().take(100).collect::<String>());
                Button::new(SharedString::from(id.clone())).label(label).when(self.slack_inbox.as_deref()==Some(id.as_str()),|b|b.primary()).disabled(self.slack_posting).on_click(cx.listener(move |this,_,w,cx|{this.slack_inbox=Some(id.clone());this.slack_reply.update(cx,|i,cx|i.set_value("",w,cx));cx.notify();}))
            }))));
        if let Some(item) = self
            .slack_inbox
            .as_deref()
            .and_then(|id| self.data.slack.inbox.iter().find(|m| m.id == id))
        {
            view = view
                .child(
                    div()
                        .id("slack-message")
                        .max_h(px(120.))
                        .overflow_y_scroll()
                        .child(div().text_sm().child(item.text.clone())),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("slack-load")
                                .label("Load local room draft")
                                .disabled(self.data.slack.current(&item.id).is_err())
                                .on_click(cx.listener(|this, _, w, cx| this.slack_load(w, cx))),
                        )
                        .child(
                            Button::new("slack-dismiss")
                                .label("Dismiss")
                                .disabled(self.slack_posting)
                                .on_click(cx.listener(|this, _, _, cx| this.slack_dismiss(cx))),
                        ),
                )
                .child(Textarea::new(&self.slack_reply).max_h(px(85.)))
                .child(
                    Button::new("slack-post")
                        .label("Post reviewed reply to exact Slack thread")
                        .disabled(
                            !self.slack_online
                                || self.slack_posting
                                || self.data.slack.current(&item.id).is_err(),
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.slack_post(cx))),
                );
        }
        view
    }
    /// Direct and scheduled sends share the current session lease fence:
    /// no worker or explicit reply draft on another local Dot alias.
    fn outbound_session_busy(&self, id: Id, allow_exact_live: bool) -> bool {
        let Ok(target) = self.data.account(id) else {
            return true;
        };
        self.data
            .accounts
            .iter()
            .filter(|other| {
                other.id == id || conclave::room_dispatch_fence::dot_alias(target, other)
            })
            .any(|other| {
                self.proxy_locked(other.id)
                    || self.native.has_job_for(other.id)
                    || self.dot_watch_leases.contains_key(&other.id)
                    || self.group_observation_leases.contains_key(&other.id)
                    || self.dot_live.as_ref().is_some_and(|(a, _)| {
                        !(allow_exact_live && a == target)
                            && (a.id == other.id
                                || conclave::room_dispatch_fence::dot_alias(a, other))
                    })
                    || (self.reply_intent_pending()
                        && self.selection == Selection::Account(other.id))
                    || self
                        .dot_reply_draft
                        .as_ref()
                        .is_some_and(|d| d.account_id() == other.id)
            })
    }
    fn schedule_route_busy(&self, id: Id) -> bool {
        self.signed_files_scope_blocks(id) || self.outbound_session_busy(id, false)
    }
    fn direct_dot_send_blocked(&self, id: Id) -> bool {
        self.outbound_session_busy(id, false)
            || conclave::room_dispatch_fence::require_direct_write_idle(&self.data, id).is_err()
    }
    /// Ordinary text historically coexists with its own exact live observer.
    /// Do not extend this exception to another local alias or typed uploads.
    fn direct_dot_text_send_blocked(&self, id: Id) -> bool {
        self.outbound_session_busy(id, true)
            || conclave::room_dispatch_fence::require_direct_write_idle(&self.data, id).is_err()
    }
    fn schedule_tick(&mut self, cx: &mut Context<Self>) {
        self.schedule_tick_with_clock(cx, conclave::now_ms);
    }
    fn schedule_tick_with_clock(&mut self, cx: &mut Context<Self>, mut clock: impl FnMut() -> u64) {
        if self.vault_busy {
            return;
        }

        // Freeze the finite set of due rows, not their decision time. A
        // previous durable save/admission can consume substantial time.
        let tick_started = clock();
        let due: Vec<_> = self
            .data
            .schedules
            .iter()
            .filter(|s| s.due(tick_started))
            .map(|s| (s.id, s.target.id))
            .collect();
        for (sid, aid) in due {
            if self.dot_challenge_holds.blocks_schedule(aid) {
                continue;
            }
            let busy = self.schedule_route_busy(aid);
            let available = self.credentials.contains(aid)
                || self.data.account(aid).is_ok_and(|a| {
                    a.provider == Provider::Hermes && a.base_url.starts_with("http://127.0.0.1:")
                });
            let now = clock();
            // Wall clock rollback may make a row from the initial due
            // set future again. Do not claim or mutate it in that case.
            let Some(row) = self
                .data
                .schedules
                .iter()
                .find(|s| s.id == sid && s.target.id == aid && s.due(now))
            else {
                continue;
            };
            let prior_run = row.history.last().map(|r| r.id);
            let dispatch = match self
                .store
                .claim_due(&mut self.data, sid, now, busy, available)
            {
                Ok(d) => d,
                Err(e) => {
                    self.status = format!("Schedule blocked before dispatch: {e}");
                    cx.notify();
                    continue;
                }
            };
            let Some(d) = dispatch else {
                self.status = match self.data.schedules.iter().find(|s| s.id == sid) {
                    Some(row)
                        if row.next_at_ms.is_none()
                            && row.history.last().map(|r| r.id) == prior_run =>
                    {
                        "Schedule paused: route or timezone requires review; no new run recorded."
                    }
                    Some(row)
                        if row.next_at_ms.is_none()
                            && row.history.last().is_some_and(|r| {
                                Some(r.id) != prior_run
                                    && r.outcome == conclave::schedule::Outcome::TargetChanged
                            }) =>
                    {
                        "Schedule paused: exact target changed; see run history."
                    }
                    _ => "Schedule slot skipped; see history",
                }
                .into();
                cx.notify();
                continue;
            };
            self.dispatch_schedule(d, cx);
        }
    }
    fn dispatch_schedule(&mut self, d: conclave::schedule::Dispatch, cx: &mut Context<Self>) {
        let worker = match self.store.admit_schedule_worker(
            &mut self.data,
            &self.credentials,
            &mut self.busy,
            d,
            conclave::now_ms(),
        ) {
            Ok(Some(worker)) => worker,
            Ok(None) => {
                self.status =
                    "Schedule claim retired Unknown before dispatch; paused for review.".into();
                cx.notify();
                return;
            }
            Err(e) => {
                self.status = format!("Schedule worker not admitted: {e}. No automatic retry.");
                cx.notify();
                return;
            }
        };
        self.spawn_schedule_worker(worker, cx);
    }
    fn spawn_schedule_worker(
        &mut self,
        worker: conclave::schedule::ScheduleWorker,
        cx: &mut Context<Self>,
    ) {
        #[cfg(all(test, feature = "desktop-smoke"))]
        if self.schedule_test_hold_worker {
            // Only an explicitly enabled synthetic UI fixture can intercept
            // an already-durable and admitted worker, before any transport.
            assert!(self.schedule_test_worker.is_none());
            self.schedule_test_worker = Some(worker);
            cx.notify();
            return;
        }
        self.status = "Scheduled prompt dispatched • no automatic retry".into();
        cx.notify();
        let task = cx.background_executor().spawn(async move { worker.send() });
        cx.spawn(async move |weak, cx| {
            let completion = task.await;
            let _ = weak.update(cx, |this, cx| {
                let challenge = completion.current_dot_challenge_account(&this.data,&this.credentials,&this.busy);
                if let Some(account) = challenge
                    && let Some(scope) = dot_challenge_hold::HoldScope::capture(&this.data,&this.credentials,account) {
                        this.record_current_schedule_challenge(scope);
                    }
                this.status = match this.store.complete_schedule_worker_report(
                    &mut this.data,
                    &this.credentials,
                    &mut this.busy,
                    completion,
                    conclave::now_ms(),
                ) {
                    Ok(report) => {
                        if let Some(account)=report.challenge_account {
                            this.dot_challenge_holds.schedule_pause_committed(account);
                            "Scheduled run Unknown; Dot challenge reported. This account's future schedules are paused. Complete manual verification if requested; no retry.".into()
                        } else { format!("Scheduled run: {:?}",report.outcome) }
                    },
                    Err(e) if challenge.is_some() => format!("Dot challenge reported; pause not saved: {e}. Automatic schedules are blocked this session. Explicitly pause enabled schedules before closing or restarting; no retry."),
                    Err(e) => format!("Scheduled result not correlated or saved: {e}. Restart to recover the pending claim; no retry."),
                };
                cx.notify();
            });
        })
        .detach();
    }
    fn schedule_review_scope_active(&self) -> bool {
        self.selection == Selection::Schedules
            && !self.app_settings_open
            && !self.adding
            && !self.room_creating
            && !self.group_management
            && !self.vault_busy
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.install_account_dialog.is_none()
            && self.clear_account_dialog.is_none()
            && self.rename_dialog.is_none()
            && self.metadata_dialog.is_none()
            && self.schedule_delete_dialog.is_none()
            && self.schedule_retarget_dialog.is_none()
            && self.paused_schedule_run_dialog.is_none()
    }
    fn schedule_review_action_allowed(&self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        use gpui_kit::component::WindowExt as _;
        self.schedule_review_scope_active() && !w.has_active_dialog(cx) && !w.has_active_sheet(cx)
    }
    fn preview_schedule_create(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.preview_schedule_create_mode(false, w, cx);
    }
    fn preview_schedule_create_mode(
        &mut self,
        paused: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.schedule_review_action_allowed(w, cx)
            || self.schedule_edit.is_some()
            || self.schedule_timing_edit.is_some()
            || self.schedule_calendar.is_some()
        {
            return;
        }
        self.schedule_create_review = None;
        let result = (|| -> conclave::Result<_> {
            let target = self
                .schedule_target
                .ok_or(Error::Invalid("select schedule account"))?;
            let name = self.schedule_name.read(cx).value();
            let prompt = self.schedule_prompt.read(cx).value();
            let delay = self.schedule_delay.read(cx).value();
            let repeat = self.schedule_repeat.read(cx).value();
            let form = conclave::schedule::ScheduleForm {
                target,
                name: &name,
                prompt: &prompt,
                delay: &delay,
                repeat: &repeat,
            };
            if paused {
                conclave::schedule::ScheduleCreateReview::prepare_paused(
                    &self.data,
                    &self.credentials,
                    &form,
                    conclave::now_ms(),
                )
            } else {
                conclave::schedule::ScheduleCreateReview::prepare(
                    &self.data,
                    &self.credentials,
                    &form,
                    conclave::now_ms(),
                )
            }
        })();
        self.status = match result {
            Ok(review) => {
                self.schedule_create_review = Some(review);
                if paused {
                    "Review the exact paused schedule. No run will be armed.".into()
                } else {
                    "Review exact schedule and UTC first slot. Nothing enabled yet.".into()
                }
            }
            Err(e) => e.to_string(),
        };
        cx.notify();
    }
    fn schedule_create_review_current(&self, cx: &mut Context<Self>) -> bool {
        let (Some(target), Some(review)) =
            (self.schedule_target, self.schedule_create_review.as_ref())
        else {
            return false;
        };
        if !self.schedule_review_scope_active()
            || self.schedule_edit.is_some()
            || self.schedule_timing_edit.is_some()
            || self.schedule_calendar.is_some()
        {
            return false;
        }
        let name = self.schedule_name.read(cx).value();
        let prompt = self.schedule_prompt.read(cx).value();
        let delay = self.schedule_delay.read(cx).value();
        let repeat = self.schedule_repeat.read(cx).value();
        review.current(
            &self.data,
            &self.credentials,
            &conclave::schedule::ScheduleForm {
                target,
                name: &name,
                prompt: &prompt,
                delay: &delay,
                repeat: &repeat,
            },
            conclave::now_ms(),
        )
    }
    fn create_schedule(
        &mut self,
        expected: Id,
        paused: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Bind the visual action to exactly the candidate and disposition
        // rendered, never consume a replacement review from a stale callback.
        if !self.schedule_review_action_allowed(w, cx) {
            return;
        }
        if self
            .schedule_create_review
            .as_ref()
            .is_none_or(|review| review.candidate().id != expected || review.is_paused() != paused)
        {
            self.status = "Schedule review changed; confirm the current review.".into();
            cx.notify();
            return;
        }
        if self.schedule_edit.is_some()
            || self.schedule_timing_edit.is_some()
            || self.vault_busy
            || self.schedule_calendar.is_some()
        {
            return;
        }
        if !paused
            && self
                .schedule_target
                .is_some_and(|id| self.dot_challenge_holds.blocks_schedule(id))
        {
            self.status = "This account's schedules are paused for manual verification or an unsaved pause. Save paused instead, or resolve the pause before enabling.".into();
            cx.notify();
            return;
        }
        let result = (|| -> conclave::Result<()> {
            let review = self.schedule_create_review.take().ok_or(Error::Conflict)?;
            let target = self.schedule_target.ok_or(Error::Conflict)?;
            let name = self.schedule_name.read(cx).value();
            let prompt = self.schedule_prompt.read(cx).value();
            let delay = self.schedule_delay.read(cx).value();
            let repeat = self.schedule_repeat.read(cx).value();
            let form = conclave::schedule::ScheduleForm {
                target,
                name: &name,
                prompt: &prompt,
                delay: &delay,
                repeat: &repeat,
            };
            if paused {
                self.store.confirm_schedule_create_paused(
                    &mut self.data,
                    &self.credentials,
                    review,
                    &form,
                    conclave::now_ms(),
                    true,
                )?;
            } else {
                self.store.confirm_schedule_create(
                    &mut self.data,
                    &self.credentials,
                    review,
                    &form,
                    conclave::now_ms(),
                    true,
                )?;
            }
            Ok(())
        })();
        self.status = match result {
            Ok(()) => {
                self.schedule_name
                    .update(cx, |i, cx| i.set_value("", w, cx));
                self.schedule_prompt
                    .update(cx, |i, cx| i.set_value("", w, cx));
                if paused {
                    "Exact reviewed schedule saved paused. No run is armed.".into()
                } else {
                    "Exact reviewed schedule enabled while Conclave is running".into()
                }
            }
            Err(e) => format!("Schedule not saved: {e}. Review the current form again."),
        };
        cx.notify();
    }
    fn cancel_schedule_create_review(&mut self, expected: Id, cx: &mut Context<Self>) {
        if self.schedule_review_scope_active()
            && self
                .schedule_create_review
                .as_ref()
                .is_some_and(|review| review.candidate().id == expected)
        {
            self.schedule_create_review = None;
            cx.notify();
        }
    }
    fn begin_schedule_timing_edit(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if !self.schedule_review_action_allowed(w, cx)
            || self.schedule_edit.is_some()
            || self.schedule_timing_edit.is_some()
            || self.schedule_calendar.is_some()
        {
            return;
        }
        if !self.data.schedules.iter().any(|s| {
            s.id == id
                && s.timing_edit_eligible()
                && self
                    .data
                    .active_account_for(&s.target, conclave::active_route::RouteUse::Direct)
                    .is_ok()
        }) {
            return;
        }
        self.schedule_create_review = None;
        self.schedule_timing_review = None;
        self.schedule_timing_edit = Some(id);
        self.schedule_timing_session = Some(Id::new_v4());
        // Explicit new timing only; a paused relative schedule has no saved
        // delay anchor to prefill. Never guess a new future run.
        self.schedule_delay
            .update(cx, |i, cx| i.set_value("", w, cx));
        self.schedule_repeat
            .update(cx, |i, cx| i.set_value("", w, cx));
        self.status = "Choose new timing for the paused schedule. Name, prompt and target stay pinned; prior runs keep their cadence.".into();
        cx.notify();
    }
    // The painted action binds both the edit session and the review
    // generation (None before preview), not just the persistent schedule ID.
    fn schedule_timing_action_token(&self) -> Option<(Id, Option<Id>)> {
        self.schedule_timing_edit?;
        Some((
            self.schedule_timing_session?,
            self.schedule_timing_review.as_ref().map(|r| r.review_id()),
        ))
    }
    fn preview_schedule_timing_edit(
        &mut self,
        expected: (Id, Option<Id>),
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.schedule_review_action_allowed(w, cx)
            || self.schedule_calendar.is_some()
            || self.schedule_timing_action_token() != Some(expected)
        {
            return;
        }
        let Some(id) = self.schedule_timing_edit else {
            return;
        };
        self.schedule_timing_review = None;
        let delay = self.schedule_delay.read(cx).value();
        let repeat = self.schedule_repeat.read(cx).value();
        let result = conclave::schedule::ScheduleTimingEditReview::prepare(
            &self.data,
            &self.credentials,
            &conclave::schedule::ScheduleTimingForm {
                id,
                delay: &delay,
                repeat: &repeat,
            },
            conclave::now_ms(),
        );
        self.status = match result {
            Ok(review) => {
                self.schedule_timing_review = Some(review);
                "Review exact replacement timing and next UTC run. Original remains paused.".into()
            }
            Err(e) => e.to_string(),
        };
        cx.notify();
    }
    fn schedule_timing_review_current(&self, cx: &mut Context<Self>) -> bool {
        let (Some(id), Some(review)) = (
            self.schedule_timing_edit,
            self.schedule_timing_review.as_ref(),
        ) else {
            return false;
        };
        if !self.schedule_review_scope_active()
            || self.schedule_timing_session.is_none()
            || self.schedule_calendar.is_some()
        {
            return false;
        }
        let delay = self.schedule_delay.read(cx).value();
        let repeat = self.schedule_repeat.read(cx).value();
        review.current(
            &self.data,
            &self.credentials,
            &conclave::schedule::ScheduleTimingForm {
                id,
                delay: &delay,
                repeat: &repeat,
            },
            conclave::now_ms(),
        )
    }
    fn cancel_schedule_timing_action(
        &mut self,
        expected: (Id, Option<Id>),
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.schedule_review_action_allowed(w, cx)
            && self.schedule_timing_action_token() == Some(expected)
        {
            self.cancel_schedule_timing_edit(w, cx);
        }
    }
    fn cancel_schedule_timing_edit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.schedule_timing_edit = None;
        self.schedule_timing_session = None;
        self.schedule_timing_review = None;
        self.schedule_calendar = None;
        self.schedule_delay
            .update(cx, |i, cx| i.set_value("", w, cx));
        self.schedule_repeat
            .update(cx, |i, cx| i.set_value("", w, cx));
        cx.notify();
    }
    fn invalidate_schedule_authorization(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.close_current_schedule_retarget(w, cx);
        self.invalidate_schedule_name_edit(w, cx);
        self.schedule_create_review = None;
        self.schedule_calendar = None;
        if self.schedule_timing_edit.is_some() {
            self.cancel_schedule_timing_edit(w, cx);
        }
        // Do not discard the unreviewed creation form when leaving its view.
    }
    fn confirm_schedule_timing_edit(
        &mut self,
        expected: (Id, Option<Id>),
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.schedule_review_action_allowed(w, cx)
            || self.schedule_calendar.is_some()
            || expected.1.is_none()
            || self.schedule_timing_action_token() != Some(expected)
        {
            return;
        }
        if self
            .schedule_timing_edit
            .and_then(|id| self.data.schedules.iter().find(|s| s.id == id))
            .is_some_and(|s| self.dot_challenge_holds.blocks_schedule(s.target.id))
        {
            self.status =
                "Resolve this account's schedule pause before enabling a new timing.".into();
            cx.notify();
            return;
        }
        let result = (|| -> conclave::Result<()> {
            let id = self.schedule_timing_edit.ok_or(Error::Conflict)?;
            let review = self.schedule_timing_review.take().ok_or(Error::Conflict)?;
            let delay = self.schedule_delay.read(cx).value();
            let repeat = self.schedule_repeat.read(cx).value();
            self.store.confirm_schedule_timing_edit(
                &mut self.data,
                &self.credentials,
                review,
                &conclave::schedule::ScheduleTimingForm {
                    id,
                    delay: &delay,
                    repeat: &repeat,
                },
                conclave::now_ms(),
                true,
            )
        })();
        self.status = match result {
            Ok(()) => {
                self.schedule_row_action_generation = Id::new_v4();
                self.cancel_schedule_timing_edit(w, cx);
                "Exact reviewed timing enabled on the same local schedule.".into()
            }
            Err(e) => format!("Timing not enabled: {e}. Review again."),
        };
        cx.notify();
    }
    fn toggle_schedule_history(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.selection != Selection::Schedules
            || !self.data.schedules.iter().any(|schedule| schedule.id == id)
        {
            return;
        }
        if !self.schedule_history_expanded.remove(&id) {
            self.schedule_history_expanded.insert(id);
        }
        cx.notify();
    }
    fn schedules_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let now = conclave::now_ms();
        v_flex().size_full().min_h_0().gap_3().p_4()
            .child(div().text_xl().font_weight(FontWeight::BOLD).child("Prompt schedules"))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Explicitly enabled schedules send only the saved prompt to the pinned account while Conclave runs. Missed slots skip; no retries. Calendar rules: daily@09:30Z, weekdays@09:30Z (Mon–Fri), weekly@mon@09:30Z; or use an explicit IANA zone, e.g. weekdays@09:30[Europe/Berlin]. Use once@2027-01-04T09:30:00+05:00 for an exact one-time instant, or cron@*/15 9-17 * * MON-FRI[Europe/Berlin] for five-field cron with explicit IANA zone (including [UTC]). First delay is ignored for typed rules. Weekdays skip weekends. Native Hermes sessions and rooms not yet supported."))
            .when(self.schedule_timing_edit.is_none(),|v|v.child(div().id("schedule-targets").test_support().max_h(px(100.)).when(self.schedule_calendar.is_some(),|list|list.flex_shrink_0().max_h(px(40.))).overflow_y_scroll().child(v_flex().gap_1().children(self.data.accounts.iter().filter(|a|conclave::schedule::can_schedule(a)&&self.data.active_account_for(a,conclave::active_route::RouteUse::Direct).is_ok()).map(|a|{
                let id=a.id;
                Button::new(SharedString::from(format!("schedule-target-{id}"))).label(a.name.clone()).when(self.schedule_target==Some(id),|b|b.primary()).on_click(cx.listener(move |this,_,_,cx|{if this.data.active_account(id,conclave::active_route::RouteUse::Direct).is_ok_and(|active|conclave::schedule::can_schedule(active.account())){this.schedule_target=Some(id);this.schedule_create_review=None;this.schedule_calendar=None;cx.notify();}}))
            }))))
            .child(Input::new(&self.schedule_name)))
            .child(h_flex().gap_2().child(div().flex_1().child(Input::new(&self.schedule_delay))).child(div().flex_1().child(Input::new(&self.schedule_repeat))))
            .child(self.schedule_calendar_panel(cx))
            .when(self.schedule_timing_edit.is_none(),|v|v.child(Textarea::new(&self.schedule_prompt).max_h(px(100.))))
            .when(self.schedule_timing_edit.is_none(),|v|{
                let blocked=!self.schedule_review_scope_active()||self.schedule_target.is_none()||self.schedule_edit.is_some()||self.schedule_calendar.is_some();
                let relative_once=self.schedule_repeat.read(cx).value().trim().is_empty();
                v.child(h_flex().gap_2()
                    .child(Button::new("review-schedule-create").label("Review schedule and next UTC run").primary().disabled(blocked).on_click(cx.listener(|this,_,w,cx|this.preview_schedule_create(w,cx))))
                    .child(Button::new("review-schedule-create-paused").label("Review paused schedule").disabled(blocked||relative_once)
                        .tooltip(if relative_once{"Relative once has no retained instant when paused. Choose an absolute once or recurrence."}else{"Save without arming a run"})
                        .on_click(cx.listener(|this,_,w,cx|this.preview_schedule_create_mode(true,w,cx)))))
                    .when(relative_once,|p|p.child(div().text_xs().text_color(cx.theme().muted_foreground).child("To save paused, choose a recurrence or absolute once; relative once has no retained instant.")))
            })
            .when_some(self.schedule_create_review.as_ref(),|v,review|{
                let s=review.candidate();
                let route=&s.target;
                let current=self.schedule_create_review_current(cx);
                let paused=review.is_paused();
                let candidate_id=s.id;
                v.child(v_flex().id("schedule-create-review").test_support().gap_1().p_3().border_1().border_color(cx.theme().border)
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(format!("Review {} → {} ({})",s.name,route.name,route.provider.label())))
                    .child(div().text_xs().child({let label=format!("Account {} • {}",route.id,s.recurrence_label());label.clone().test_text(label)}))
                    .when(route.provider==Provider::Dot,|p|p.child(div().text_xs().child(format!("Profile {} • Room {} • Workspace {}",route.remote_profile.as_deref().unwrap_or("unselected"),route.remote_room.as_deref().unwrap_or("unselected"),route.dot_account_id.as_deref().unwrap_or("default")))))
                    .child(div().text_xs().child({let label=if paused{review.first_slot_label()}else{format!("First run: {}",review.first_slot_label())};label.clone().test_text(label)}))
                    .when(paused,|p|p.child(div().text_xs().child(if s.absolute_once.is_some(){"Save paused; resume only the unchanged future absolute instant."}else if s.repeat_minutes.is_some(){"Save paused; the initial delay is not retained. Resume separately to choose the next interval slot."}else{"Save paused; no next slot is retained. Resume separately to choose the next future calendar slot."})))
                    .when(s.zoned_calendar.is_some()||s.cron.is_some(),|p|p.child(div().text_xs().child("IANA civil time: first occurrence on clock rollback; nonexistent times run at the gap-end transition. Bundled TZDB version pinned.")))
                    .when(s.absolute_once.is_some(),|p|p.child(div().text_xs().child("Absolute once: only the reviewed UTC slot (one-minute local tick grace), no early Run now, repeat or delay rearm.")))
                    .when(!route.model.is_empty(),|p|p.child(div().text_xs().child(format!("Model {}",route.model))))
                    .child(div().id("schedule-reviewed-prompt").max_h(px(100.)).overflow_y_scroll().child(div().text_sm().child(s.prompt.clone())))
                    .child(div().text_xs().child(if review.credential_available(){"Current session credential is pinned for confirmation."}else if route.provider==Provider::Hermes&&route.base_url.starts_with("http://127.0.0.1:"){"Local loopback Hermes can run without a session credential; changing credentials pauses schedules for review."}else{"No session credential loaded. Missing-credential slots skip; changing credentials pauses schedules for review."}))
                    .when(!current,|p|p.child(div().text_xs().child("Review expired: form, target, credential, or first slot changed.")))
                    .child(h_flex().gap_1()
                        .child(Button::new(if paused{"save-schedule-paused"}else{"enable-schedule"}).label(if paused{"Confirm save paused"}else{"Confirm & enable automatic prompt"}).primary().disabled(!current).on_click(cx.listener(move|this,_,w,cx|this.create_schedule(candidate_id,paused,w,cx))))
                        .child(Button::new("cancel-schedule-create").label("Cancel review").on_click(cx.listener(move|this,_,_,cx|this.cancel_schedule_create_review(candidate_id,cx))))))
            })
            .when_some(self.schedule_timing_action_token(),|v,token|{
                let id=self.schedule_timing_edit.expect("timing action belongs to an edit");
                v.child(div().text_xs().child(self.data.schedules.iter().find(|s|s.id==id).map_or("Original schedule unavailable".into(),|s|format!("Change timing: {} → {} • Current rule: {}. Name, prompt and target remain pinned.",s.name,s.target.name,s.recurrence_label()))))
                .when(self.data.schedules.iter().any(|s|s.id==id&&!s.history.is_empty()),|v|v.child(div().text_xs().child("With prior runs, only another recurring rule may be enabled. Previous cadence and run outcomes are retained; no old slot is replayed.")))
                .child(h_flex().gap_2()
                    .child(Button::new("review-schedule-timing").label("Review replacement timing").primary().disabled(!self.schedule_review_scope_active()||self.schedule_calendar.is_some()).on_click(cx.listener(move|this,_,w,cx|this.preview_schedule_timing_edit(token,w,cx))))
                    .child(Button::new("cancel-schedule-timing").label("Cancel timing edit").on_click(cx.listener(move|this,_,w,cx|this.cancel_schedule_timing_action(token,w,cx)))))
            })
            .when_some(self.schedule_timing_review.as_ref(),|v,review|{
                let s=review.candidate();
                let current=self.schedule_timing_review_current(cx);
                let token=self.schedule_timing_action_token();
                let route=&s.target;
                v.child(v_flex().id("schedule-timing-review").test_support().gap_1().p_3().border_1().border_color(cx.theme().border)
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(format!("Review timing: {} → {}",s.name,route.name)))
                    .child(div().text_xs().child(format!("Account {} • {}",route.id,route.provider.label())))
                    .when(route.provider==Provider::Dot,|p|p.child(div().text_xs().child(format!("Profile {} • Room {} • Workspace {}",route.remote_profile.as_deref().unwrap_or("unselected"),route.remote_room.as_deref().unwrap_or("unselected"),route.dot_account_id.as_deref().unwrap_or("default")))))
                    .child(div().text_xs().child(format!("Old: {} (paused)",review.original().recurrence_label())))
                    .child(div().text_xs().child({let label=format!("New: {}",s.recurrence_label());label.clone().test_text(label)}))
                    .child(div().text_xs().child(format!("First run: {}",review.first_slot_label())))
                    .when(!s.history.is_empty(),|p|p.child(div().text_xs().child({let label=format!("{} historical runs retained with their previous cadence.",s.history.len());label.clone().test_text(label)})))
                    .when(s.zoned_calendar.is_some()||s.cron.is_some(),|p|p.child(div().text_xs().child("IANA civil time: first occurrence on rollback; nonexistent times run at gap-end. Bundled TZDB pinned.")))
                    .when(s.absolute_once.is_some(),|p|p.child(div().text_xs().child("Absolute once: only reviewed UTC slot, no early run or replay.")))
                    .when(!route.model.is_empty(),|p|p.child(div().text_xs().child(format!("Model {}",route.model))))
                    .child(div().id("schedule-timing-reviewed-prompt").max_h(px(100.)).overflow_y_scroll().child(div().text_sm().child(s.prompt.clone())))
                    .child(div().text_xs().child(if review.credential_available(){"Current session credential pinned for confirmation."}else{"No session credential loaded; missing-credential slots skip."}))
                    .when(!current,|p|p.child(div().text_xs().child("Review expired: form, target, credential, original schedule or first slot changed.")))
                    .child(Button::new("confirm-schedule-timing").label("Confirm timing & enable").primary().disabled(!current||token.is_none()).on_click(cx.listener(move|this,_,w,cx|if let Some(token)=token{this.confirm_schedule_timing_edit(token,w,cx)}))))
            })
            .when(self.schedule_edit.is_some(), |v| v.child(self.schedule_name_edit_controls(cx)))
            .child(div().id("schedule-list").test_support().w_full().min_w_0().flex_1().min_h_0().overflow_y_scroll().child(v_flex().w_full().min_w_0().gap_2().children(self.data.schedules.iter().map(|s|{
                let id=s.id;
                let enabled=s.next_at_ms.is_some();
                let expanded=self.schedule_history_expanded.contains(&id);
                let toggle_pin=self.schedule_toggle_pin(s);
                let rearm_pin=self.schedule_rearm_pin(s,cx);
                let manual_pin=self.schedule_manual_pin(s);
                v_flex().w_full().min_w_0().gap_1().p_3().border_1().border_color(cx.theme().border)
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(format!("{} → {}",s.name,s.target.name)))
                    .child(div().text_xs().child(s.recurrence_label()))
                    .child(div().text_xs().child({let label=s.recorded_next_slot_label(now);label.clone().test_text(label)}))
                    .when(!s.calendar_available(),|v|v.child(div().text_xs().child("Timezone database changed. Schedule cannot run or resume; create a new reviewed schedule. History retained.")))
                    .when(s.absolute_once.is_some()&&!enabled&&!s.can_resume_absolute(now),|v|v.child(div().text_xs().child("Absolute instant elapsed or consumed; cannot resume or replay. Only unused paused schedules may be explicitly retimed.")))
                    .child(div().text_sm().child(s.prompt.clone()))
                    .child(div().text_xs().child(s.history.last().map_or("No runs yet".into(),|r|format!("Last: {}",r.history_slot_label()))))
                    .child(h_flex().w_full().min_w_0().flex_wrap().gap_1()
                        .child(self.schedule_name_edit_button(s,cx))
                        .when(conclave::schedule_retarget::schedule_retarget_eligible(&self.data,s,now),|row|row.child(self.schedule_retarget_button(s,cx)))
                        .child(Button::new(SharedString::from(format!("timing-local-schedule-{id}"))).label("Change timing").disabled(self.schedule_edit.is_some()||self.schedule_timing_edit.is_some()||!s.timing_edit_eligible()||self.vault_busy||self.schedule_calendar.is_some()||self.data.active_account_for(&s.target,conclave::active_route::RouteUse::Direct).is_err()).on_click(cx.listener(move |this,_,w,cx|this.begin_schedule_timing_edit(id,w,cx))))
                        .child(Button::new(SharedString::from(format!("delete-local-schedule-{id}"))).label("Delete local schedule & history").disabled(self.schedule_delete_dialog.is_some()||!self.schedule_delete_scope_idle()||enabled||s.pending()).on_click(cx.listener(move |this,_,w,cx|this.open_schedule_delete(id,w,cx))))
                        .when(!enabled&&!s.is_recurring()&&s.absolute_once.is_none()&&s.history.is_empty(),|row|row.child(Button::new(SharedString::from(format!("rearm-once-{id}"))).label("Rearm once using delay").disabled(rearm_pin.is_none()).on_click(cx.listener(move |this,_,w,cx|if let Some(pin)=&rearm_pin{this.execute_schedule_row_action(pin,w,cx)})))))
                    .when(!enabled&&s.is_recurring(),|row| row.child(Button::new(SharedString::from(format!("review-run-paused-{id}"))).label("Run now (review)").disabled(!self.paused_schedule_run_available(s)).on_click(cx.listener(move|this,_,w,cx|this.open_paused_schedule_run(id,w,cx)))))
                    .when(enabled||!s.is_recurring(),|row| row.child(Button::new(SharedString::from(format!("run-schedule-{id}"))).label("Run now").disabled(manual_pin.is_none()).on_click(cx.listener(move |this,_,w,cx|if let Some(pin)=&manual_pin{this.execute_schedule_row_action(pin,w,cx)}))))
                    .child(Button::new(SharedString::from(format!("toggle-schedule-{id}"))).label(if enabled{"Pause"}else if s.absolute_once.is_some(){"Resume exact instant"}else{"Resume recurring"}).disabled(toggle_pin.is_none()).on_click(cx.listener(move |this,_,w,cx|if let Some(pin)=&toggle_pin{this.execute_schedule_row_action(pin,w,cx)})))
                    .child(Button::new(SharedString::from(format!("schedule-history-toggle-{id}"))).small().ghost()
                        .label(if expanded{"Hide run history".into()}else{format!("Run history ({})",s.history.len())})
                        .accessibility_label(format!("{} run history for {}",if expanded{"Hide"}else{"Show"},s.name))
                        .on_click(cx.listener(move |this,_,_,cx|this.toggle_schedule_history(id,cx))))
                    .when(expanded,|row|row.child(v_flex().id(SharedString::from(format!("schedule-history-records-{id}"))).test_support().gap_1().text_xs()
                        .when(s.history.is_empty(),|history|history.child(div().text_color(cx.theme().muted_foreground).child("No runs yet")))
                        .when(!s.history.is_empty(),|history|history.child(div().text_color(cx.theme().muted_foreground).child("Local decision means claim or skip, not a remote send or acceptance time.")))
                        .children(s.history.iter().rev().map(|r|v_flex().gap_1()
                            .child(div().child({let label=r.history_slot_label();label.clone().test_text(label)}))
                            .child(div().id(SharedString::from(format!("schedule-history-decision-{}",r.id))).text_color(cx.theme().muted_foreground)
                                .child({let label=r.history_decision_label();label.clone().test_text(label)}).test_support())
                            .child(div().text_color(cx.theme().muted_foreground).child({let label=r.history_finished_label();label.clone().test_text(label)}))
                            .when_some(r.archived_recurrence_label(),|row,rule|row.child(div().text_color(cx.theme().muted_foreground).child({let label=format!("Previous cadence: {rule}");label.clone().test_text(label)})))))))
            }))))
    }
    fn current_draft_pin(&self) -> conclave::Result<conclave::local_drafts::RoutePin> {
        use conclave::local_drafts::{DraftTarget, RoutePin};
        if self.group_management
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.dot_pane == DotPane::Native
        {
            return Err(Error::Conflict);
        }
        let target = match self.selection {
            Selection::Account(id) => DraftTarget::Direct(id),
            Selection::Room(id) => DraftTarget::Group(id),
            _ => return Err(Error::Conflict),
        };
        RoutePin::capture(&self.data, &self.credentials, target)
    }
    // Reconcile immediately after successful route/credential/ownership
    // changes, including transitions that may later return to the old value.
    fn reconcile_local_drafts(&mut self) {
        self.dot_challenge_holds.retain_accounts(&self.data);
        #[cfg(all(target_os = "linux", feature = "portal-open"))]
        {
            self.cancel_reader_link_worker();
            self.cancel_group_link_worker();
        }
        self.workspace_quota
            .reconcile(&self.data, &self.credentials);
        self.observed_unread
            .reconcile(&self.data, &self.credentials);
        self.group_observed_unread
            .reconcile(&self.data, &self.credentials);
        self.account_fact_scope_generation = Id::new_v4();
        self.reconcile_sealed_memory_scope();
        self.schedule_row_action_generation = Id::new_v4();
        self.reconcile_goal_editor_scope();
        self.reconcile_page_editor_scope();
        self.reconcile_profile_create_scope();
        self.reconcile_other_profile_runtime_scope();
        self.reconcile_selected_runtime_scope();
        self.reconcile_schedule_name_edit();
        self.reconcile_verified_memory_export();
        self.invalidate_paused_schedule_run_review();
        if self
            .schedule_create_review
            .as_ref()
            .is_some_and(|review| !review.scope_current(&self.data, &self.credentials))
        {
            self.schedule_create_review = None;
        }
        if self
            .schedule_calendar
            .as_ref()
            .is_some_and(|helper| !helper.route_matches(self))
        {
            self.schedule_calendar = None;
        }
        if self
            .schedule_timing_review
            .as_ref()
            .is_some_and(|review| !review.scope_current(&self.data, &self.credentials))
        {
            self.schedule_timing_review = None;
        }
        self.kept_drafts.reconcile(&self.data, &self.credentials);
        if let Some((pin, stale)) = self.restored_draft.as_mut() {
            *stale |= !pin.matches(&self.data, &self.credentials);
        }
    }
    fn restored_draft_stale(&self) -> bool {
        self.restored_draft.as_ref().is_some_and(|(pin, stale)| {
            *stale
                || !pin.matches(&self.data, &self.credentials)
                || self.current_draft_pin().ok().as_ref() != Some(pin)
        })
    }
    fn restored_draft_send_ok(&mut self, cx: &mut Context<Self>) -> bool {
        if self.restored_draft_stale() {
            self.status = "Retained text target changed. Copy or discard the quarantined draft; nothing sent.".into();
            cx.notify();
            false
        } else {
            true
        }
    }
    fn text_draft_eligible(&self, cx: &Context<Self>) -> bool {
        !self.reply_intent_pending()
            && !self.vault_busy
            && !self.native.has_draft(cx)
            && self.dot_image.is_none()
            && !self.generic_files_pending(cx)
            && self.prompt_fill.is_none()
            && self
                .group_recipients
                .as_ref()
                .is_none_or(|r| r.selected.is_empty())
            && !self.restored_draft_stale()
            && self.current_draft_pin().is_ok()
    }
    fn keep_text_draft(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.reconcile_local_drafts();
        let result = (|| -> conclave::Result<()> {
            if !self.text_draft_eligible(cx) {
                return Err(Error::Conflict);
            }
            let pin = self.current_draft_pin()?;
            self.kept_drafts
                .keep(pin, self.composer.read(cx).value().to_string())?;
            self.restored_draft = None;
            self.composer.update(cx, |i, cx| i.set_value("", w, cx));
            Ok(())
        })();
        self.status = match result {
            Ok(()) => "Text kept for this exact chat, session only. You can switch chats.".into(),
            Err(e) => format!("Draft not kept: {e}. Composer unchanged."),
        };
        cx.notify();
    }
    fn restore_text_draft(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        self.reconcile_local_drafts();
        let result = (|| -> conclave::Result<()> {
            if !self.text_draft_eligible(cx) || !self.composer.read(cx).value().is_empty() {
                return Err(Error::Conflict);
            }
            let pin = self.current_draft_pin()?;
            let (pin, text) = self
                .kept_drafts
                .restore(id, &pin, &self.data, &self.credentials)?;
            self.restored_draft = Some((pin, false));
            self.composer
                .update(cx, |i, cx| i.set_value(text.as_str(), w, cx));
            Ok(())
        })();
        self.status = match result {
            Ok(()) => "Exact text draft restored. Review before sending.".into(),
            Err(e) => format!("Draft not restored: {e}. Copy or discard quarantined text."),
        };
        cx.notify();
    }
    fn kept_drafts_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let pin = self.current_draft_pin().ok();
        let eligible = self.text_draft_eligible(cx);
        let stale = self.restored_draft_stale();
        let has_text = !self.composer.read(cx).value().trim().is_empty();
        v_flex()
            .id("kept-drafts-panel")
            .gap_1()
            .child(
                h_flex()
                    .gap_1()
                    .when(has_text && !stale, |row| {
                        row.child(
                            Button::new("keep-text-draft")
                                .small()
                                .ghost()
                                .label("Keep text draft")
                                .disabled(!eligible)
                                .on_click(
                                    cx.listener(|this, _, w, cx| this.keep_text_draft(w, cx)),
                                ),
                        )
                    })
                    .when(!self.kept_drafts.entries().is_empty(), |row| {
                        row.child(
                            Button::new("kept-drafts-toggle")
                                .small()
                                .ghost()
                                .label(format!(
                                    "Kept drafts ({})",
                                    self.kept_drafts.entries().len()
                                ))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.kept_drafts_open = !this.kept_drafts_open;
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .when(stale, |panel| {
                panel
                    .child(
                        div()
                            .text_xs()
                            .child("Text quarantined: its exact route changed. No send allowed."),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                Button::new("copy-stale-text-draft")
                                    .small()
                                    .label("Copy quarantined text")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        if this.restored_draft_stale() {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                this.composer.read(cx).value().to_string(),
                                            ));
                                            this.status = "Copied quarantined text only.".into();
                                            cx.notify();
                                        }
                                    })),
                            )
                            .child(
                                Button::new("discard-stale-text-draft")
                                    .small()
                                    .label("Discard quarantined text")
                                    .on_click(cx.listener(|this, _, w, cx| {
                                        if this.restored_draft_stale() {
                                            this.restored_draft = None;
                                            this.composer
                                                .update(cx, |i, cx| i.set_value("", w, cx));
                                            cx.notify();
                                        }
                                    })),
                            ),
                    )
            })
            .when(self.kept_drafts_open, |panel| {
                panel
                    .child(
                        div()
                            .text_xs()
                            .child("Session only. Text never sent automatically."),
                    )
                    .child(
                        div()
                            .id("kept-draft-list")
                            .max_h(px(160.))
                            .overflow_y_scroll()
                            .child(v_flex().gap_1().children(
                                self.kept_drafts.entries().iter().map(|draft| {
                                    let id = draft.id();
                                    let stale = draft.quarantined()
                                        || !draft.pin().matches(&self.data, &self.credentials);
                                    let can_restore = !stale
                                        && eligible
                                        && !has_text
                                        && pin.as_ref() == Some(draft.pin());
                                    v_flex()
                                        .gap_1()
                                        .child(div().text_xs().child(format!(
                                            "{} · {} bytes{}",
                                            draft.pin().label(),
                                            draft.text().len(),
                                            if stale { " · quarantined" } else { "" }
                                        )))
                                        .child(
                                            h_flex()
                                                .gap_1()
                                                .child(
                                                    Button::new(SharedString::from(format!(
                                                        "restore-draft-{id}"
                                                    )))
                                                    .small()
                                                    .label("Restore")
                                                    .disabled(!can_restore)
                                                    .on_click(cx.listener(move |this, _, w, cx| {
                                                        this.restore_text_draft(id, w, cx)
                                                    })),
                                                )
                                                .child(
                                                    Button::new(SharedString::from(format!(
                                                        "copy-draft-{id}"
                                                    )))
                                                    .small()
                                                    .label("Copy")
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        if let Some(d) = this
                                                            .kept_drafts
                                                            .entries()
                                                            .iter()
                                                            .find(|d| d.id() == id)
                                                        {
                                                            cx.write_to_clipboard(
                                                                ClipboardItem::new_string(
                                                                    d.text().into(),
                                                                ),
                                                            );
                                                            this.status =
                                                                "Draft copied locally.".into();
                                                            cx.notify();
                                                        }
                                                    })),
                                                )
                                                .child(
                                                    Button::new(SharedString::from(format!(
                                                        "discard-draft-{id}"
                                                    )))
                                                    .small()
                                                    .label("Discard")
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        let _ = this.kept_drafts.discard(id);
                                                        cx.notify();
                                                    })),
                                                ),
                                        )
                                }),
                            )),
                    )
            })
            .test_support()
    }
    fn navigate(&mut self, selection: Selection, w: &mut Window, cx: &mut Context<Self>) {
        if matches!(selection, Selection::Account(id) if self.data.is_account_archived(id)) {
            self.status =
                "This account is archived locally; it has no active conversation route.".into();
            cx.notify();
            return;
        }
        let selection = match route_chat_selection(&self.data, selection) {
            Ok(selection) => selection,
            Err(e) => {
                self.status = format!(
                    "Conflicting group ownership; resolve group membership before opening direct chat: {e}"
                );
                cx.notify();
                return;
            }
        };
        self.navigate_inner(selection, false, w, cx);
    }
    fn manage_group_account(
        &mut self,
        room: Id,
        account: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selection != Selection::Room(room)
            || self.data.require_group_owner(room, account).is_err()
        {
            self.status = "Group ownership changed; reopen the group.".into();
            cx.notify();
            return;
        }
        self.navigate_inner(Selection::Account(account), true, w, cx);
    }
    fn navigate_inner(
        &mut self,
        selection: Selection,
        management: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.navigate_inner_with_mode(selection, management, NavigationMode::Normal, w, cx);
    }
    fn navigate_inner_with_mode(
        &mut self,
        selection: Selection,
        management: bool,
        mode: NavigationMode,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Internal callers must not bypass the same lifecycle admission as
        // sidebar/palette navigation. Reject before dismissing current drafts.
        if let Selection::Account(id) = selection {
            let purpose = if management {
                conclave::active_route::RouteUse::Management
            } else {
                conclave::active_route::RouteUse::Direct
            };
            if self.data.active_account(id, purpose).is_err() {
                self.status = "Account has no active route; current view unchanged.".into();
                cx.notify();
                return;
            }
        }
        self.cancel_library_url_scope(w, cx);
        self.cancel_account_file_scope(w, cx);
        self.cancel_remote_preview_scope(w, cx);
        self.cancel_direct_task_scope(w, cx);
        self.cancel_direct_option_scope(w, cx);
        #[cfg(all(target_os = "linux", feature = "portal-open"))]
        self.cancel_reader_link_scope(w, cx);
        self.close_room_note_prompt(w, cx);
        self.close_current_account_photo(w, cx);
        if self.selection != selection || self.group_management != management {
            if self.reply_intent_pending()
                || !self.composer.read(cx).value().trim().is_empty()
                || self.native.has_draft(cx)
                || self.attachment_draft_pending(cx)
            {
                self.status =
                    "Finish or copy the current draft, cancel any reply, or explicitly discard selected attachments before changing the selected target.".into();
                cx.notify();
                return;
            }
            self.invalidate_profile_switch_route();
            self.close_install_review(w, cx);
            self.close_schedule_delete_review(w, cx);
            self.close_current_paused_schedule_run(w, cx);
            self.schedule_history_expanded.clear();
            self.invalidate_schedule_authorization(w, cx);
            self.reset_older_history();
            // No target-specific draft or masked credential may be reused
            // for another account, room, or non-chat view.
            self.clear_primary_observation();
            self.prompt_fill = None;
            self.slash_dismissed = None;
            self.mention_dismissed = None;
            self.mention_keyboard.reset();
            self.slash_keyboard.reset();
            self.workspace_artifacts = false;
            self.workspace_quota.reset_page();
            self.clear_artifact_source();
            self.artifact_kind = None;
            self.artifact_author.reset();
            self.artifact_query
                .update(cx, |input, cx| input.set_value("", w, cx));
            self.workbench_page = WorkbenchPage::Chat;
            self.dot_pane = DotPane::Chat;
            self.direct_search = None;
            self.direct_search_query
                .update(cx, |input, cx| input.set_value("", w, cx));
            self.reset_direct_scroll();
            self.reset_group_find(w, cx);
            self.group_goal_expanded = None;
            self.virtual_direct = None;
            self.virtual_direct_request = None;
            self.search_direct_reveal = None;

            self.native.reset(w, cx);
            self.edit_proxy.update(cx, |i, cx| i.set_value("", w, cx));
            self.secret.update(cx, |i, cx| i.set_value("", w, cx));
            self.dot_workspace_id
                .update(cx, |i, cx| i.set_value("", w, cx));
            self.cancel_verified_memory_export();
            self.dot_memory_path
                .update(cx, |i, cx| i.set_value("", w, cx));
            self.clear_dot_memory_edit(w, cx);
            self.dot_goal_draft
                .update(cx, |i, cx| i.set_value("", w, cx));
            self.dot_page_title
                .update(cx, |i, cx| i.set_value("", w, cx));
            self.session_name.update(cx, |i, cx| i.set_value("", w, cx));
            self.dot_image = None;
            self.picked_dot_files = None;
            self.dot_picker_request = None;
            self.attachment_metadata_open = None;
            self.dot_files = None;
            self.dot_files_input
                .update(cx, |i, cx| i.set_value("", w, cx));
            self.dot_saved_preview = None;
            self.dot_goal_change = None;
            self.dot_usage_limits = None;
            self.dot_usage_models = None;
            self.dot_page_draft = None;
            self.dot_create_draft = None;
            self.dot_delete_draft = None;
            self.dot_create_name
                .update(cx, |i, cx| i.set_value("", w, cx));
            self.dot_create_color
                .update(cx, |i, cx| i.set_value("", w, cx));
            self.invalidate_selected_runtime_scope();
            self.mcp_preview = None;
            self.stop_dot_watch();
            if let Some((_, flag)) = &self.dot_live {
                flag.store(true, Ordering::Release);
            }
            if let Selection::Account(id) = selection
                && let Ok(a) = self.data.account(id)
                && a.provider == Provider::Dot
            {
                self.dot_pane = if !self.credentials.contains(id) {
                    DotPane::Settings
                } else if a.remote_profile.is_none() || a.remote_room.is_none() {
                    DotPane::Profiles
                } else {
                    DotPane::Chat
                };
            }
        }
        self.close_workbench_tool(w, cx);
        self.close_group_final_dialog(w, cx);
        self.close_unsent_edit(w, cx);
        self.close_group_links(w, cx);
        self.close_selected_export(w, cx);
        self.close_metadata_dialog(w, cx);
        self.close_mcp_import_dialog(w, cx);
        self.close_mcp_remove_dialog(w, cx);
        self.close_room_caps(w, cx);
        self.close_room_rename(w, cx);
        self.close_room_move(w, cx);
        self.close_room_notes(w, cx);
        self.close_account_notes(w, cx);
        self.close_account_facts(w, cx);
        self.close_empty_room_removal(w, cx);
        self.close_group_queue_removal(w, cx);
        self.close_group_queue_resume(w, cx);
        self.close_current_group_text_reference(w, cx);
        self.discard_direct_reader(w, cx);
        self.direct_article_expanded.clear();
        let changed = self.selection != selection || self.group_management != management;
        self.leave_app_settings(w, cx);
        self.selection = selection;
        self.group_management = management;
        if changed {
            self.room_history_limits.clear();
            self.group_overlap.clear();
            self.group_history_gaps.clear();
            self.dot_auth_hints_open = false;
            self.html_export_review = None;
            self.json_export_review = None;
            self.unsent_ui = unsent::UnsentUi::default();
            self.dot_outbox_open = false;
            self.dot_outbox_offset = 0;
            self.dot_outbox_review = None;
            self.group_forward = None;
            self.group_recipients = None;
            self.set_group_watch(match (mode, selection) {
                (NavigationMode::Normal, Selection::Room(id)) => Some((id, 0, 0, Id::new_v4())),
                _ => None,
            });
        }
        self.room_history_member = None;
        if management {
            self.dot_pane = DotPane::Settings;
            self.workbench_page = WorkbenchPage::Chat;
            self.inspector = true;
        }
        self.close_add_dialog(w, cx);
        self.room_creating = false;
        self.close_command_palette(w, cx);
        if changed && mode == NavigationMode::Normal && !management {
            self.begin_fresh_direct_tail();
        }
        if selection == Selection::Search {
            self.search_query.read(cx).focus_handle(cx).focus(w, cx);
        }
        cx.notify();
    }
    fn palette_entries(&self) -> Vec<palette_roster::PaletteEntry> {
        palette_roster::entries(&self.data, &self.credentials)
    }

    fn close_command_palette(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::WindowExt as _;
        if let Some((id, _)) = self.command_palette.take() {
            w.close_dialog_by_id(id, cx);
            cx.notify();
        }
    }

    fn open_command_palette(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::{
            WindowExt as _,
            command::{Command, CommandItem, CommandState},
        };
        // Do not bury a modal decision or discard any pending chat draft.
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.command_palette.is_some()
            || self.dot_batch_dialog.is_some()
            || self.rename_dialog.is_some()
            || self.clear_account_dialog.is_some()
            || self.remove_unused_dialog.is_some()
            || self.account_lifecycle_dialog.is_some()
            || self.archived_history_dialog.is_some()
            || self.sections_dialog.is_some()
            || self.room_remove_empty_dialog.is_some()
            || self.group_queue_removal_dialog.is_some()
            || self.group_queue_resume_dialog.is_some()
            || self.room_note_prompt_dialog.is_some()
            || self.library_url_review_dialog.is_some()
            || self.account_file_picker.is_some()
            || self.account_file_review.is_some()
            || self.install_account_dialog.is_some()
            || self.adding
            || self.room_creating
            || self.workbench_tool.is_some()
            || self.saved_document.is_some()
        {
            return;
        }
        if self.app_settings_has_draft(cx) {
            self.status =
                "Finish or copy the current draft before changing the selected target.".into();
            cx.notify();
            return;
        }
        let origin = (
            self.selection,
            self.group_management,
            self.app_settings_open,
            self.profile_switch_route_generation,
            self.app_settings_scope_generation,
        );
        // The Command component returns its original input index even after
        // filtering. Capture that exact list for the whole modal lifetime.
        let entries = std::rc::Rc::new(self.palette_entries());
        let state = cx.new(|cx| CommandState::new(w, cx));
        let state_for_dialog = state.clone();
        let weak = cx.weak_entity();
        let focus_on_mount = std::rc::Rc::new(std::cell::Cell::new(true));
        let opening_id = std::rc::Rc::new(std::cell::Cell::new(None));
        let close_id = opening_id.clone();
        let handle = w.open_dialog(cx, move |dialog, _, _| {
            let entries = entries.clone();
            let state = state_for_dialog.clone();
            let focus_on_mount = focus_on_mount.clone();
            let weak_for_close = weak.clone();
            let weak_for_confirm = weak.clone();
            let close_id = close_id.clone();
            let confirm_id = close_id.clone();
            dialog
                .title("Command palette")
                .width(px(600.))
                .overlay_closable(false)
                .on_close(move |_, _, app| {
                    let _ = weak_for_close.update(app, |view, cx| {
                        if view
                            .command_palette
                            .as_ref()
                            .is_some_and(|(id, _)| Some(*id) == close_id.get())
                        {
                            view.command_palette = None;
                            cx.notify();
                        }
                    });
                })
                .content(move |content, window, app| {
                    if focus_on_mount.replace(false) {
                        let focus_state = state.clone();
                        window.defer(app, move |window, app| {
                            focus_state.read(app).focus_handle(app).focus(window, app);
                        });
                    }
                    let choices = entries.clone();
                    let owner = weak_for_confirm.clone();
                    let confirm_id = confirm_id.clone();
                    content.child(
                        Command::new(&state)
                            .placeholder("Search commands and chats…")
                            .aria_label("Search commands and chats")
                            .accessibility_id("conclave.command-palette.query")
                            .bordered(false)
                            .max_h(window.viewport_size().height * 0.60)
                            .items(entries.iter().map(|entry| {
                                CommandItem::new()
                                    .label(entry.label.clone())
                                    .keywords(entry.keywords.iter().cloned())
                            }))
                            .on_confirm(move |index, w, app| {
                                let Some(entry) = (index.section == 0 && index.column == 0)
                                    .then(|| choices.get(index.row))
                                    .flatten()
                                else {
                                    return;
                                };
                                let target = entry.target;
                                let _ = owner.update(app, |view, cx| {
                                    if !view
                                        .command_palette
                                        .as_ref()
                                        .is_some_and(|(id, _)| Some(*id) == confirm_id.get())
                                    {
                                        return;
                                    }
                                    // An account claimed by a group while the palette is open
                                    // must not silently select a different conversation.
                                    let current = view.palette_entries();
                                    if origin
                                        != (
                                            view.selection,
                                            view.group_management,
                                            view.app_settings_open,
                                            view.profile_switch_route_generation,
                                            view.app_settings_scope_generation,
                                        )
                                        || view.app_settings_has_draft(cx)
                                        || !current.iter().any(|candidate| candidate == entry)
                                    {
                                        view.close_command_palette(w, cx);
                                        view.status =
                                            "Navigation changed; reopen the command palette."
                                                .into();
                                        cx.notify();
                                        return;
                                    }
                                    view.close_command_palette(w, cx);
                                    view.navigate(target, w, cx);
                                    view.defer_palette_composer_focus(target, w, cx);
                                });
                            }),
                    )
                })
        });
        opening_id.set(Some(handle));
        self.command_palette = Some((handle, state));
        cx.notify();
    }
    fn start_search(&mut self, cx: &mut Context<Self>) {
        if self.search_busy {
            return;
        }
        let query = self.search_query.read(cx).value();
        let snapshot = self.data.clone();
        self.search_revision = Id::new_v4();
        let revision = self.search_revision;
        let navigation = self.profile_switch_route_generation;
        self.search_query_observed = query.clone();
        self.search_result_query = None;
        let worker_query = query.clone();
        self.search_busy = true;
        self.search_open = None;
        self.search_results = Default::default();
        self.status = "Searching local transcripts…".into();
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { conclave::search::search(&snapshot, &worker_query, 100) });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.search_busy = false;
                if this.search_revision != revision
                    || this.search_query.read(cx).value() != query
                    || this.selection != Selection::Search
                    || this.profile_switch_route_generation != navigation
                {
                    cx.notify();
                    return;
                }
                match result {
                    Ok(mut results) => {
                        let before = results.hits.len();
                        results.hits.retain(|hit| {
                            conclave::search::resolve(&this.data, &hit.source, hit.message)
                                .is_some()
                        });
                        if before != results.hits.len() {
                            this.status = "Some search results changed. Search again.".into();
                            this.search_results = Default::default();
                            cx.notify();
                            return;
                        }
                        this.status = format!(
                            "{} local matches • {} shown{}",
                            results.total,
                            results.hits.len(),
                            if results.scan_limited {
                                " • scan limit reached"
                            } else {
                                ""
                            }
                        );
                        this.search_result_query = Some(query);
                        this.search_results = results;
                    }
                    Err(e) => this.status = e.to_string(),
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn search_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut view = v_flex()
            .size_full()
            .min_h_0()
            .p_5()
            .gap_3()
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::BOLD)
                    .child("Search local transcripts"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("Direct chats, rooms and archived sessions • never contacts a provider"),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .id("global-search-query")
                            .flex_1()
                            .child(Input::new(&self.search_query))
                            .test_support(),
                    )
                    .child(
                        Button::new("run-search")
                            .label("Search")
                            .disabled(self.search_busy)
                            .on_click(cx.listener(|this, _, _, cx| this.start_search(cx))),
                    ),
            )
            .child(div().text_sm().child(format!(
                "{} matches, {} shown{}",
                self.search_results.total,
                self.search_results.hits.len(),
                if self.search_results.scan_limited {
                    " • partial scan"
                } else {
                    ""
                }
            )));
        if let Some((source, id)) = &self.search_open {
            let message = conclave::search::resolve(&self.data, source, *id);
            view = view.child(
                v_flex()
                    .gap_2()
                    .p_3()
                    .border_1()
                    .border_color(cx.theme().border)
                    .child(
                        h_flex()
                            .justify_between()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Exact message • read-only"),
                            )
                            .child(Button::new("close-search-hit").label("Close").on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.search_open = None;
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(
                        div()
                            .id("search-exact")
                            .max_h(px(240.))
                            .overflow_y_scroll()
                            .child(message.map(|m| m.text.clone()).unwrap_or_else(|| {
                                "Message moved or no longer exists. Search again.".into()
                            })),
                    ),
            );
        }
        let jump_pins = self.search_jump_pins(cx);
        view.child(
            div()
                .id("search-results")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(
                    v_flex()
                        .gap_2()
                        .children(self.search_results.hits.iter().zip(jump_pins).enumerate().map(
                            |(index, (hit,jump_pin))| {
                                let source = hit.source.clone();
                                let id = hit.message;
                                let archived = matches!(&source, conclave::search::Source::Account(id) if self.data.is_account_archived(*id));
                                v_flex()
                                    .gap_1()
                                    .p_3()
                                    .border_1()
                                    .border_color(cx.theme().border)
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(format!("{} • {}{}", hit.title, hit.sender, if archived { " · Archived local account" } else { "" })),
                                    )
                                    .child(div().text_sm().child(hit.snippet.clone()))
                                    .child(
                                        Button::new(SharedString::from(format!(
                                            "search-hit-{index}"
                                        )))
                                        .label("Read exact message")
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                this.search_open = Some((source.clone(), id));
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                    .when_some(jump_pin, |row,pin| row.child(
                                        Button::new(SharedString::from(format!("search-jump-{index}")))
                                            .small()
                                            .label("Open in conversation")
                                            .tooltip("Reveal this exact local message without starting observation")
                                            .on_click(cx.listener(move |this,_,w,cx|{this.open_search_jump(&pin,w,cx);}))
                                    ))
                            },
                        )),
                ),
        )
    }
    // Local display-only state; the rail never changes a chat or its draft.
    // BotArk Sidebar.tsx keeps the avatar navigation while moving expand and
    // quick actions to the rail's bottom. Expanded controls are restored intact.
    fn toggle_account_pin(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.selection != Selection::Account(id)
            || self.group_management
            || self
                .data
                .active_account(id, conclave::active_route::RouteUse::Direct)
                .is_err()
        {
            self.status = "Select a direct account before changing its local pin.".into();
            cx.notify();
            return;
        }
        self.sidebar_pin_menu_open = None;
        let pinned = !self.data.is_account_pinned(id);
        self.status = match self.store.save_account_pin(&mut self.data, id, pinned) {
            Ok(()) if pinned => "Pinned this account locally.".into(),
            Ok(()) => "Unpinned this account locally.".into(),
            Err(error) => format!("Pin not changed: {error}"),
        };
        cx.notify();
    }
    fn toggle_room_pin(&mut self, id: Id, expected: bool, w: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::WindowExt as _;
        if self.selection != Selection::Room(id)
            || self.group_management
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.vault_busy
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
        {
            return;
        }
        self.sidebar_pin_menu_open = None;
        self.status = match self
            .store
            .save_room_pin(&mut self.data, id, expected, !expected)
        {
            Ok(()) if !expected => "Pinned this group locally.".into(),
            Ok(()) => "Unpinned this group locally.".into(),
            Err(e) => format!("Group pin not changed: {e}"),
        };
        cx.notify();
    }
    fn pinned_room_avatar(
        &self,
        r: &conclave::Room,
        single: Pixels,
        multiple: Pixels,
    ) -> AnyElement {
        use gpui_kit::component::avatar::{Avatar, AvatarGroup};
        let avatars: Vec<_> = r
            .members
            .iter()
            .filter_map(|id| self.data.account(*id).ok())
            .map(|a| self.bot_avatar(a.id, a.name.clone()))
            .collect();
        if avatars.is_empty() {
            Avatar::new()
                .name("Group")
                .with_size(single)
                .into_any_element()
        } else if avatars.len() == 1 {
            avatars
                .into_iter()
                .next()
                .unwrap()
                .with_size(single)
                .into_any_element()
        } else {
            AvatarGroup::new()
                .children(avatars)
                .with_size(multiple)
                .limit(2)
                .into_any_element()
        }
    }
    fn collapsed_account_button(
        &self,
        row: conclave::DirectDisplayAccount<'_>,
        cx: &mut Context<Self>,
    ) -> Button {
        let a = row.account();
        let id = a.id;
        Button::new(SharedString::from(format!("account-{id}")))
            .ghost()
            .size(px(44.))
            .p_0()
            .rounded(px(11.))
            .accessibility_label(self.unread_account_label(a, row.pinned()))
            .accessibility_id(format!("conclave.sidebar.account.{id}"))
            .aria_selected(self.selection == Selection::Account(id))
            .tooltip(a.name.clone())
            .when(self.selection == Selection::Account(id), |b| b.primary())
            .child(self.unread_avatar(
                id,
                self.bot_avatar(a.id, a.name.clone()).with_size(px(34.)),
                9,
                cx,
            ))
            .on_click(
                cx.listener(move |this, _, w, cx| this.navigate(Selection::Account(id), w, cx)),
            )
            .map(|button| {
                self.sidebar_keyboard
                    .button(sidebar_keyboard::Row::Account(id), button, cx)
            })
    }
    fn collapsed_room_button(&self, r: &conclave::Room, cx: &mut Context<Self>) -> Button {
        let id = r.id;
        let pinned = self.data.is_room_pinned(id);
        Button::new(SharedString::from(format!("room-{id}")))
            .ghost()
            .size(px(44.))
            .p_0()
            .rounded(px(11.))
            .accessibility_label(self.group_unread_room_label(r, pinned))
            .accessibility_id(format!("conclave.sidebar.room.{id}"))
            .aria_selected(self.selection == Selection::Room(id))
            .tooltip(r.name.clone())
            .when(self.selection == Selection::Room(id), |b| b.primary())
            .child(self.group_unread_avatar(
                id,
                self.pinned_room_avatar(r, px(34.), px(19.)),
                9,
                cx,
            ))
            .on_click(cx.listener(move |this, _, w, cx| this.navigate(Selection::Room(id), w, cx)))
            .map(|button| {
                self.sidebar_keyboard
                    .button(sidebar_keyboard::Row::Room(id), button, cx)
            })
    }
    fn pinned_room_tile(&self, r: &conclave::Room, cx: &mut Context<Self>) -> AnyElement {
        let id = r.id;
        Button::new(SharedString::from(format!("room-{id}")))
            .flex_1()
            .min_w_0()
            .h(px(98.))
            .rounded(px(16.))
            .accessibility_label(self.group_unread_room_label(r, true))
            .accessibility_id(format!("conclave.sidebar.room.{id}"))
            .aria_selected(self.selection == Selection::Room(id))
            .tooltip(r.name.clone())
            .when(self.selection == Selection::Room(id), |b| b.primary())
            .child(
                v_flex()
                    .w_full()
                    .min_w_0()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .h(px(48.))
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(self.group_unread_avatar(
                                id,
                                self.pinned_room_avatar(r, px(48.), px(26.)),
                                99,
                                cx,
                            )),
                    )
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .text_center()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .truncate()
                            .child(r.name.clone()),
                    ),
            )
            .on_click(cx.listener(move |this, _, w, cx| this.navigate(Selection::Room(id), w, cx)))
            .map(|button| {
                self.sidebar_keyboard
                    .button(sidebar_keyboard::Row::Room(id), button, cx)
            })
            .map(|button| self.sidebar_pin_menu(sidebar_keyboard::Row::Room(id), true, button, cx))
    }
    // Keep the established sidebar hit frames separate from Button's
    // semantic icon scale. Sizable custom pixels also enlarge the glyph;
    // stock Small content stays compact without reducing the click target.
    fn collapsed_sidebar(
        &self,
        roster: sidebar_keyboard::Roster<'_>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        use gpui_kit::component::IconName;
        let sidebar_keyboard::Roster {
            pinned: pinned_direct,
            pinned_rooms,
            regular,
            rooms,
            ..
        } = roster;
        let direct_accounts = regular.into_iter().flat_map(|section| section.rows);
        v_flex()
            .id("sidebar-collapsed-rail")
            .test_support()
            .w(sidebar_lane_width(true))
            .h_full()
            .min_h_0()
            .flex_shrink_0()
            .bg(cx.theme().sidebar)
            .text_color(cx.theme().sidebar_foreground)
            .border_r_1()
            .border_color(cx.theme().sidebar_border)
            .items_center()
            .child(div().h(px(42.)).flex_shrink_0())
            .child(
                v_flex()
                    .w_full()
                    .px_1()
                    .min_h_0()
                    .flex_1()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("workspace")
                            .ghost()
                            .small()
                            .size(px(44.))
                            .icon(IconName::LayoutDashboard)
                            .accessibility_label("Workspace")
                            .accessibility_id("conclave.sidebar.workspace")
                            .aria_selected(self.selection == Selection::Workspace)
                            .tooltip("Workspace")
                            .when(self.selection == Selection::Workspace, |b| b.primary())
                            .on_click(cx.listener(|this, _, w, cx| {
                                this.navigate(Selection::Workspace, w, cx)
                            })),
                    )
                    .child(self.live_runs_button(true, cx))
                    .child(
                        v_flex()
                            .id("sidebar-direct-list")
                            .track_scroll(self.sidebar_keyboard.direct_scroll(true))
                            .test_support()
                            .w_full()
                            .min_h_0()
                            .flex_1()
                            .items_center()
                            .overflow_y_scroll()
                            .children(
                                pinned_direct
                                    .into_iter()
                                    .map(|a| self.collapsed_account_button(a, cx)),
                            )
                            .children(
                                pinned_rooms
                                    .into_iter()
                                    .map(|r| self.collapsed_room_button(r, cx)),
                            )
                            .children(
                                direct_accounts
                                    .into_iter()
                                    .map(|a| self.collapsed_account_button(a, cx)),
                            ),
                    )
                    .when(!rooms.is_empty(), |rail| {
                        rail.child(
                            v_flex()
                                .id("sidebar-group-list")
                                .track_scroll(self.sidebar_keyboard.group_scroll(true))
                                .test_support()
                                .w_full()
                                .min_h_0()
                                .flex_shrink_0()
                                .h(px(4. + 44. * rooms.len() as f32))
                                .max_h(relative(0.4))
                                .items_center()
                                .overflow_y_scroll()
                                .pt_1()
                                .border_t_1()
                                .border_color(cx.theme().sidebar_border)
                                .children(
                                    rooms.into_iter().map(|r| self.collapsed_room_button(r, cx)),
                                ),
                        )
                    }),
            )
            .child(
                v_flex()
                    .items_center()
                    .flex_shrink_0()
                    .gap_1()
                    .py_2()
                    .child(
                        Button::new("sidebar-expand")
                            .ghost()
                            .small()
                            .size(px(34.))
                            .rounded(px(17.))
                            .icon(IconName::PanelLeftOpen)
                            .accessibility_label("Expand sidebar")
                            .accessibility_id("conclave.sidebar.toggle")
                            .aria_expanded(false)
                            .track_focus(&self.sidebar_toggle_focus)
                            .tooltip("Expand sidebar")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.sidebar_collapsed = false;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("add")
                            .ghost()
                            .small()
                            .size(px(34.))
                            .rounded(px(17.))
                            .icon(IconName::Plus)
                            .accessibility_label("Add account")
                            .accessibility_id("conclave.sidebar.add")
                            .tooltip(if cx.platform_info().is_mac() {
                                "Add account (Cmd+N)"
                            } else {
                                "Add account (Ctrl+N)"
                            })
                            .on_click(cx.listener(|this, _, w, cx| this.open_add_dialog(w, cx))),
                    )
                    .child(
                        Button::new("command-palette")
                            .ghost()
                            .small()
                            .size(px(34.))
                            .rounded(px(17.))
                            .icon(IconName::Search)
                            .accessibility_label("Search")
                            .accessibility_id("conclave.sidebar.palette")
                            .aria_expanded(self.command_palette.is_some())
                            .tooltip("Search commands and chats")
                            .when(self.command_palette.is_some(), |b| b.primary())
                            .on_click(
                                cx.listener(|this, _, w, cx| this.open_command_palette(w, cx)),
                            ),
                    )
                    .child(
                        Button::new("sidebar-prompts-open")
                            .ghost()
                            .small()
                            .size(px(34.))
                            .rounded(px(17.))
                            .icon(IconName::BookOpen)
                            .accessibility_label("Prompt library")
                            .accessibility_id("conclave.sidebar.prompts")
                            .tooltip("Prompt library")
                            .on_click(cx.listener(|this, _, w, cx| {
                                this.open_workbench_tool(WorkbenchPage::Prompts, w, cx)
                            })),
                    )
                    .child(
                        Button::new("app-settings-open")
                            .secondary()
                            .small()
                            .size(px(34.))
                            .rounded(px(17.))
                            .icon(IconName::Settings)
                            .accessibility_label("Settings & accounts")
                            .accessibility_id("conclave.sidebar.settings")
                            .aria_selected(self.app_settings_open)
                            .tooltip("Settings & accounts")
                            .when(self.app_settings_open, |b| b.primary())
                            .on_click(cx.listener(|this, _, w, cx| this.open_app_settings(w, cx))),
                    ),
            )
    }
    fn toggle_sidebar_section(
        &mut self,
        section: Id,
        revision: Option<Id>,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) {
        // Only a currently displayed named regular section can be toggled.
        // Rail, pin grid, group ownership and the current selection are not
        // modified by this display preference.
        if self.sidebar_collapsed
            || !self.data.accounts.iter().any(|a| {
                self.data
                    .active_account_for(a, conclave::active_route::RouteUse::Direct)
                    .is_ok()
                    && !self.data.is_account_pinned(a.id)
                    && self.data.local_sections().assigned_section(a.id) == Some(section)
            })
        {
            return;
        }
        if let Err(error) =
            self.store
                .toggle_local_section(&mut self.data, section, revision, collapsed)
        {
            self.status = format!("Section display preference not saved: {error}.");
        }
        cx.notify();
    }
    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let roster = sidebar_keyboard::Roster::capture(&self.data, self.sidebar_collapsed);
        self.sidebar_keyboard
            .sync(&roster, self.sidebar_collapsed, cx);
        if self.sidebar_collapsed {
            return self.collapsed_sidebar(roster, cx).into_any_element();
        }
        use gpui_kit::component::{
            Icon, IconName,
            avatar::{Avatar, AvatarGroup},
        };
        let sidebar_keyboard::Roster {
            pinned,
            pinned_rooms,
            regular,
            rooms,
            named,
        } = roster;
        let direct_count = pinned.len() + regular.iter().map(|s| s.rows.len()).sum::<usize>();
        // BotArk BotList.tsx: pinned local bots, then pinned groups; no
        // duplicated regular row or hidden grid when every bot is grouped.
        enum PinnedTile<'a> {
            Account(&'a Account),
            Room(&'a conclave::Room),
        }
        let pinned_tiles: Vec<_> = pinned
            .iter()
            .map(|row| PinnedTile::Account(row.account()))
            .chain(pinned_rooms.iter().copied().map(PinnedTile::Room))
            .collect();
        let columns = if pinned_tiles.len() <= 2 { 2 } else { 3 };
        let group_count = rooms.len();
        // Same local message rows used by the transcript; only one line.
        // Never read credentials, other chats, or remote history for previews.
        let preview = sidebar_preview::snippet;
        // Upstream SidebarRow uses a 54px row and a short relative timestamp.
        // Only use a real local journal timestamp; no synthesized activity.
        let now = conclave::now_ms();
        let short_time = |stamp: u64| -> String {
            if stamp == 0 || stamp > now {
                return String::new();
            }
            let minutes = (now - stamp) / 60_000;
            match minutes {
                0 => "now".into(),
                1..=59 => format!("{minutes}m"),
                60..=1439 => format!("{}h", minutes / 60),
                1440..=10079 => format!("{}d", minutes / 1440),
                _ => time::OffsetDateTime::from_unix_timestamp((stamp / 1000) as i64)
                    .map(|dt| format!("{}/{}", u8::from(dt.month()), dt.day()))
                    .unwrap_or_default(),
            }
        };
        // Named sections are a local display preference only. Apply them to
        // the exact already-filtered regular direct accounts: never render a
        // grouped DM or duplicate a pinned account from the mixed pin grid.
        // Reuse the same Button, ID, accessibility label and 54px hitbox.
        let render_regular = |row: conclave::DirectDisplayAccount<'_>, cx: &mut Context<Self>| {
            let a = row.account();
            let id = a.id;
            let selected = self.selection == Selection::Account(id);
            let last = self.data.messages(id).last();
            let stamp = last
                .map(|m| short_time(m.created_at_ms))
                .unwrap_or_default();
            let secondary =
                sidebar_preview::direct(row).unwrap_or_else(|| "No local messages".into());
            let muted = if selected {
                cx.theme().button_primary_foreground
            } else {
                cx.theme().muted_foreground
            };
            Button::new(SharedString::from(format!("account-{id}")))
                .ghost()
                .w_full()
                .min_w_0()
                .h(px(54.))
                .px_2()
                .rounded(px(11.))
                .accessibility_label(self.unread_account_label(a, false))
                .accessibility_id(format!("conclave.sidebar.account.{id}"))
                .aria_selected(selected)
                .tooltip(a.name.clone())
                .when(selected, |b| b.primary())
                .child(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .items_center()
                        .gap(px(10.))
                        .child(
                            self.bot_avatar(a.id, a.name.clone())
                                .with_size(px(38.))
                                .flex_shrink_0(),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_0()
                                .child(
                                    h_flex()
                                        .items_center()
                                        .min_w_0()
                                        .gap_1()
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_sm()
                                                .font_weight(FontWeight::MEDIUM)
                                                .truncate()
                                                .child(a.name.clone()),
                                        )
                                        .when(!stamp.is_empty(), |row| {
                                            row.child(
                                                div()
                                                    .flex_shrink_0()
                                                    .text_xs()
                                                    .text_color(muted)
                                                    .child(stamp),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(muted)
                                        .truncate()
                                        .child(secondary.clone().test_text(secondary)),
                                ),
                        )
                        .when_some(self.unread_summary(id), |row, summary| {
                            row.child(self.unread_inline_badge(id, summary))
                        }),
                )
                .on_click(
                    cx.listener(move |this, _, w, cx| this.navigate(Selection::Account(id), w, cx)),
                )
                .map(|button| {
                    self.sidebar_keyboard
                        .button(sidebar_keyboard::Row::Account(id), button, cx)
                })
                .map(|button| {
                    self.sidebar_pin_menu(sidebar_keyboard::Row::Account(id), false, button, cx)
                })
        };
        let sections = self.data.local_sections();
        let regular_rows: Vec<AnyElement> = if !named {
            regular
                .into_iter()
                .flat_map(|section| section.rows)
                .map(|a| render_regular(a, cx))
                .collect()
        } else {
            let mut rows = Vec::new();
            let mut render_section =
                |id: Option<Id>,
                 name: &str,
                 collapsed: bool,
                 accounts: Vec<conclave::DirectDisplayAccount<'_>>| {
                    let element_id = id.map_or_else(
                        || "sidebar-section-default".to_owned(),
                        |id| format!("sidebar-section-{id}"),
                    );
                    let heading = if let Some(id) = id {
                        let revision = sections.revision();
                        let count = accounts.len();
                        let accessible_label = if collapsed {
                            format!("{name}, {count} hidden")
                        } else {
                            name.to_owned()
                        };
                        Button::new(SharedString::from(format!("sidebar-section-toggle-{id}")))
                            .ghost()
                            .small()
                            .w_full()
                            .min_w_0()
                            .h(px(28.))
                            .px_2()
                            .accessibility_label(accessible_label)
                            .accessibility_id(format!("conclave.sidebar.section.{id}.toggle"))
                            .aria_expanded(!collapsed)
                            .tooltip(if collapsed {
                                "Expand section"
                            } else {
                                "Collapse section"
                            })
                            .child(
                                h_flex()
                                    .w_full()
                                    .min_w_0()
                                    .items_center()
                                    .gap_1()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_left()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(cx.theme().muted_foreground)
                                            .truncate()
                                            .child(name.to_owned()),
                                    )
                                    .when(collapsed, |row| {
                                        row.child(
                                            div()
                                                .flex_shrink_0()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .child(count.to_string()),
                                        )
                                    })
                                    .child(
                                        Icon::new(if collapsed {
                                            IconName::ChevronRight
                                        } else {
                                            IconName::ChevronDown
                                        })
                                        .xsmall(),
                                    ),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_sidebar_section(id, revision, collapsed, cx)
                            }))
                            .into_any_element()
                    } else {
                        // The default Bots heading is intentionally unchanged.
                        h_flex()
                            .h(px(28.))
                            .px_2()
                            .items_center()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .font_weight(FontWeight::MEDIUM)
                                    .truncate()
                                    .child(name.to_owned()),
                            )
                            .into_any_element()
                    };
                    // The existing sidebar list still owns scrolling. A closed
                    // section retains only its heading, never hidden row widgets.
                    let keys = std::iter::once(None)
                        .chain(
                            accounts
                                .iter()
                                .map(|a| Some(sidebar_keyboard::Row::Account(a.account().id))),
                        )
                        .collect();
                    self.sidebar_keyboard
                        .measure(v_flex(), keys)
                        .id(SharedString::from(element_id))
                        .role(gpui_kit::Role::Group)
                        .aria_label(format!("Local section: {name}"))
                        .gap_0()
                        .test_support()
                        .child(heading)
                        .when(!collapsed, |section| {
                            section.children(accounts.into_iter().map(|a| render_regular(a, cx)))
                        })
                        .into_any_element()
                };
            for section in regular {
                if let Some(named) = section.section {
                    rows.push(render_section(
                        Some(named.id()),
                        named.name(),
                        named.collapsed(),
                        section.rows,
                    ));
                } else {
                    rows.push(render_section(None, "Bots", false, section.rows));
                }
            }
            rows
        };
        // Independent scroll regions preserve the groups directly above the footer.
        let group_height = px(28. + 54. * group_count as f32);
        v_flex().w(sidebar_lane_width(false)).h_full().min_h_0().flex_shrink_0()
            .bg(cx.theme().sidebar).text_color(cx.theme().sidebar_foreground).border_r_1()
            .border_color(cx.theme().sidebar_border)
            .gap_0()
            .child(h_flex().h(px(54.)).px_3().flex_shrink_0().items_center().justify_end()
                .child(h_flex().items_center().gap_1()
                    .child(Button::new("sidebar-collapse").small().size(px(34.)).rounded(px(17.)).icon(IconName::PanelLeftClose)
                        .accessibility_label("Collapse sidebar").accessibility_id("conclave.sidebar.toggle")
                        .aria_expanded(true).track_focus(&self.sidebar_toggle_focus).tooltip("Collapse sidebar")
                        .on_click(cx.listener(|this,_,_,cx|{this.sidebar_collapsed=true;cx.notify();})))
                    .child(Button::new("command-palette").small().size(px(34.)).rounded(px(17.)).icon(IconName::Search)
                        .accessibility_label("Search").accessibility_id("conclave.sidebar.palette")
                        .aria_expanded(self.command_palette.is_some()).tooltip("Search commands and chats")
                        .when(self.command_palette.is_some(),|b|b.primary())
                        .on_click(cx.listener(|this,_,w,cx|this.open_command_palette(w,cx))))
                    .child(Button::new("add").small().size(px(34.)).rounded(px(17.)).icon(IconName::Plus)
                        .accessibility_label("Add account").accessibility_id("conclave.sidebar.add").tooltip(if cx.platform_info().is_mac() {"Add account (Cmd+N)"} else {"Add account (Ctrl+N)"})
                        .on_click(cx.listener(|this,_,w,cx|{
                            this.open_add_dialog(w,cx);
                        })))))
            .child(v_flex().px_2().pb_2().gap_1().flex_1().min_h_0()
                .child(Button::new("workspace").ghost().w_full().small().px_2()
                    .accessibility_label("Workspace").accessibility_id("conclave.sidebar.workspace")
                    .aria_selected(self.selection==Selection::Workspace)
                    .child(h_flex().w_full().items_center().gap_2().child(IconName::LayoutDashboard).child("Workspace"))
                    .when(self.selection==Selection::Workspace,|b|b.primary())
                    .on_click(cx.listener(|this,_,w,cx|this.navigate(Selection::Workspace,w,cx))))
                .child(self.live_runs_button(false,cx))
                .child(v_flex().min_h_0().flex_1()
                    .when(direct_count==0&&pinned_tiles.is_empty(),|s|s.child(div().text_xs().text_color(cx.theme().muted_foreground).child("No direct chats")))
                    .when(direct_count>0||!pinned_tiles.is_empty(),|s|s.child(v_flex().id("sidebar-direct-list").track_scroll(self.sidebar_keyboard.direct_scroll(false)).flex_1().min_h(px(40.)).overflow_y_scroll().gap_0()
                        .when(!pinned_tiles.is_empty(),|list|list.child(v_flex().id("sidebar-pinned-grid").test_support().gap_1().pb_2()
                            .children(pinned_tiles.chunks(columns).map(|row|{
                                let keys=row.iter().map(|tile|Some(match tile{PinnedTile::Account(a)=>sidebar_keyboard::Row::Account(a.id),PinnedTile::Room(r)=>sidebar_keyboard::Row::Room(r.id)})).collect();
                                self.sidebar_keyboard.measure(h_flex(),keys).gap_1().items_center()
                                    .children(row.iter().map(|tile|match tile{
                                        PinnedTile::Room(room)=>self.pinned_room_tile(room,cx),
                                        PinnedTile::Account(a)=>{
                                        let id=a.id;
                                        Button::new(SharedString::from(format!("account-{id}"))).flex_1().min_w_0().h(px(98.)).rounded(px(16.))
                                            .accessibility_label(self.unread_account_label(a,true))
                                            .accessibility_id(format!("conclave.sidebar.account.{id}"))
                                            .aria_selected(self.selection==Selection::Account(id)).tooltip(a.name.clone())
                                            .when(self.selection==Selection::Account(id),|b|b.primary())
                                            .child(v_flex().w_full().min_w_0().items_center().gap_1()
                                                .child(self.unread_avatar(id, self.bot_avatar(a.id,a.name.clone()).with_size(px(48.)),99,cx))
                                                .child(div().w_full().min_w_0().text_center().text_xs().font_weight(FontWeight::MEDIUM).truncate().child(a.name.clone())))
                                            .on_click(cx.listener(move|this,_,w,cx|this.navigate(Selection::Account(id),w,cx)))
                                            .map(|button|self.sidebar_keyboard.button(sidebar_keyboard::Row::Account(id),button,cx))
                                            .map(|button|self.sidebar_pin_menu(sidebar_keyboard::Row::Account(id),true,button,cx))
                                        }
                                    }))
                                    .children((row.len()..columns).map(|_|div().flex_1().min_w_0()))
                            }))))
                        .children(regular_rows).test_support())))
                .child(v_flex().gap_0().min_h_0().flex_shrink_0()
                    .when(group_count>0,|s|s.h(group_height).max_h(relative(0.4)))
                    .child(h_flex().h(px(28.)).px_2().border_t_1().border_color(cx.theme().sidebar_border).flex_shrink_0().items_center().justify_between()
                        .child(div().text_xs().text_color(cx.theme().muted_foreground).font_weight(FontWeight::MEDIUM).child("Group chats"))
                        .child(Button::new("new-room").ghost().small().icon(IconName::Plus)
                            .accessibility_label("New group").accessibility_id("conclave.sidebar.new-group").tooltip("New group")
                            .on_click(cx.listener(|this,_,w,cx|{
                                if this.group_text_reference_active() || this.room_note_prompt_dialog.is_some() || this.reply_intent_pending() || !this.composer.read(cx).value().trim().is_empty() || this.native.has_draft(cx) || this.attachment_draft_pending(cx) {
                                    this.status="Finish or copy the current draft, cancel any reply, or explicitly discard selected attachments before creating a group.".into();cx.notify();return;
                                }
                                this.close_add_dialog(w,cx);
                                this.stop_dot_watch();this.discard_dot_credential_draft(w,cx);this.leave_app_settings(w,cx);this.room_creating=true;this.room_members.clear();this.adding=false;cx.notify();
                            }))))
                    .when(group_count==0,|s|s.child(div().text_xs().text_color(cx.theme().muted_foreground).child(if pinned_rooms.is_empty(){"No group chats"}else{"All group chats pinned"})))
                    .when(group_count>0,|s|s.child(v_flex().id("sidebar-group-list").track_scroll(self.sidebar_keyboard.group_scroll(false)).flex_1().min_h(px(40.)).overflow_y_scroll().gap_0()
                        .children(rooms.into_iter().map(|r|{
                            let id=r.id;
                            let selected=self.selection==Selection::Room(id);
                            let muted=if selected{cx.theme().button_primary_foreground}else{cx.theme().muted_foreground};
                            let last=r.messages.last();
                            let stamp=last.map(|m|short_time(m.created_at_ms)).unwrap_or_default();
                            let secondary=last.map(|m|preview(&conclave::export::current_transcript_row(&self.data,conclave::export_html::TranscriptTarget::Group(id),m).text)).filter(|s|!s.is_empty()).unwrap_or_else(||format!("{} member{}",r.members.len(),if r.members.len()==1{""}else{"s"}));
                            let avatars:Vec<_>=r.members.iter().filter_map(|member|self.data.account(*member).ok()).map(|a|self.bot_avatar(a.id,a.name.clone())).collect();
                            Button::new(SharedString::from(format!("room-{id}"))).ghost().w_full().min_w_0().h(px(54.)).px_2().rounded(px(11.))
                                .accessibility_label(self.group_unread_room_label(r,false))
                                .accessibility_id(format!("conclave.sidebar.room.{id}"))
                                .aria_selected(selected).tooltip(r.name.clone())
                                .when(selected,|b|b.primary())
                                .child(h_flex().w_full().min_w_0().items_center().gap(px(10.))
                                    .child(div().w(px(38.)).flex_shrink_0().child(if avatars.is_empty(){
                                        Avatar::new().name("Group").with_size(px(38.)).into_any_element()
                                    }else if avatars.len()==1{
                                        avatars.into_iter().next().unwrap().with_size(px(38.)).into_any_element()
                                    }else{AvatarGroup::new().children(avatars).with_size(px(22.)).limit(2).into_any_element()}))
                                    .child(v_flex().flex_1().min_w_0().gap_0()
                                        .child(h_flex().items_center().min_w_0().gap_1()
                                            .child(div().flex_1().min_w_0().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(r.name.clone()))
                                            .when(!stamp.is_empty(),|row|row.child(div().flex_shrink_0().text_xs().text_color(muted).child(stamp))))
                                        .child(div().text_xs().text_color(muted).truncate().child(secondary.clone().test_text(secondary))))
                                    .when_some(self.group_unread_summary(id),|row,summary|row.child(self.group_unread_tag(id,summary,false))))
                                .on_click(cx.listener(move|this,_,w,cx|this.navigate(Selection::Room(id),w,cx)))
                                .map(|button|self.sidebar_keyboard.button(sidebar_keyboard::Row::Room(id),button,cx))
                                .map(|button|self.sidebar_pin_menu(sidebar_keyboard::Row::Room(id),false,button,cx))
                        })).test_support()))))
            .child(v_flex().flex_shrink_0().gap_1().px_2().py_2().border_t_1().border_color(cx.theme().sidebar_border)
                .when(self.advanced_navigation,|footer|footer
                    .child(h_flex().gap_1()
                        .child(Button::new("local-search").small().flex_1().min_w_0().label("Search transcripts")
                            .accessibility_id("conclave.sidebar.search-transcripts").aria_selected(self.selection==Selection::Search)
                            .when(self.selection==Selection::Search,|b|b.primary())
                            .on_click(cx.listener(|this,_,w,cx|this.navigate(Selection::Search,w,cx)))))
                    .child(h_flex().gap_1()
                        .child(Button::new("prompt-schedules").small().flex_1().min_w_0().label("Schedules")
                            .accessibility_id("conclave.sidebar.schedules").aria_selected(self.selection==Selection::Schedules).when(self.selection==Selection::Schedules,|b|b.primary()).on_click(cx.listener(|this,_,w,cx|this.navigate(Selection::Schedules,w,cx))))
                        .child(Button::new("slack-workspace").small().label("Slack")
                            .accessibility_id("conclave.sidebar.slack").aria_selected(self.selection==Selection::Slack).on_click(cx.listener(|this,_,w,cx|this.navigate(Selection::Slack,w,cx))))
                        .child(Button::new("mcp-workspace").small().label("MCP")
                            .accessibility_id("conclave.sidebar.mcp").aria_selected(self.selection==Selection::Mcp).on_click(cx.listener(|this,_,w,cx|this.navigate(Selection::Mcp,w,cx))))))
                .child(h_flex().gap_1().items_center()
                    .child(Button::new("app-settings-open").secondary().h(px(36.)).flex_1().min_w_0().rounded(px(18.))
                        .accessibility_label("Settings & accounts").accessibility_id("conclave.sidebar.settings")
                        .aria_selected(self.app_settings_open)
                        .child(h_flex().w_full().items_center().gap_2()
                            .child(Avatar::new().name("Conclave").with_size(px(24.)).flex_shrink_0())
                            .child(div().flex_1().min_w_0().text_sm().font_weight(FontWeight::MEDIUM).truncate().child("Settings & accounts"))
                            .child(IconName::Settings))
                        .when(self.app_settings_open,|b|b.primary())
                        .on_click(cx.listener(|this,_,w,cx|this.open_app_settings(w,cx))))
                    .child(Button::new("sidebar-prompts-open").ghost().small().size(px(34.)).rounded(px(17.)).icon(IconName::BookOpen)
                        .accessibility_label("Prompt library").accessibility_id("conclave.sidebar.prompts").tooltip("Prompt library")
                        .on_click(cx.listener(|this,_,w,cx|this.open_workbench_tool(WorkbenchPage::Prompts,w,cx))))
                    .child(Button::new("advanced-navigation").ghost().with_size(px(34.)).rounded(px(17.)).label(if self.advanced_navigation{"▴"}else{"▾"}).accessibility_label("Additional navigation").accessibility_id("conclave.sidebar.additional")
                        .aria_expanded(self.advanced_navigation).tooltip("Workspace, commands, schedules and tools").on_click(cx.listener(|this,_,_,cx|{this.advanced_navigation = !this.advanced_navigation;cx.notify();})))))
            .into_any_element()
    }
    fn add_form(&self, max_height: Pixels, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::component::{
            form::{Field, Form},
            input::InputContentType,
        };
        let endpoint_label = if self.new_provider == Provider::Orca {
            "Absolute path to local Orca executable (no shell)"
        } else {
            "Endpoint"
        };
        let model_label = if self.new_provider == Provider::Dot {
            "Model (not applicable for Dot)"
        } else {
            "Model"
        };
        let model_required = self.new_provider.supported()
            && !matches!(
                self.new_provider,
                Provider::Dot
                    | Provider::Hark
                    | Provider::GrokBot
                    | Provider::DsBot
                    | Provider::Cue
                    | Provider::Orca
                    | Provider::Antigravity
                    | Provider::GeminiWeb
            );
        let regional_presets = conclave::regional::preset_models(self.new_provider);
        let muted = cx.theme().muted_foreground;
        let dot = self.new_provider == Provider::Dot;
        let advanced = !dot || self.add_dot_advanced;
        let workspace_visible = dot && self.add_dot_advanced;
        let custom_route = dot
            && (self.endpoint.read(cx).value().as_ref() != Provider::Dot.default_url()
                || !self.new_proxy.read(cx).value().is_empty()
                || !self.add_dot_workspace.read(cx).value().is_empty());
        let dialog = self.add_dialog;
        // The upstream wizard separates provider choice, credential input and
        // naming. Here these remain one local-only, explicit configuration
        // form; there is no browser login, import, or auto-connection step.
        v_flex()
            .id("add-bot-dialog")
            .gap_3()
            .min_h_0()
            .max_h(max_height)
            .overflow_y_scroll()
            .child(div().text_sm().text_color(muted)
                .child("Local account only. No automatic connection."))
            .child(v_flex().gap_1()
                .child(div().text_sm().font_weight(FontWeight::MEDIUM).child("Provider"))
                .when(!self.add_provider_expanded, |v| v.child(
                    Button::new(self.new_provider.label()).small()
                        .accessibility_id(SharedString::from(format!("conclave.add-bot.provider.{:?}", self.new_provider)))
                        .aria_selected(true).aria_expanded(false)
                        .label(format!("{} · Change provider", self.new_provider.label()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.add_dialog == dialog && this.add_review.is_none() {
                                this.add_provider_expanded = true;
                                cx.notify();
                            }
                        }))))
                .when(self.add_provider_expanded, |v| v.child(div().flex().flex_wrap().gap_2()
                    .children(Provider::ALL.into_iter().map(|p| {
                        Button::new(p.label())
                            .accessibility_id(SharedString::from(format!("conclave.add-bot.provider.{p:?}")))
                            .aria_selected(self.new_provider == p)
                            .label(if p.supported() { p.label().to_owned() }
                                else { format!("{} · planned", p.label()) })
                            .disabled(!p.supported())
                            .when(self.new_provider == p, |b| b.primary())
                            .on_click(cx.listener(move |this, _, w, cx| this.choose_provider(p, w, cx)))
                    })))))
            .child(Form::new()
                .child(Field::new().label("Account label").required(true)
                    .child(Input::new(&self.name).id("add-account-name")
                        .accessibility_id("conclave.add-bot.name").aria_label("Account label")))
                .when(dot, |form| form.child(Field::new().child(
                    Button::new("add-dot-advanced").small()
                        .label(if self.add_dot_advanced {"Hide advanced settings"} else if custom_route {"Advanced settings · custom route"} else {"Advanced settings"})
                        .aria_expanded(self.add_dot_advanced)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.add_dialog == dialog && this.new_provider == Provider::Dot && this.add_review.is_none() {
                                this.add_dot_advanced = !this.add_dot_advanced;
                                cx.notify();
                            }
                        })))))
                .when(advanced, |form| form.child(Field::new().label(endpoint_label).required(true)
                    .child(v_flex().gap_2()
                        .when(self.new_provider == Provider::Qwen, |v| {
                            v.child(h_flex().gap_2()
                                .child(Button::new("qwen-cn").label("China")
                                    .accessibility_id("conclave.add-bot.qwen-china")
                                    .on_click(cx.listener(|this, _, w, cx| {
                                        this.endpoint.update(cx, |i, cx| i.set_value(conclave::regional::QWEN_CN, w, cx));
                                        this.add_secret.update(cx, |i, cx| i.set_value("", w, cx));
                                        cx.notify();
                                    })))
                                .child(Button::new("qwen-intl").label("International")
                                    .accessibility_id("conclave.add-bot.qwen-international")
                                    .on_click(cx.listener(|this, _, w, cx| {
                                        this.endpoint.update(cx, |i, cx| i.set_value(conclave::regional::QWEN_INTL, w, cx));
                                        this.add_secret.update(cx, |i, cx| i.set_value("", w, cx));
                                        cx.notify();
                                    }))))
                        })
                        .child(Input::new(&self.endpoint).id("add-account-endpoint")
                            .accessibility_id("conclave.add-bot.endpoint").aria_label(endpoint_label)
                            .when(self.new_provider != Provider::Orca, |i| i.content_type(InputContentType::Url))))))
                .when(!dot, |form| form.child(Field::new().label(model_label).required(model_required)
                    .child(v_flex().gap_2()
                        .child(Input::new(&self.model).id("add-account-model")
                            .accessibility_id("conclave.add-bot.model").aria_label(model_label))
                        .when(!regional_presets.is_empty(), |v| v
                            .child(div().flex().flex_wrap().gap_1().children(regional_presets.iter().map(|(id, label)| {
                                let model = *id;
                                Button::new(SharedString::from(format!("regional-{id}")))
                                    .label(*label)
                                    .accessibility_id(SharedString::from(format!("conclave.add-bot.regional.{id}")))
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        this.model.update(cx, |i, cx| i.set_value(model, w, cx));
                                        cx.notify();
                                    }))
                            })))
                            .child(div().text_xs().text_color(muted).child("Offline presets • account/model activation not verified."))))))
                .when(advanced, |form| form.child(Field::new().label("Per-account proxy (optional)")
                    .description("HTTP(S) / SOCKS5(H), no credentials")
                    .child(Input::new(&self.new_proxy).id("add-account-proxy")
                        .accessibility_id("conclave.add-bot.proxy").aria_label("Per-account proxy (optional)"))))
                .when(workspace_visible, |form| form.child(Field::new().label("ChatGPT workspace ID (optional)")
                    .description("Explicit workspace override; must match credential JSON when present.")
                    .child(Input::new(&self.add_dot_workspace).id("add-dot-workspace")
                        .accessibility_id("conclave.add-bot.dot-workspace").aria_label("ChatGPT workspace ID (optional)"))))
                .child(Field::new().label("Credential (optional)")
                    .description(if dot {"Paste accessToken (Bearer optional) or ChatGPT session JSON. No refresh tokens."} else {"Masked, session-only. Saved only on explicit Save."})
                    .child(Input::new(&self.add_secret).id("add-account-credential")
                        .accessibility_id("conclave.add-bot.credential").aria_label("New account session credential (optional)")
                        .content_type(InputContentType::Password)
                        .when(dot, |input| {
                            let weak = cx.weak_entity();
                            input.on_paste(move |clipboard, w, app| {
                                let _ = weak.update(app, |this, cx| this.paste_new_dot_credential(dialog, clipboard, w, cx));
                                true
                            })
                        }))))
            .when_some(self.add_error.as_ref(), |panel, error| panel.child(
                div().id("add-account-error").text_sm().text_color(cx.theme().danger).child(error.clone().test_text(error.clone())).test_support()
            ))
            .test_support()
    }
    fn room_form(&self, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::component::{
            avatar::Avatar,
            checkbox::Checkbox,
            form::{Field, Form},
            group_box::{GroupBox, GroupBoxVariants},
            radio::{Radio, RadioGroup},
        };
        // Match BotArk CreateRoom's hierarchy, never its online-based
        // automatic selection or connection. Ownership remains local.
        let candidates: Vec<_> = self
            .data
            .accounts
            .iter()
            .filter(|a| {
                self.data
                    .active_account_for(a, conclave::active_route::RouteUse::Direct)
                    .is_ok()
            })
            .collect();
        let selected: Vec<_> = self
            .room_members
            .iter()
            .filter_map(|id| {
                self.data
                    .active_account(*id, conclave::active_route::RouteUse::Direct)
                    .ok()
                    .map(|route| route.account())
            })
            .collect();
        let caps = conclave::room::RelayCaps::default();
        let line = cx.theme().border;
        let muted = cx.theme().muted_foreground;
        let count = selected.len();
        let has_dot = selected.iter().any(|a| a.provider == Provider::Dot);
        v_flex().id("room-form-page").size_full().min_h_0().min_w_0()
            .child(div().h(px(44.)).w_full().flex_shrink_0().border_b_1().border_color(line))
            .child(v_flex().id("room-form-scroll").flex_1().min_h_0().w_full().overflow_y_scroll().items_center().px_5().py_5()
                .child(v_flex().id("room-form-body").w_full().max_w(px(600.)).min_w_0().gap_4()
                    .child(v_flex().id("room-form-chorus").w_full().items_center().gap_2()
                        .child(h_flex().w_full().min_h(px(48.)).justify_center().flex_wrap().gap_2()
                            .when(selected.is_empty(), |p| p.child(Avatar::new().name("Group").with_size(px(46.))))
                            .children(selected.iter().map(|a|div().id(SharedString::from(format!("room-form-preview-{}",a.id)))
                                .child(self.bot_avatar(a.id,a.name.clone()).with_size(px(42.))).test_support())))
                        .child(div().text_xl().font_weight(FontWeight::SEMIBOLD).child("New group chat"))
                        .test_support())
                    .child(v_flex().id("room-form-name").gap_1()
                        .child(Form::new().child(Field::new().label("Group name").required(true).child(Input::new(&self.room_name)))).test_support())
                    .child(v_flex().id("room-form-members").gap_2()
                        .child(h_flex().justify_between().gap_2()
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Choose unowned members"))
                            .child(div().text_xs().text_color(muted).child(format!("{count} selected · max 32"))))
                        .child(div().text_xs().text_color(muted).child("A bot belongs to only one group. Private histories stay local and are not relayed."))
                        .when(candidates.is_empty(), |p| p.child(v_flex().w_full().items_center().gap_2().p_4().border_1().border_color(line).rounded_md()
                            .child(div().text_sm().child("No unowned bots available"))
                            .child(Button::new("room-form-add-bot").small().label("Add bot").disabled(self.vault_busy)
                                .on_click(cx.listener(|this,_,w,cx| this.open_add_dialog(w,cx))))))
                        .children(candidates.chunks(2).map(|row| h_flex().w_full().gap_2().items_start()
                            .children(row.iter().map(|a| {
                                let id = a.id;
                                let chosen = self.room_members.contains(&id);
                                let available = self.group_member_available(id);
                                let local_state = if chosen { "Selected" } else if available { "Available locally" } else { "Unavailable locally" };
                                Checkbox::new(SharedString::from(format!("pick-room-{id}")))
                                    .flex_1().min_w_0().h(px(74.)).p_2().border_1().border_color(line).rounded_md()
                                    .checked(chosen)
                                    .disabled(!available)
                                    .accessibility_label(format!("{} · {local_state}",a.name))
                                    .child(h_flex().w_full().min_w_0().gap_2()
                                        .child(self.bot_avatar(a.id,a.name.clone()).with_size(px(32.)).flex_shrink_0())
                                        .child(v_flex().flex_1().min_w_0().gap_1()
                                            .child(div().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(a.name.clone()))
                                            .child(div().text_xs().truncate().child(a.provider.label()))
                                            .child(div().text_xs().truncate().child(local_state))))
                                    .on_change(cx.listener(move |this,checked,_,cx| {
                                        if *checked {
                                            if this.group_member_available(id) { this.room_members.insert(id); }
                                        } else if this.group_member_available(id) {
                                            this.room_members.remove(&id);
                                        }
                                        cx.notify();
                                    }))
                            })).when(row.len()==1,|p|p.child(div().flex_1())))
                        ).test_support())
                    .child(v_flex().id("room-form-dispatch").w_full()
                        .child(GroupBox::new().outline().child(v_flex().gap_2()
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Reply mode"))
                            .child(RadioGroup::horizontal("room-form-reply-mode")
                                .child(Radio::new("manual").label("Manual @mentions"))
                                .child(Radio::new("auto").label(if has_dot {group_mode_label(RoomMode::Autonomous, true)}else{"Bounded autonomous"}))
                                .selected_index(Some(if self.room_mode == RoomMode::Manual {0} else {1}))
                                .on_change(cx.listener(|this,index,_,cx|{
                                    this.room_mode=if *index==0 {RoomMode::Manual} else {RoomMode::Autonomous};
                                    cx.notify();
                                })))
                            .when(has_dot,|p|p.child(div().id("room-form-dot-hint").text_xs().text_color(muted)
                                .child(DOT_GROUP_MODE_HINT.test_text(DOT_GROUP_MODE_HINT)).test_support()))
                            .child(div().id("room-form-limits").text_xs().text_color(muted)
                                .child(format!("Relay limits: {} turns · {} hops · {} revisits",caps.max_turns,caps.max_hops,caps.max_revisits)).test_support())))
                        .test_support())
                    .when(self.status.starts_with("Group not created:"), |p|
                        p.child(div().text_sm().text_color(cx.theme().danger).child(self.status.clone())))
                    .child(h_flex().w_full().justify_center().child(Button::new("create-room").primary()
                        .label("Create group").disabled(self.room_members.is_empty() || self.vault_busy)
                        .on_click(cx.listener(|this,_,w,cx|this.create_room(w,cx)))))
                    .test_support())
                .test_support())
            .test_support()
    }
    fn artifact_route_ok(&self) -> bool {
        self.selection == Selection::Workspace
            && !self.app_settings_open
            && !self.adding
            && !self.room_creating
            && !self.group_management
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.saved_document.is_none()
            && self.rename_dialog.is_none()
            && self.clear_account_dialog.is_none()
            && self.remove_unused_dialog.is_none()
            && self.account_lifecycle_dialog.is_none()
            && self.archived_history_dialog.is_none()
            && self.sections_dialog.is_none()
            && self.install_account_dialog.is_none()
            && self.saved_document.is_none()
    }
    fn workspace_header_pin(&self) -> Option<WorkspaceHeaderPin> {
        self.artifact_route_ok().then_some(WorkspaceHeaderPin {
            route_generation: self.profile_switch_route_generation,
            settings_generation: self.app_settings_scope_generation,
            gallery_opening: self.artifact_final_opening,
            artifacts: self.workspace_artifacts,
        })
    }
    fn workspace_header_current(
        &self,
        pin: &WorkspaceHeaderPin,
        w: &mut Window,
        cx: &mut App,
    ) -> bool {
        use gpui_kit::component::WindowExt as _;
        !w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
            && self.workspace_header_pin().as_ref() == Some(pin)
    }
    fn select_workspace_lens(
        &mut self,
        pin: &WorkspaceHeaderPin,
        index: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if index > 1 || !self.workspace_header_current(pin, w, cx) {
            return false;
        }
        self.workspace_artifacts = index == 1;
        self.clear_artifact_source();
        cx.notify();
        true
    }
    fn dashboard(&self, narrow: bool, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::component::{
            Icon, IconName,
            tab::{Tab, TabBar},
        };
        let pin = self.workspace_header_pin();
        v_flex()
            .size_full()
            .min_h_0()
            .min_w_0()
            .child(
                h_flex()
                    .id("workspace-header")
                    .h(px(52.))
                    .px_4()
                    .gap_2()
                    .flex_shrink_0()
                    .items_center()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap_2()
                            .child(Icon::new(IconName::LayoutDashboard).small())
                            .child(
                                div()
                                    .id("workspace-header-title")
                                    .role(gpui_kit::Role::Heading)
                                    .aria_level(1)
                                    .aria_label("Workspace")
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child("Workspace")
                                    .test_support(),
                            ),
                    )
                    .child(
                        TabBar::new("workspace-lens-tabs")
                            .segmented()
                            .small()
                            .flex_none()
                            .selected_index(usize::from(self.workspace_artifacts))
                            .children([
                                Tab::new().label("Overview").disabled(pin.is_none()),
                                Tab::new().label("Artifacts").disabled(pin.is_none()),
                            ])
                            .on_click(cx.listener(move |this, index: &usize, w, cx| {
                                if let Some(pin) = pin.as_ref() {
                                    this.select_workspace_lens(pin, *index, w, cx);
                                }
                            })),
                    )
                    .child(
                        Button::new("workspace-header-search")
                            .small()
                            .ghost()
                            .icon(IconName::Search)
                            .accessibility_label("Search & commands")
                            .tooltip("Search commands and chats")
                            .aria_expanded(self.command_palette.is_some())
                            .disabled(pin.is_none())
                            .on_click(cx.listener(move |this, _, w, cx| {
                                if pin
                                    .as_ref()
                                    .is_some_and(|pin| this.workspace_header_current(pin, w, cx))
                                {
                                    this.open_command_palette(w, cx);
                                }
                            })),
                    )
                    .test_support(),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .child(if self.workspace_artifacts {
                        self.artifact_gallery(cx).into_any_element()
                    } else {
                        self.dashboard_overview(narrow, cx).into_any_element()
                    }),
            )
    }
    fn artifact_final_target_ok(&self, key: &conclave::artifact_gallery::Key) -> bool {
        self.artifact_route_ok()
            && self.workspace_artifacts
            && self.artifact_open.as_ref() == Some(key)
            && conclave::artifact_gallery::can_export_group_final(&self.data, key)
    }
    fn reset_artifact_final(&mut self) {
        self.artifact_final_opening = Id::new_v4();
        self.artifact_final_revision = Id::new_v4();
        self.artifact_final_target = None;
        self.artifact_final_review = None;
        self.artifact_final_chooser = None;
        self.artifact_final_chooser_status = None;
    }
    fn artifact_final_path_edited(&mut self, path: String) {
        self.artifact_final_observed_path = path;
        self.artifact_final_revision = Id::new_v4();
        self.artifact_final_review = None;
        if self.artifact_final_chooser.take().is_some() {
            self.artifact_final_chooser_status = Some("Destination changed. Nothing saved.");
        } else if self.artifact_final_chooser_status != Some("Destination changed. Nothing saved.")
        {
            self.artifact_final_chooser_status = None;
        }
    }
    fn clear_artifact_source(&mut self) {
        self.artifact_open = None;
        self.reset_artifact_final();
    }
    fn artifact_final_action_pin(
        &self,
        key: &conclave::artifact_gallery::Key,
        cx: &App,
    ) -> Option<ArtifactFinalActionPin> {
        if self.artifact_final_target.as_ref() != Some(key) || !self.artifact_final_target_ok(key) {
            return None;
        }
        let path = self.artifact_final_path.read(cx).value().to_string();
        let approval = self
            .artifact_final_review
            .as_ref()
            .filter(|review| review.summary().destination.to_str() == Some(path.as_str()))
            .map(|review| review.summary().approval_sha256.clone());
        Some(ArtifactFinalActionPin {
            opening: self.artifact_final_opening,
            revision: self.artifact_final_revision,
            key: key.clone(),
            path,
            approval,
        })
    }
    fn artifact_final_action_current(
        &self,
        pin: &ArtifactFinalActionPin,
        w: &mut Window,
        cx: &mut App,
    ) -> bool {
        use gpui_kit::component::WindowExt as _;
        !w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
            && self.artifact_final_action_pin(&pin.key, cx).as_ref() == Some(pin)
    }
    fn begin_artifact_final_export(
        &mut self,
        key: conclave::artifact_gallery::Key,
        opening: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::WindowExt as _;
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || opening != self.artifact_final_opening
            || self.artifact_final_target.is_some()
            || !self.artifact_final_target_ok(&key)
        {
            return;
        }
        self.reset_artifact_final();
        self.artifact_final_target = Some(key);
        self.artifact_final_observed_path.clear();
        self.artifact_final_path
            .update(cx, |input, cx| input.set_value("", w, cx));
        self.artifact_final_path
            .read(cx)
            .focus_handle(cx)
            .focus(w, cx);
        cx.notify();
    }
    fn choose_artifact_final_destination(
        &mut self,
        pin: &ArtifactFinalActionPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.artifact_final_chooser.is_some()
            || self.artifact_final_observed_path != pin.path
            || !self.artifact_final_action_current(pin, w, cx)
        {
            return;
        }
        let Some(workspace) = self.workspace_header_pin() else {
            return;
        };
        let Some(dirs) = directories::BaseDirs::new() else {
            self.artifact_final_chooser_status =
                Some("No local home directory for the system Save chooser. Nothing saved.");
            cx.notify();
            return;
        };
        // A new destination selection always requires a new explicit review.
        self.artifact_final_review = None;
        self.artifact_final_revision = Id::new_v4();
        let Some(action) = self.artifact_final_action_pin(&pin.key, cx) else {
            return;
        };
        let chooser = ArtifactFinalChooser {
            token: Id::new_v4(),
            action,
            workspace,
        };
        self.artifact_final_chooser = Some(chooser.clone());
        self.artifact_final_chooser_status = Some("Choose a new local file. Nothing saved.");
        let response = cx.prompt_for_new_path(dirs.home_dir(), Some("reply.md"));
        cx.notify();
        cx.spawn_in(w, async move |weak, cx| {
            let result = match response.await {
                Ok(Ok(path)) => Ok(path),
                _ => Err(()),
            };
            let _ = weak.update_in(cx, |view, w, cx| {
                view.finish_artifact_final_destination(&chooser, result, w, cx);
            });
        })
        .detach();
    }
    fn finish_artifact_final_destination(
        &mut self,
        chooser: &ArtifactFinalChooser,
        result: std::result::Result<Option<std::path::PathBuf>, ()>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.artifact_final_chooser.as_ref() != Some(chooser) {
            return;
        }
        let current = self.workspace_header_current(&chooser.workspace, w, cx)
            && self.artifact_final_action_current(&chooser.action, w, cx)
            && self.artifact_final_observed_path == chooser.action.path;
        self.artifact_final_chooser = None;
        self.artifact_final_revision = Id::new_v4();
        if !current {
            self.artifact_final_chooser_status =
                Some("Artifact or destination changed. Nothing saved.");
            cx.notify();
            return;
        }
        self.artifact_final_chooser_status = Some(match result {
            Ok(Some(path)) if path.is_absolute() && path.file_name().is_some() => {
                if let Some(value) = path
                    .to_str()
                    .filter(|s| s.len() <= 4096 && !s.chars().any(char::is_control))
                {
                    self.artifact_final_path
                        .update(cx, |input, cx| input.set_value(value, w, cx));
                    if self.artifact_final_path.read(cx).value().as_ref() == value {
                        self.artifact_final_observed_path = value.to_owned();
                        "Destination selected. Nothing saved."
                    } else {
                        self.artifact_final_path
                            .update(cx, |input, cx| input.set_value(&chooser.action.path, w, cx));
                        self.artifact_final_observed_path =
                            self.artifact_final_path.read(cx).value().to_string();
                        "Choose a path that can be represented exactly. Nothing saved."
                    }
                } else {
                    "Choose a path that can be represented exactly. Nothing saved."
                }
            }
            Ok(Some(_)) => "Choose an absolute local file path. Nothing saved.",
            Ok(None) => "Save chooser cancelled. Nothing saved.",
            Err(()) => {
                #[cfg(target_os = "linux")]
                {
                    "System Save chooser unavailable. Check XDG desktop portal FileChooser support. Nothing saved."
                }
                #[cfg(not(target_os = "linux"))]
                {
                    "System Save chooser unavailable. Nothing saved."
                }
            }
        });
        cx.notify();
    }
    fn prepare_artifact_final_export(
        &mut self,
        pin: &ArtifactFinalActionPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.artifact_final_chooser.is_some() || !self.artifact_final_action_current(pin, w, cx)
        {
            return;
        }
        self.artifact_final_review = None;
        self.artifact_final_revision = Id::new_v4();
        self.artifact_final_observed_path = pin.path.clone();
        let path = std::path::PathBuf::from(pin.path.as_str());
        match conclave::artifact_gallery::FinalExportReview::prepare(&self.data, &pin.key, &path) {
            Ok(review) => {
                self.artifact_final_review = Some(review);
                self.status = "Review the exact final-only Markdown before saving.".into();
            }
            Err(error) => self.status = error.to_string(),
        }
        cx.notify();
    }
    fn confirm_artifact_final_export(
        &mut self,
        pin: &ArtifactFinalActionPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Never consume the current review or recompute its approval on
        // behalf of an earlier painted button.
        if self.artifact_final_chooser.is_some() || !self.artifact_final_action_current(pin, w, cx)
        {
            return;
        }
        let Some(approved) = pin.approval.as_deref() else {
            return;
        };
        let Some(review) = self.artifact_final_review.take() else {
            return;
        };
        self.artifact_final_revision = Id::new_v4();
        match review.confirm(&self.data, &pin.key, approved) {
            Ok(()) => {
                self.reset_artifact_final();
                self.status = "Saved selected group final to a new local Markdown file.".into();
            }
            Err(error) => self.status = error.to_string(),
        }
        cx.notify();
    }
    fn cancel_artifact_final_export(
        &mut self,
        pin: &ArtifactFinalActionPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.artifact_final_action_current(pin, w, cx) {
            self.reset_artifact_final();
            cx.notify();
        }
    }
    fn artifact_final_controls(
        &self,
        key: &conclave::artifact_gallery::Key,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let key = key.clone();
        let active = self.artifact_final_target.as_ref() == Some(&key);
        let opening = self.artifact_final_opening;
        let review_pin = self.artifact_final_action_pin(&key, cx);
        let confirm_pin = review_pin.clone();
        let cancel_pin = review_pin.clone();
        let chooser_pin = review_pin.clone();
        let pending = self.artifact_final_chooser.is_some();
        let current_review = self.artifact_final_review.as_ref().filter(|_| {
            confirm_pin
                .as_ref()
                .is_some_and(|pin| pin.approval.is_some())
        });
        v_flex().gap_2()
            .when(!active,|panel|panel.child(h_flex().justify_end().child(Button::new("artifact-final-export").small().label("Export this final (.md)")
                .on_click(cx.listener(move|this,_,w,cx|this.begin_artifact_final_export(key.clone(),opening,w,cx))))))
            .when(active,|panel|panel.child(v_flex().id("artifact-final-export-review").test_support().gap_2().p_2().border_1().border_color(cx.theme().border).rounded_md()
                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Export only this group final"))
                .child(div().text_xs().text_color(cx.theme().muted_foreground).child("New local absolute .md path. No adjacent messages, private retained history, attachment content, or remote share."))
                .child(h_flex().gap_2().items_center()
                    .child(div().id("artifact-final-export-path").test_support().flex_1().min_w_0()
                        .child(Input::new(&self.artifact_final_path).aria_label("New absolute output path")))
                    .child(Button::new("artifact-final-choose-destination").small()
                        .label(if pending {"Choosing…"} else {"Choose destination…"})
                        .disabled(pending || chooser_pin.is_none())
                        .on_click(cx.listener(move|this,_,w,cx|if let Some(pin)=chooser_pin.as_ref(){this.choose_artifact_final_destination(pin,w,cx)}))))
                .when_some(self.artifact_final_chooser_status,|panel,status|panel.child(div()
                    .id("artifact-final-chooser-status").test_support().text_xs().text_color(cx.theme().muted_foreground).child(status.test_text(status))))
                .when_some(current_review,|panel,review|{
                    let summary=review.summary();
                    panel.child(v_flex().gap_1().text_xs().text_color(cx.theme().muted_foreground)
                        .child(format!("Group {} · Message {} · {} bytes",summary.group,summary.message,summary.bytes))
                        .child(format!("Group scope SHA-256: {}",summary.group_scope_sha256))
                        .child(format!("Message SHA-256: {}",summary.message_sha256))
                        .child(format!("Markdown SHA-256: {}",summary.markdown_sha256))
                        .child("The exact Markdown preview is shown below."))
                })
                .child(h_flex().items_center().flex_wrap().gap_2()
                    .child(Button::new("artifact-final-review").small().label("Review Markdown")
                        .disabled(pending || review_pin.is_none())
                        .on_click(cx.listener(move|this,_,w,cx|if let Some(pin)=review_pin.as_ref(){this.prepare_artifact_final_export(pin,w,cx)})))
                    .child(Button::new("artifact-final-confirm").small().primary().label("Save reviewed final")
                        .disabled(pending || confirm_pin.as_ref().is_none_or(|pin|pin.approval.is_none()))
                        .on_click(cx.listener(move|this,_,w,cx|if let Some(pin)=confirm_pin.as_ref(){this.confirm_artifact_final_export(pin,w,cx)})))
                    .child(Button::new("artifact-final-cancel").small().label("Cancel")
                        .disabled(cancel_pin.is_none())
                        .on_click(cx.listener(move|this,_,w,cx|if let Some(pin)=cancel_pin.as_ref(){this.cancel_artifact_final_export(pin,w,cx)}))))))
    }
    fn artifact_gallery(&self, cx: &mut Context<Self>) -> impl IntoElement {
        use conclave::artifact_gallery::{self as gallery, Kind, Source};
        use gpui_kit::component::tab::{Tab, TabBar};
        let results = gallery::collect(&self.data);
        let query = self.artifact_query.read(cx).value();
        let selected_kind = self
            .artifact_kind
            .and_then(|kind| Kind::ALL.iter().position(|k| *k == kind))
            .map_or(0, |n| n + 1);
        let rows: Vec<_> = results
            .items
            .iter()
            .filter(|item| {
                item.matches_author(self.artifact_author.selected())
                    && item.matches(self.artifact_kind, &query)
            })
            .collect();
        let mut panel=v_flex().id("workspace-artifact-gallery").test_support().size_full().min_h_0().min_w_0().p_4().gap_3()
            .child(h_flex().items_center().gap_2()
                .child(div().flex_1().min_w_0().text_xl().font_weight(FontWeight::BOLD).child("Artifacts"))
                .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("{} of {} recent{}",rows.len(),results.items.len(),if results.partial{" · bounded/partial"}else{""}))))
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Local visible bot messages only; reports/code are textual classifications, attachments are recorded metadata. No external content retrieval."));
        if let Some(key) = self.artifact_open.as_ref() {
            let key = key.clone();
            let message = gallery::resolve(&self.data, &key);
            let jump_pin = self.artifact_jump_pin(&key, cx);
            let reviewed = self.artifact_final_review.as_ref().filter(|review| {
                self.artifact_final_target.as_ref() == Some(&key)
                    && review.summary().destination.to_str()
                        == Some(self.artifact_final_path.read(cx).value().as_ref())
            });
            return panel
                .child(h_flex().items_center().gap_2()
                    .child(Button::new("artifact-back").small().label("Back to artifacts")
                        .on_click(cx.listener(|this,_,_,cx|{this.clear_artifact_source();cx.notify();})))
                    .child(div().flex_1().min_w_0().font_weight(FontWeight::SEMIBOLD).child("Exact source message · read-only"))
                    .when(message.is_some() && match key.source { Source::Direct(id) => self.data.active_account(id,conclave::active_route::RouteUse::Direct).is_ok(), Source::Group(_) => true },|bar|bar.child(Button::new("artifact-open-conversation").small().label("Open conversation")
                        .tooltip(if jump_pin.is_some(){"Reveal exact local source without starting observation"}else{"Finish any local review or draft; exact source route required"})
                        .disabled(jump_pin.is_none())
                        .on_click(cx.listener(move|this,_,w,cx|{
                            if let Some(pin)=jump_pin.as_ref(){this.open_artifact_jump(pin,w,cx);}
                        })))))
                .when(gallery::can_export_group_final(&self.data,&key),|panel|panel.child(self.artifact_final_controls(&key,cx)))
                .child(v_flex().id(if reviewed.is_some(){"artifact-final-markdown-preview"}else{"artifact-exact-source"}).test_support().flex_1().min_h_0().overflow_y_scroll().gap_2()
                    .child(reviewed.map(|r|r.markdown().to_owned()).or_else(||message.map(|m|m.text.clone())).unwrap_or_else(||"Artifact source changed or is no longer visible. Return to the gallery.".into())))
                .into_any_element();
        }
        panel = panel
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .id("artifact-query")
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.artifact_query))
                            .test_support(),
                    )
                    .child(self.artifact_author_button(&results, cx)),
            )
            .child(
                TabBar::new("artifact-kind-tabs")
                    .segmented()
                    .small()
                    .selected_index(selected_kind)
                    .children(
                        std::iter::once(Tab::new().label("All")).chain(
                            Kind::ALL
                                .into_iter()
                                .map(|kind| Tab::new().label(kind.label())),
                        ),
                    )
                    .on_click(cx.listener(|this, index: &usize, _, cx| {
                        if !this.artifact_route_ok()
                            || !this.workspace_artifacts
                            || *index > Kind::ALL.len()
                        {
                            return;
                        }
                        this.artifact_kind =
                            index.checked_sub(1).and_then(|i| Kind::ALL.get(i).copied());
                        cx.notify();
                    })),
            );
        panel.child(v_flex().id("artifact-results").test_support().flex_1().min_h_0().overflow_y_scroll().gap_2()
            .when(rows.is_empty(),|list|list.child(div().id("artifact-empty").test_support().text_sm().text_color(cx.theme().muted_foreground).child(if results.items.is_empty(){"No artifacts yet"}else{"No matching artifacts"})))
            .children(rows.into_iter().map(|row|{
                let key=row.key.clone();
                let button_id=SharedString::from(format!("artifact-source-{:?}-{}-{:?}",key.source,key.message,key.kind));
                v_flex().gap_1().p_2().border_1().border_color(cx.theme().border).rounded_md()
                    .child(h_flex().items_center().gap_2()
                        .child(v_flex().flex_1().min_w_0()
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).truncate().child(row.title.clone()))
                            .child(div().text_xs().text_color(cx.theme().muted_foreground).truncate().child(format!("{} · {} · {}",row.key.kind.label(),row.source_name,row.author))))
                        .child(Button::new(button_id).small().label("Read exact source")
                            .on_click(cx.listener(move|this,_,_,cx|{
                                if !this.artifact_route_ok()||!this.workspace_artifacts||gallery::resolve(&this.data,&key).is_none(){
                                    this.clear_artifact_source();this.status="Artifact source changed; review the gallery again.".into();cx.notify();return;
                                }
                                this.reset_artifact_final();this.artifact_open=Some(key.clone());cx.notify();
                            }))))
                    .child(div().text_sm().child(row.preview.clone()))
            }))).into_any_element()
    }
    fn dashboard_overview(&self, narrow: bool, cx: &mut Context<Self>) -> impl IntoElement {
        use conclave::workspace_status::{Target, summarize, upcoming_schedules};
        let mut summary = summarize(&self.data, self.busy.keys().copied());
        // Archived history/terminal outcomes remain in the local model,
        // but are not actionable live Workspace routes.
        summary.routes.retain(|target, _| match target {
            Target::Account(id) | Target::Conflict(id) => !self.data.is_account_archived(*id),
            Target::Group(_) => true,
        });
        summary.active_routes = summary
            .routes
            .values()
            .filter(|status| status.active())
            .count();
        summary.attention_records = summary
            .routes
            .values()
            .map(|status| status.attention())
            .sum();
        let active_accounts = self
            .data
            .accounts
            .iter()
            .filter(|a| !self.data.is_account_archived(a.id))
            .count();
        let archived_accounts = self.data.accounts.len() - active_accounts;
        let unread: BTreeMap<_, _> = self
            .data
            .accounts
            .iter()
            .filter_map(|a| self.unread_summary(a.id).map(|s| (a.id, s)))
            .collect();
        for id in unread.keys() {
            summary.routes.entry(Target::Account(*id)).or_default();
        }
        let upcoming = upcoming_schedules(&self.data, conclave::now_ms());
        let mut finals: Vec<_> = self
            .data
            .rooms
            .iter()
            .flat_map(|r| {
                r.messages
                    .iter()
                    .filter(move |m| {
                        m.final_deliverable
                            && !conclave::export::is_remote_deleted(
                                &self.data,
                                conclave::export_html::TranscriptTarget::Group(r.id),
                                m,
                            )
                    })
                    .map(move |m| {
                        (
                            r.id,
                            m.id,
                            r.name.as_str(),
                            m.created_at_ms,
                            m.text.as_str(),
                        )
                    })
            })
            .collect();
        finals.sort_by_key(|row| std::cmp::Reverse(row.3));
        finals.truncate(20);

        // Each owner route appears exactly once. Attention takes precedence
        // over work-only rows; its local busy/queued claims remain visible.
        let mut attention_rows = Vec::new();
        let mut activity_rows = Vec::new();
        for (target, status) in &summary.routes {
            let (name, selection) = match target {
                Target::Group(room) => (
                    self.data
                        .rooms
                        .iter()
                        .find(|r| r.id == *room)
                        .map(|r| r.name.clone())
                        .unwrap_or_else(|| "Group".into()),
                    Some(Selection::Room(*room)),
                ),
                Target::Account(account) => (
                    self.data
                        .account(*account)
                        .map(|a| a.name.clone())
                        .unwrap_or_else(|_| "Account".into()),
                    Some(Selection::Account(*account)),
                ),
                Target::Conflict(account) => (
                    self.data
                        .account(*account)
                        .map(|a| format!("{} · ownership conflict", a.name))
                        .unwrap_or_else(|_| "Ownership conflict".into()),
                    None,
                ),
            };
            let attention = status.attention();
            let unread_row = match target {
                Target::Account(id) => unread.get(id).copied().map(|s| (*id, s)),
                _ => None,
            };
            let needs_attention = attention > 0 || unread_row.is_some();
            let mut local = Vec::new();
            if status.local_workers > 0 {
                local.push(format!("Busy markers {}", status.local_workers));
            }
            if status.queued_turns > 0 {
                local.push(format!("Queued/active turns {}", status.queued_turns));
            }
            if status.native_active > 0 {
                local.push(format!("Native claims {}", status.native_active));
            }
            let details = local.join(" · ");
            let row = v_flex()
                .min_w_0()
                .p_2()
                .gap_1()
                .rounded_md()
                .border_1()
                .border_color(cx.theme().border)
                .child(
                    h_flex()
                        .gap_2()
                        .items_start()
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(name),
                                )
                                .when(attention > 0, |p| {
                                    p.child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(format!(
                                                "{attention} review record{}",
                                                if attention == 1 { "" } else { "s" }
                                            )),
                                    )
                                }),
                        )
                        .when_some(selection, |row, selection| {
                            if let Some((id, _)) = unread_row {
                                return row
                                    .child(self.workspace_unread_open_button(id, *target, cx));
                            }
                            row.child(
                                Button::new(SharedString::from(format!(
                                    "workspace-route-{target:?}"
                                )))
                                .small()
                                .label("Open")
                                .on_click(cx.listener(
                                    move |this, _, w, cx| this.navigate(selection, w, cx),
                                )),
                            )
                        }),
                )
                .when_some(unread_row, |row, (id, summary)| {
                    row.child(self.workspace_unread_label(id, summary))
                })
                .when(
                    status.unresolved_delivery + status.failed_delivery > 0,
                    |row| {
                        let exact = match target {
                            Target::Account(id) => self.workspace_delivery_record_button(*id, cx),
                            _ => None,
                        };
                        row.child(div().text_xs().child(format!(
                            "Delivery: {} unknown · {} failed",
                            status.unresolved_delivery, status.failed_delivery
                        )))
                        .when_some(exact, |row, button| row.child(button))
                    },
                )
                .when(status.native_unresolved > 0, |row| {
                    row.child(div().text_xs().child(format!(
                        "Native records requiring review: {}",
                        status.native_unresolved
                    )))
                })
                .when(status.ownership_conflict, |row| {
                    row.child(
                        div()
                            .text_xs()
                            .child("Resolve conflicting group membership before routing."),
                    )
                })
                .when(status.group_paused, |row| {
                    row.child(
                        div()
                            .text_xs()
                            .child("Group paused: delivery or provider needs review"),
                    )
                })
                .when(status.schedule_attention > 0, |row| {
                    row.child(div().text_xs().child(format!(
                        "Schedules needing review: {}",
                        status.schedule_attention
                    )))
                })
                .when(!details.is_empty(), |row| {
                    row.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!(
                                "{}{}",
                                if needs_attention {
                                    "Also locally active: "
                                } else {
                                    ""
                                },
                                details
                            )),
                    )
                });
            if needs_attention {
                attention_rows.push(row);
            } else if status.active() {
                activity_rows.push(row);
            }
        }
        let attention_count = attention_rows.len();
        let activity_count = activity_rows.len();
        let finals_count = finals.len();
        let has_overlap = summary.routes.iter().any(|(target, s)| {
            s.active()
                && (s.attention() > 0
                    || matches!(target,Target::Account(id) if unread.contains_key(id)))
        });
        let header_pin = self.workspace_header_pin();
        let muted = cx.theme().muted_foreground;
        let attention_section = v_flex()
            .id("workspace-needs-review")
            .test_support()
            .min_w_0()
            .gap_1()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Needs you"),
                    )
                    .when(attention_count > 0, |header| {
                        header.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(format!(
                                    "{attention_count} route{}",
                                    if attention_count == 1 { "" } else { "s" }
                                )),
                        )
                    }),
            )
            .when(attention_count == 0, |p| {
                p.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("No unresolved local records or new observations."),
                )
            })
            .children(attention_rows);
        let activity_section = v_flex()
            .id("workspace-local-activity")
            .test_support()
            .min_w_0()
            .gap_1()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(
                        if has_overlap {
                            "Other local activity"
                        } else {
                            "Local activity"
                        },
                    ))
                    .when(activity_count > 0, |header| {
                        header.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(format!(
                                    "{activity_count} route{}",
                                    if activity_count == 1 { "" } else { "s" }
                                )),
                        )
                    }),
            )
            .when(has_overlap, |p| {
                p.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("Active routes needing attention are listed in Needs you."),
                )
            })
            .when(activity_count == 0 && !has_overlap, |p| {
                p.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("No outstanding local activity."),
                )
            })
            .children(activity_rows);
        let final_section = v_flex()
            .id("workspace-final-deliverables")
            .test_support()
            .min_w_0()
            .gap_1()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Final deliverables"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!("{finals_count} recent")),
                    ),
            )
            .children(finals.into_iter().map(|(room, msg, name, _, text)| {
                let snippet: String = text.chars().take(140).collect();
                v_flex()
                    .min_w_0()
                    .gap_1()
                    .p_2()
                    .border_1()
                    .rounded_md()
                    .border_color(cx.theme().border)
                    .child(
                        h_flex()
                            .gap_2()
                            .items_start()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(name.to_string()),
                            )
                            .child(
                                Button::new(SharedString::from(format!("workspace-final-{msg}")))
                                    .small()
                                    .label("Open group")
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        this.navigate(Selection::Room(room), w, cx)
                                    })),
                            ),
                    )
                    .child(div().text_xs().truncate().child(snippet))
            }));
        let schedule_section = v_flex()
            .id("workspace-upcoming-schedules")
            .test_support()
            .gap_1()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .gap_2()
                    .child(
                        v_flex()
                            .min_w_0()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Scheduled prompts"),
                            )
                            .when(!self.data.schedules.is_empty(), |header| {
                                header.child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(format!(
                                            "{} local schedule{}",
                                            self.data.schedules.len(),
                                            if self.data.schedules.len() == 1 {
                                                ""
                                            } else {
                                                "s"
                                            }
                                        )),
                                )
                            }),
                    )
                    .child(
                        Button::new("workspace-schedules-manage")
                            .small()
                            .label("Manage schedules")
                            .on_click(cx.listener(|this, _, w, cx| {
                                this.navigate(Selection::Schedules, w, cx)
                            })),
                    ),
            )
            .when(!upcoming.is_empty(), |section| {
                section.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("Recorded local slots; delivery not confirmed."),
                )
            })
            .when(upcoming.is_empty(), |section| {
                section.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(
                            "No planned slots."
                                .to_owned()
                                .test_text("No planned slots."),
                        ),
                )
            })
            .children(upcoming.into_iter().map(|item| {
                let label = format!("Recorded slot: {}", item.slot_label());
                v_flex()
                    .id(SharedString::from(format!(
                        "workspace-schedule-{}",
                        item.id
                    )))
                    .test_support()
                    .min_w_0()
                    .gap_1()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(item.name.to_owned()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!("Pinned account: {}", item.target_name)),
                    )
                    .child(div().text_xs().child(label.clone().test_text(label)))
                    .when(item.requires_review, |row| {
                        row.child(
                            div().text_xs().child(
                                "Route or timezone needs review."
                                    .to_owned()
                                    .test_text("Route or timezone needs review."),
                            ),
                        )
                    })
                    .when(item.pending, |row| {
                        row.child(
                            div().text_xs().child(
                                "Previous local result pending."
                                    .to_owned()
                                    .test_text("Previous local result pending."),
                            ),
                        )
                    })
                    .when(item.due_or_elapsed, |row| {
                        row.child(
                            div().text_xs().child(
                                "Due or elapsed recorded slot."
                                    .to_owned()
                                    .test_text("Due or elapsed recorded slot."),
                            ),
                        )
                    })
            }));
        let left = v_flex()
            .id("workspace-overview-left")
            .test_support()
            .min_w_0()
            .when(narrow, |column| column.w_full())
            .when(!narrow, |column| column.flex_1())
            .gap_3()
            .child(attention_section)
            .when(finals_count > 0, |column| column.child(final_section));
        let right = v_flex()
            .id("workspace-overview-right")
            .test_support()
            .min_w_0()
            .when(narrow, |column| column.w_full())
            .when(!narrow, |column| column.flex_1())
            .gap_3()
            .child(activity_section)
            .child(schedule_section)
            .when(
                self.workspace_quota
                    .has_eligible(&self.data, &self.credentials),
                |column| column.child(self.workspace_quota_card(cx)),
            )
            .child(self.workspace_accounts_setup_card(cx));
        let lower = if narrow {
            v_flex()
                .id("workspace-overview-lower")
                .test_support()
                .gap_3()
                .child(left)
                .child(right)
                .into_any_element()
        } else {
            h_flex()
                .id("workspace-overview-lower")
                .test_support()
                .items_start()
                .gap_4()
                .child(left)
                .child(right)
                .into_any_element()
        };
        // One scroll owner for the complete overview, like WorkspaceCanvas.
        // All counts are local and retain the same exact owner aggregation.
        div()
            .id("workspace-overview-scroll")
            .test_support()
            .size_full()
            .min_h_0()
            .min_w_0()
            .overflow_y_scroll()
            .child(v_flex().min_w_0().gap_3().p_4()
                .child(h_flex().gap_2().items_center()
                    .child(div().id("workspace-overview-summary").test_support().flex_1().min_w_0().text_sm().text_color(muted).child(format!(
                            "{} account{}{} · {} group{} · {} active local route{} · {} local review record{}",
                            active_accounts,
                            if active_accounts==1{""}else{"s"},
                            if archived_accounts==0{String::new()}else{format!(" · {archived_accounts} archived")},
                            self.data.rooms.len(),
                            if self.data.rooms.len()==1{""}else{"s"},
                            summary.active_routes,
                            if summary.active_routes==1{""}else{"s"},
                            summary.attention_records,
                            if summary.attention_records==1{""}else{"s"},
                        )))
                    .child(Button::new("dashboard-add").primary().small().label("Connect provider").disabled(header_pin.is_none())
                        .on_click(cx.listener(move|this,_,w,cx|{
                            if header_pin.as_ref().is_some_and(|pin|!pin.artifacts && this.workspace_header_current(pin,w,cx)){
                                this.open_add_dialog(w,cx);
                            }
                        }))))
                .child(self.quick_brief_card(cx))
                .child(self.workspace_rooms_card(&summary,cx))
                .child(lower))
    }
    fn retained_member_rows<'a>(
        &'a self,
        room: &conclave::Room,
        member: Id,
        limit: usize,
    ) -> (usize, Vec<&'a Message>) {
        let Ok(history) = self.data.group_private_history(room.id, member) else {
            return (0, vec![]);
        };
        let canonical_by_id: BTreeMap<_, _> = history.iter().map(|m| (m.id, m)).collect();
        let canonical_by_remote: BTreeMap<_, _> = history
            .iter()
            .filter_map(|m| m.remote_id.as_deref().map(|remote| (remote, m)))
            .collect();
        // Deduplicate only the exact canonical source when a projection
        // matches its visible content. A retained prior epoch with a reused
        // remote ID must not hide a different or corrected local record.
        let projected: BTreeSet<Id> = room
            .messages
            .iter()
            .filter(|row| row.member == Some(member) && row.role == Role::Assistant)
            .filter_map(|row| {
                let source = if let Some(stamp) = room.projection_provenance.get(&row.id) {
                    let source = canonical_by_id.get(&stamp.source_id).copied()?;
                    if !stamp.matches_source(source) {
                        return None;
                    }
                    source
                } else {
                    canonical_by_remote
                        .get(row.remote_id.as_deref()?)
                        .copied()?
                };
                (source.role == Role::Assistant
                    && source.text == row.text
                    && source.created_at_ms == row.created_at_ms
                    && source.dot_attachments == row.dot_attachments)
                    .then_some(source.id)
            })
            .collect();
        let mut visible = history
            .iter()
            .filter(|m| {
                !(m.role == Role::User && m.member == Some(member)) && !projected.contains(&m.id)
            })
            .collect::<Vec<_>>();
        let total = visible.len();
        visible.drain(..total.saturating_sub(limit.min(200)));
        (total, visible)
    }
    fn group_member_status(&self, room: &conclave::Room, member: Id) -> String {
        if self.data.require_group_owner(room.id, member).is_err() {
            return "ownership conflict".into();
        }
        if room.active.as_ref().is_some_and(|t| t.member == member) {
            return "sending / working".into();
        }
        if room.queue.iter().any(|t| t.member == member) {
            return "queued".into();
        }
        let accepted = room
            .member_epoch(member)
            .ok()
            .and_then(|epoch| {
                room.member_deliveries
                    .get(&member)
                    .filter(|d| d.epoch == epoch.id)
            })
            .is_some_and(|d| {
                self.data.messages(member).iter().any(|m| {
                    m.id == d.turn
                        && m.role == Role::User
                        && m.member == Some(member)
                        && m.delivery == Delivery::Accepted
                        && m.remote_id.as_deref() == Some(d.remote_id.as_str())
                })
            });
        if accepted {
            "last confirmed: accepted (not a reply)".into()
        } else {
            "no confirmed group delivery".into()
        }
    }
    fn expand_group_history(&mut self, room: Id, member: Id, more: bool, cx: &mut Context<Self>) {
        if self.selection != Selection::Room(room)
            || self.data.require_group_owner(room, member).is_err()
        {
            return;
        }
        self.pause_group_follow_for_retained(room);
        if more {
            let limit = self.room_history_limits.entry(member).or_insert(0);
            *limit = (*limit + 20).min(200);
        } else {
            self.room_history_limits.remove(&member);
        }
        cx.notify();
    }
    fn direct_search_account(&self) -> Option<&Account> {
        let Selection::Account(id) = self.selection else {
            return None;
        };
        if self.group_management {
            return None;
        }
        self.data
            .active_account(id, conclave::active_route::RouteUse::Direct)
            .ok()
            .map(|active| active.account())
    }
    fn direct_search_changed(&mut self, cx: &mut Context<Self>) {
        #[cfg(all(target_os = "linux", feature = "portal-open"))]
        self.cancel_reader_link_if_scope_changed(cx);
        self.cancel_task_if_scope_changed(cx);
        self.cancel_option_if_scope_changed(cx);
        let Some(pin) = self.direct_search.as_ref() else {
            cx.notify();
            return;
        };
        if self.direct_search_account() != Some(&pin.account) {
            self.direct_search = None;
            cx.notify();
            return;
        }
        let account = pin.account.id;
        let query = self.direct_search_query.read(cx).value().to_string();
        // Input entity also notifies on focus/selection; only real text edits
        // reset the current match.
        if pin.last_query == query {
            cx.notify();
            return;
        }
        let hits = current_direct_message_hits(&self.data, account, &query);
        if let Some(pin) = self.direct_search.as_mut() {
            pin.last_query = query.clone();
            pin.selected = hits.first().copied();
        }
        self.scroll_direct_search(Some((account, query, hits)), cx);
    }
    fn toggle_direct_search(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        let Some(account) = self.direct_search_account().filter(|a| a.id == id).cloned() else {
            return;
        };
        self.cancel_direct_task_scope(w, cx);
        self.cancel_direct_option_scope(w, cx);
        #[cfg(all(target_os = "linux", feature = "portal-open"))]
        self.cancel_reader_link_scope(w, cx);
        self.direct_initial_tail = None;
        if self
            .direct_search
            .as_ref()
            .is_some_and(|s| s.account == account)
        {
            self.direct_search = None;
            self.direct_search_query
                .update(cx, |input, cx| input.set_value("", w, cx));
            self.composer.read(cx).focus_handle(cx).focus(w, cx);
        } else {
            self.direct_search_query
                .update(cx, |input, cx| input.set_value("", w, cx));
            self.direct_search = Some(DirectTranscriptSearch {
                account,
                session: Id::new_v4(),
                last_query: String::new(),
                selected: None,
                filter: false,
            });
            self.direct_search_query
                .read(cx)
                .focus_handle(cx)
                .focus(w, cx);
        }
        cx.notify();
    }
    fn scroll_direct_search(
        &mut self,
        same_event_hits: Option<(Id, String, Vec<Id>)>,
        cx: &mut Context<Self>,
    ) {
        let Some(pin) = self.direct_search.as_ref() else {
            return;
        };
        if self.direct_search_account() != Some(&pin.account) {
            self.direct_search = None;
            cx.notify();
            return;
        }
        let query = self.direct_search_query.read(cx).value().to_string();
        let messages = self.data.messages(pin.account.id);
        // Query edits and Next/Previous already scanned the same borrowed
        // View state this event. Reuse that owned vector only for the exact
        // current account/query. Focus may end composition; if input changed,
        // the old behavior still obtains a fresh result. No retained cache.
        let hits = match same_event_hits {
            Some((account, scanned_query, hits))
                if account == pin.account.id && scanned_query == query =>
            {
                hits
            }
            _ => current_direct_message_hits(&self.data, pin.account.id, &query),
        };
        let selected = pin
            .selected
            .filter(|id| hits.contains(id))
            .or_else(|| hits.first().copied());
        let matched: BTreeSet<_> = hits.into_iter().collect();
        if let Some(id) = selected {
            let filter = pin.filter && !query.trim().is_empty();
            if let Some(index) = messages
                .iter()
                .filter(|m| !filter || matched.contains(&m.id))
                .position(|m| m.id == id)
            {
                self.virtual_direct_request = Some(virtual_direct::ScrollRequest::Message(id));
                if messages.len() <= virtual_direct::VIRTUAL_THRESHOLD {
                    self.direct_search_scroll.scroll_to_item(index);
                }
            }
        } else if pin.filter {
            self.virtual_direct_request = Some(virtual_direct::ScrollRequest::Start);
            if messages.len() <= virtual_direct::VIRTUAL_THRESHOLD {
                self.direct_search_scroll.scroll_to_item(0);
            }
        }
        if let Some(pin) = self.direct_search.as_mut() {
            pin.selected = selected;
        }
        cx.notify();
    }
    fn step_direct_search(&mut self, direction: i32, w: &mut Window, cx: &mut Context<Self>) {
        let Some(pin) = self.direct_search.as_ref() else {
            return;
        };
        if self.direct_search_account() != Some(&pin.account) {
            self.direct_search = None;
            cx.notify();
            return;
        }
        let account = pin.account.id;
        let query = self.direct_search_query.read(cx).value().to_string();
        let hits = current_direct_message_hits(&self.data, account, &query);
        let next = direct_hit_step(&hits, pin.selected, direction);
        if let Some(pin) = self.direct_search.as_mut() {
            pin.selected = next;
        }
        self.direct_search_query
            .read(cx)
            .focus_handle(cx)
            .focus(w, cx);
        self.scroll_direct_search(Some((account, query, hits)), cx);
    }
    fn toggle_direct_search_filter(&mut self, cx: &mut Context<Self>) {
        #[cfg(all(target_os = "linux", feature = "portal-open"))]
        self.cancel_reader_link_worker();
        self.cancel_direct_task_worker();
        self.cancel_direct_option_worker();
        let Some(pin) = self.direct_search.as_ref() else {
            return;
        };
        if self.direct_search_account() != Some(&pin.account) {
            self.direct_search = None;
            cx.notify();
            return;
        }
        if let Some(pin) = self.direct_search.as_mut() {
            pin.filter = !pin.filter;
        }
        self.scroll_direct_search(None, cx);
    }
    fn sync_virtual_direct(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .direct_initial_tail
            .as_ref()
            .is_some_and(|pin| !pin.current(self))
        {
            self.direct_initial_tail = None;
        }
        #[cfg(test)]
        if self.virtual_direct_disabled {
            self.virtual_direct = None;
            self.direct_eager_map = None;
            self.direct_settings_scroll = None;
            self.virtual_direct_request = None;
            return;
        }
        if let Some(pin) = self.direct_settings_scroll.as_ref() {
            if !pin.current(self) {
                self.virtual_direct = None;
                self.reset_direct_scroll();
                self.virtual_direct_request = None;
            } else if self.app_settings_open {
                // Settings never mounts the hidden timeline. Drop any old
                // scroll request; the current local projection is rebuilt or
                // synchronized normally before returning to the chat.
                self.virtual_direct_request = None;
                return;
            } else {
                self.direct_settings_scroll = None;
            }
        }
        let route = self
            .direct_search_account()
            .filter(|a| {
                !self.app_settings_open
                    && !self.room_creating
                    && !(a.provider == Provider::Dot && self.dot_pane == DotPane::Native)
            })
            .cloned();
        let Some(account) = route else {
            if self.virtual_direct.take().is_some() {
                self.reset_direct_scroll();
            }
            self.direct_eager_map = None;
            self.virtual_direct_request = None;
            self.search_direct_reveal = None;
            return;
        };
        let local_reveal = self
            .search_direct_reveal
            .take()
            .filter(|pin| pin.current(self, account.id))
            .map(|pin| pin.message());
        let messages = self.data.messages(account.id);
        let search = self
            .direct_search
            .as_ref()
            .filter(|pin| pin.account == account);
        let query = search.map_or_else(SharedString::default, |_| {
            self.direct_search_query.read(cx).value()
        });
        let current = search.and_then(|pin| pin.selected);
        let filter = search.is_some_and(|pin| pin.filter) && !query.trim().is_empty();
        if messages.len() <= virtual_direct::VIRTUAL_THRESHOLD {
            if messages.is_empty() {
                // The empty conversation was its first local layout. Do not
                // turn a later history refresh into an implicit fresh jump.
                self.direct_initial_tail = None;
            }
            let local_index = local_reveal.and_then(|id| messages.iter().position(|m| m.id == id));
            if self.virtual_direct.take().is_some() {
                self.reset_direct_scroll();
            }
            // Short Find already populated the stock eager scroll request.
            // Keep the pending UUID only if a model change virtualizes
            // the transcript before this eager frame is rendered.
            self.virtual_direct_request = None;
            self.direct_eager_map =
                virtual_direct::EagerMap::capture(self, &account, &query, filter);
            if let Some(index) = local_index {
                self.direct_search_scroll.scroll_to_item(index);
            }
            return;
        }
        let eager_anchor = self
            .direct_eager_map
            .as_ref()
            .and_then(|map| map.anchor(self, &account));
        self.direct_eager_map = None;
        let authors = messages
            .iter()
            .filter_map(|m| m.member)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .filter_map(|id| self.data.account(id).ok().map(|a| (id, a.name.as_str())))
            .collect();
        let request = self
            .virtual_direct_request
            .take()
            .filter(|_| search.is_some())
            .or(local_reveal.map(virtual_direct::ScrollRequest::Message));
        let fresh_tail = self.direct_initial_tail.take().is_some()
            && eager_anchor.is_none()
            && request.is_none()
            && current.is_none()
            && !filter;
        let projection = virtual_direct::DirectProjection::new(
            &self.data,
            messages,
            authors,
            self.avatar_cache.clone(),
            &query,
            filter,
            current,
            request,
            (account.provider == Provider::Dot && self.credentials.contains(account.id))
                .then(|| !self.reply_intent_pending() && self.reply_route_idle(account.id, cx)),
        );
        if let Some(timeline) = self
            .virtual_direct
            .as_mut()
            .filter(|timeline| timeline.matches(&account))
        {
            timeline.sync(projection, cx);
        } else {
            self.direct_search_scroll = ScrollHandle::new();
            self.direct_scroll_generation = Id::new_v4();
            self.virtual_direct = Some(virtual_direct::DirectTimeline::new(
                account,
                projection,
                eager_anchor,
                fresh_tail,
                cx,
            ));
            self.observe_retained_tail(window, cx);
        }
    }
    fn toggle_conversation_details(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::WindowExt as _;
        // Same owner command for capsule and icon. A modal/settings route
        // cannot dispatch a stale header action through a preserved chat.
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.account_facts_dialog.is_some()
            || self.signed_files_dialog.is_some()
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.group_management
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
            || !matches!(self.selection, Selection::Account(_) | Selection::Room(_))
        {
            return;
        }
        if self.direct_reader.is_some() && w.viewport_size().width < px(1200.) {
            self.close_current_direct_reader(w, cx);
            self.inspector = true;
            cx.notify();
            return;
        }
        if self.inspector {
            self.cancel_library_url_scope(w, cx);
            self.cancel_account_file_scope(w, cx);
            self.cancel_remote_preview_scope(w, cx);
            self.cancel_direct_task_scope(w, cx);
            self.cancel_direct_option_scope(w, cx);
            #[cfg(all(target_os = "linux", feature = "portal-open"))]
            self.cancel_reader_link_scope(w, cx);
            self.close_room_note_prompt(w, cx);
            self.close_empty_room_removal(w, cx);
            self.close_group_queue_removal(w, cx);
            self.close_group_queue_resume(w, cx);
            self.discard_dot_credential_draft(w, cx);
        }
        self.invalidate_profile_switch_route();
        self.inspector = !self.inspector;
        cx.notify();
    }
    fn dot_chat_connect_pin(&self, id: Id) -> Option<DotChatConnectPin> {
        if self.selection != Selection::Account(id)
            || self.group_management
            || self.dot_pane == DotPane::Native
            || self.workbench_page != WorkbenchPage::Chat
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.vault_busy
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || self.direct_reader.is_some()
            || self.busy.contains_key(&id)
        {
            return None;
        }
        let route = self
            .data
            .active_account(id, conclave::active_route::RouteUse::Direct)
            .ok()?;
        let account = route.account();
        if account.provider != Provider::Dot
            || (self.credentials.contains(id)
                && account.remote_room.is_some()
                && account.remote_profile.is_some())
        {
            return None;
        }
        Some(DotChatConnectPin {
            account: account.clone(),
            pane: self.dot_pane,
            destination: if self.credentials.contains(id) {
                DotPane::Profiles
            } else {
                DotPane::Settings
            },
            credential_generation: self.credentials.generation(id),
            // Existing shared Dot inspector/navigation epoch: also changes
            // on pane/inspector changes and A→B→A navigation.
            route_generation: self.profile_switch_route_generation,
            settings_generation: self.app_settings_scope_generation,
        })
    }
    fn open_chat_connect(
        &mut self,
        expected: &DotChatConnectPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        use gpui_kit::component::WindowExt as _;
        let id = expected.account.id;
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.dot_chat_connect_pin(id).as_ref() != Some(expected)
        {
            return false;
        }
        // A credential-ready but unbound account needs an explicit profile
        // choice, not another credential form. Do not make a provider request
        // here or silently discard a replacement token the user is editing.
        if expected.destination == DotPane::Profiles && !self.secret.read(cx).value().is_empty() {
            self.status =
                "Review or clear the current credential draft before choosing a Dot profile."
                    .into();
            cx.notify();
            return false;
        }
        // Use the checked existing transition; never reveal an inspector
        // after a rejected Native/draft route transition.
        if !self.open_inspector_pane(id, expected.destination, w, cx) {
            return false;
        }
        if !self.inspector {
            self.invalidate_profile_switch_route();
            self.inspector = true;
        }
        cx.notify();
        true
    }
    fn dot_empty_history_pin(&self, id: Id) -> Option<DotEmptyHistoryPin> {
        if self.selection != Selection::Account(id)
            || self.group_management
            || self.dot_pane == DotPane::Native
            || self.workbench_page != WorkbenchPage::Chat
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.vault_busy
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || self.direct_reader.is_some()
            || self.busy.contains_key(&id)
            || !self.data.messages(id).is_empty()
        {
            return None;
        }
        let account = self
            .data
            .active_account(id, conclave::active_route::RouteUse::Direct)
            .ok()?
            .account();
        if account.provider != Provider::Dot
            || account.remote_profile.is_none()
            || account.remote_room.is_none()
        {
            return None;
        }
        Some(DotEmptyHistoryPin {
            account: account.clone(),
            pane: self.dot_pane,
            credential_generation: self.credentials.generation(id)?,
            route_generation: self.profile_switch_route_generation,
            settings_generation: self.app_settings_scope_generation,
        })
    }
    fn open_empty_dot_history(
        &mut self,
        expected: &DotEmptyHistoryPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        use gpui_kit::component::WindowExt as _;
        let id = expected.account.id;
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.dot_empty_history_pin(id).as_ref() != Some(expected)
        {
            return false;
        }
        // Navigation only. The existing explicit Verify room & read recent
        // history action remains the sole provider operation here.
        if !self.open_inspector_pane(id, DotPane::Chat, w, cx) {
            return false;
        }
        if !self.inspector {
            self.invalidate_profile_switch_route();
            self.inspector = true;
        }
        cx.notify();
        true
    }
    fn inspector_toggle_button(&self, cx: &mut Context<Self>) -> Button {
        use gpui_kit::assets::IconName;
        let title = if self.details_visible() {
            "Hide conversation details"
        } else {
            "Show conversation details"
        };
        Button::new("toggle-inspector")
            .icon(if self.details_visible() {
                IconName::PanelRightClose
            } else {
                IconName::PanelRightOpen
            })
            .small()
            .ghost()
            .rounded_full()
            .w(rems(2.))
            .h(rems(2.))
            .tooltip(if cx.platform_info().is_mac() {
                title.to_owned()
            } else {
                format!("{title} (Ctrl+I)")
            })
            .accessibility_label(title)
            .aria_expanded(self.details_visible())
            .on_click(cx.listener(|this, _, w, cx| this.toggle_conversation_details(w, cx)))
    }
    fn chat(
        &self,
        title: String,
        id: Id,
        messages: &[Message],
        room: bool,
        group_find_paint: Option<&group_find::GroupFindPaint>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        use gpui_kit::assets::IconName;
        let colors = cx.theme().color_tokens();
        let target = if room {
            conclave::export_html::TranscriptTarget::Group(id)
        } else {
            conclave::export_html::TranscriptTarget::DirectAccount(id)
        };
        let virtual_timeline = self
            .virtual_direct
            .as_ref()
            .filter(|timeline| !room && self.data.account(id).is_ok_and(|a| timeline.matches(a)));
        let virtual_group = self
            .virtual_group
            .as_ref()
            .filter(|timeline| room && timeline.group() == id);
        // sync_virtual_direct ran against this snapshot in Render. Reuse the
        // same redacted immutable projection already used by row painting.
        let current_rows = if let Some(timeline) = virtual_timeline {
            std::borrow::Cow::Borrowed(timeline.projected_messages())
        } else if virtual_group.is_some() {
            // Virtual row render resolves and redacts its exact current
            // canonical public row lazily. No full group clone.
            std::borrow::Cow::Borrowed(messages)
        } else {
            current_chat_rows(&self.data, target, messages)
        };
        let messages = current_rows.as_ref();
        let rich_start = if virtual_group.is_none() {
            conclave_markdown::rich_start(messages)
        } else {
            0
        };
        let group_reply_scope = (room && virtual_group.is_none())
            .then(|| conclave::artifact_gallery::GroupReplyScope::capture(&self.data, id))
            .flatten();
        // Borrowed identity index only for this group paint; actual Save
        // interactions still resolve the full immutable reviewed scope.
        let group_attachment_paint_index = (room && virtual_group.is_none())
            .then(|| self.group_attachment_paint_index(id))
            .flatten();
        let busy = self.busy.contains_key(&id);
        let is_dot = !room
            && self
                .data
                .account(id)
                .is_ok_and(|a| a.provider == Provider::Dot);
        let dot_unready = is_dot
            && (!self.credentials.contains(id)
                || self
                    .data
                    .account(id)
                    .is_ok_and(|a| a.remote_room.is_none() || a.remote_profile.is_none()));
        let connect_pin = dot_unready.then(|| self.dot_chat_connect_pin(id)).flatten();
        let connect_title = if self.credentials.contains(id) {
            "Choose Dot profile"
        } else {
            "Connect"
        };
        let empty_history_account = (is_dot
            && !dot_unready
            && messages.is_empty()
            && self.selection == Selection::Account(id)
            && !self.group_management
            && self.data.require_direct_owner(id).is_ok())
        .then(|| self.data.account(id).ok())
        .flatten();
        let empty_history_pin = empty_history_account.and_then(|_| self.dot_empty_history_pin(id));
        let starter_pin = empty_history_account.and_then(|_| self.dot_starter_pin(id, cx));
        let group_unready = room
            && self.data.rooms.iter().find(|r| r.id == id).is_none_or(|r| {
                r.members.is_empty()
                    || r.members
                        .iter()
                        .any(|member| self.data.require_group_owner(id, *member).is_err())
            });
        // Control frames and gap share the same rem scale. The action lane
        // keeps its intrinsic minimum so narrow layouts yield the left spacer
        // rather than cover the identity or clip keyboard focus.
        let action_count = 2
            + 2 * usize::from(is_dot)
            + 2
            + usize::from(busy || dot_unready)
            + 2 * usize::from(room);
        let action_min_width =
            rems(2. * action_count as f32 + 0.25 * action_count.saturating_sub(1) as f32 + 0.75);
        let room_pinned = room && self.data.is_room_pinned(id);
        let search = self.direct_search.as_ref().filter(|pin| {
            !room
                && self
                    .direct_search_account()
                    .is_some_and(|a| a == &pin.account && a.id == id)
        });
        let query = search.map_or_else(SharedString::default, |_| {
            self.direct_search_query.read(cx).value()
        });
        let reply_action = self
            .credentials
            .generation(id)
            .filter(|_| is_dot && self.data.require_direct_owner(id).is_ok())
            .map(|generation| reply_send::ReplyRowAction {
                owner: cx.weak_entity(),
                generation,
                enabled: !self.reply_intent_pending() && self.reply_route_idle(id, cx),
            });
        let copy_action = (!room && is_dot)
            .then(|| self.direct_copy_action(id, cx))
            .flatten();
        let direct_replies = if !room && virtual_timeline.is_none() {
            conclave::dot_reply::direct_labels(&self.data, id)
        } else {
            BTreeMap::new()
        };
        let (direct_picker_ids, direct_option_send_states) =
            if !room && is_dot && virtual_timeline.is_none() {
                conclave::dot_option_send::direct_option_cards(&self.data, id).into_parts()
            } else {
                (BTreeSet::new(), BTreeMap::new())
            };
        let direct_schedule_provenance = if !room && is_dot && virtual_timeline.is_none() {
            conclave::schedule::direct_run_provenance(&self.data, id)
        } else {
            BTreeMap::new()
        };
        let hits = virtual_timeline
            .and_then(|timeline| timeline.search_hits(&query))
            .map_or_else(
                || std::borrow::Cow::Owned(direct_message_hits(messages, &query)),
                std::borrow::Cow::Borrowed,
            );
        let current = search
            .and_then(|pin| pin.selected.filter(|m| hits.contains(m)))
            .or_else(|| hits.first().copied());
        let current_index = current.and_then(|m| hits.iter().position(|hit| *hit == m));
        let group_current = room.then(|| self.group_find_selected(id)).flatten();
        let group_row_actions = group_transcript_rows::GroupRowActions::new(cx.weak_entity());
        let group_public_paint = group_transcript_rows::GroupPublicPaint {
            group: id,
            room: room
                .then(|| {
                    let mut matching = self.data.rooms.iter().filter(|r| r.id == id);
                    matching.next().filter(|_| matching.next().is_none())
                })
                .flatten(),
            current: group_current,
            rich_start,
            busy,
            reply_scope: group_reply_scope.as_ref(),
            attachment_index: group_attachment_paint_index
                .as_ref()
                .map(group_transcript_rows::GroupAttachmentIndex::Borrowed),
        };
        let filtering = search.is_some_and(|pin| pin.filter) && !query.trim().is_empty();
        let matched: BTreeSet<_> = if filtering && virtual_timeline.is_none() {
            hits.iter().copied().collect()
        } else {
            BTreeSet::new()
        };
        let mut previous_direct = None;
        v_flex()
            .id("conclave-transcript")
            .key_context("ConclaveTranscript")
            .size_full()
            .min_h_0()
            .child(
                h_flex()
                    .id("conversation-header")
                    .h(px(52.))
                    .flex_shrink_0()
                    .gap(px(12.))
                    .pl(px(16.)).pr(px(12.))
                    .items_center()
                    .child(div().flex_1().min_w_0().overflow_hidden().when(is_dot && !room, |slot| {
                        slot.when_some(self.live_activity_label(id, cx), |slot, label| slot.child(label))
                    }))
                    .child(
                        Button::new("conversation-identity-pill")
                            .outline().rounded_full().h(rems(2.5)).max_w(relative(0.5)).min_w_0().shadow_sm()
                            .accessibility_label(format!("{}: {} conversation details",title,if self.details_visible(){"Hide"}else{"Show"}))
                            .aria_expanded(self.details_visible())
                            .tooltip(if self.details_visible(){"Hide conversation details"}else{"Show conversation details"})
                            .child(h_flex().min_w_0().gap_2().items_center()
                                .when(!room,|pill|pill.child(self.bot_avatar(id,title.clone()).small()))
                                .when(room,|pill|pill.child(gpui_kit::component::avatar::AvatarGroup::new().small().limit(3).ellipsis()
                                    .children(self.data.rooms.iter().filter(|r|r.id==id).flat_map(|r|r.members.iter()).filter_map(|member|self.data.account(*member).ok()).map(|account|self.bot_avatar(account.id,account.name.clone())))))
                                .child(div().min_w_0().truncate().text_sm().font_weight(FontWeight::MEDIUM).child(title.clone())))
                            .on_click(cx.listener(|this,_,w,cx|this.toggle_conversation_details(w,cx)))
                    )
                    .child(h_flex().flex_1().min_w(action_min_width).justify_end().gap_1()
                    .when(is_dot,|bar|bar.child(self.live_bell_button(id,cx)))
                    .when(room,|bar|bar.child(self.group_bell_button(id,cx)))
                    .when(is_dot,|bar|bar.child(self.manual_history_button(id,manual_history::ManualHistoryAction::Header,Button::new("refresh-room").icon(IconName::RefreshCw).small().ghost().rounded_full().w(rems(2.)).h(rems(2.)).tooltip("Refresh room history").accessibility_label("Refresh room history"),cx)))
                    .child(self.transcript_export_button(id,room,cx))
                    .when(!room,|bar|bar.child(Button::new("direct-search-toggle").icon(IconName::Search).small().ghost().rounded_full().w(rems(2.)).h(rems(2.)).tooltip(if search.is_some(){"Close find (Esc)"}else{"Find (Ctrl+F)"}).accessibility_label(if search.is_some(){"Close find"}else{"Find"}).on_click(cx.listener(move|this,_,w,cx|this.toggle_direct_search(id,w,cx)))))
                    .when(room, |bar| {
                        bar.when_some(self.group_find_button(id,cx),|p,button|p.child(button)).child(
                            Button::new("group-members-workbench")
                                .icon(IconName::User).small().ghost().rounded_full().w(rems(2.)).h(rems(2.)).tooltip("Members").accessibility_label("Members")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.inspector = true;
                                    this.workbench_page = WorkbenchPage::Chat;
                                    cx.notify();
                                })),
                        )
                    })
                    .when(busy || dot_unready,|bar|bar.child(if busy && !room && self.native.has_job_for(id) {
                        Button::new("native-open-from-chat")
                            .icon(IconName::Settings).small().ghost().rounded_full().w(rems(2.)).h(rems(2.)).tooltip("Native").accessibility_label("Native")
                            .on_click(cx.listener(move|this,_,w,cx|{
                                if this.allow_dot_pane(id,DotPane::Native,w,cx){this.dot_pane=DotPane::Native;this.workbench_page=WorkbenchPage::Chat;this.inspector=true;cx.notify();}
                            }))
                    } else if busy {
                        Button::new("stop")
                            .icon(IconName::Square).small().ghost().rounded_full().w(rems(2.)).h(rems(2.)).tooltip("Stop locally").accessibility_label("Stop locally")
                            .on_click(cx.listener(move |this, _, _, cx| this.stop(id, cx)))
                    } else {
                        Button::new("dot-chat-connect")
                            .icon(IconName::Settings).small().ghost().rounded_full().w(rems(2.)).h(rems(2.)).tooltip(connect_title).accessibility_label(connect_title)
                            .disabled(connect_pin.is_none())
                            .on_click(cx.listener(move |this, _, w, cx| {
                                if let Some(pin)=connect_pin.as_ref() {this.open_chat_connect(pin,w,cx);}
                            }))
                    }))
                    .when(!room && !self.group_management,|bar|bar.child(Button::new("pin-account").ghost().small().compact().w(rems(2.75)).h(rems(2.))
                        .label(if self.data.is_account_pinned(id){"Unpin"}else{"Pin"})
                        .accessibility_label(if self.data.is_account_pinned(id){"Unpin account"}else{"Pin account"})
                        .disabled(self.data.require_direct_owner(id).is_err())
                        .on_click(cx.listener(move|this,_,_,cx|this.toggle_account_pin(id,cx)))))
                    .when(room&&!self.group_management,|bar|bar.child(Button::new("pin-room").ghost().small().compact().w(rems(2.75)).h(rems(2.))
                        .label(if room_pinned{"Unpin"}else{"Pin"})
                        .accessibility_label(if room_pinned{"Unpin group"}else{"Pin group"})
                        .aria_selected(room_pinned)
                        .tooltip(if room_pinned{"Unpin from sidebar"}else{"Pin to sidebar"})
                        .disabled(self.vault_busy)
                        .on_click(cx.listener(move|this,_,w,cx|this.toggle_room_pin(id,room_pinned,w,cx)))))
                    .child(self.inspector_toggle_button(cx))
                    )
                    .test_support(),
            )
            .when_some(self.dot_challenge_banner(id,room,cx),|panel,strip|panel.child(strip))
            .when_some((!room && is_dot).then(||self.direct_unread_strip(id,cx)).flatten(),|panel,strip|panel.child(strip))
            .when_some(room.then(||self.group_unread_strip(id,cx)).flatten(),|panel,strip|panel.child(strip))
            .when_some(empty_history_account,|panel,account|panel.child(
                h_flex().id("dot-empty-history").flex_shrink_0().flex_wrap().gap_2().items_center().justify_center().px_4().py_2()
                    .child(div().text_sm().text_color(cx.theme().muted_foreground)
                        .child(self.dot_empty_history_label(account).test_text(self.dot_empty_history_label(account))))
                    .child(Button::new("dot-open-history-controls").small().outline().label("Open history controls")
                        .disabled(empty_history_pin.is_none())
                        .on_click(cx.listener(move|this,_,w,cx|{
                            if let Some(pin)=empty_history_pin.as_ref(){this.open_empty_dot_history(pin,w,cx);}
                        })))
                    .test_support()
            ))
            .when_some(self.data.rooms.iter().find(|r|room&&r.id==id),|panel,r|panel.child(
                h_flex().id("group-member-summary").flex_shrink_0().gap(px(8.)).px(px(32.)).h(px(24.)).items_center()
                    .child(div().flex_shrink_0().text_size(px(11.)).text_color(cx.theme().muted_foreground).child(format!("{} members · {} queued{}",r.members.len(),r.queue.len(),if r.paused.is_some(){" · paused"}else{""})))
                    .child(div().id("group-member-summary-list").flex_1().min_w_0().overflow_x_scroll()
                        .child(h_flex().gap(px(10.)).children(r.members.iter().filter_map(|member|self.data.account(*member).ok().map(|a|(member,a))).map(|(member,a)|
                            div().id(SharedString::from(format!("group-member-status-{member}"))).flex_shrink_0().text_size(px(11.)).text_color(cx.theme().muted_foreground)
                                .child(format!("{} · {}",a.name,self.group_member_status(r,*member))).test_support()
                        ))))
                    .test_support()
            ))
            .when_some(search,|panel,pin|panel.child(
                h_flex().id("direct-transcript-search").flex_shrink_0().gap_1().px_4().py_2().border_b_1().border_color(cx.theme().border)
                    .child(div().flex_1().min_w_0()
                        .capture_action(cx.listener({let session=pin.session; move|this,action:&gpui_kit::component::input::Enter,w,cx|{
                            if !action.secondary && this.keyboard_direct_find_action(id,session,Some(if action.shift{-1}else{1}),w,cx){cx.stop_propagation();}
                        }}))
                        .capture_action(cx.listener({let session=pin.session; move|this,_:&gpui_kit::component::input::Escape,w,cx|{
                            if this.keyboard_direct_find_action(id,session,None,w,cx){cx.stop_propagation();}
                        }}))
                        .child(Input::new(&self.direct_search_query).aria_label("Find in conversation").accessibility_id("conclave.direct.find.query")))
                    .child(div().id("direct-search-count").text_xs().child(format!("{} / {}",current_index.map_or(0,|i|i+1),hits.len())).test_support())
                    .child(Button::new("direct-search-prev").small().label("Previous").tooltip("Previous match (Shift+Enter)").disabled(current.is_none()).on_click(cx.listener(|this,_,w,cx|this.step_direct_search(-1,w,cx))))
                    .child(Button::new("direct-search-next").small().label("Next").tooltip("Next match (Enter)").disabled(current.is_none()).on_click(cx.listener(|this,_,w,cx|this.step_direct_search(1,w,cx))))
                    .child(Button::new("direct-search-filter").small().label(if pin.filter{"Show all"}else{"Matches only"}).when(pin.filter,|b|b.primary()).on_click(cx.listener(|this,_,_,cx|this.toggle_direct_search_filter(cx))))
                    .child(Button::new("direct-search-clear").small().label("Clear").on_click(cx.listener(|this,_,w,cx|{this.cancel_direct_task_scope(w,cx);this.cancel_direct_option_scope(w,cx);#[cfg(all(target_os="linux",feature="portal-open"))] this.cancel_reader_link_scope(w,cx);this.direct_search_query.update(cx,|input,cx|input.set_value("",w,cx));this.direct_search_query.read(cx).focus_handle(cx).focus(w,cx);this.direct_search_changed(cx);})))
                    .test_support()
            ))
            .when(room, |p|p.when_some(self.group_find_panel(id,group_find_paint,cx),|p,find|p.child(find)))
            .when(room, |p|p.when_some(self.group_goal_strip(id,cx),|p,strip|p.child(strip)))
            .child(if let Some(timeline)=virtual_timeline {timeline.render(reply_action.clone(),copy_action.clone(),self.tail_badge_label(id),self.retained_tail_measure(id,cx)).into_any_element()}else if let Some(timeline)=virtual_group {self.group_follow_view(id,timeline.render(cx.weak_entity()),cx)}else{
                let list = v_flex()
                    .id("messages")
                    .gap(px(0.))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .items_center()
                    .px(px(32.)).py(px(if room {20.} else {24.}))
                    .when(!room,|list|list.track_scroll(&self.direct_search_scroll))
                    .when_some(starter_pin,|list,pin|list.justify_center().child(self.dot_starter_panel(pin,cx)))
                    .when(room,|list|list.track_scroll(&self.group_find_scroll).on_scroll(self.group_eager_scroll_listener(id,cx)))
                        .when(room,|list|{
                            let room_data=self.data.rooms.iter().find(|r|r.id==id);
                            list.children(room_data.into_iter().flat_map(|r|r.members.iter().map(move|member|(r,*member))).filter_map(|(r,member)|{
                                self.render_retained_group_section(r,member,&group_row_actions,cx)
                            }))
                        })
                        .children(messages.iter().enumerate().filter(|(_,m)|!filtering||matched.contains(&m.id)).map(
                        |(index, m)| {
                            if !room {
                                let author=m.member.and_then(|member|self.data.account(member).ok()).or_else(||self.data.account(id).ok()).map_or("Agent",|a|a.name.as_str());
                                let chronology=conclave::direct_chronology::row(previous_direct,m);
                                previous_direct=Some(m);
                                return virtual_direct::render_row(m,index,chronology,current,rich_start,author,&self.avatar_cache,id,colors,direct_replies.get(&m.id),virtual_direct::current_picker_for_row(m,&direct_picker_ids),direct_option_send_states.get(&m.id).copied(),direct_schedule_provenance.get(&m.id).copied(),reply_action.as_ref(),copy_action.as_ref(),is_dot).into_any_element();
                            }
                            self.render_group_public_row(index,m,messages.get(index.saturating_sub(1)),&group_public_paint,&group_row_actions,cx)
                        },
                    ));
                if room {self.group_follow_view(id,list.test_support().into_any_element(),cx)} else { self.short_direct_jump_view(id,messages,list.test_support().into_any_element(),cx) }
            })
            .when_some(self.group_forward.as_ref().filter(|review|room&&review.draft().room()==id),|p,review|{
                let review_id=review.id();
                let draft=review.draft();
                p.child(v_flex().flex_shrink_0().gap_2().p_3().border_t_1().border_color(cx.theme().border)
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(format!("Review forwarding {} → {}",draft.author().name,draft.target().name)))
                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Text only. No private history, attachments or local identifiers sent."))
                    .when_some(draft.target().remote_room.clone(),|p,remote_room|p.child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("Pinned target room: {remote_room}"))))
                    .child(div().id("group-forward-review").max_h(px(96.)).overflow_y_scroll().child(div().text_sm().child(draft.prompt().to_string())).test_support())
                    .child(h_flex().gap_2()
                        .child(Button::new("group-forward-confirm").primary().label("Confirm exact forward").accessibility_label(format!("Confirm forward to {}",draft.target().name)).disabled(busy).on_click(cx.listener(move|this,_,w,cx|this.confirm_group_forward(id,review_id,w,cx))))
                        .child(Button::new("group-forward-discard").label("Discard").accessibility_label("Discard forward review").on_click(cx.listener(move|this,_,w,cx|this.discard_group_forward(id,review_id,w,cx)))))
                )
            })
            .when_some(self.streaming.get(&id).cloned(), |p, text| {
                p.child(
                    v_flex()
                        .px_5()
                        .py_2()
                        .max_h(px(120.))
                        .id("stream-preview")
                        .overflow_y_scroll()
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child("STREAMING • not yet committed"),
                        )
                        .child(div().text_sm().child(text)),
                )
            })
            .when(is_dot && !self.group_management && self.data.require_direct_owner(id).is_ok(),|panel|panel.child(
                v_flex().flex_shrink_0().w_full().px(px(32.)).items_center().child(
                    div().id("chat-outbox-panel").w_full().max_w(px(796.)).max_h(px(440.)).overflow_y_scroll().child(self.unsent_panel(id,cx)).child(self.dot_outbox_panel(id,cx)).test_support()
                )
            ))
            .child(
                v_flex()
                    .id("conversation-composer")
                    .when_some(self.mention_keyboard.paint_scope(),|panel,scope|{
                        use gpui_kit::component::input::{MoveUp,MoveDown,Enter,IndentInline};
                        use group_mention::MentionKey;
                        let up=scope.clone();
                        let down=scope.clone();
                        let enter=scope.clone();
                        panel
                            .capture_action(cx.listener(move|this,_:&MoveUp,w,cx|{
                                if this.keyboard_mention(&up,MentionKey::Previous,w,cx){cx.stop_propagation();}
                            }))
                            .capture_action(cx.listener(move|this,_:&MoveDown,w,cx|{
                                if this.keyboard_mention(&down,MentionKey::Next,w,cx){cx.stop_propagation();}
                            }))
                            .capture_action(cx.listener(move|this,action:&Enter,w,cx|{
                                if !action.secondary&&!action.shift&&this.keyboard_mention(&enter,MentionKey::Insert,w,cx){cx.stop_propagation();}
                            }))
                            .capture_action(cx.listener(move|this,_:&IndentInline,w,cx|{
                                if this.keyboard_mention(&scope,MentionKey::Insert,w,cx){cx.stop_propagation();}
                            }))
                    })
                    .when(!room, |panel| panel.capture_action(cx.listener(move|this,action:&gpui_kit::component::input::Enter,w,cx|{
                        if this.keyboard_queue_unsent(id,action,w,cx){
                            cx.stop_propagation();
                        }
                    })))
                    .when_some(self.slash_keyboard.paint_scope(),|panel,scope|{
                        use gpui_kit::component::input::{MoveUp,MoveDown,Enter,IndentInline,Escape};
                        use prompt_slash::SlashKey;
                        let up=scope.clone();
                        let down=scope.clone();
                        let enter=scope.clone();
                        let tab=scope.clone();
                        panel
                            .capture_action(cx.listener(move|this,_:&MoveUp,w,cx|{
                                if this.keyboard_slash(&up,SlashKey::Previous,w,cx){cx.stop_propagation();}
                            }))
                            .capture_action(cx.listener(move|this,_:&MoveDown,w,cx|{
                                if this.keyboard_slash(&down,SlashKey::Next,w,cx){cx.stop_propagation();}
                            }))
                            .capture_action(cx.listener(move|this,action:&Enter,w,cx|{
                                if !action.secondary&&!action.shift&&this.keyboard_slash(&enter,SlashKey::Insert,w,cx){cx.stop_propagation();}
                            }))
                            .capture_action(cx.listener(move|this,_:&IndentInline,w,cx|{
                                if this.keyboard_slash(&tab,SlashKey::Insert,w,cx){cx.stop_propagation();}
                            }))
                            .capture_action(cx.listener(move|this,_:&Escape,w,cx|{
                                if this.keyboard_slash(&scope,SlashKey::Dismiss,w,cx){cx.stop_propagation();}
                            }))
                    })
                    .when_some(self.dot_reply_review.filter(|_|is_dot&&!room&&self.reply_intent_pending()),|panel,review|panel
                        .capture_action(cx.listener(move|this,_:&gpui_kit::component::input::Escape,w,cx|{
                            if this.keyboard_cancel_dot_reply(id,review,w,cx){cx.stop_propagation();}
                        })))
                    .on_action(cx.listener(|this,_:&gpui_kit::component::input::Escape,_,cx|{
                        if this.has_mention_suggestions(cx) {
                            this.dismiss_mention_suggestions(cx);
                        } else if this.has_slash_suggestions(cx) {
                            this.dismiss_slash_suggestions(cx);
                        } else {
                            cx.propagate();
                        }
                    }))
                    .flex_shrink_0()
                    .w_full()
                    .items_center()
                    .px(px(32.)).pt(px(8.)).pb(px(20.))
                    .child(v_flex().w_full().max_w(px(796.)).gap_2()
                    .when_some(self.data.rooms.iter().find(|r|room&&r.id==id),|panel,r|{
                        let presented=GroupRecipients::presented(&self.data,id,self.group_recipients.as_ref()).ok().map(std::rc::Rc::new);
                        let chosen=presented.as_deref();
                        let explicit=group_text_has_explicit_recipient(&self.composer.read(cx).value());
                        let count=chosen.map_or(0,|selection|selection.selected.len());
                        let effective=composer_group_targets(&self.data,id,&self.composer.read(cx).value(),chosen);
                        let all_pin=presented.clone();
                        let clear_pin=presented.clone();
                        let brief_pin=presented.clone();
                        panel.child(v_flex().gap_1().child(h_flex().gap_1().items_center().child(div().flex_1().min_w_0().text_size(px(11.)).text_color(cx.theme().muted_foreground).child(if explicit{
                            match effective {Ok(ids)=>format!("Explicit @aliases address {} recipient(s); chips ignored",ids.len()),Err(_)=>"Invalid or ambiguous @recipient; send blocked".into()}
                        }else{format!("Recipients: {count} selected • @aliases override chips")}))
                        .child(Button::new("group-prepare-brief").small().ghost().label("Prepare collaboration brief").tooltip("Insert current participant aliases into an empty local draft; no recipient change or send").disabled(brief_pin.is_none()||r.members.len()<2||!self.group_brief_ready(id,cx)).on_click(cx.listener(move|this,_,w,cx|if let Some(pin)=brief_pin.as_deref(){this.prepare_group_brief(pin,w,cx)}))))
                        .child(h_flex().min_w_0().gap_1().child(div().id("group-recipient-chips").flex_1().min_w_0().max_h(px(32.)).overflow_x_scroll().child(h_flex().gap_1()
                            .children(r.members.iter().filter_map(|member|self.data.account(*member).ok()).map(|a|{
                                let member=a.id;
                                let selected=chosen.is_some_and(|selection|selection.selected.contains(&member));
                                let pin=presented.clone();
                                Button::new(SharedString::from(format!("group-recipient-{member}"))).small()
                                    .label(format!("{} {}",if selected{"✓"}else{"+"},a.name))
                                    .accessibility_label(format!("Recipient {}",a.name))
                                    .accessibility_id(format!("conclave.group.{id}.recipient.{member}"))
                                    .aria_selected(selected)
                                    .when(selected,|button|button.primary())
                                    .disabled(busy||pin.is_none()||self.data.require_group_owner(id,member).is_err())
                                    .on_click(cx.listener(move|this,_,w,cx|if let Some(pin)=pin.as_deref(){this.choose_group_recipient(pin,Some(member),false,w,cx)}))
                            }))))
                            .child(Button::new("group-recipient-all").small().label("All").tooltip("Select all members").accessibility_label("Select all members").disabled(busy||group_unready||all_pin.is_none()).on_click(cx.listener(move|this,_,w,cx|if let Some(pin)=all_pin.as_deref(){this.choose_group_recipient(pin,None,true,w,cx)})))
                            .child(Button::new("group-recipient-clear").small().label("Clear").accessibility_label("Clear selected recipients").disabled(busy||count==0||clear_pin.is_none()).on_click(cx.listener(move|this,_,w,cx|if let Some(pin)=clear_pin.as_deref(){this.choose_group_recipient(pin,None,false,w,cx)})))))
                    })
                    .when(is_dot&&self.reply_intent_pending(),|panel|panel.child(self.reply_panel(id,cx)))
                    .when(is_dot && self.mixed_attachment_active(),|panel|panel.child(self.mixed_attachment_summary(cx)))
                    .when(is_dot && !self.mixed_attachment_active() && (self.generic_files_pending(cx)||self.dot_image.is_some()),|panel|panel.child(self.composer_attachments_panel(id,cx)))
                    .when(is_dot || room || !self.kept_drafts.entries().is_empty(), |panel|panel.child(self.kept_drafts_panel(cx)))
                    .when_some(self.composer_mention_panel(cx).or_else(||self.composer_slash_panel(cx)), |panel,suggestions|panel.child(suggestions))
                    .child(
                        h_flex().id("conversation-composer-frame")
                            .gap(px(4.)).p(px(7.)).rounded(px(22.)).border_1().border_color(cx.theme().border).shadow_sm()
                            .bg(colors.surface).text_color(colors.surface_foreground).items_end()
                            .when_some(self.composer_drop_pin(id,cx), |frame,pin| {
                                frame
                                    .drag_over::<ExternalPaths>(|style,_,_,cx|style.bg(cx.theme().tokens.drop_target))
                                    .on_drop(cx.listener(move |this,paths: &ExternalPaths,w,cx|this.drop_composer_paths(id,&pin,paths,w,cx)))
                            })
                            .when(room,|bar|bar.child(self.group_text_reference_button(id,cx)))
                            .when(is_dot, |bar| {
                                let chooser_pin=self.attachment_chooser_action_pin(id,cx);
                                bar.child(
                                    Button::new("chat-attach-image")
                                        .icon(IconName::Plus).small().ghost().rounded(px(16.)).w(px(32.)).h(px(32.))
                                        .tooltip(self.attachment_choose_reason(id,cx).unwrap_or(if self.attachment_append_pin(id,cx).is_some(){"Add more generic files or drop them onto the composer"}else{"Attach files or drop them onto the composer"}))
                                        .accessibility_label(if self.attachment_append_pin(id,cx).is_some(){"Add more files"}else{"Attach files"})
                                        .disabled(dot_unready || busy || self.attachment_choose_reason(id,cx).is_some())
                                        .on_click(cx.listener(move|this, _, w, cx| if let Some(pin)=chooser_pin.as_ref(){this.choose_attachment_action(id,pin,w,cx)})),
                                )
                            })
                            .child(Button::new("workbench-prompts").icon(IconName::BookOpen).small().ghost().rounded(px(16.)).w(px(32.)).h(px(32.)).tooltip("Prompt library").accessibility_label("Prompt library").on_click(cx.listener(|this,_,w,cx|this.open_workbench_tool(WorkbenchPage::Prompts,w,cx))))
                            .when(!room,|bar|bar.child(Button::new("workbench-context").icon(IconName::FolderOpen).small().ghost().rounded(px(16.)).w(px(32.)).h(px(32.)).tooltip("Workspace context").accessibility_label("Workspace context").on_click(cx.listener(|this,_,w,cx|this.open_workbench_tool(WorkbenchPage::Context,w,cx)))))
                            .child(div().flex_1().min_w_0().child(Textarea::new(&self.composer).appearance(false).bordered(false).text_size(px(14.)).line_height(px(22.))
                                .when_some(is_dot.then(||self.clipboard_image_pin(id,cx)).flatten(),|input,pin|{
                                    let weak=cx.weak_entity();
                                    input.on_paste(move|clipboard,w,app|weak.update(app,|this,cx|this.paste_clipboard_image(id,&pin,clipboard,w,cx)).unwrap_or(false))
                                })))
                            .when(is_dot, |bar|bar.child(Button::new("queue-locally").small().ghost().label("Queue").disabled(self.unsent_disabled_reason(id,cx).is_some()).tooltip(self.unsent_disabled_reason(id,cx).unwrap_or(if cx.platform_info().is_mac() {"Queue text locally without sending (Cmd+Enter)"} else {"Queue text locally without sending (Ctrl+Enter)"})).on_click(cx.listener(move|this,_,w,cx|this.enqueue_unsent(id,w,cx)))))
                            .child(
                                Button::new("send")
                                    .primary().small().icon(IconName::ArrowUp).rounded(px(16.)).w(px(32.)).h(px(32.)).tooltip("Send").accessibility_label("Send")
                                    .disabled(self.prompt_fill.is_some() || self.group_text_dialog.is_some() || self.room_note_prompt_dialog.is_some() || self.reply_intent_pending()||busy || dot_unready || group_unready || self.restored_draft_stale() || (is_dot && (self.generic_files_pending(cx)||self.dot_image.is_some()||self.direct_dot_text_send_blocked(id))) || (room && composer_group_targets(&self.data,id,&self.composer.read(cx).value(),self.group_recipients.as_ref()).is_err()))
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        if room {
                                            this.send_room(id, w, cx)
                                        } else {
                                            this.send_account(id, w, cx)
                                        }
                                    })),
                            ).test_support(),
                    ))
                    .test_support()
            )
    }
    fn confirm_outbox_review(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.selection != Selection::Account(id)
            || self.group_management
            || self.data.require_direct_owner(id).is_err()
        {
            return;
        }
        let Some((target, message)) = self.dot_outbox_review.take() else {
            return;
        };
        if self.data.account(id).ok() != Some(&target) {
            self.status = "Local delivery review target changed.".into();
            cx.notify();
            return;
        }
        self.status = match self
            .store
            .archive_dot_unknown(&mut self.data, id, message, true)
        {
            Ok(_) => {
                "Unknown marked locally reviewed. Remote delivery remains unknown; no request sent."
                    .into()
            }
            Err(e) => format!("Local delivery review not saved: {e}"),
        };
        cx.notify();
    }
    fn dot_outbox_panel(&self, id: Id, cx: &mut Context<Self>) -> impl IntoElement {
        let mut panel = v_flex().gap_2().child(
            Button::new("dot-outbox-toggle")
                .small()
                .ghost()
                .rounded(px(12.))
                .label(if self.dot_outbox_open {
                    "Hide local delivery journal"
                } else {
                    "Open local delivery journal"
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.dot_outbox_open = !this.dot_outbox_open;
                    this.dot_outbox_review = None;
                    cx.notify();
                })),
        );
        if !self.dot_outbox_open {
            return panel;
        }
        panel=panel.child(div().text_xs().child("Local records only. Accepted user message is not a reply. Unknown is never automatically retried."))
            .child(Button::new("outbox-archived-toggle").label(if self.dot_outbox_archived{"Hide locally reviewed Unknown"}else{"Show locally reviewed Unknown"}).on_click(cx.listener(|this,_,_,cx|{this.dot_outbox_archived = !this.dot_outbox_archived;this.dot_outbox_offset=0;this.dot_outbox_review=None;cx.notify();})));
        let Ok(view) =
            self.data
                .dot_outbox(id, self.dot_outbox_offset, 20, self.dot_outbox_archived)
        else {
            return panel.child(
                div()
                    .text_xs()
                    .child("Select exact direct Dot profile and room first."),
            );
        };
        panel = panel.child(div().text_xs().child(format!(
            "{} user delivery records • offset {} • assistant rows excluded",
            view.total_records, self.dot_outbox_offset
        )));
        let next = view.next_offset;
        panel = panel.child(
            h_flex()
                .gap_1()
                .child(
                    Button::new("outbox-prev")
                        .small()
                        .label("Previous")
                        .disabled(self.dot_outbox_offset == 0)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.dot_outbox_offset = this.dot_outbox_offset.saturating_sub(20);
                            this.dot_outbox_review = None;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("outbox-next")
                        .small()
                        .label("Next")
                        .disabled(next.is_none())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(offset) = next {
                                this.dot_outbox_offset = offset;
                                this.dot_outbox_review = None;
                                cx.notify();
                            }
                        })),
                ),
        );
        panel.child(div().id("dot-outbox-records").max_h(px(260.)).overflow_y_scroll().child(v_flex().gap_2().children(view.records.into_iter().map(|row|{
            let message=row.id;
            let unknown=row.state==conclave::dot_outbox::OutboxState::Unknown;
            let reviewed=self.dot_outbox_review.as_ref().is_some_and(|(a,mid)|*mid==message&&self.data.account(id).ok()==Some(a));
            let snippet:String=if row.text.is_empty()&&row.image.is_some() {"Image only (no caption)".into()} else if row.text.is_empty()&&row.files.is_some() {"Files only (no caption)".into()} else {row.text.chars().take(180).collect()};
            v_flex().gap_1().border_1().border_color(cx.theme().border).rounded_md().p_2()
                .child(div().id(SharedString::from(format!("outbox-state-{message}-{:?}",row.state))).text_sm().font_weight(FontWeight::SEMIBOLD).child(format!("{:?}",row.state)).test_support())
                .child(div().text_xs().child(snippet))
                .when_some(row.existing_reply_history,|p,observed|p.child(div().id(SharedString::from(format!("outbox-reply-history-{message}"))).text_xs().child(observed.label()).test_support()))
                .when_some(row.remote_id.as_ref(),|p,remote|p.child(div().text_xs().child(format!("Observed remote user ID: {remote}"))))
                .when_some(row.image.as_ref(),|p,image|p.child(div().text_xs().child(format!("Image receipt: {} bytes • {}",image.bytes,image.sha256))))
                .when_some(row.files.as_ref(),|p,files|p.when(files.reply_intent.is_some(), |p|{
                    let label=if matches!(row.state,conclave::dot_outbox::OutboxState::Unknown|conclave::dot_outbox::OutboxState::ArchivedUnknown) {
                        "Reviewed reply with generic files · Delivery unconfirmed; no automatic retry"
                    } else {"Reviewed reply with generic files"};
                    p.child(div().id(SharedString::from(format!("outbox-reply-files-{message}"))).text_xs().child(label.to_owned().test_text(label.to_owned())).test_support())
                }).when(files.botark_signed_request.is_some(), |p| {
                    let label=if matches!(row.state,conclave::dot_outbox::OutboxState::Unknown|conclave::dot_outbox::OutboxState::ArchivedUnknown) {
                        "Reviewed BotArk signed transport · Delivery unconfirmed; no automatic retry"
                    } else {"Reviewed BotArk signed transport"};
                    p.child(div().id(SharedString::from(format!("outbox-signed-files-{message}"))).text_xs().child(label.to_owned().test_text(label.to_owned())).test_support())
                }).children(files.files.iter().map(|f|div().text_xs().child(format!("{} · {} bytes · {}",f.name,f.bytes,f.sha256))))
                    .when_some(files.last_failure.as_ref(), |panel,d|panel.child(div().id(SharedString::from(format!("outbox-file-failure-{message}"))).text_xs().child(format!("Last local attempt: {}",d.label())).test_support())))
                .when(unknown&&!reviewed,|p|p.child(Button::new(SharedString::from(format!("review-outbox-{message}"))).small().label("Review Unknown locally").on_click(cx.listener(move|this,_,_,cx|{if let Ok(a)=this.data.account(id).cloned(){this.dot_outbox_review=Some((a,message));cx.notify();}}))))
                .when(unknown&&reviewed,|p|p.child(div().text_xs().child("Keep original Unknown; hide it only from the local unreviewed list.")).child(Button::new(SharedString::from(format!("confirm-outbox-{message}"))).small().label("Confirm local review only").on_click(cx.listener(move|this,_,_,cx|this.confirm_outbox_review(id,cx)))))
        }))).test_support())
    }
    fn prompt_reset(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.prompt_transfer = None;
        self.prompt_transfer_path
            .update(cx, |i, cx| i.set_value("", w, cx));
        self.prompt_edit = None;
        self.prompt_edit_pin = None;
        self.prompt_editor_open = false;
        self.prompt_editor_revision = Id::new_v4();
        self.prompt_editor_error = None;
        self.prompt_delete_review = None;
        self.prompt_title.update(cx, |i, cx| i.set_value("", w, cx));
        self.prompt_description
            .update(cx, |i, cx| i.set_value("", w, cx));
        self.prompt_alias.update(cx, |i, cx| i.set_value("", w, cx));
        self.prompt_category
            .update(cx, |i, cx| i.set_value("", w, cx));
        self.prompt_body.update(cx, |i, cx| i.set_value("", w, cx));
        cx.notify();
    }
    fn prompt_begin_new(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.prompt_tool_scope_ok(cx)
            || self.prompt_editor_open
            || self.prompt_fill.is_some()
            || self.prompt_transfer.is_some()
        {
            return;
        }
        self.prompt_fill = None;
        self.prompt_reset(w, cx);
        self.prompt_editor_open = true;
        self.prompt_title.update(cx, |i, cx| i.focus(w, cx));
        cx.notify();
    }
    fn prompt_insert_editor_token(
        &mut self,
        pin: &prompt_actions::EditorPin,
        token: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.prompt_editor_current(pin, cx) {
            return;
        }
        let field = self.prompt_body.read(cx);
        let mut body = field.value().to_string();
        let selection = field
            .selections()
            .first()
            .map(|(range, _)| range.clone())
            .unwrap_or(body.len()..body.len());
        if selection.start > selection.end
            || selection.end > body.len()
            || !body.is_char_boundary(selection.start)
            || !body.is_char_boundary(selection.end)
        {
            return;
        }
        if body.len() - (selection.end - selection.start) + token.len()
            > conclave::prompts::MAX_BODY_BYTES
        {
            return;
        }
        body.replace_range(selection.clone(), token);
        let end = selection.start + token.len();
        self.prompt_body.update(cx, |i, cx| {
            i.set_value(body, w, cx);
            i.set_selections(vec![(end..end, false)], cx);
            i.focus(w, cx);
        });
        cx.notify();
    }
    fn prompt_begin_edit(
        &mut self,
        pin: &std::rc::Rc<prompt_actions::RowPin>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.prompt_row_action_current(pin, cx) {
            self.status = "Prompt row changed; select it again.".into();
            cx.notify();
            return;
        }
        {
            let d = pin.template().draft.clone();
            self.prompt_edit = Some(pin.template().id);
            self.prompt_edit_pin = Some(pin.clone());
            self.prompt_editor_open = true;
            self.prompt_editor_revision = Id::new_v4();
            self.prompt_editor_error = None;
            self.prompt_delete_review = None;
            self.prompt_fill = None;
            self.prompt_title
                .update(cx, |i, cx| i.set_value(d.title, w, cx));
            self.prompt_description.update(cx, |i, cx| {
                i.set_value(d.description.unwrap_or_default(), w, cx)
            });
            self.prompt_alias.update(cx, |i, cx| {
                i.set_value(d.trigger.unwrap_or_default(), w, cx)
            });
            self.prompt_category.update(cx, |i, cx| {
                i.set_value(d.category.unwrap_or_default(), w, cx)
            });
            self.prompt_body
                .update(cx, |i, cx| i.set_value(d.body, w, cx));
            self.prompt_title.update(cx, |i, cx| i.focus(w, cx));
            cx.notify();
        }
    }
    fn prompt_begin_duplicate(
        &mut self,
        pin: &prompt_actions::RowPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.prompt_row_action_current(pin, cx) {
            self.status = "Prompt row changed; select it again.".into();
            cx.notify();
            return;
        }
        let draft = match self.data.prompts.duplicate_draft(pin.template()) {
            Ok(draft) => draft,
            Err(e) => {
                self.status = format!("Cannot duplicate prompt: {e}.");
                cx.notify();
                return;
            }
        };
        self.prompt_begin_new(w, cx);
        self.prompt_title
            .update(cx, |i, cx| i.set_value(draft.title, w, cx));
        self.prompt_description.update(cx, |i, cx| {
            i.set_value(draft.description.unwrap_or_default(), w, cx)
        });
        self.prompt_alias.update(cx, |i, cx| {
            i.set_value(draft.trigger.unwrap_or_default(), w, cx)
        });
        self.prompt_category.update(cx, |i, cx| {
            i.set_value(draft.category.unwrap_or_default(), w, cx)
        });
        self.prompt_body
            .update(cx, |i, cx| i.set_value(draft.body, w, cx));
        cx.notify();
    }
    fn prompt_save(
        &mut self,
        pin: &prompt_actions::EditorPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.prompt_editor_current(pin, cx) {
            return;
        }
        let result = (|| -> conclave::Result<()> {
            let mut next = self.data.clone();
            let draft = conclave::prompts::PromptDraft::new(
                &self.prompt_title.read(cx).value(),
                &self.prompt_body.read(cx).value(),
                Some(self.prompt_description.read(cx).value().to_string()),
                Some(self.prompt_category.read(cx).value().to_string()),
                Some(self.prompt_alias.read(cx).value().to_string()),
            )?;
            if let Some(id) = self.prompt_edit {
                if !self.prompt_edit_pin.as_ref().is_some_and(|pin| {
                    pin.template().id == id && self.prompt_row_scope_current(pin, cx)
                }) {
                    return Err(Error::Conflict);
                }
                next.prompts.update(id, draft, conclave::now_ms())?;
            } else {
                next.prompts.create(draft, conclave::now_ms())?;
            }
            self.store.save(&next)?;
            self.data = next;
            Ok(())
        })();
        self.status = match result {
            Ok(()) => {
                self.prompt_reset(w, cx);
                "Local prompt saved; no message sent.".into()
            }
            Err(e) => {
                let message = e.to_string();
                self.prompt_editor_error = Some(message.clone());
                message
            }
        };
        cx.notify();
    }
    fn prompt_fill_target(&self, cx: &Context<Self>) -> conclave::Result<&Account> {
        let Selection::Account(id) = self.selection else {
            return Err(Error::Conflict);
        };
        if self.app_settings_open
            || self.adding
            || self.room_creating
            || !self.prompt_tool_scope_ok(cx)
            || self.group_management
            || self.dot_image.is_some()
            || self.generic_files_pending(cx)
            || self.native.has_draft(cx)
            || !self.composer.read(cx).value().is_empty()
        {
            return Err(Error::Conflict);
        }
        self.data.require_direct_owner(id)?;
        self.data.account(id)
    }
    fn begin_prompt_fill(
        &mut self,
        target: PromptFillTarget,
        dialog: gpui_kit::component::dialog::DialogId,
        template: conclave::prompts::PromptTemplate,
        parsed: prompt_variables::Template,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let fields = parsed
            .names
            .iter()
            .map(|name| {
                let name = name.clone();
                let field =
                    cx.new(|cx| InputState::new(w, cx).placeholder(format!("Value for {name}")));
                cx.observe(&field, |_, _, cx| cx.notify()).detach();
                (name, field)
            })
            .collect();
        self.prompt_fill = Some(PromptFill {
            id: Id::new_v4(),
            dialog,
            target,
            focus: cx.focus_handle(),
            template,
            parsed,
            fields,
            reviewed: None,
        });
    }
    fn prompt_fill_scope_ok(&self, fill: &PromptFill, cx: &Context<Self>) -> bool {
        if self.workbench_tool != Some((fill.dialog, self.selection, WorkbenchPage::Prompts))
            || !self.prompt_tool_scope_ok(cx)
            || self.app_settings_open
            || self.data.prompts.get(fill.template.id).ok() != Some(&fill.template)
        {
            return false;
        }
        match &fill.target {
            PromptFillTarget::Empty {
                account,
                generation,
            } => self.prompt_fill_target(cx).is_ok_and(|a| {
                a == account.as_ref() && self.credentials.generation(a.id) == *generation
            }),
            PromptFillTarget::Slash(pin) => self.slash_fill_matches(pin, fill.dialog, cx),
        }
    }
    fn current_fill_values(fill: &PromptFill, cx: &Context<Self>) -> BTreeMap<String, String> {
        fill.fields
            .iter()
            .map(|(name, field)| (name.clone(), field.read(cx).value().to_string()))
            .collect()
    }
    fn prompt_fill_expanded(
        &self,
        fill: &PromptFill,
        cx: &Context<Self>,
    ) -> conclave::Result<prompt_variables::Expanded> {
        if !self.prompt_fill_scope_ok(fill, cx) {
            return Err(Error::Conflict);
        }
        let expanded = fill.parsed.expand(&Self::current_fill_values(fill, cx))?;
        match &fill.target {
            PromptFillTarget::Empty { .. } => Ok(expanded),
            PromptFillTarget::Slash(pin) => pin.replace_expanded(expanded),
        }
    }
    fn prompt_fill_action_ok(&self, expected: Id, w: &mut Window, cx: &mut Context<Self>) -> bool {
        use gpui_kit::component::WindowExt as _;
        self.prompt_fill.as_ref().is_some_and(|fill| {
            fill.id == expected
                && self.prompt_fill_scope_ok(fill, cx)
                && w.has_active_dialog(cx)
                && (!matches!(fill.target, PromptFillTarget::Slash(_))
                    || fill.focus.contains_focused(w, cx))
        })
    }
    fn review_prompt_fill(&mut self, expected: Id, w: &mut Window, cx: &mut Context<Self>) {
        if !self.prompt_fill_action_ok(expected, w, cx) {
            return;
        }
        let result = self
            .prompt_fill
            .as_ref()
            .ok_or(Error::Conflict)
            .and_then(|fill| self.prompt_fill_expanded(fill, cx));
        match result {
            Ok(expanded) => {
                if let Some(fill) = self.prompt_fill.as_mut() {
                    fill.reviewed = Some(ReviewedPromptExpansion {
                        id: Id::new_v4(),
                        expanded,
                    });
                }
                self.status =
                    "Review the complete resulting draft before inserting. No message sent.".into();
            }
            Err(e) => {
                if let Some(fill) = self.prompt_fill.as_mut() {
                    fill.reviewed = None;
                }
                self.status = format!("Prompt review blocked: {e}");
            }
        }
        cx.notify();
    }
    fn confirm_prompt_fill(
        &mut self,
        expected: Id,
        expected_review: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.prompt_fill_action_ok(expected, w, cx) {
            return;
        }
        let result = (|| -> conclave::Result<bool> {
            // Confirmation is for one painted expansion, not for a later
            // review in the same form. Do not consume fields on any mismatch
            // or persistence failure.
            let fill = self.prompt_fill.as_ref().ok_or(Error::Conflict)?;
            let reviewed = fill
                .reviewed
                .as_ref()
                .filter(|review| review.id == expected_review)
                .ok_or(Error::Conflict)?;
            let expanded = self.prompt_fill_expanded(fill, cx)?;
            if reviewed.expanded != expanded {
                return Err(Error::Conflict);
            }
            let mut next = self.data.clone();
            let slash = matches!(fill.target, PromptFillTarget::Slash(_));
            if slash {
                next.prompts.record_reviewed_selection(&fill.template)?;
            } else {
                let literal = next
                    .prompts
                    .copy_into_empty_draft(fill.template.id, &self.composer.read(cx).value())?;
                if literal != fill.template.draft.body {
                    return Err(Error::Conflict);
                }
            }
            self.store.save(&next)?;
            self.data = next;
            self.prompt_fill = None;
            if slash {
                self.close_workbench_tool(w, cx);
            }
            self.composer.update(cx, |input, cx| {
                input.set_value(expanded.text, w, cx);
                input.set_selections(vec![(expanded.cursor..expanded.cursor, false)], cx);
                input.focus(w, cx);
            });
            if slash {
                self.dismiss_slash_suggestions(cx);
            }
            Ok(slash)
        })();
        self.status = match result {
            Ok(true) => {
                "Reviewed prompt inserted at the slash token. Review again before sending.".into()
            }
            Ok(false) => {
                "Reviewed prompt inserted into empty local draft. Review again before sending."
                    .into()
            }
            Err(e) => format!("Prompt not inserted: {e}. Current values preserved; review again."),
        };
        cx.notify();
    }
    fn cancel_prompt_fill(&mut self, expected: Id, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .prompt_fill
            .as_ref()
            .is_none_or(|fill| fill.id != expected)
        {
            return;
        }
        let slash = self
            .prompt_fill
            .as_ref()
            .is_some_and(|fill| matches!(fill.target, PromptFillTarget::Slash(_)));
        self.prompt_fill = None;
        if slash {
            self.close_workbench_tool(w, cx);
            self.composer.read(cx).focus_handle(cx).focus(w, cx);
            self.dismiss_slash_suggestions(cx);
        }
        cx.notify();
    }
    fn prompt_insert(
        &mut self,
        pin: &prompt_actions::RowPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let result = (|| -> conclave::Result<bool> {
            if !self.prompt_row_action_current(pin, cx)
                || self.app_settings_open
                || self.adding
                || self.room_creating
                || !self.prompt_tool_scope_ok(cx)
                || self.group_management
                || self.dot_image.is_some()
                || self.generic_files_pending(cx)
                || self.native.has_draft(cx)
                || !self.composer.read(cx).value().is_empty()
            {
                return Err(Error::Conflict);
            }
            match self.selection {
                Selection::Account(_) => {
                    let account = self.prompt_fill_target(cx)?.clone();
                    let template = pin.template().clone();
                    let parsed = prompt_variables::Template::parse(&template.draft.body)?;
                    if parsed.needs_review {
                        let generation = self.credentials.generation(account.id);
                        self.begin_prompt_fill(
                            PromptFillTarget::Empty {
                                account: Box::new(account),
                                generation,
                            },
                            pin.dialog(),
                            template,
                            parsed,
                            w,
                            cx,
                        );
                        return Ok(false);
                    }
                }
                // Existing plain-text group draft behavior remains unchanged.
                Selection::Room(room) if self.data.rooms.iter().any(|r| r.id == room) => {}
                _ => return Err(Error::Conflict),
            }
            let mut next = self.data.clone();
            let body = next
                .prompts
                .copy_into_empty_draft(pin.template().id, &self.composer.read(cx).value())?;
            self.store.save(&next)?;
            self.data = next;
            self.prompt_fill = None;
            self.composer.update(cx, |i, cx| i.set_value(body, w, cx));
            Ok(true)
        })();
        self.status = match result {
            Ok(true) => "Prompt inserted into current draft. Review before sending.".into(),
            Ok(false) => "Fill explicit prompt variables, then review the expanded draft.".into(),
            Err(e) => e.to_string(),
        };
        cx.notify();
    }
    fn prompt_transfer_allowed(&self, cx: &App) -> bool {
        self.prompt_tool_scope_ok(cx)
            && !self.prompt_editor_open
            && self.prompt_fill.is_none()
            && !self.vault_busy
    }
    fn prompt_transfer_scope(&self, cx: &App) -> Option<PromptTransferScope> {
        if !self.prompt_transfer_allowed(cx) {
            return None;
        }
        let (dialog, selection, WorkbenchPage::Prompts) = self.workbench_tool? else {
            return None;
        };
        Some(PromptTransferScope {
            dialog,
            selection,
            settings: self.prompt_settings_scope.clone(),
            route_generation: self.profile_switch_route_generation,
        })
    }
    fn prompt_transfer_pin(&self, cx: &App) -> Option<PromptTransferPin> {
        let scope = self.prompt_transfer_scope(cx)?;
        let transfer = self.prompt_transfer.as_ref()?;
        if transfer.scope != scope {
            return None;
        }
        Some(PromptTransferPin {
            scope,
            transfer: transfer.id,
            generation: transfer.generation,
            kind: transfer.kind,
            path: self.prompt_transfer_path.read(cx).value().to_string(),
        })
    }
    fn prompt_transfer_pin_current(&self, pin: &PromptTransferPin, cx: &App) -> bool {
        self.prompt_transfer_pin(cx).as_ref() == Some(pin)
    }
    fn prompt_transfer_begin(
        &mut self,
        scope: &PromptTransferScope,
        kind: PromptTransferKind,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.prompt_transfer_scope(cx).as_ref() != Some(scope) || self.prompt_transfer.is_some()
        {
            return;
        }
        self.prompt_delete_review = None;
        self.prompt_transfer_path
            .update(cx, |i, cx| i.set_value("", w, cx));
        self.prompt_transfer = Some(PromptTransfer {
            id: Id::new_v4(),
            scope: scope.clone(),
            generation: Id::new_v4(),
            kind,
            path_value: String::new(),
            chooser: None,
            reviewed: None,
            preview_index: 0,
            feedback: None,
        });
        self.prompt_transfer_path.update(cx, |i, cx| i.focus(w, cx));
        cx.notify();
    }
    fn prompt_transfer_cancel(
        &mut self,
        pin: &PromptTransferPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.prompt_transfer_pin_current(pin, cx) {
            return;
        }
        self.prompt_transfer = None;
        self.prompt_transfer_path
            .update(cx, |i, cx| i.set_value("", w, cx));
        cx.notify();
    }
    fn prompt_transfer_choose(
        &mut self,
        pin: &PromptTransferPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.prompt_transfer_pin_current(pin, cx) {
            return;
        }
        let transfer = self.prompt_transfer.as_mut().unwrap();
        if transfer.chooser.is_some() {
            return;
        }
        transfer.path_value = pin.path.clone();
        transfer.generation = Id::new_v4();
        transfer.reviewed = None;
        transfer.preview_index = 0;
        let pending = PromptTransferPin {
            generation: transfer.generation,
            ..pin.clone()
        };
        transfer.chooser = Some(pending.clone());
        transfer.feedback = Some((
            "Choose a local JSON path. Nothing read or committed.".into(),
            false,
        ));
        cx.notify();
        match pending.kind {
            PromptTransferKind::Import => {
                let response = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some("Choose prompt library JSON".into()),
                });
                cx.spawn_in(w, async move |weak, cx| {
                    let result = match response.await {
                        Ok(Ok(Some(paths))) if paths.len() == 1 => Ok(paths.into_iter().next()),
                        Ok(Ok(None)) => Ok(None),
                        Ok(Ok(Some(_))) => Err(PromptChooserFailure::SelectionCount),
                        _ => Err(PromptChooserFailure::Unavailable),
                    };
                    let _ = weak.update_in(cx, |v, w, cx| {
                        v.prompt_transfer_finish_chooser(&pending, result, w, cx)
                    });
                })
                .detach();
            }
            PromptTransferKind::Export => {
                let Some(dirs) = directories::BaseDirs::new() else {
                    self.prompt_transfer_finish_chooser(
                        &pending,
                        Err(PromptChooserFailure::Unavailable),
                        w,
                        cx,
                    );
                    return;
                };
                let response = cx.prompt_for_new_path(dirs.home_dir(), Some("prompts.json"));
                cx.spawn_in(w, async move |weak, cx| {
                    let result = match response.await {
                        Ok(Ok(path)) => Ok(path),
                        _ => Err(PromptChooserFailure::Unavailable),
                    };
                    let _ = weak.update_in(cx, |v, w, cx| {
                        v.prompt_transfer_finish_chooser(&pending, result, w, cx)
                    });
                })
                .detach();
            }
        }
    }
    fn prompt_transfer_finish_chooser(
        &mut self,
        pin: &PromptTransferPin,
        result: std::result::Result<Option<std::path::PathBuf>, PromptChooserFailure>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self
            .prompt_transfer
            .as_ref()
            .is_some_and(|t| t.chooser.as_ref() == Some(pin))
        {
            return;
        }
        let current = self.prompt_transfer_pin_current(pin, cx);
        let transfer = self.prompt_transfer.as_mut().unwrap();
        transfer.chooser = None;
        transfer.generation = Id::new_v4();
        if !current {
            transfer.feedback = Some((
                "Prompt library selection changed. Nothing read or committed.".into(),
                true,
            ));
            cx.notify();
            return;
        }
        transfer.feedback = Some(match result {
            Ok(Some(path)) => {
                // The chooser supplies only a literal input value. Review is
                // the sole authority to open/import or pin an output file.
                if let Some(value) = path.to_str().filter(|s| {
                    path.is_absolute() && s.len() <= 4096 && !s.chars().any(char::is_control)
                }) {
                    self.prompt_transfer_path
                        .update(cx, |i, cx| i.set_value(value, w, cx));
                    if self.prompt_transfer_path.read(cx).value().as_ref() == value {
                        transfer.path_value = value.to_owned();
                        (
                            "Path selected. Review before reading or saving.".into(),
                            false,
                        )
                    } else {
                        self.prompt_transfer_path
                            .update(cx, |i, cx| i.set_value(&pin.path, w, cx));
                        ("Choose a path that can be represented exactly. Nothing read or committed.".into(), true)
                    }
                } else {
                    (
                        "Choose one absolute local JSON path. Nothing read or committed.".into(),
                        true,
                    )
                }
            }
            Ok(None) => (
                "File chooser cancelled. Nothing read or committed.".into(),
                false,
            ),
            Err(PromptChooserFailure::SelectionCount) => (
                "Choose exactly one local JSON file. Nothing read or committed.".into(),
                true,
            ),
            Err(PromptChooserFailure::Unavailable) => {
                #[cfg(target_os = "linux")]
                let message = "System file chooser unavailable. Check XDG desktop portal FileChooser support. Nothing read or committed.";
                #[cfg(not(target_os = "linux"))]
                let message = "System file chooser unavailable. Nothing read or committed.";
                (message.into(), true)
            }
        });
        cx.notify();
    }
    fn prompt_transfer_prepare(&mut self, pin: &PromptTransferPin, cx: &mut Context<Self>) {
        if !self.prompt_transfer_pin_current(pin, cx) {
            return;
        }
        let transfer = self.prompt_transfer.as_mut().unwrap();
        if transfer.chooser.is_some() {
            return;
        }
        transfer.generation = Id::new_v4();
        transfer.path_value = pin.path.clone();
        transfer.reviewed = None;
        transfer.preview_index = 0;
        let raw = pin.path.clone();
        let path = std::path::PathBuf::from(&raw);
        let reviewed = match transfer.kind {
            PromptTransferKind::Import => {
                conclave::prompts::PromptImportReview::prepare(&self.data.prompts, &path)
                    .map(PromptTransferReview::Import)
            }
            PromptTransferKind::Export => {
                conclave::prompts::PromptExportReview::prepare(&self.data.prompts, &path)
                    .map(PromptTransferReview::Export)
            }
        };
        match reviewed {
            Ok(review) => {
                transfer.reviewed = Some((raw, review));
                transfer.feedback = Some((
                    "Exact local preview ready. Nothing committed yet.".into(),
                    false,
                ));
            }
            Err(error) => transfer.feedback = Some((format!("Preview unavailable: {error}"), true)),
        }
        cx.notify();
    }
    fn prompt_transfer_confirm(
        &mut self,
        pin: &PromptTransferPin,
        approval: &str,
        cx: &mut Context<Self>,
    ) {
        if !self.prompt_transfer_pin_current(pin, cx) {
            return;
        }
        let transfer = self.prompt_transfer.as_mut().unwrap();
        if transfer.chooser.is_some()
            || !transfer
                .reviewed
                .as_ref()
                .is_some_and(|(path, review)| path == &pin.path && review.approval() == approval)
        {
            return;
        }
        let (_, review) = transfer.reviewed.take().unwrap();
        transfer.generation = Id::new_v4();
        transfer.preview_index = 0;
        let result = match review {
            PromptTransferReview::Import(review) => review
                .confirm(&self.store, &mut self.data, approval, conclave::now_ms())
                .map(|count| {
                    format!("Imported {count} local templates. No message inserted or sent.")
                }),
            PromptTransferReview::Export(review) => {
                review.confirm(&self.data.prompts, approval).map(|()| {
                    "Prompt library saved to new private local JSON. Nothing uploaded.".into()
                })
            }
        };
        transfer.feedback = Some(match result {
            Ok(message) => {
                self.status = message.clone();
                (message, false)
            }
            Err(error) => (format!("Not committed: {error}. Review again."), true),
        });
        cx.notify();
    }
    fn prompt_transfer_panel(
        &self,
        transfer: &PromptTransfer,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        use gpui_kit::component::form::{Field, Form};
        let import = transfer.kind == PromptTransferKind::Import;
        let muted = cx.theme().muted_foreground;
        let Some(pin) = self.prompt_transfer_pin(cx) else {
            return v_flex()
                .id("prompt-transfer-panel")
                .child("Prompt library changed. Close and reopen it.")
                .test_support();
        };
        let back_pin = pin.clone();
        let choose_pin = pin.clone();
        let prepare_pin = pin.clone();
        let mut panel=v_flex().id("prompt-transfer-panel").gap_2().min_w_0()
            .child(h_flex().justify_between().gap_2()
                .child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(if import {"Import JSON"} else {"Export JSON"}))
                .child(Button::new("prompt-transfer-back").small().label("Back to library").on_click(cx.listener(move |this,_,w,cx|this.prompt_transfer_cancel(&back_pin,w,cx)))))
            .child(div().text_xs().text_color(muted).child(if import {
                "Choose an existing local .json file. Conflicting titles, IDs or triggers reject the whole import. Imported text is not executed, expanded or inserted."
            } else {
                "Export all saved templates, not search results. Choose a new absolute .json path. Existing files are never overwritten."
            }))
            .child(Form::new().child(Field::new().label(if import {"Source file (absolute .json path)"} else {"New file (absolute .json path)"}).required(true)
                .child(h_flex().gap_2().items_center()
                    .child(Button::new("prompt-transfer-choose").small().label(if import {"Choose file…"} else {"Choose destination…"})
                        .disabled(transfer.chooser.is_some())
                        .on_click(cx.listener(move|this,_,w,cx|this.prompt_transfer_choose(&choose_pin,w,cx))))
                    .child(div().flex_1().min_w_0().child(Input::new(&self.prompt_transfer_path).id("prompt-transfer-path")
                    .accessibility_id("conclave.prompt-library.transfer-path").aria_label(if import {"Source file (absolute .json path)"} else {"New file (absolute .json path)"}))))))
            .child(Button::new("prompt-transfer-review").label(if import {"Review import"} else {"Review export"})
                .disabled(transfer.chooser.is_some())
                .on_click(cx.listener(move|this,_,_,cx|this.prompt_transfer_prepare(&prepare_pin,cx))));
        if let Some((path, review)) = &transfer.reviewed {
            let confirm_enabled = transfer.chooser.is_none() && &pin.path == path;
            let approval = review.approval().to_owned();
            let mut summary = v_flex()
                .id("prompt-transfer-summary")
                .gap_1()
                .min_w_0()
                .p_2()
                .border_1()
                .border_color(cx.theme().border)
                .rounded_md()
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .child("Exact local review"),
                );
            match review {
                PromptTransferReview::Import(review) => {
                    let s = review.summary();
                    summary = summary
                        .child(
                            div()
                                .text_sm()
                                .child(format!("Source: {}", s.source.display())),
                        )
                        .child(div().text_sm().child(format!(
                            "{} bytes · {} existing · {} additions · {} skipped",
                            s.bytes, s.existing_count, s.additions, s.skipped
                        )))
                        .child(
                            div()
                                .text_xs()
                                .child(format!("Source SHA-256: {}", s.source_sha256)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .child(format!("Library SHA-256: {}", s.library_sha256)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .child(format!("Review SHA-256: {}", s.approval_sha256)),
                        );
                    let count = review.drafts().len();
                    let previous_pin = pin.clone();
                    let next_pin = pin.clone();
                    if let Some(draft) = review.drafts().get(transfer.preview_index) {
                        // Literal preview of at most one bounded body per frame.
                        // Escape invisible controls/bidi switches rather than let
                        // arbitrary imported text disguise the surrounding UI.
                        let mut body = String::with_capacity(draft.body.len());
                        for c in draft.body.chars() {
                            if c != '\n'
                                && c != '\t'
                                && (c.is_control()
                                    || matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
                            {
                                body.extend(c.escape_unicode());
                            } else {
                                body.push(c);
                            }
                        }
                        summary = summary
                            .child(
                                h_flex()
                                    .justify_between()
                                    .gap_1()
                                    .child(
                                        Button::new("prompt-transfer-previous")
                                            .small()
                                            .label("Previous")
                                            .disabled(transfer.preview_index == 0)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if this
                                                    .prompt_transfer_pin_current(&previous_pin, cx)
                                                    && let Some(t) = this.prompt_transfer.as_mut()
                                                {
                                                    t.preview_index =
                                                        t.preview_index.saturating_sub(1);
                                                    cx.notify();
                                                }
                                            })),
                                    )
                                    .child(div().text_xs().child(format!(
                                        "Template {} / {count}",
                                        transfer.preview_index + 1
                                    )))
                                    .child(
                                        Button::new("prompt-transfer-next")
                                            .small()
                                            .label("Next")
                                            .disabled(transfer.preview_index + 1 >= count)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if this.prompt_transfer_pin_current(&next_pin, cx)
                                                    && let Some(t) = this.prompt_transfer.as_mut()
                                                {
                                                    t.preview_index = (t.preview_index + 1)
                                                        .min(count.saturating_sub(1));
                                                    cx.notify();
                                                }
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(draft.title.clone()),
                            )
                            .when_some(draft.trigger.as_ref(), |v, t| {
                                v.child(div().text_xs().child(format!("Trigger: /{t}")))
                            })
                            .when_some(draft.category.as_ref(), |v, t| {
                                v.child(div().text_xs().child(format!("Category: {t}")))
                            })
                            .when_some(draft.description.as_ref(), |v, t| {
                                v.child(div().text_xs().child(t.clone()))
                            })
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
                                    .child("Literal source body. Invisible controls are escaped."),
                            )
                            .child(
                                div()
                                    .id("prompt-transfer-body")
                                    .w_full()
                                    .min_w_0()
                                    .text_sm()
                                    .child(body)
                                    .test_support(),
                            );
                    }
                }
                PromptTransferReview::Export(review) => {
                    let s = review.summary();
                    summary = summary
                        .child(
                            div()
                                .text_sm()
                                .child(format!("Destination: {}", s.destination.display())),
                        )
                        .child(div().text_sm().child(format!(
                            "{} templates · {} bytes",
                            s.template_count, s.bytes
                        )))
                        .child(
                            div()
                                .text_xs()
                                .child(format!("Library SHA-256: {}", s.library_sha256)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .child(format!("Export SHA-256: {}", s.export_sha256)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .child(format!("Review SHA-256: {}", s.approval_sha256)),
                        );
                }
            }
            panel = panel.child(summary.test_support()).child(
                Button::new("prompt-transfer-confirm")
                    .primary()
                    .label(if import {
                        "Confirm local import"
                    } else {
                        "Save reviewed JSON once"
                    })
                    .disabled(!confirm_enabled)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.prompt_transfer_confirm(&pin, &approval, cx)
                    })),
            );
        }
        panel
            .when_some(transfer.feedback.as_ref(), |p, (message, error)| {
                p.child(
                    div()
                        .id("prompt-transfer-feedback")
                        .text_sm()
                        .text_color(if *error { cx.theme().danger } else { muted })
                        .child(message.clone())
                        .test_support(),
                )
            })
            .test_support()
    }
    fn prompt_library_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
        if let Some(transfer) = self.prompt_transfer.as_ref() {
            return self.prompt_transfer_panel(transfer, cx).into_any_element();
        }
        // BotArk LibraryBody: an editor replaces the list; variable review is
        // another transient, pinned view, never stacked underneath other forms.
        if let Some(fill) = self
            .prompt_fill
            .as_ref()
            .filter(|fill| self.prompt_fill_scope_ok(fill, cx))
        {
            let session = fill.id;
            let slash = matches!(fill.target, PromptFillTarget::Slash(_));
            let still_reviewed = fill.reviewed.as_ref().is_some_and(|reviewed| {
                self.prompt_fill_expanded(fill, cx)
                    .is_ok_and(|expanded| expanded == reviewed.expanded)
            });
            return v_flex().id("prompt-variable-form").track_focus(&fill.focus).gap_1().p_2().border_1().border_color(cx.theme().border)
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(format!("Fill template: {}",fill.template.draft.title)))
                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child("All values are manually typed. date, bot and clipboard are plain explicit fields; no implicit context access."))
                    .child(div().id("prompt-variable-inputs").max_h(px(240.)).overflow_y_scroll().child(v_flex().gap_1().children(fill.fields.iter().enumerate().map(|(index,(name,field))|v_flex().gap_1()
                        .child(div().text_xs().child(name.clone())).child(div().id(SharedString::from(format!("prompt-variable-{index}"))).child(Input::new(field)).test_support())))))
                    .when_some(match &fill.target {PromptFillTarget::Slash(pin)=>Some(pin.target_label()),_=>None},|p,label|p
                        .child(div().text_xs().child(label))
                        .child(div().text_xs().child("Only the selected slash token is replaced. The preview includes your complete resulting draft, with its original prefix and suffix.")))
                    .child(Button::new("prompt-variable-review").label("Review expanded text").on_click(cx.listener(move|this,_,w,cx|this.review_prompt_fill(session,w,cx))))
                    .when_some(fill.reviewed.as_ref(),|p,reviewed|{
                        let review_id=reviewed.id;
                        p.child(div().text_xs().child(if still_reviewed{"Exact reviewed text (not inserted)"}else{"Values changed. Review again before inserting."}))
                        .child(div().id("prompt-variable-preview").max_h(px(200.)).overflow_y_scroll().child(div().text_sm().child(reviewed.expanded.text.clone())).test_support())
                        .when(slash,|p|p.child(div().text_xs().child(format!("Caret byte offset in resulting draft: {}",reviewed.expanded.cursor))))
                        .child(Button::new("prompt-variable-confirm").primary().label("Insert reviewed local draft").disabled(!still_reviewed).on_click(cx.listener(move|this,_,w,cx|this.confirm_prompt_fill(session,review_id,w,cx))))})
                    .child(Button::new("prompt-variable-cancel").label("Discard values").on_click(cx.listener(move|this,_,w,cx|this.cancel_prompt_fill(session,w,cx))))
                    .test_support().into_any_element();
        }
        if self.prompt_editor_open {
            let editor_pin = self.prompt_editor_pin(cx).map(std::rc::Rc::new);
            let cancel_pin = editor_pin.clone();
            let body = self.prompt_body.read(cx).value();
            let variables = match prompt_variables::Template::parse(&body) {
                Ok(parsed) if !parsed.names.is_empty() => {
                    format!("Explicit values to fill: {}", parsed.names.join(", "))
                }
                Ok(_) => "Add placeholders such as {{name}} for manually entered values.".into(),
                Err(e) => format!("Template variable preview unavailable: {e}"),
            };
            return v_flex()
                .id("prompt-library-editor")
                .gap_2()
                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(
                    if self.prompt_edit.is_some() {
                        "Edit template"
                    } else {
                        "New template"
                    },
                ))
                .child(
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child("Template title"),
                        )
                        .child(
                            div()
                                .id("prompt-editor-title")
                                .child(Input::new(&self.prompt_title))
                                .test_support(),
                        ),
                )
                .child(
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child("Description (optional)"),
                        )
                        .child(
                            div()
                                .id("prompt-editor-description")
                                .child(Input::new(&self.prompt_description))
                                .test_support(),
                        ),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child("Slash trigger (optional)"),
                                )
                                .child(
                                    div()
                                        .id("prompt-editor-alias")
                                        .child(Input::new(&self.prompt_alias))
                                        .test_support(),
                                ),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child("Category"),
                                )
                                .child(
                                    div()
                                        .id("prompt-editor-category")
                                        .child(Input::new(&self.prompt_category))
                                        .test_support(),
                                ),
                        ),
                )
                .child(
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child("Prompt text"),
                        )
                        .child(
                            div()
                                .id("prompt-editor-body")
                                .child(Textarea::new(&self.prompt_body).h(px(96.)))
                                .test_support(),
                        ),
                )
                .child(
                    h_flex().gap_1().flex_wrap().children(
                        ["date", "bot", "clipboard", "cursor"]
                            .into_iter()
                            .map(|name| {
                                let token = format!("{{{{{name}}}}}");
                                let token_pin = editor_pin.clone();
                                Button::new(SharedString::from(format!(
                                    "prompt-editor-token-{name}"
                                )))
                                .small()
                                .ghost()
                                .label(token.clone())
                                .disabled(token_pin.is_none())
                                .on_click(cx.listener(
                                    move |this, _, w, cx| {
                                        if let Some(pin) = token_pin.as_deref() {
                                            this.prompt_insert_editor_token(pin, &token, w, cx)
                                        }
                                    },
                                ))
                            }),
                    ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(variables),
                )
                .child(
                    v_flex()
                        .gap_1()
                        .border_1()
                        .border_color(cx.theme().border)
                        .rounded_lg()
                        .p_2()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Template preview (literal; values entered at insertion)"),
                        )
                        .child(
                            div()
                                .id("prompt-editor-preview")
                                .max_h(px(110.))
                                .overflow_y_scroll()
                                .child(div().text_sm().child(body.to_string()))
                                .test_support(),
                        ),
                )
                .when_some(self.prompt_editor_error.clone(), |panel, error| {
                    panel.child(
                        div()
                            .id("prompt-editor-error")
                            .text_xs()
                            .child(error)
                            .test_support(),
                    )
                })
                .child(
                    h_flex()
                        .gap_2()
                        .justify_end()
                        .child(
                            Button::new("prompt-reset-local")
                                .label("Cancel")
                                .disabled(cancel_pin.is_none())
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    if let Some(pin) = cancel_pin.as_deref() {
                                        this.prompt_cancel_editor(pin, w, cx)
                                    }
                                })),
                        )
                        .child(
                            Button::new("prompt-save-local")
                                .primary()
                                .label(if self.prompt_edit.is_some() {
                                    "Save edit"
                                } else {
                                    "Save template"
                                })
                                .disabled(editor_pin.is_none())
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    if let Some(pin) = editor_pin.as_deref() {
                                        this.prompt_save(pin, w, cx)
                                    }
                                })),
                        ),
                )
                .test_support()
                .into_any_element();
        }
        let rows = self
            .data
            .prompts
            .search(&self.prompt_query.read(cx).value())
            .unwrap_or_default();
        let categories = self
            .data
            .prompts
            .search("")
            .unwrap_or_default()
            .into_iter()
            .filter_map(|t| t.draft.category.clone())
            .collect::<BTreeSet<_>>();
        let selected = self
            .prompt_category_filter
            .as_ref()
            .filter(|name| categories.contains(*name));
        let rows: Vec<_> = rows
            .into_iter()
            .filter(|t| selected.is_none_or(|name| t.draft.category.as_ref() == Some(name)))
            .collect();
        let weak = cx.weak_entity();
        let category_button = Button::new("prompt-library-category")
            .small()
            .label(selected.cloned().unwrap_or_else(|| "All categories".into()))
            .dropdown_menu(move |menu, _, _| {
                let target = weak.clone();
                let mut menu = menu.item(PopupMenuItem::new("All categories").on_click(
                    move |_, _, app| {
                        if let Some(entity) = target.upgrade() {
                            entity.update(app, |view, cx| {
                                view.prompt_category_filter = None;
                                cx.notify();
                            });
                        }
                    },
                ));
                for name in &categories {
                    let target = weak.clone();
                    let name = name.clone();
                    menu =
                        menu.item(PopupMenuItem::new(name.clone()).on_click(move |_, _, app| {
                            if let Some(entity) = target.upgrade() {
                                entity.update(app, |view, cx| {
                                    view.prompt_category_filter = Some(name.clone());
                                    cx.notify();
                                });
                            }
                        }));
                }
                menu
            });
        let library_scope = self.prompt_library_scope(cx).map(std::rc::Rc::new);
        let import_scope = self.prompt_transfer_scope(cx);
        let export_scope = import_scope.clone();
        v_flex().id("prompt-library-list").gap_2()
            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(if self.app_settings_open {"Manage local templates. Return to a chat to insert into a draft. No provider connection is made."} else {"Local plain text. Direct chats can fill explicit {{name}} values; groups retain literal templates. No automatic clipboard or context access. Insert only into an empty draft."}))
            .child(h_flex().gap_2().items_center()
                .child(div().flex_1().min_w_0().id("prompt-library-search").child(Input::new(&self.prompt_query)).test_support())
                .child(category_button)
                .child(Button::new("prompt-new-local").primary().small().label("New template").on_click(cx.listener(|this,_,w,cx|this.prompt_begin_new(w,cx)))))
            .child(div().id("prompt-library-results").rounded_lg().border_1().border_color(cx.theme().border).max_h(px(320.)).overflow_y_scroll().test_support().child(v_flex().when(rows.is_empty(),|p|p.child(div().p_3().text_sm().text_color(cx.theme().muted_foreground).child("No matching templates"))).children(rows.into_iter().map(|t|{
                let id=t.id;let pinned=t.pinned;
                let row_pin=library_scope.as_ref().map(|scope|std::rc::Rc::new(prompt_actions::RowPin::new(scope.clone(),t)));
                let insert_pin=row_pin.clone();let edit_pin=row_pin.clone();let duplicate_pin=row_pin.clone();let pin_pin=row_pin.clone();let delete_pin=row_pin.clone();
                let delete_review=self.prompt_delete_review.as_ref().filter(|review|row_pin.as_ref().is_some_and(|row|review.matches_row(row))).map(|review|review.id());
                let detail=[t.draft.trigger.as_ref().map(|s|format!("/{s}")),t.draft.category.clone(),t.draft.description.clone()].into_iter().flatten().collect::<Vec<_>>().join(" · ");
                h_flex().id(SharedString::from(format!("prompt-row-{id}"))).items_center().gap_1().p_2().border_b_1().border_color(cx.theme().border).flex_wrap()
                    .child(v_flex().flex_1().min_w(px(112.)).gap_1()
                        .child(div().text_sm().font_weight(FontWeight::MEDIUM).truncate().child(t.draft.title.clone()))
                        .child(div().text_xs().text_color(cx.theme().muted_foreground).truncate().child(if detail.is_empty(){t.draft.body.chars().take(120).collect::<String>()}else{detail})))
                    .child(Button::new(SharedString::from(format!("prompt-insert-{id}"))).small().label(if matches!(self.selection,Selection::Account(_)) && prompt_variables::Template::parse(&t.draft.body).is_ok_and(|p|p.needs_review) {"Fill / review"}else{"Copy into draft"}).tooltip("Insert only into empty local draft; never send").disabled(self.app_settings_open || self.adding || self.room_creating || !matches!(self.selection,Selection::Account(_) | Selection::Room(_)) || self.group_management || self.dot_image.is_some() || self.generic_files_pending(cx) || self.native.has_draft(cx) || !self.composer.read(cx).value().is_empty() || self.prompt_fill.is_some() || insert_pin.is_none()).on_click(cx.listener(move |this,_,w,cx|if let Some(pin)=insert_pin.as_deref(){this.prompt_insert(pin,w,cx)})))
                    .child(Button::new(SharedString::from(format!("prompt-edit-{id}"))).small().label("Edit").disabled(edit_pin.is_none()).on_click(cx.listener(move |this,_,w,cx|if let Some(pin)=edit_pin.as_ref(){this.prompt_begin_edit(pin,w,cx)})))
                    .child(Button::new(SharedString::from(format!("prompt-duplicate-{id}"))).small().label("Duplicate").disabled(duplicate_pin.is_none()).on_click(cx.listener(move |this,_,w,cx|if let Some(pin)=duplicate_pin.as_deref(){this.prompt_begin_duplicate(pin,w,cx)})))
                    .child(Button::new(SharedString::from(format!("prompt-pin-{id}"))).small().label(if pinned{"Unpin"}else{"Pin"}).disabled(pin_pin.is_none()).on_click(cx.listener(move |this,_,_,cx|if let Some(pin)=pin_pin.as_deref(){this.prompt_pin_row(pin,!pinned,cx)})))
                    .when(delete_review.is_none(),|row|row.child(Button::new(SharedString::from(format!("prompt-delete-{id}"))).small().label("Delete").disabled(delete_pin.is_none()).on_click(cx.listener(move|this,_,_,cx|if let Some(pin)=delete_pin.as_ref(){this.begin_prompt_delete(pin,cx)}))))
                    .when_some(delete_review,|row,review_id|row.child(Button::new(SharedString::from(format!("prompt-delete-confirm-{id}"))).small().label("Confirm deletion").accessibility_label(format!("Delete template {}",t.draft.title)).on_click(cx.listener(move|this,_,_,cx|this.confirm_prompt_delete(review_id,cx))))
                        .child(Button::new(SharedString::from(format!("prompt-delete-cancel-{id}"))).small().label("Cancel").on_click(cx.listener(move|this,_,_,cx|this.cancel_prompt_delete(review_id,cx)))))
                    .test_support()
            }))))
            .child(h_flex().gap_1().flex_wrap()
                .child(Button::new("prompt-import-json").small().label("Import JSON")
                    .disabled(import_scope.is_none())
                    .on_click(cx.listener(move|this,_,w,cx|if let Some(scope)=import_scope.as_ref(){this.prompt_transfer_begin(scope,PromptTransferKind::Import,w,cx)})))
                .child(Button::new("prompt-export-json").small().label("Export JSON")
                    .disabled(export_scope.is_none())
                    .on_click(cx.listener(move|this,_,w,cx|if let Some(scope)=export_scope.as_ref(){this.prompt_transfer_begin(scope,PromptTransferKind::Export,w,cx)}))))
            .test_support().into_any_element()
    }
    fn workbench_aux_panel(
        &self,
        page: WorkbenchPage,
        panel: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        if page == WorkbenchPage::Prompts {
            return panel.child(self.prompt_library_panel(cx));
        }
        if page == WorkbenchPage::Context {
            return panel
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("WORKSPACE CONTEXT"),
                )
                .child(Input::new(&self.workspace_root))
                .child(self.context_mode_tabs(cx))
                .child(self.context_mode_fields(cx))
                .child(self.context_read_button(cx));
        }
        if page == WorkbenchPage::Export {
            if self
                .transcript_export_dialog_scope(TranscriptExportMode::Markdown)
                .is_some()
            {
                return panel
                    .child(div().text_sm().child("Save the selected conversation to a new private local Markdown file. Nothing uploaded."))
                    .child(self.transcript_export_destination_fields(TranscriptExportMode::Markdown,cx))
                    .child(Button::new("save-transcript").primary().label("Save as new .md").disabled(self.transcript_export_chooser.is_some())
                        .on_click(cx.listener(|this,_,_,cx|this.save_markdown_export(cx))));
            }
            if self
                .transcript_export_dialog_scope(TranscriptExportMode::Json)
                .is_some()
            {
                return panel
                    .child(div().text_xs().child("Local structured JSON. Visible message text is preserved, including any private text. No raw account or credential fields, provider routes, attachment bytes or receipt IDs. Group export excludes retained private DM history."))
                    .child(self.transcript_export_destination_fields(TranscriptExportMode::Json,cx))
                    .child(Button::new("review-transcript-json").label("Review private JSON export").disabled(self.transcript_export_chooser.is_some()).on_click(cx.listener(|this,_,_,cx|this.prepare_json_export(cx))))
                    .when_some(self.json_export_review.as_ref(),|p,review|p
                        .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).child(format!("{} · {} messages · {} bytes",review.summary().title,review.summary().message_count,review.summary().bytes)))
                        .child(div().text_xs().child(format!("Path: {}", review.summary().destination.display())))
                        .child(div().text_xs().child(format!("Review SHA-256: {}",review.summary().approval_sha256)))
                        .child(div().text_xs().text_color(cx.theme().muted_foreground).child("JSON preview (first 4096 characters; full content includes all selected messages)"))
                        .child(div().id("transcript-json-preview").max_h(px(180.)).overflow_y_scroll().text_xs().child(review.json().chars().take(4096).collect::<String>()).test_support())
                        .child(Button::new("confirm-transcript-json").primary().label("Save reviewed JSON once").disabled(self.transcript_export_chooser.is_some()).on_click(cx.listener(|this,_,_,cx|this.confirm_json_export(cx))))
                        .child(Button::new("discard-transcript-json").label("Discard review").on_click(cx.listener(|this,_,_,cx|{this.json_export_review=None;cx.notify();}))));
            }
            if self
                .transcript_export_dialog_scope(TranscriptExportMode::Html)
                .is_none()
            {
                return panel.child("The conversation changed; close and reopen its export menu.");
            }
            return panel
                .child(self.transcript_export_destination_fields(TranscriptExportMode::Html,cx))
                .child(Button::new("review-transcript-html").label("Review private HTML export").disabled(self.transcript_export_chooser.is_some()).on_click(cx.listener(|this,_,_,cx|this.prepare_html_export(cx))))
                .when_some(self.html_export_review.as_ref(),|p,review|p
                    .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).child(format!("{} · {} messages · {} bytes",review.summary().title,review.summary().message_count,review.summary().bytes)))
                    .child(div().text_xs().child(format!("Path: {}",review.summary().destination.display())))
                    .child(div().text_xs().child(format!("Review SHA-256: {}",review.summary().approval_sha256)))
                    .child(div().text_xs().child("Local private HTML, no live resources. Group export excludes retained private DM history."))
                    .child(Button::new("confirm-transcript-html").primary().label("Save reviewed HTML once").disabled(self.transcript_export_chooser.is_some()).on_click(cx.listener(|this,_,_,cx|this.confirm_html_export(cx))))
                    .child(Button::new("discard-transcript-html").label("Discard review").on_click(cx.listener(|this,_,_,cx|{this.html_export_review=None;cx.notify();}))))
                ;
        }
        panel
    }
    fn workbench_tool_route_ok(&self, page: WorkbenchPage, selection: Selection) -> bool {
        if selection != self.selection
            || self.adding
            || self.room_creating
            || self.command_palette.is_some()
        {
            return false;
        }
        if page == WorkbenchPage::Prompts {
            // The prompt library is global; insertion separately requires a
            // real conversation and an empty, eligible draft.
            return true;
        }
        if self.app_settings_open || self.group_management || page == WorkbenchPage::Chat {
            return false;
        }
        match selection {
            Selection::Account(id) => {
                self.data.require_direct_owner(id).is_ok()
                    && self.data.account(id).is_ok()
                    && self.dot_pane != DotPane::Native
            }
            Selection::Room(id) => {
                page == WorkbenchPage::Export && self.data.rooms.iter().any(|room| room.id == id)
            }
            _ => false,
        }
    }
    fn prompt_tool_scope_ok(&self, cx: &App) -> bool {
        self.workbench_tool.is_some_and(|(_, selection, page)| {
            page == WorkbenchPage::Prompts && self.workbench_tool_route_ok(page, selection)
        }) && !self.vault_busy
            && if self.app_settings_open {
                self.prompt_settings_scope.as_ref() == Some(&self.app_settings_scope_pin(cx))
            } else {
                self.prompt_settings_scope.is_none()
            }
    }
    fn open_settings_prompt_library(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.app_settings_open
            || self.app_settings_page(cx) != AppSettingsPage::General
            || self.vault_busy
        {
            return;
        }
        self.open_workbench_tool(WorkbenchPage::Prompts, w, cx);
    }
    fn close_workbench_tool(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::WindowExt as _;
        if let Some((id, _, page)) = self.workbench_tool.take() {
            if page == WorkbenchPage::Prompts {
                self.prompt_settings_scope = None;
                self.prompt_fill = None;
                self.prompt_reset(w, cx);
            } else if page == WorkbenchPage::Export {
                self.retire_transcript_export_chooser();
                self.html_export_review = None;
                self.json_export_review = None;
                self.transcript_export = None;
            }
            w.close_dialog_by_id(id, cx);
            cx.notify();
        }
    }
    // BotArk mounts the prompt library as an application dialog; transcript
    // export is a header action and group workspace belongs to its inspector.
    // These local-only surfaces keep their existing reviewed operation handlers.
    fn open_workbench_tool(&mut self, page: WorkbenchPage, w: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::WindowExt as _;
        if self.rename_dialog.is_some()
            || self.clear_account_dialog.is_some()
            || self.remove_unused_dialog.is_some()
            || self.account_lifecycle_dialog.is_some()
            || self.archived_history_dialog.is_some()
            || self.sections_dialog.is_some()
            || self.install_account_dialog.is_some()
            || self.metadata_dialog.is_some()
            || self.dot_batch_dialog.is_some()
            || self.group_final_dialog.is_some()
            || self.group_links_dialog.is_some()
            || self.unsent_edit_dialog.is_some()
            || self.room_caps_dialog.is_some()
            || self.room_rename_dialog.is_some()
            || self.room_move_dialog.is_some()
            || self.room_notes_dialog.is_some()
            || self.account_notes_dialog.is_some()
            || self.account_facts_dialog.is_some()
            || self.room_remove_empty_dialog.is_some()
            || self.group_queue_removal_dialog.is_some()
            || self.group_queue_resume_dialog.is_some()
            || self.room_note_prompt_dialog.is_some()
            || self.library_url_review_dialog.is_some()
            || self.account_file_picker.is_some()
            || self.account_file_review.is_some()
            || self.group_text_reference_active()
            || self.mixed_attachment_active()
            || self.memory_migration_dialog.is_some()
        {
            return;
        }
        if self.saved_document.is_some() || (page == WorkbenchPage::Prompts && self.vault_busy) {
            return;
        }
        let selection = self.selection;
        if !self.workbench_tool_route_ok(page, selection) {
            self.status = "Select the appropriate conversation before opening this tool.".into();
            cx.notify();
            return;
        }
        if self.workbench_tool.is_some() {
            self.close_workbench_tool(w, cx);
        }
        self.cancel_direct_task_scope(w, cx);
        self.cancel_direct_option_scope(w, cx);
        #[cfg(all(target_os = "linux", feature = "portal-open"))]
        self.cancel_reader_link_scope(w, cx);
        let settings_scope = (page == WorkbenchPage::Prompts && self.app_settings_open)
            .then(|| self.app_settings_scope_pin(cx));
        let weak = cx.weak_entity();
        let title = match page {
            WorkbenchPage::Prompts => "Prompt library",
            WorkbenchPage::Context => "Local workspace context",
            WorkbenchPage::Export => match self.transcript_export.as_ref().map(|(_, mode)| *mode) {
                Some(TranscriptExportMode::Markdown) => "Export as Markdown",
                Some(TranscriptExportMode::Json) => "Export as JSON",
                Some(TranscriptExportMode::Html) => "Review private HTML export",
                None => return,
            },
            WorkbenchPage::Chat => return,
        };
        let opening_id = std::rc::Rc::new(std::cell::Cell::new(None));
        let close_id = opening_id.clone();
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let body = weak.upgrade().map(|entity| {
                entity.update(app, |view, cx| {
                    let panel = v_flex()
                        .id("workbench-tool-dialog")
                        .gap_3()
                        .min_h_0()
                        .max_h(window.viewport_size().height * 0.60)
                        .overflow_y_scroll();
                    if view.workbench_tool_route_ok(page, selection)
                        && (page != WorkbenchPage::Prompts || view.prompt_tool_scope_ok(cx))
                        && (page != WorkbenchPage::Context
                            || close_id.get().is_some_and(|handle| {
                                view.workbench_tool == Some((handle, selection, page))
                            }))
                    {
                        view.workbench_aux_panel(page, panel, cx)
                            .test_support()
                            .into_any_element()
                    } else {
                        panel
                            .child("The conversation changed; close and reopen this tool.")
                            .into_any_element()
                    }
                })
            });
            let footer = weak.upgrade().map(|entity| {
                entity.update(app, |_, cx| {
                    Button::new("workbench-tool-close")
                        .label("Close")
                        .on_click(cx.listener(|this, _, w, cx| this.close_workbench_tool(w, cx)))
                        .into_any_element()
                })
            });
            let on_close = weak.clone();
            let close_id = close_id.clone();
            dialog
                .title(title)
                .width(px(if page == WorkbenchPage::Prompts {
                    700.
                } else {
                    500.
                }))
                .overlay_closable(false)
                .footer(footer.unwrap_or_else(|| div().into_any_element()))
                .child(body.unwrap_or_else(|| {
                    div()
                        .child("This workspace is no longer available.")
                        .into_any_element()
                }))
                .on_close(move |_, w, app| {
                    if let Some(entity) = on_close.upgrade() {
                        entity.update(app, |view, cx| {
                            if view.workbench_tool.is_some_and(|(id, target, active)| {
                                Some(id) == close_id.get() && target == selection && active == page
                            }) {
                                view.workbench_tool = None;
                                if page == WorkbenchPage::Prompts {
                                    view.prompt_settings_scope = None;
                                    view.prompt_fill = None;
                                    view.prompt_reset(w, cx);
                                }
                                if page == WorkbenchPage::Export {
                                    view.retire_transcript_export_chooser();
                                    view.html_export_review = None;
                                    view.json_export_review = None;
                                    view.transcript_export = None;
                                }
                                cx.notify();
                            }
                        });
                    }
                })
        });
        opening_id.set(Some(handle));
        self.workbench_tool = Some((handle, selection, page));
        self.prompt_settings_scope = settings_scope;
        cx.notify();
    }
    // Settings overview actions use the same exact local ownership and
    // navigation fences as the sidebar. Choosing a grouped account never
    // opens a parallel direct chat; management shows settings only.
    fn app_settings_has_draft(&self, cx: &App) -> bool {
        self.group_text_reference_active()
            || self.reply_intent_pending()
            || !self.composer.read(cx).value().trim().is_empty()
            || self.native.has_draft(cx)
            || self.dot_image.is_some()
            || self.generic_files_pending(cx)
            || self.prompt_fill.is_some()
    }
    fn app_settings_account_route(
        &mut self,
        pin: &app_settings::SettingsAccountRowPin,
        management: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use conclave::room_ownership::RoomOwner;
        if !self.settings_account_row_current(pin, cx) {
            return;
        }
        let id = pin.account_id();
        let owner = match self.data.room_owner(id) {
            Ok(owner) => owner,
            Err(e) => {
                self.status = format!("Account ownership changed; resolve the group conflict: {e}");
                cx.notify();
                return;
            }
        };
        let (target, group_management) = match owner {
            RoomOwner::Direct => (Selection::Account(id), false),
            RoomOwner::Group(room) if management => {
                if self.data.require_group_owner(room, id).is_err() {
                    self.status = "Group ownership changed; review again.".into();
                    cx.notify();
                    return;
                }
                (Selection::Account(id), true)
            }
            RoomOwner::Group(room) => (Selection::Room(room), false),
        };
        if (self.selection != target || self.group_management != group_management)
            && self.app_settings_has_draft(cx)
        {
            self.status =
                "Finish or copy the current draft and attachments before changing targets.".into();
            cx.notify();
            return;
        }
        if matches!(owner, RoomOwner::Direct)
            && self.selection == target
            && self.dot_pane == DotPane::Native
            && self.native.has_draft(cx)
        {
            self.status =
                "Clear or copy the native draft before opening this account route.".into();
            cx.notify();
            return;
        }
        self.navigate_inner(target, group_management, w, cx);
        if self.app_settings_open
            || self.selection != target
            || self.group_management != group_management
        {
            return;
        }
        if matches!(owner, RoomOwner::Direct) {
            if management {
                self.inspector = true;
                self.workbench_page = WorkbenchPage::Chat;
                self.workbench_section_closed = None;
            }
            if self
                .data
                .account(id)
                .is_ok_and(|a| a.provider == Provider::Dot)
            {
                self.open_inspector_pane(
                    id,
                    if management {
                        DotPane::Settings
                    } else {
                        DotPane::Chat
                    },
                    w,
                    cx,
                );
            }
        }
        cx.notify();
    }
    fn open_inspector_pane(
        &mut self,
        id: Id,
        pane: DotPane,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.allow_dot_pane(id, pane, w, cx) {
            return false;
        }
        if pane != DotPane::Chat {
            if let Some((_, flag)) = &self.dot_live {
                flag.store(true, Ordering::Release);
            }
            self.stop_dot_watch();
        }
        if self.dot_pane != pane {
            self.close_unsent_edit(w, cx);
            self.cancel_direct_task_scope(w, cx);
            self.cancel_direct_option_scope(w, cx);
            #[cfg(all(target_os = "linux", feature = "portal-open"))]
            self.cancel_reader_link_scope(w, cx);
            self.cancel_verified_memory_export();
            if self.dot_pane == DotPane::Native || pane == DotPane::Native {
                self.direct_scroll_generation = Id::new_v4();
            }
            self.dot_picker_request = None;
            self.clear_primary_observation();
            self.dot_delete_draft = None;
            self.dot_saved_preview = None;
        }
        if self.workbench_section_closed.is_some() {
            self.invalidate_profile_switch_route();
        }
        self.dot_pane = pane;
        self.workbench_page = WorkbenchPage::Chat;
        self.workbench_section_closed = None;
        cx.notify();
        true
    }
    fn inspector_section_name(pane: DotPane) -> &'static str {
        match pane {
            DotPane::Chat => "Conversation & delivery",
            DotPane::Profiles => "Dot profiles",
            DotPane::Usage => "Quota & model roster",
            DotPane::Settings => "Connection & credentials",
            DotPane::Goals => "Goals, threads & memory",
            DotPane::Library => "Library & pages",
            DotPane::Media => "Files & images",
            DotPane::Runtime => "Runtime controls",
            DotPane::Native => "Native App-Server",
        }
    }
    fn inspector_card(&self, key: &'static str, cx: &App) -> Stateful<Div> {
        v_flex()
            .id(key)
            .gap_2()
            .p_2()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
    }
    /// Quiet semantic trigger for the kit's controlled Collapsible. A pane
    /// retains one accessible button and one focus stop; the historical
    /// collapse ID is only an observed child of the active trigger.
    fn inspector_section_trigger(
        id: impl Into<ElementId>,
        label: String,
        expanded: bool,
        active_alias: bool,
    ) -> Button {
        use gpui_kit::component::{Icon, IconName};
        let chevron = div().flex_shrink_0().child(
            Icon::new(if expanded {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
            .xsmall(),
        );
        let chevron = if active_alias {
            chevron
                .id("collapse-workbench-section")
                .test_support()
                .into_any_element()
        } else {
            chevron.into_any_element()
        };
        Button::new(id)
            .ghost()
            .small()
            .w_full()
            .accessibility_label(label.clone())
            .aria_expanded(expanded)
            .child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .gap_2()
                    .items_center()
                    .child(chevron)
                    .child(
                        div()
                            .min_w_0()
                            .text_left()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(label),
                    ),
            )
    }
    fn inspector_panel(&self, narrow: bool, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::component::avatar::{Avatar, AvatarGroup};
        let mut panel = v_flex()
            .w(details_lane_width(narrow))
            .id("workbench-container")
            .min_h_0()
            .flex_shrink_0()
            .h_full()
            .p_3()
            .gap_2()
            .border_l_1()
            .border_color(cx.theme().sidebar_border)
            .bg(cx.theme().sidebar)
            .text_color(cx.theme().sidebar_foreground)
            .child(
                h_flex().justify_end().child(
                    Button::new("close-workbench")
                        .ghost()
                        .small()
                        .compact()
                        .label("×")
                        .accessibility_label("Close details")
                        .disabled(self.group_management)
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.cancel_library_url_scope(w, cx);
                            this.cancel_account_file_scope(w, cx);
                            this.cancel_remote_preview_scope(w, cx);
                            this.cancel_direct_task_scope(w, cx);
                            this.cancel_direct_option_scope(w, cx);
                            this.close_room_note_prompt(w, cx);
                            this.close_empty_room_removal(w, cx);
                            this.close_group_queue_removal(w, cx);
                            this.close_group_queue_resume(w, cx);
                            this.discard_dot_credential_draft(w, cx);
                            this.invalidate_profile_switch_route();
                            this.inspector = false;
                            cx.notify();
                        })),
                ),
            );
        let account = match self.selection {
            Selection::Account(id) => self.data.account(id).ok(),
            _ => None,
        };
        let room = match self.selection {
            Selection::Room(id) => self.data.rooms.iter().find(|room| room.id == id),
            _ => None,
        };
        let dot_account = account.filter(|a| a.provider == Provider::Dot);
        panel = panel
            .when_some(account, |p, a| {
                p.child(
                    h_flex()
                        .items_center()
                        .gap_3()
                        .child(
                            self.bot_avatar(a.id, a.name.clone())
                                .small()
                                .flex_shrink_0(),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .truncate()
                                        .child(a.name.clone()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .truncate()
                                        .child(format!(
                                            "{} · {}",
                                            if self.credentials.contains(a.id) {
                                                "Credential present"
                                            } else {
                                                "Not connected"
                                            },
                                            a.provider.label()
                                        )),
                                ),
                        ),
                )
            })
            .when_some(room, |p, r| {
                let avatars = r
                    .members
                    .iter()
                    .filter_map(|id| self.data.account(*id).ok())
                    .map(|a| self.bot_avatar(a.id, a.name.clone()))
                    .collect::<Vec<_>>();
                p.child(
                    h_flex()
                        .items_center()
                        .gap_3()
                        .child(if avatars.is_empty() {
                            Avatar::new().name("Group").small().into_any_element()
                        } else {
                            AvatarGroup::new()
                                .children(avatars)
                                .small()
                                .limit(2)
                                .ellipsis()
                                .into_any_element()
                        })
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .truncate()
                                        .child(r.name.clone()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .truncate()
                                        .child(format!("Group chat · {} members", r.members.len())),
                                ),
                        )
                        .child(self.room_rename_button(r.id, cx)),
                )
            });
        let page = if room.is_some() && self.workbench_page == WorkbenchPage::Context {
            WorkbenchPage::Context
        } else {
            WorkbenchPage::Chat
        };
        let category = if page == WorkbenchPage::Context {
            InspectorCategory::Workspace
        } else if dot_account.is_some() {
            InspectorCategory::for_dot(self.dot_pane)
        } else {
            InspectorCategory::Overview
        };
        let categories = if dot_account.is_some() {
            vec![
                InspectorCategory::Overview,
                InspectorCategory::Memory,
                InspectorCategory::Pages,
            ]
        } else if room.is_some() {
            vec![InspectorCategory::Overview, InspectorCategory::Workspace]
        } else {
            vec![InspectorCategory::Overview]
        };
        // The native kit tab list owns roving focus, keyboard activation,
        // selected styling and the underline indicator. The application owns
        // the exact category mapping and guarded route transition.
        use gpui_kit::component::tab::{Tab, TabBar};
        let selected_index = categories
            .iter()
            .position(|cat| *cat == category)
            .unwrap_or(0);
        let selected_target = self.selection;
        let selected_management = self.group_management;
        let dot_id = dot_account.map(|a| a.id);
        let is_room = room.is_some();
        let bar = TabBar::new("workbench-tabs")
            .underline()
            .small()
            .w_full()
            .selected_index(selected_index)
            .children(categories.iter().map(|cat| {
                let caption = if is_room && *cat == InspectorCategory::Overview {
                    "Coordination"
                } else {
                    cat.label()
                };
                // This kit version assigns native Tab IDs by position. Keep
                // application identity on the painted label, with the native
                // Tab itself exposing its readable accessible name.
                Tab::new().flex_1().min_w_0().aria_label(caption).child(
                    div()
                        .id(SharedString::from(format!(
                            "workbench-category-{}",
                            cat.label()
                        )))
                        .text_sm()
                        .child(caption)
                        .test_support(),
                )
            }))
            .on_click(cx.listener(move |this, index: &usize, w, cx| {
                if this.selection != selected_target
                    || this.group_management != selected_management
                    || this.adding
                    || this.room_creating
                    || this.app_settings_open
                    || this.workbench_tool.is_some()
                {
                    return;
                }
                let Some(cat) = categories.get(*index).copied() else {
                    return;
                };
                let current = if is_room && this.workbench_page == WorkbenchPage::Context {
                    InspectorCategory::Workspace
                } else if dot_id.is_some() {
                    InspectorCategory::for_dot(this.dot_pane)
                } else {
                    InspectorCategory::Overview
                };
                if cat == current {
                    return;
                }
                if cat == InspectorCategory::Workspace {
                    if !matches!(this.selection, Selection::Room(_)) {
                        return;
                    }
                    this.close_room_note_prompt(w, cx);
                    this.close_empty_room_removal(w, cx);
                    this.close_group_queue_removal(w, cx);
                    this.close_group_queue_resume(w, cx);
                    this.close_group_links(w, cx);
                    this.workspace_context_generation = Id::new_v4();
                    this.workbench_page = WorkbenchPage::Context;
                    this.workbench_section_closed = None;
                    cx.notify();
                    return;
                }
                if let Some(id) = dot_id {
                    if this.selection != Selection::Account(id)
                        || !this
                            .data
                            .account(id)
                            .is_ok_and(|a| a.provider == Provider::Dot)
                    {
                        return;
                    }
                    let pane = match cat {
                        InspectorCategory::Overview => {
                            if this.group_management {
                                DotPane::Settings
                            } else {
                                DotPane::Chat
                            }
                        }
                        InspectorCategory::Memory => DotPane::Goals,
                        InspectorCategory::Pages => DotPane::Library,
                        InspectorCategory::Workspace => return,
                    };
                    this.open_inspector_pane(id, pane, w, cx);
                } else if cat == InspectorCategory::Overview {
                    this.workspace_context_generation = Id::new_v4();
                    this.workbench_page = WorkbenchPage::Chat;
                    this.workbench_section_closed = None;
                    cx.notify();
                }
            }));
        panel = panel.child(bar);
        let mut scroll = v_flex()
            .id("workbench-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap_2();
        let closed = self.workbench_section_closed == Some((self.selection, self.dot_pane, page));
        use gpui_kit::component::collapsible::Collapsible;
        let exact_selection = self.selection;
        let exact_management = self.group_management;
        let exact_pane = self.dot_pane;
        let exact_page = self.workbench_page;
        // The owner decides what may open. Collapsible mounts only the
        // controlled visible body (no motion_id/retained hidden actions).
        if category == InspectorCategory::Workspace && room.is_some() {
            let expanded = !closed;
            let trigger = Self::inspector_section_trigger(
                "workbench-context",
                "Workspace context".into(),
                expanded,
                true,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.selection != exact_selection
                    || this.group_management != exact_management
                    || this.dot_pane != exact_pane
                    || this.workbench_page != exact_page
                    || this.app_settings_open
                    || this.adding
                    || this.room_creating
                    || this.workbench_tool.is_some()
                {
                    return;
                }
                this.workspace_context_generation = Id::new_v4();
                this.workbench_section_closed = if expanded {
                    Some((this.selection, this.dot_pane, page))
                } else {
                    None
                };
                cx.notify();
            }));
            scroll = scroll.child(
                Collapsible::new()
                    .w_full()
                    .open(expanded)
                    .child(trigger)
                    .content(self.workbench_aux_panel(
                        WorkbenchPage::Context,
                        self.inspector_card("workbench-section", cx),
                        cx,
                    )),
            );
        } else if let Some(a) = dot_account {
            let id = a.id;
            for pane in [
                DotPane::Chat,
                DotPane::Settings,
                DotPane::Usage,
                DotPane::Profiles,
                DotPane::Runtime,
                DotPane::Native,
                DotPane::Goals,
                DotPane::Library,
                DotPane::Media,
            ] {
                if InspectorCategory::for_dot(pane) != category
                    || self.group_management
                        && matches!(pane, DotPane::Chat | DotPane::Media | DotPane::Native)
                {
                    continue;
                }
                let selected = self.dot_pane == pane;
                let expanded = selected && !closed;
                let trigger = Self::inspector_section_trigger(
                    SharedString::from(format!("dot-pane-{}", pane.label())),
                    Self::inspector_section_name(pane).into(),
                    expanded,
                    selected,
                )
                .on_click(cx.listener(move |this, _, w, cx| {
                    if this.selection != exact_selection
                        || this.group_management != exact_management
                        || this.dot_pane != exact_pane
                        || this.workbench_page != exact_page
                        || this.app_settings_open
                        || this.adding
                        || this.room_creating
                        || this.workbench_tool.is_some()
                    {
                        return;
                    }
                    if expanded {
                        // Preserve protocol mode and other drafts/observers,
                        // but a hidden credential input must not be reusable.
                        if pane == DotPane::Settings {
                            this.discard_dot_credential_draft(w, cx);
                        }
                        if pane == DotPane::Library {
                            this.cancel_library_url_scope(w, cx);
                            this.cancel_account_file_scope(w, cx);
                            this.cancel_remote_preview_scope(w, cx);
                            this.cancel_direct_task_scope(w, cx);
                            this.cancel_direct_option_scope(w, cx);
                        }
                        this.invalidate_profile_switch_route();
                        this.workbench_section_closed = Some((this.selection, this.dot_pane, page));
                        cx.notify();
                    } else {
                        // All opening and cross-pane changes use the exact
                        // existing owner/Native unsent-draft fence.
                        this.open_inspector_pane(id, pane, w, cx);
                    }
                }));
                let section = Collapsible::new().w_full().open(expanded).child(trigger);
                // Inactive panes do not even construct a protocol body.
                // The selected body is pure presentation and Collapsible
                // does not mount it when closed.
                let section = if selected {
                    section.content(self.inspector_contextual_panel(
                        self.inspector_card("workbench-section", cx),
                        cx,
                    ))
                } else {
                    section
                };
                scroll = scroll.child(section);
            }
            if category == InspectorCategory::Overview
                && !self.group_management
                && self.data.require_direct_owner(id).is_ok()
            {
                scroll = scroll
                    .child(self.account_facts_section(id, cx))
                    .child(self.account_notes_section(id, cx));
            }
        } else if let Some(room) = room {
            let id = room.id;
            let dispatch_open = self.room_dispatch_closed != Some(id);
            let members_open = self.room_members_closed != Some(id);
            scroll = scroll
                .child(
                    Collapsible::new()
                        .w_full()
                        .open(dispatch_open)
                        .child(
                            Self::inspector_section_trigger(
                                "room-dispatch-section",
                                "Coordination".into(),
                                dispatch_open,
                                false,
                            )
                            .on_click(cx.listener(
                                move |this, _, w, cx| {
                                    if this.selection != Selection::Room(id)
                                        || this.workbench_page != exact_page
                                        || this.app_settings_open
                                        || this.adding
                                        || this.room_creating
                                        || this.workbench_tool.is_some()
                                    {
                                        return;
                                    }
                                    this.close_group_queue_removal(w, cx);
                                    this.close_group_queue_resume(w, cx);
                                    this.room_dispatch_closed =
                                        if dispatch_open { Some(id) } else { None };
                                    cx.notify();
                                },
                            )),
                        )
                        .content(self.room_dispatch_panel(
                            room,
                            self.inspector_card("room-dispatch-card", cx),
                            cx,
                        )),
                )
                .child(
                    Collapsible::new()
                        .w_full()
                        .open(members_open)
                        .child(
                            Self::inspector_section_trigger(
                                "workbench-chat",
                                format!("Members ({})", room.members.len()),
                                members_open,
                                false,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if this.selection != Selection::Room(id)
                                        || this.workbench_page != exact_page
                                        || this.app_settings_open
                                        || this.adding
                                        || this.room_creating
                                        || this.workbench_tool.is_some()
                                    {
                                        return;
                                    }
                                    this.room_members_closed =
                                        if members_open { Some(id) } else { None };
                                    cx.notify();
                                },
                            )),
                        )
                        .content(self.room_members_panel(
                            room,
                            self.inspector_card("room-members-card", cx),
                            cx,
                        )),
                )
                .child(self.room_notes_section(id, exact_page, cx))
                .when(room.members.is_empty(), |scroll| {
                    scroll.child(self.empty_room_removal_panel(id, cx))
                });
        } else {
            scroll = scroll.child(
                self.inspector_contextual_panel(self.inspector_card("workbench-section", cx), cx),
            );
        }
        panel.child(scroll.test_support()).test_support()
    }
    fn room_dispatch_panel(
        &self,
        r: &conclave::Room,
        mut panel: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = r.id;
        let has_dot = group_has_dot(&self.data, r.members.iter().copied());
        panel = panel
            .child(div().text_sm().child(format!(
                "{} • {} turns",
                group_mode_label(r.mode, has_dot),
                r.turns
            )))
            .when(has_dot, |p| {
                p.child(
                    div()
                        .id("room-dispatch-dot-hint")
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(DOT_GROUP_MODE_HINT.test_text(DOT_GROUP_MODE_HINT))
                        .test_support(),
                )
            })
            .child(div().text_sm().child(format!(
                "{} queued • {} members",
                r.queue.len(),
                r.members.len()
            )))
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!(
                        "Relay cap {} • revisits {} • max turns {}",
                        r.caps.max_hops, r.caps.max_revisits, r.caps.max_turns
                    )),
            )
            .child(div().text_sm().child(format!("Pause: {:?}", r.paused)))
            .child(self.room_caps_edit_button(id, cx))
            .child(
                Button::new("observe-group")
                    .small()
                    .label(
                        if self.group_watch.is_some_and(|(room, _, _, _)| room == id) {
                            "Stop group observation"
                        } else {
                            "Observe group replies"
                        },
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_group_watch(id, cx))),
            )
            .when(
                has_dot
                    && r.paused == Some(conclave::PauseReason::DeliveryUnknown)
                    && !r.queue.is_empty(),
                |p| p.child(self.group_queue_resume_button(id, cx)),
            )
            .when_some(
                GroupNextTurnPin::capture(&self.data, &self.credentials, id).ok(),
                |p, pin| {
                    let label = format!("Send next: {}", pin.account.name);
                    p.child(
                        Button::new("next-group-target")
                            .label(label.clone())
                            .accessibility_label(label)
                            .disabled(
                                self.vault_busy
                                    || self.busy.contains_key(&id)
                                    || self.busy.contains_key(&pin.turn.member),
                            )
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.dispatch_painted_group_target(&pin, w, cx)
                            })),
                    )
                },
            )
            .when(r.active.is_some() || !r.queue.is_empty(), |p| {
                p.child(self.group_dispatch_checklist(id, cx))
            });
        panel
    }
    /// The inspector owns scrolling. Next remains the only queue dispatch
    /// control; removal affects one explicitly reviewed unclaimed local row.
    fn group_dispatch_checklist(&self, id: Id, cx: &mut Context<Self>) -> impl IntoElement {
        use conclave::group_dispatch_checklist::{DispatchChecklist, DispatchState};
        use gpui_kit::component::tag::Tag;
        let panel = v_flex()
            .id("group-dispatch-checklist")
            .gap_1()
            .min_w_0()
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Dispatch checklist".test_text("Dispatch checklist")),
            )
            .test_support();
        let Ok(checklist) = DispatchChecklist::capture(&self.data, id) else {
            return panel.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(
                        "Current dispatch ownership or claim could not be verified.".test_text(
                            "Current dispatch ownership or claim could not be verified.",
                        ),
                    ),
            );
        };
        panel
            .children(checklist.rows().iter().map(|row| {
                let name = row.assignee().to_owned();
                let preview = row.preview().to_owned();
                let state = row.state();
                let tag = match state {
                    DispatchState::Queued => Tag::secondary(),
                    DispatchState::SendingClaim => Tag::info(),
                };
                v_flex()
                    .id(SharedString::from(format!(
                        "group-dispatch-row-{}",
                        row.turn()
                    )))
                    .min_w_0()
                    .gap_1()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .py_1()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .flex_wrap()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(name.clone().test_text(name)),
                            )
                            .child(tag.small().child(state.label().test_text(state.label())))
                            .when(state == DispatchState::Queued, |line| {
                                line.child(self.group_queue_remove_button(id, row.turn(), cx))
                            }),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(preview.clone().test_text(preview)),
                    )
                    .test_support()
            }))
            .when(checklist.hidden() > 0, |p| {
                let label = format!("{} additional queued dispatches", checklist.hidden());
                p.child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(label.clone().test_text(label)),
                )
            })
    }
    fn room_members_panel(
        &self,
        r: &conclave::Room,
        mut panel: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = r.id;
        use member_actions::MemberAction;
        let member_roster = self.member_action_roster(id);
        panel=panel
                        .child(div().text_xs().child("Owned bots have no separate direct chat. Leaving restores the direct route; previous private history stays local."))
                        .children(r.members.iter().filter_map(|member|self.data.account(*member).ok()).map(|a|{
                            let member=a.id;
                            let exact=self.data.require_group_owner(id,member).is_ok();
                            v_flex().gap_1().border_b_1().border_color(cx.theme().border).py_2()
                                .child(h_flex().gap_2().items_center().child(self.bot_avatar(a.id,a.name.clone()).small()).child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(a.name.clone())))
                                .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("Alias: @{}",conclave::group_address::group_alias(&a.name))))
                                .child(div().text_xs().text_color(cx.theme().muted_foreground).child(self.group_member_status(r,member)))
                                .when_some(self.group_history_gaps.get(&member),|p,gap|p.child(div().text_xs().text_color(cx.theme().muted_foreground).child(gap.clone())))
                                .when(!exact,|p|p.child(div().text_xs().child("Ownership conflict: remove from one group to resolve.")))
                                .child(h_flex().flex_wrap().gap_1()
                                    .child(self.member_action_button(member_roster.as_ref(),a,MemberAction::Settings,cx))
                                    .child(self.member_action_button(member_roster.as_ref(),a,MemberAction::History,cx))
                                    .child(self.room_move_button(id,member,cx))
                                    .child(self.member_action_button(member_roster.as_ref(),a,MemberAction::Leave,cx)))
                        }))
                        .when_some(self.room_history_member.filter(|member|self.data.require_group_owner(id,*member).is_ok()),|p,member|{
                            let (total,rows)=self.retained_member_rows(r,member,50);
                            p.child(div().text_xs().child(format!("LOCAL ONLY · retained private history ({}/{total}) • display only, not group context",rows.len())))
                                .child(div().id("group-private-history").max_h(px(220.)).overflow_y_scroll().child(v_flex().gap_1().children(rows.into_iter().map(|m|div().id(SharedString::from(format!("group-private-row-{}",m.id))).text_xs().child(format!("{:?}: {}",m.role,m.text)).test_support()))).test_support())
                        })
                        .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).child("ADD UNOWNED BOT"))
                        .children(self.data.accounts.iter().filter(|a|self.data.active_account_for(a,conclave::active_route::RouteUse::Direct).is_ok()).map(|a|{
                            self.member_action_button(member_roster.as_ref(),a,MemberAction::Add,cx)
                        }));
        panel
    }
    fn inspector_contextual_panel(
        &self,
        mut panel: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        match self.selection {
            Selection::Account(id) => {
                if let Ok(a) = self.data.account(id) {
                    if a.provider != Provider::Dot || self.dot_pane == DotPane::Settings {
                        panel = panel
                            .child(div().text_sm().child(a.provider.label()))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(a.base_url.clone()),
                            )
                            .child(div().text_xs().child(format!(
                                "Route: {}",
                                a.proxy.as_deref().unwrap_or("direct")
                            )))
                            .child(Input::new(&self.edit_proxy))
                            .child(
                                Button::new("save-proxy")
                                    .label("Apply network route")
                                    .disabled(self.proxy_locked(id))
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        this.save_proxy(id, w, cx)
                                    })),
                            )
                            .child(div().text_sm().child(if self.credentials.contains(id) {
                                "Session credential present"
                            } else {
                                "No session credential"
                            }))
                            .when(a.provider == Provider::Dot, |panel| panel.child(
                                div().text_xs().text_color(cx.theme().muted_foreground)
                                    .child("Paste accessToken (Bearer optional) or ChatGPT session JSON. Existing workspace must match.")
                            ))
                            .child(Input::new(&self.secret).when(a.provider == Provider::Dot, |input| {
                                let weak = cx.weak_entity();
                                input.on_paste(move |clipboard, w, app| {
                                    let _ = weak.update(app, |this, cx| this.paste_existing_dot_credential(id, clipboard, w, cx));
                                    true
                                })
                            }))
                            .child(
                                Button::new("unlock")
                                    .label(if a.provider == Provider::Dot {
                                        "Review credential"
                                    } else {
                                        "Set session credential"
                                    })
                                    .disabled(
                                        self.secret.read(cx).value().trim().is_empty()
                                            || self.proxy_locked(id)
                                            || (a.provider == Provider::Dot
                                                && !self.install_account_route_idle(id, cx)),
                                    )
                                    .on_click(
                                        cx.listener(move |this, _, w, cx| this.unlock(id, w, cx)),
                                    ),
                            );
                    }
                    if !self.group_management && conclave::sessions::supported(a.provider) {
                        let locked = self.proxy_locked(id);
                        panel=panel.child(div().text_sm().child(format!("Local chat: {}",self.data.local_title(id).unwrap_or("Unknown"))))
                            .child(Button::new("local-default").label("Default chat").disabled(locked || a.local_session.is_none()).on_click(cx.listener(move |this,_,w,cx|this.change_local_session(id,None,false,w,cx))))
                            .child(div().id("local-chat-list").max_h(px(200.)).overflow_y_scroll().child(v_flex().gap_1().children(
                                self.data.local_sessions.iter().filter(|r|r.account==id).map(|r| {
                                    let sid=r.id;
                                    Button::new(SharedString::from(format!("local-{sid}"))).label(r.title.clone()).disabled(locked || a.local_session==Some(sid)).on_click(cx.listener(move |this,_,w,cx|this.change_local_session(id,Some(sid),false,w,cx)))
                                })
                            )))
                            .child(Input::new(&self.session_name))
                            .child(Button::new("local-new").label("Create empty local chat").disabled(locked).on_click(cx.listener(move |this,_,w,cx|this.change_local_session(id,None,true,w,cx))))
                            .child(div().text_xs().child("Local transcript only. Switching never sends a request; scheduled prompts remain pinned to their original chat."));
                    }
                    if conclave::generation::supported(a.provider) {
                        panel = panel.child(
                            Button::new("api-settings")
                                .label("Edit text API settings")
                                .disabled(self.proxy_locked(id))
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.edit_generation(id, w, cx)
                                })),
                        );
                        if self.api_settings_target == Some(id) {
                            panel=panel.child(Input::new(&self.api_model)).child(Input::new(&self.api_temperature)).child(Textarea::new(&self.api_system).max_h(px(100.)))
                                .child(div().text_xs().child("Applies to compatible text API, not native Hermes sessions. Settings also pin scheduled requests."))
                                .child(Button::new("save-api-settings").label("Save generation settings").disabled(self.proxy_locked(id)).on_click(cx.listener(move |this,_,_,cx|this.save_generation(id,cx))));
                        }
                    }
                    if conclave::models::supports_discovery(a.provider) {
                        panel = panel
                            .child(div().text_xs().child(format!("Model: {}", a.model)))
                            .child(
                                Button::new("discover-models")
                                    .label("Discover models")
                                    .disabled(self.proxy_locked(id))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.refresh_models(id, cx)
                                    })),
                            );
                        if let Some(catalog) = self.model_catalogs.get(&id) {
                            panel = panel.child(
                                div()
                                    .id("model-catalog")
                                    .max_h(px(180.))
                                    .overflow_y_scroll()
                                    .child(v_flex().gap_1().children(
                                        catalog.models.iter().enumerate().map(|(i, m)| {
                                            let model = m.id.clone();
                                            Button::new(SharedString::from(format!("model-{i}")))
                                                .label(format!(
                                                    "{}{}",
                                                    m.name,
                                                    if m.text_generation_advertised {
                                                        ""
                                                    } else {
                                                        " • unverified chat"
                                                    }
                                                ))
                                                .disabled(self.proxy_locked(id))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.select_model(id, model.clone(), cx)
                                                }))
                                        }),
                                    )),
                            );
                        }
                    }
                    if a.provider == Provider::Dot {
                        if self.dot_pane == DotPane::Settings {
                            panel = panel.child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!(
                                        "Profile: {} · room: {}",
                                        a.remote_profile.as_deref().unwrap_or("none"),
                                        a.remote_room.as_deref().unwrap_or("none")
                                    )),
                            );
                        }
                        if self.dot_pane == DotPane::Profiles {
                            panel = panel
                                .child(
                                    Button::new("list-dots").small()
                                        .label("Discover Dot profiles")
                                        .disabled(self.busy.contains_key(&id))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.refresh_dots(id, cx)
                                        })),
                                )
                                .child(Button::new("inspect-dot-primary").small()
                                    .label("Inspect primary Dot (read only)")
                                    .disabled(!self.primary_observation_allowed(id))
                                    .on_click(cx.listener(move|this,_,_,cx|this.inspect_dot_primary(id,cx))))
                                .when_some(self.dot_primary_observed.as_ref().filter(|(generation,observation)|self.primary_observation_current(*generation,observation)),|panel,(_,observed)|{
                                    use conclave::dot_primary::PrimaryStatus;
                                    let rendered=|value:String|value.clone().test_text(value);
                                    let card=match observed.status(){
                                        PrimaryStatus::Unavailable=>v_flex().gap_1().child(div().text_sm().child(rendered("No available primary Dot reported".into()))),
                                        PrimaryStatus::Available{name,profile,room,thread,thread_echoed,subject_hint}=>v_flex().gap_1()
                                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(rendered(format!("Observed primary: {name}"))))
                                            .child(div().text_xs().child(rendered(format!("Profile: {profile}"))))
                                            .child(div().text_xs().child(rendered(format!("Room: {room}"))))
                                            .child(div().text_xs().child(rendered(format!("Thread: {thread} ({})",if *thread_echoed{"echoed by profile"}else{"selection only; not echoed"}))))
                                            .child(div().text_xs().child(rendered(format!("DM participants verified. Local subject hint: {} (not an auth proof).",if *subject_hint==conclave::dot_room_proof::SubjectHint::Consistent{"consistent"}else{"unavailable"})))),
                                    };
                                    panel.child(card.id("dot-primary-observation").child(div().text_xs().text_color(cx.theme().muted_foreground).child(rendered("Observation only. Existing roster and selected Dot are unchanged.".into()))).test_support())
                                })
                                .when(self.group_management,|p|p.child(div().text_xs().child("Remote profile selection is pinned while grouped; leave the group before changing it.")))
                                .child(v_flex().gap_2().children(
                                    self.dots.get(&id).into_iter().flatten().map(|d| {
                                        // Primary is a remote roster property, not
                                        // the selected local route. Both exact IDs
                                        // must match before marking a selected row.
                                        let selected = a.remote_profile.as_deref() == Some(d.id.as_str())
                                            && a.remote_room.as_deref() == Some(d.room.as_str());
                                        let label = format!(
                                            "{}{}{}{}{}",
                                            d.name,
                                            if selected { " • selected" } else { "" },
                                            d.color.as_ref().map_or(String::new(), |c|format!(" • color: {c}")),
                                            if d.primary { " • primary" } else { "" },
                                            if d.paused == Some(true) {
                                                " • paused"
                                            } else {
                                                ""
                                            }
                                        );
                                        let elem = d.id.clone();
                                        let select=self.profile_switch_ui_pin(id,d,cx);
                                        let runtime=self.other_profile_runtime_row_pin(id,d);
                                        let nonselected=a.remote_profile.as_deref()!=Some(d.id.as_str())&&a.remote_room.as_deref()!=Some(d.room.as_str());
                                        let may_review_delete = self.dots.get(&id).is_some_and(|rows|rows.len()>1)
                                            && !d.primary && a.remote_profile.as_deref()!=Some(d.id.as_str());
                                        v_flex().id(SharedString::from(format!("dot-profile-row-{elem}"))).gap_1()
                                            .child(Button::new(SharedString::from(format!("dot-{elem}")))
                                                .label(label)
                                                .aria_selected(selected)
                                                .disabled(select.is_none())
                                                .when(select.is_none(),|button|button.tooltip(if selected {
                                                    "Currently selected local profile and room"
                                                } else {
                                                    "Finish drafts, attachment reviews and active observers before changing profiles"
                                                }))
                                                .on_click(cx.listener(move |this, _, w, cx| {
                                                    if let Some(pin)=select.as_ref(){this.set_dot(pin,w,cx)}
                                                })))
                                            .when(nonselected && !self.group_management,|row|row.child(
                                                Button::new(SharedString::from(format!("review-runtime-profile-{elem}"))).small().ghost().w_full()
                                                    .label(match d.paused{Some(true)=>"Review resume",Some(false)=>"Review pause",None=>"Pause state unknown"})
                                                    .accessibility_label(format!("{}: {}",d.name,match d.paused{Some(true)=>"Review resume",Some(false)=>"Review pause",None=>"Pause state unknown"}))
                                                    .disabled(runtime.is_none())
                                                    .when(d.paused.is_some()&&self.data.check_unpinned_profile_runtime(a,d).is_err(),|button|button.tooltip("Profile or room is locally pinned; use its selected runtime controls."))
                                                    .on_click(cx.listener(move|this,_,w,cx|if let Some(pin)=runtime.as_ref(){this.preview_other_profile_runtime(pin,w,cx)}))))
                                            .when(may_review_delete, |row| row.child(
                                                self.dot_delete_row_button(id,dot_delete_ui::DeleteUiRow::Profile(d.clone()),cx)
                                            ))
                                            .test_support()
                                    }),
                                ))
                                .child(v_flex().gap_1().children(self.observed_roomless_profiles(a).iter().map(|row|{
                                    let name = format!("{} • no room reported", row.name);
                                    v_flex().gap_1()
                                        .child(Button::new(SharedString::from(format!("roomless-dot-{}", row.id)))
                                            .small().disabled(true).label(name))
                                        .child(div().text_xs().text_color(cx.theme().muted_foreground)
                                            .child(format!("Profile: {}", row.id).test_text(format!("Profile: {}", row.id))))
                                        .when_some(row.status.as_ref(), |card,status|card.child(
                                            div().text_xs().text_color(cx.theme().muted_foreground)
                                                .child(format!("Reported status: {status}").test_text(format!("Reported status: {status}")))))
                                })))
                                .when_some(self.other_profile_runtime_draft.as_ref().filter(|draft|draft.account_id()==id&&self.other_profile_runtime_review_current()),|panel,draft|panel.child(self.other_profile_runtime_review_view(id,draft,cx)))
                                .when_some(self.dot_delete_review_panel(id,conclave::dot::DeleteKind::Profile,cx),|panel,review|panel.child(review))
                                .when(!self.observed_roomless_profiles(a).is_empty(), |panel|panel.child(div().text_xs().text_color(cx.theme().muted_foreground).child("Discover again to observe a room before reviewing profile creation.")))
                                .child(self.profile_create_panel(id,cx));
                        }
                        if self.dot_pane == DotPane::Chat {
                            panel = panel
                                .child(self.manual_history_button(id,manual_history::ManualHistoryAction::Verified,Button::new("dot-verified-history").small().label("Verify room & read recent history"),cx))
                                .child(self.older_history_button(id,cx))
                                .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Verified read checks the exact DM and both participant IDs; unknown actors block the whole page. Refresh, watch and live require verified participants. Celsius accepts only acknowledged topics."))
                                .child(div().text_xs().text_color(cx.theme().muted_foreground).child("One observer at a time; observations do not confirm a completed reply."))
                                .child(h_flex().gap_1()
                                    .children([DotLiveMode::Sse, DotLiveMode::Celsius].into_iter().map(|mode| {
                                        let active = self.dot_live.as_ref().is_some_and(|(target,_)|target.id==id && self.dot_live_mode==mode);
                                        let stopping = self.dot_live.as_ref().is_some_and(|(_,flag)|flag.load(Ordering::Acquire));
                                        let blocked = if active { stopping } else {
                                            self.dot_live.is_some() || self.proxy_locked(id) || self.vault_busy || a.remote_profile.is_none() || a.remote_room.is_none() || !self.credentials.contains(id)
                                            || (mode == DotLiveMode::Celsius && (a.proxy.is_some() || a.dot_account_id.is_some()))
                                        };
                                        Button::new(if mode==DotLiveMode::Sse {"dot-live"} else {"dot-celsius-live"})
                                            .small()
                                            .label(if active && stopping {"Stopping…"} else if active {
                                                if mode==DotLiveMode::Sse {"Stop SSE"} else {"Stop Celsius"}
                                            } else if mode==DotLiveMode::Sse {"Observe SSE"} else {"Observe Celsius"})
                                            .disabled(blocked)
                                            .on_click(cx.listener(move |this,_,_,cx| this.toggle_dot_live(id,mode,cx)))
                                    })))
                                .when(a.proxy.is_some() || a.dot_account_id.is_some(), |panel| panel.child(div().text_xs().child("Celsius unavailable for explicit workspace/proxy routes; no fallback.")))
                                .child(
                                    Button::new("dot-watch")
                                        .label(if self.dot_watch.as_ref().is_some_and(|w|w.account()==id) {"Stop auto-refresh"} else {"Start auto-refresh (read only)"})
                                        .disabled(self.dot_live.is_some() || (!self.dot_watch.as_ref().is_some_and(|w|w.account()==id) && self.proxy_locked(id)))
                                        .on_click(cx.listener(move |this, _, _, cx| this.toggle_dot_watch(id,cx))),
                                )
                                .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!(
                                    "Selected profile: {} • room: {}",
                                    a.remote_profile.as_deref().unwrap_or("none"),
                                    a.remote_room.as_deref().unwrap_or("none")
                                )))
                                .when_some(
                                    conclave::dot_history_cursor::latest_direct_after_anchor(&self.data,id),
                                    |panel, cursor| {
                                        panel.child(
                                            self.manual_history_button(id,manual_history::ManualHistoryAction::After(cursor),Button::new("dot-after")
                                                .label("Check after last live accepted message"),cx),
                                        )
                                    },
                                );
                        }
                        if self.dot_pane == DotPane::Settings {
                            panel = panel.child(
                                Button::new("local-auth-hints")
                                    .label(if self.dot_auth_hints_open {
                                        "Hide local credential hints"
                                    } else {
                                        "Inspect local credential hints"
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.dot_auth_hints_open = !this.dot_auth_hints_open;
                                        cx.notify();
                                    })),
                            );
                            if self.dot_auth_hints_open {
                                let key = self.credentials.get(id);
                                match conclave::dot_auth_status::inspect(
                                    a,
                                    key.as_ref().map(|s| s.as_str()),
                                    conclave::now_ms(),
                                ) {
                                    Ok(status) => {
                                        // Register the exact text actually rendered; test_support
                                        // is a no-op in production and supplies no alternative state.
                                        let observed = |text: String| text.clone().test_text(text);
                                        panel=panel.child(div().text_xs().child(observed(format!("Credential present: {} · token format: {:?}",status.credential_present,status.token_format))))
                                            .child(div().text_xs().child(observed(format!("Expiry hint: {:?} · workspace hint: {:?}",status.expiry_hint,status.workspace_hint))))
                                            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Unverified local payload hints only; signature, remote identity and authorization were not checked.".test_text("Unverified local payload hints only; signature, remote identity and authorization were not checked.")))
                                            .when_some(status.unverified_claims.display_name.as_ref(),|p,v|p.child(div().text_xs().child(observed(format!("Claimed name: {v}")))))
                                            .when_some(status.unverified_claims.email.as_ref(),|p,v|p.child(div().text_xs().child(observed(format!("Claimed email: {v}")))))
                                            .when_some(status.unverified_claims.plan_type.as_ref(),|p,v|p.child(div().text_xs().child(observed(format!("Claimed plan: {v}")))));
                                    }
                                    Err(_) => {
                                        panel = panel.child(
                                            div()
                                                .text_xs()
                                                .child("Local credential could not be inspected."),
                                        )
                                    }
                                }
                            }
                            panel = panel
                                .child(div().text_xs().child(format!(
                                    "ChatGPT workspace: {}",
                                    a.dot_account_id.as_deref().unwrap_or("default")
                                )))
                                .when(
                                    a.remote_profile.is_none() && a.remote_room.is_none(),
                                    |panel| {
                                        panel.child(Input::new(&self.dot_workspace_id)).child(
                                            Button::new("dot-workspace-save")
                                                .label(
                                                    "Save workspace route before profile selection",
                                                )
                                                .disabled(self.proxy_locked(id))
                                                .on_click(cx.listener(move |this, _, w, cx| {
                                                    this.save_dot_workspace(id, w, cx)
                                                })),
                                        )
                                    },
                                );
                        }
                        if matches!(self.dot_pane, DotPane::Media | DotPane::Library)
                            && self.data.require_direct_owner(id).is_ok()
                        {
                            panel = panel.when_some(
                                self.dot_saved_preview.as_ref().filter(|saved| {
                                    if saved.target != *a || saved.transient.as_ref().is_some_and(|pin|!self.remote_preview_current(pin)) { return false; }
                                    #[cfg(target_os = "linux")]
                                    if let conclave::download_preview::SavedPreview::Audio(audio) = &saved.snapshot {
                                        let pane=if self.dot_pane==DotPane::Media {conclave::download_preview::SavedMediaPane::Media} else {conclave::download_preview::SavedMediaPane::Library};
                                        return audio.matches_current(&self.data,&self.credentials,pane);
                                    }
                                    #[cfg(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64"))]
                                    if let conclave::download_preview::SavedPreview::Pdf(pdf) = &saved.snapshot {
                                        let pane = if self.dot_pane == DotPane::Media {conclave::download_preview::SavedPdfPane::Media} else {conclave::download_preview::SavedPdfPane::Library};
                                        return pdf.matches_current(&self.data, &self.credentials, pane);
                                    }
                                    true
                                }),
                                |panel, saved| {
                                    use conclave::download_preview::SavedPreview;
                                    let is_image=matches!(&saved.snapshot,SavedPreview::Image(_));
                                    let is_pdf=saved.snapshot.is_pdf();
                                    let is_audio=saved.snapshot.is_audio();
                                    let literal_only=saved.transient.as_ref().is_some_and(|pin|pin.literal_text_only());
                                    let is_markdown=!literal_only&&matches!(&saved.snapshot,SavedPreview::Text(text) if text.mime_type()=="text/markdown");
                                    let is_literal=matches!(&saved.snapshot,SavedPreview::Text(_))&&!is_markdown;
                                    let snapshot_id=saved.snapshot_id;
                                    let transient=saved.transient.is_some();
                                    panel
                                        .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).child(if transient {"In-memory preview (not saved)"} else if is_image {"Last saved image"} else if is_pdf {"Last saved PDF file"} else if is_audio {"Last saved WAV file"} else {"Last saved plaintext file"}))
                                        .child(div().text_xs().child(saved.snapshot.path().map(|p|p.display().to_string()).unwrap_or_else(||saved.transient.as_ref().map_or("In-memory file".into(),|pin|pin.title().to_owned()))))
                                        .child(div().text_xs().child(format!("Source SHA-256: {}",saved.snapshot.sha256())))
                                        .when_some(match &saved.snapshot {SavedPreview::Image(p)=>Some(p),_=>None}, |panel,image| {
                                            let (width,height)=image.dimensions();
                                            panel.child(div().text_xs().child(format!("{}×{} • {} • {} source bytes",width,height,image.mime_type(),image.source_bytes())))
                                                .child(div().text_xs().child(format!("Normalized preview PNG SHA-256: {}",image.preview_sha256())))
                                        })
                                        .when(!is_pdf&&!is_audio, |panel| panel.child(Button::new("dot-saved-preview-toggle")
                                            .label(if saved.visible {"Hide local preview"} else if transient {"Show in-memory preview"} else if is_image {"Show saved image preview"} else {"Preview exact saved text"})
                                            .on_click(cx.listener(move |this,_,_,cx| {
                                                if this.selection == Selection::Account(id)
                                                    && matches!(this.dot_pane,DotPane::Media|DotPane::Library)
                                                    && this.data.require_direct_owner(id).is_ok()
                                                    && this.dot_saved_preview.as_ref().is_some_and(|saved|saved.snapshot_id==snapshot_id&&saved.transient.as_ref().is_none_or(|pin|this.remote_preview_current(pin)))
                                                    && let Some(saved) = &mut this.dot_saved_preview
                                                    && this.data.account(id).is_ok_and(|a| a == &saved.target)
                                                {
                                                    saved.toggle();
                                                    cx.notify();
                                                }
                                            }))))
                                        .when(is_audio,|panel|panel.child(Button::new("dot-saved-audio-open")
                                            .label("Open saved WAV")
                                            .on_click(cx.listener(move|this,_,w,cx|this.open_saved_document(id,snapshot_id,w,cx)))))
                                        .when(is_pdf,|panel|panel.child(Button::new("dot-saved-pdf-open")
                                            .label(if transient {"Open in-memory PDF"} else {"Open saved PDF"})
                                            .on_click(cx.listener(move|this,_,w,cx|this.open_saved_document(id,snapshot_id,w,cx)))))
                                        .when(is_image,|panel|panel.child(Button::new("dot-saved-image-open")
                                            .label(if transient {"Open in-memory image viewer"} else {"Open saved image viewer"})
                                            .on_click(cx.listener(move|this,_,w,cx|this.open_saved_document(id,snapshot_id,w,cx)))))
                                        .when(is_literal,|panel|panel.child(Button::new("dot-saved-text-open")
                                            .label(if transient {"Open in-memory text document"} else {"Open saved text document"})
                                            .on_click(cx.listener(move|this,_,w,cx|this.open_saved_document(id,snapshot_id,w,cx)))))
                                        .when(is_markdown,|panel|panel.child(Button::new("dot-saved-document-open")
                                            .label(if transient {"Open in-memory Markdown document"} else {"Open saved Markdown document"})
                                            .on_click(cx.listener(move|this,_,w,cx|this.open_saved_document(id,snapshot_id,w,cx)))))
                                        .child(Button::new("dot-saved-preview-discard").label("Discard local preview").on_click(cx.listener(move|this,_,_,cx| {
                                            if this.dot_saved_preview.as_ref().is_some_and(|saved|saved.snapshot_id==snapshot_id){this.dot_saved_preview = None;}
                                            cx.notify();
                                        })))
                                        .when(saved.visible, |panel| match &saved.snapshot {
                                            SavedPreview::Text(text) => panel
                                                .child(div().text_xs().child(if transient {"Exact fetched snapshot; no file saved. Content is inert plain text."}else{"Exact snapshot saved earlier; not a reread of the current disk file. Content is inert plain text."}))
                                                .child(div().id("dot-saved-preview-body").h(px(124.)).flex_shrink_0().overflow_y_scroll().p_2().border_1().border_color(cx.theme().border).text_xs().child(text.text().to_owned())),
                                            SavedPreview::Image(_) => panel
                                                .child(div().text_xs().child("Local normalized PNG of the exact source bytes; no disk reread, remote image fetch, or upload."))
                                                .when_some(saved.image.as_ref(),|panel,image|panel.child(img(image.clone()).w_full().h(px(170.)).object_fit(ObjectFit::Contain))),
                                            #[cfg(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64"))]
                                            SavedPreview::Pdf(_) => panel,
                                            #[cfg(target_os = "linux")]
                                            SavedPreview::Audio(_) => panel,
                                        })
                                },
                            );
                        }
                        if self.dot_pane == DotPane::Media {
                            // Presence comes from the same bounded observed rows as the
                            // download actions, independent of transient authorization.
                            let projected =
                                conclave::dot_media_rows::observed_media_rows(&self.data, id);
                            let media_paint = media_paint_rows::MediaPaintRows::capture(
                                &self.data, id, &projected,
                            );
                            let conclave::dot_media_rows::MediaRows {
                                known: known_rows,
                                parts: part_rows,
                            } = projected;
                            let received_download_visible = !known_rows.is_empty()
                                || !part_rows.is_empty()
                                || self.room_file_save_active()
                                || self.account_file_save_active()
                                || self.history_part_review.is_some()
                                || self.history_part_worker.is_some()
                                || self.history_save_picker.is_some()
                                || self.library_url_review_dialog.is_some()
                                || self.library_url_worker.is_some();
                            panel=panel
                            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Attach generic raw files (direct Dot only)"))
                            .child({let chooser_pin=self.attachment_chooser_action_pin(id,cx); Button::new("dot-files-choose").label(if self.dot_picker_request.is_some() {"Choosing files…"} else if self.attachment_append_pin(id,cx).is_some() {"Add more files…"} else {"Choose files…"})
                                .tooltip(self.attachment_choose_reason(id,cx).unwrap_or("Choose exact local paths; no bytes read until review"))
                                .disabled(self.attachment_choose_reason(id,cx).is_some()||a.remote_profile.is_none()||a.remote_room.is_none()||self.data.require_direct_owner(id).is_err())
                                .on_click(cx.listener(move|this,_,w,cx|if let Some(pin)=chooser_pin.as_ref(){this.choose_attachment_action(id,pin,w,cx)}))})
                            .child(v_flex().gap_1()
                                .child(Button::new("dot-files-review").label("Review selected files").disabled(self.picked_image().is_some()||self.dot_picker_request.is_some()||self.picked_dot_files.as_ref().is_some_and(|p|p.paths.is_empty())||self.proxy_locked(id)||a.remote_profile.is_none()||a.remote_room.is_none()||self.data.require_direct_owner(id).is_err()||self.dot_image.is_some()).on_click(cx.listener(move|this,_,_,cx|this.prepare_dot_files(id,cx))))
                                .child({let picker_token=self.dot_picker_request; let revision=self.dot_files_selection_revision; let rows=self.dot_files_input.read(cx).value(); Button::new("dot-files-discard").label(if picker_token.is_some() {"Ignore chooser result"} else {"Discard file selection"}).tooltip(if picker_token.is_some() {"Ignore the response in Conclave; the system chooser may remain open."}else{"Discard all selected generic files"}).disabled(self.proxy_locked(id)||!self.nonimage_generic_files_pending(cx)).on_click(cx.listener(move|this,_,w,cx|if let Some(token)=picker_token{this.cancel_attachment_chooser(token,cx)}else if this.dot_picker_request.is_none()&&this.dot_files_selection_revision==revision&&this.dot_files_input.read(cx).value()==rows{this.discard_dot_files(w,cx)}))}))
                            .child(div().text_xs().text_color(cx.theme().muted_foreground).child("Up to 8 files · 16 MiB each · 32 MiB total. Raw files may contain private metadata. Review locally before upload; PNG/JPEG use sanitized preview. Caption from the composer is optional."))
                            .when_some(self.picked_dot_files.as_ref().filter(|p|!p.image),|p,picked|p.child(div().text_xs().child(if picked.paths.is_empty() {"Native selection invalidated. Discard it and choose again."} else {"Only chosen paths may be reviewed."})))
                            .child(self.attachment_metadata_controls(id,cx))
                            .when_some(self.dot_files.as_ref().filter(|d|d.prepared.target()==a), |panel,d| {
                                let current=d.matches(a,&self.workspace_root.read(cx).value(),&self.dot_files_input.read(cx).value(),&self.composer.read(cx).value());
                                panel.child(div().text_xs().font_weight(FontWeight::SEMIBOLD).child(format!("Review {} files • target {}",d.journal.files.len(),a.name)))
                                    .child(div().text_xs().child(format!("Profile: {} • Room: {} • Workspace: {}",d.journal.profile,d.journal.room,d.journal.workspace.as_deref().unwrap_or("default"))))
                                    .child(div().text_xs().child(format!("Endpoint: {} • Proxy: {}",a.base_url,a.proxy.as_deref().unwrap_or("direct"))))
                                    .child(div().id("dot-file-review-receipts").h(px(if d.journal.files.len()==1 {94.} else {184.})).flex_shrink_0().overflow_y_scroll().child(v_flex().gap_1().children(d.journal.files.iter().map(|f| {
                                        let metadata=format!("{} • {} • {} bytes",f.name,f.mime_type,f.bytes);
                                        let checksum=format!("SHA-256: {}",f.sha256);
                                        v_flex().gap_1()
                                            .child(div().text_xs().child(metadata.clone().test_text(metadata)))
                                            .child(div().text_xs().child(checksum.clone().test_text(checksum)))
                                    }))))
                                    .child(div().text_xs().child({
                                        let checksum=format!("Approval SHA-256: {}",d.journal.approval_sha256);
                                        checksum.clone().test_text(checksum)
                                    }))
                                    .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).child("Exact caption to send"))
                                    .child(div().id("dot-file-review-prompt").h(px(76.)).flex_shrink_0().overflow_y_scroll().border_1().border_color(cx.theme().border).p_1().text_xs().child({
                                        let display=if d.prompt.is_empty() {"No caption (files only)".to_owned()} else if d.prompt.trim().is_empty() {format!("Whitespace-only caption ({} bytes, kept verbatim)",d.prompt.len())} else {d.prompt.clone()};
                                        display.clone().test_text(display)
                                    }))
                                    .when(!current,|p|p.child(div().text_xs().child("Inputs changed; review again before sending.".test_text("Inputs changed; review again before sending."))))
                                    .child(div().text_xs().child("Default transport: Beeper room multipart."))
                                    .child(Button::new("dot-files-send").label(if d.prompt.is_empty() {"Send files only"} else {"Send files + caption"}).primary().disabled(!current||self.direct_dot_send_blocked(id)||self.dot_image.is_some()||self.picked_image().is_some()||!self.credentials.contains(id)).on_click(cx.listener(move|this,_,w,cx|this.send_dot_files(id,w,cx)))
                                    .child(self.signed_files_button(id,cx)))
                            })
                            .child(div().text_sm().child(if self.clipboard_image_present(){"Pasted PNG/JPEG image · local review"}else{"Attach a single local PNG/JPEG image"}))
                            .when_some(self.picked_image(), |p,picked| {
                                let revision=self.dot_image_source_revision;
                                let reviewed=self.dot_image.as_ref().map(|d|d.image.clone());
                                let label=picked.paths.first().map_or_else(||"Image grant invalidated; discard and choose again.".into(),|path|path.display().to_string());
                                p.child(v_flex().gap_1()
                                .child(div().id("dot-picker-image-path").text_xs().child(label.clone().test_text(label)).test_support())
                                .child(Button::new("dot-picker-image-discard").label("Discard chosen image").disabled(self.proxy_locked(id)).on_click(cx.listener(move|this,_,_,cx|{if this.image_discard_current(revision,reviewed.as_ref()){this.dot_image_source_revision=Id::new_v4();this.dot_image=None;this.picked_dot_files=None;this.status="Chosen image discarded; nothing uploaded.".into();cx.notify();}}))))
                            })
                            .when(self.picked_image().is_none()&&!self.clipboard_image_present(),|p|p.child(Input::new(&self.workspace_file)))
                            .when(!self.clipboard_image_present(),|p|p.child(
                                {let pin=self.image_prepare_pin(id,cx);
                                Button::new("dot-prepare-image")
                                    .label("Preview image locally")
                                    .disabled(pin.is_none() || self.proxy_locked(id))
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        if let Some(pin)=pin.as_ref(){this.prepare_dot_image(pin,w,cx);}
                                    }))},
                            ))
                            .when_some(
                                self.dot_image.as_ref().filter(|d| d.target == *a),
                                |panel, d| {
                                    let receipt = d.image.receipt();
                                    let revision=self.dot_image_source_revision;
                                    let reviewed=d.image.clone();
                                    let send_pin=self.image_send_pin(id,cx);
                                    panel
                                        .child(
                                            img(d.preview.clone())
                                                .w_full()
                                                .h(px(160.))
                                                .object_fit(ObjectFit::Contain),
                                        )
                                        .child(div().text_xs().child(format!(
                                            "{}×{} • {} bytes • normalized PNG",
                                            receipt.width, receipt.height, receipt.bytes
                                        )))
                                        .child(
                                            div()
                                                .text_xs()
                                                .child(format!("SHA-256: {}", receipt.sha256)),
                                        )
                                        .child({
                                            let caption=self.composer.read(cx).value();
                                            let display=if caption.is_empty() {"No caption (image only)".to_owned()} else if caption.trim().is_empty() {format!("Whitespace-only caption ({} bytes, kept verbatim)",caption.len())} else {caption.to_string()};
                                            div().id("dot-image-caption-review").max_h(px(76.)).flex_shrink_0().overflow_y_scroll().text_xs().child(display.clone().test_text(display)).test_support()
                                        })
                                        .when_some(send_pin.as_ref(),|p,pin|{
                                            let digest=format!("Approval SHA-256: {}",pin.approval.approval_sha256());
                                            p.child(div().id("dot-image-approval-digest").text_xs().child(digest.clone().test_text(digest)).test_support())
                                        })
                                        .when(send_pin.is_none(),|p|p.child(div().text_xs().child("Image source or review changed; review the current preview again before sending.")))
                                        .child(
                                            Button::new("dot-send-image")
                                                .label(if self.composer.read(cx).value().is_empty() {"Send reviewed image only"} else {"Send reviewed image + caption"})
                                                .primary()
                                                .disabled(send_pin.is_none()||self.direct_dot_send_blocked(id)||!self.credentials.contains(id))
                                                .tooltip("Send the reviewed image and exact optional caption")
                                                .on_click(cx.listener(move |this, _, w, cx| {
                                                    if let Some(pin)=send_pin.as_ref(){this.send_dot_image(pin,w,cx);}
                                                })),
                                        )
                                        .child(
                                            Button::new("dot-discard-image")
                                                .label("Discard image preview")
                                                .on_click(cx.listener(move|this, _, _, cx| {
                                                    if this.image_discard_current(revision,Some(&reviewed)) {
                                                        this.dot_image_source_revision=Id::new_v4();
                                                        this.dot_image = None;
                                                        cx.notify();
                                                    }
                                                })),
                                        )
                                },
                            )
                            .when(
                                self.dot_image.as_ref().is_some_and(|d| d.target != *a),
                                |panel| {
                                    let revision=self.dot_image_source_revision;
                                    let reviewed=self.dot_image.as_ref().map(|d|d.image.clone());
                                    panel.child(
                                        Button::new("dot-discard-other")
                                            .label("Discard preview for previous target")
                                            .on_click(cx.listener(move|this, _, _, cx| {
                                                if this.image_discard_current(revision,reviewed.as_ref()) {
                                                    this.dot_image_source_revision=Id::new_v4();
                                                    this.dot_image = None;
                                                    cx.notify();
                                                }
                                            })),
                                    )
                                },
                            )
                            .when(received_download_visible, |panel| panel
                            .child(div().id("dot-received-download-heading").text_sm().child("Download observed room attachments").test_support())
                            .child(div().text_xs().child("All Save actions use the system chooser. Review the exact source and new destination before downloading. No overwrite or auto-open."))
                            .child(div().id("dot-download-list").max_h(px(180.)).overflow_y_scroll().child(v_flex().gap_1().children(
                                known_rows.into_iter().enumerate().map(|(n,(remote,file,att,local_message))|{
                                    let alternative=conclave::dot::account_file_id(file).then(||self.account_file_save_button(id,(remote,file,att,local_message),media_paint.as_ref(),cx));
                                    let preview=self.room_file_preview_button(id,(remote,file,att,local_message),media_paint.as_ref(),cx);
                                    let history_alternative=self.history_file_save_button(id,local_message,remote,att,media_paint.as_ref(),cx);
                                    v_flex().gap_1()
                                        .child(self.room_file_save_button(n,id,(remote,file,att,local_message),media_paint.as_ref(),cx))
                                        .child(preview)
                                        .child(history_alternative)
                                        .when_some(alternative,|row,button|row.child(button))
                                })
                            )))
                            .child(self.history_part_buttons(id,part_rows,media_paint.as_ref(),cx))
                            );
                        }
                        if self.dot_pane == DotPane::Runtime {
                            panel = panel.child(self.selected_runtime_panel(id, cx));
                        }
                        if self.dot_pane == DotPane::Library {
                            let url_paint = self.library_url_paint_scope(id);
                            let preview_paint = self.library_preview_paint_scope(id);
                            let roster =
                                self.dot_library_observed.as_ref().filter(|r| r.matches(a));
                            panel=panel
                            .child(h_flex().gap_2().items_center()
                                .child(v_flex().flex_1().min_w_0().gap_0()
                                    .child(div().text_sm().font_weight(FontWeight::MEDIUM).child("Account Pages and Files"))
                                    .when_some(roster,|p,r|p.child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("{} nodes • more: {}",r.items.len(),r.has_more)))))
                                .child(Button::new("dot-library-read").small().ghost().w(rems(2.)).h(rems(2.)).icon(gpui_kit::assets::IconName::RefreshCw)
                                    .accessibility_label("Refresh account library").tooltip("Refresh account library").disabled(self.proxy_locked(id)).on_click(cx.listener(move|this,_,_,cx|this.read_dot_library(id,cx)))))
                            .child(div().text_xs().child("Library is workspace-wide, not restricted to the selected Dot room."))
                            .child(self.page_create_panel(id,cx))
                            .when_some(roster,|panel,roster|panel
                                .child(div().text_xs().text_color(cx.theme().muted_foreground).child("File actions review the exact node."))
                                .child(div().id("dot-library-nodes").max_h(px(340.)).overflow_y_scroll().test_support().child(v_flex().children(roster.items.iter().enumerate().map(|(index,node)|{
                                    let metadata=format!("{} • {}",node.kind.as_deref().unwrap_or("unknown"),node.id);
                                    let full_label=format!("{} • {}",node.title,metadata);
                                    let tooltip=full_label.clone();
                                    v_flex()
                                        .when(index>0,|list|list.child(gpui_kit::component::separator::Separator::horizontal().h(px(1.))))
                                        .child(h_flex().id(SharedString::from(format!("dot-library-node-{}",node.id))).w_full().min_w_0().gap_2().py_1().items_center().test_support()
                                            .child(v_flex().id(SharedString::from(format!("dot-library-node-info-{}",node.id))).role(gpui_kit::Role::Group).aria_label(full_label).flex_1().min_w_0().gap_0()
                                                .tooltip(move|window,app|gpui_kit::component::tooltip::Tooltip::new(tooltip.clone()).build(window,app)).test_support()
                                                .child(div().w_full().min_w_0().truncate().text_sm().font_weight(FontWeight::MEDIUM).child(node.title.clone().test_text(node.title.clone())))
                                                .child(div().w_full().min_w_0().truncate().text_xs().text_color(cx.theme().muted_foreground).child(metadata.clone().test_text(metadata))))
                                            .when(node.file_id.is_some(),|row|row.child(h_flex().gap_1().flex_shrink_0()
                                                .child(self.library_file_preview_button(node,preview_paint.as_ref(),cx))
                                                .child(self.library_url_save_button(node,url_paint.as_ref(),cx))))
                                            .when(node.url_only_downloadable&&node.file_id.is_none(),|row|row.child(h_flex().gap_1().flex_shrink_0()
                                                .child(self.library_url_preview_button(node,preview_paint.as_ref(),cx))
                                                .child(self.library_url_save_button(node,url_paint.as_ref(),cx))))
                                            .when(node.file_id.is_none()&&node.kind.as_deref().is_none_or(|k|matches!(k,"page"|"document"|"spatial")),|row|{
                                                row.child(self.dot_delete_row_button(id,dot_delete_ui::DeleteUiRow::Page(node.clone()),cx).flex_shrink_0())
                                            }))
                                })))))
                            .when_some(self.dot_delete_review_panel(id,conclave::dot::DeleteKind::Page,cx),|panel,review|panel.child(review));
                        }
                        if self.dot_pane == DotPane::Usage {
                            let disabled = self.proxy_locked(id)
                                || self.vault_busy
                                || a.proxy.is_some()
                                || a.dot_account_id.is_some()
                                || !self.credentials.contains(id);
                            panel = panel
                                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Account usage and model roster"))
                                .child(div().text_xs().child("Read-only account observations. Refresh manually; listings do not confirm model access."))
                                .when(a.proxy.is_some() || a.dot_account_id.is_some(), |panel| panel.child(div().text_xs().child("Explicit workspace/proxy app-server routing is unsupported; no direct fallback.")))
                                .child(Button::new("dot-usage-limits-read").label("Read rate limits").disabled(disabled).on_click(cx.listener(move |this, _, _, cx| this.read_dot_usage(id, DotUsageRead::Limits, cx))))
                                .when_some(self.dot_usage_limits.as_ref().filter(|(target, _)| target == a).map(|(_, limits)| limits).or_else(|| self.workspace_quota.limits(&self.data, &self.credentials, id)), |panel, limits| panel
                                    .child(div().text_xs().child(format!("Reported plan: {}", limits.plan_type.as_deref().unwrap_or("unknown"))))
                                    .children([("Primary", limits.primary.as_ref()), ("Secondary", limits.secondary.as_ref())].into_iter().map(|(label, window)| {
                                        let used = window.and_then(|w| w.used_percent).map_or("unknown".into(), |n| format!("{n}%"));
                                        let reset = window.and_then(|w| w.resets_at).map_or("unknown".into(), |n| n.to_string());
                                        div().text_xs().child(format!("{label}: {used} used • reset timestamp (raw): {reset}"))
                                    })))
                                .child(Button::new("dot-usage-models-read").label("Read model roster").disabled(disabled).on_click(cx.listener(move |this, _, _, cx| this.read_dot_usage(id, DotUsageRead::Models, cx))))
                                .when_some(self.dot_usage_models.as_ref().filter(|(target, _)| target == a), |panel, (_, roster)| panel
                                    .child(div().text_xs().child(format!("{} models on first page • {}", roster.models.len(), if roster.more_available {"more pages reported; not fetched"} else {"no further page reported"})))
                                    .child(div().id("dot-usage-roster").h(px(240.)).flex_shrink_0().overflow_y_scroll().child(v_flex().gap_1().children(roster.models.iter().map(|m| {
                                        v_flex().gap_1().child(div().text_sm().child(m.display_name.clone()))
                                            .child(div().text_xs().child(format!("{} • {}{}{}", m.model, m.id, if m.hidden {" • hidden"} else {""}, if m.is_default {" • default"} else {""})))
                                            .when_some(m.description.as_ref(),|p,desc|p.child(div().text_xs().child(desc.clone())))
                                            .when_some(m.default_reasoning_effort.as_ref(),|p,e|p.child(div().text_xs().child(format!("Reported default effort: {e} (not selected)"))))
                                            .when_some(m.input_modalities.as_ref(),|p,modalities|p.child(div().text_xs().child(format!("Reported modalities: {}",modalities.join(", ")))))
                                            .when_some(m.service_tiers.as_ref(),|p,tiers|p.child(div().text_xs().child(format!("Reported service tiers: {}",tiers.iter().map(|tier|tier.name.as_str()).collect::<Vec<_>>().join(", ")))))
                                            .when_some(m.supported_reasoning_efforts.as_ref(),|p,efforts|p.children(efforts.iter().map(|e|{
                                                let row=m.id.clone();
                                                let effort=e.reasoning_effort.clone();
                                                let label=format!("Use {} • {}",m.display_name,effort);
                                                let choice=self.native_catalog_choice(id,&row,&effort);
                                                v_flex().gap_1().child(div().text_xs().child(e.description.clone()))
                                                .child(Button::new(SharedString::from(format!("native-model-{}-{}",row,effort))).small().label(label).disabled(choice.is_none()).on_click(cx.listener(move|this,_,w,cx|if let Some(choice)=choice.as_ref(){this.native_apply_catalog_selection(choice,w,cx)})))
                                            })))
                                    })))));
                        }
                        if self.dot_pane == DotPane::Goals {
                            panel=panel                                .child(div().text_xs().child("Global ChatGPT memory (whole account/workspace, not selected Dot). Explicit read; only count displayed. No automatic import or storage."))
                                .child(Button::new("dot-memory-count").small().label("Read memories and show count").disabled(self.proxy_locked(id)).on_click(cx.listener(move|this,_,_,cx|this.read_dot_memory_count(id,cx))))
                                .when(!self.group_management, |panel| panel.child(self.memory_organize_panel(id,cx)))
                                .child(div().text_xs().child("Private fast snapshot: account-wide global memories, exact selected root goal only on supported route, recent local room text cache. Explicit local Markdown export only, never import/send/overwrite."))
                                .child(self.memory_snapshot_path_field(id,cx))
                                .child({
                                    let intent=self.fast_memory_intent(id,cx);
                                    Button::new("dot-memory-snapshot").label("Export private snapshot to new .md").disabled(self.proxy_locked(id)||intent.is_none()||self.memory_snapshot_choice_pending())
                                        .on_click(cx.listener(move|this,_,w,cx|if let Some(intent)=intent.as_ref(){this.export_dot_memory_snapshot(intent,w,cx)}))
                                })
                                .child(self.verified_memory_export_panel(id,cx))
                                .child(self.local_dot_memory_draft_panel(id,cx))
;

                            panel = panel
                                .child(div().text_sm().child("Dot threads and active goal"))
                                .child(
                                    Button::new("dot-threads-read")
                                        .label("Read threads")
                                        .disabled(
                                            self.proxy_locked(id) || a.remote_profile.is_none(),
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.read_dot_threads(id, cx)
                                        })),
                                )
                                .when_some(
                                    self.dot_threads_observed
                                        .as_ref()
                                        .filter(|(target, _)| target == a),
                                    |panel, (_, roster)| {
                                        panel
                                            .child(div().text_xs().child(format!(
                                                    "Active root: {}",
                                                    roster
                                                        .active_root_thread
                                                        .as_deref()
                                                        .unwrap_or("unknown")
                                                )))
                                            .child(
                                                div()
                                                    .id("dot-thread-roster")
                                                    .max_h(px(160.))
                                                    .overflow_y_scroll()
                                                    .child(v_flex().gap_1().children(
                                                        roster.items.iter().map(|thread| {
                                                            div().text_xs().child(format!(
                                                                "{} • {}",
                                                                thread.title, thread.id
                                                            ))
                                                        }),
                                                    )),
                                            )
                                    },
                                )
                                .child(self.goal_editor_panel(id, cx));
                        }
                    }
                    if !self.group_management && a.provider == Provider::Hermes {
                        panel = panel
                            .child(
                                Button::new("list-hermes")
                                    .label("List native sessions")
                                    .disabled(self.busy.contains_key(&id))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.hermes_sessions(id, false, cx)
                                    })),
                            )
                            .child(
                                Button::new("create-hermes")
                                    .label("New native session")
                                    .disabled(self.busy.contains_key(&id))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.hermes_sessions(id, true, cx)
                                    })),
                            )
                            .child(
                                Button::new("refresh-hermes")
                                    .label("Refresh selected session")
                                    .disabled(
                                        self.busy.contains_key(&id) || a.hermes_session.is_none(),
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.refresh_history(id, cx)
                                    })),
                            )
                            .child(
                                v_flex().gap_1().children(
                                    self.hermes_sessions
                                        .get(&id)
                                        .into_iter()
                                        .flatten()
                                        .cloned()
                                        .map(|session| {
                                            let label = session.title.clone();
                                            Button::new(SharedString::from(format!(
                                                "hermes-session-{}",
                                                session.id
                                            )))
                                            .label(label)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.select_hermes(id, session.clone(), cx)
                                            }))
                                        }),
                                ),
                            );
                        if let Some(approvals) = self.approvals.get(&id) {
                            for approval in approvals.values() {
                                let request = approval.request_id.clone();
                                let deny_request = request.clone();
                                let pending = self.approving.contains(&(id, request.clone()));
                                panel = panel.child(
                                    v_flex()
                                        .border_1()
                                        .border_color(cx.theme().primary)
                                        .rounded_md()
                                        .p_3()
                                        .gap_2()
                                        .child(
                                            div()
                                                .font_weight(FontWeight::BOLD)
                                                .child("Approval required"),
                                        )
                                        .child(div().text_sm().child(approval.detail.clone()))
                                        .child(
                                            h_flex()
                                                .gap_1()
                                                .child(
                                                    Button::new(SharedString::from(format!(
                                                        "allow-{request}"
                                                    )))
                                                    .primary()
                                                    .label("Allow once")
                                                    .disabled(pending)
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.decide_hermes(
                                                            id,
                                                            request.clone(),
                                                            true,
                                                            cx,
                                                        )
                                                    })),
                                                )
                                                .child(
                                                    Button::new(SharedString::from(format!(
                                                        "deny-{deny_request}"
                                                    )))
                                                    .label("Deny")
                                                    .disabled(pending)
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        this.decide_hermes(
                                                            id,
                                                            deny_request.clone(),
                                                            false,
                                                            cx,
                                                        )
                                                    })),
                                                ),
                                        ),
                                );
                            }
                        }
                    }
                    if !self.group_management && a.provider == Provider::Hark {
                        panel = panel
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(
                                        "Enter your own Hark Cookie header; no browser extraction.",
                                    ),
                            )
                            .child(
                                Button::new("list-hark")
                                    .label("List Hark projects")
                                    .disabled(self.busy.contains_key(&id))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.hark_projects(id, false, cx)
                                    })),
                            )
                            .child(
                                Button::new("create-hark")
                                    .label("New project")
                                    .disabled(self.busy.contains_key(&id))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.hark_projects(id, true, cx)
                                    })),
                            )
                            .child(
                                Button::new("refresh-hark")
                                    .label("Refresh project history")
                                    .disabled(
                                        self.busy.contains_key(&id) || a.hark_project.is_none(),
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.refresh_history(id, cx)
                                    })),
                            )
                            .child(
                                v_flex().gap_1().children(
                                    self.hark_projects
                                        .get(&id)
                                        .into_iter()
                                        .flatten()
                                        .cloned()
                                        .map(|project| {
                                            let label = project.title.clone();
                                            Button::new(SharedString::from(format!(
                                                "hark-project-{}",
                                                project.id
                                            )))
                                            .label(label)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.select_hark(id, project.clone(), cx)
                                            }))
                                        }),
                                ),
                            );
                    }
                    if !self.group_management && a.provider == Provider::GeminiWeb {
                        panel=panel.child(div().text_xs().text_color(cx.theme().muted_foreground).child("Experimental Gemini Web • own credential JSON {cookie, at, build_label, session_id, auth_user}; explicit values only"))
                            .child(Button::new("gemweb-list").label("Discover Gemini Web conversations").disabled(self.proxy_locked(id)).on_click(cx.listener(move |this,_,_,cx|this.discover_gemweb(id,cx))))
                            .child(Button::new("gemweb-history").label("Refresh selected conversation").disabled(self.proxy_locked(id)||a.gemini_web_conversation.is_none()).on_click(cx.listener(move |this,_,_,cx|this.refresh_history(id,cx))))
                            .child(v_flex().gap_1().children(self.gemweb_conversations.get(&id).into_iter().flatten().cloned().enumerate().map(|(i,row)|{
                                Button::new(SharedString::from(format!("gemweb-{i}"))).label(row.title.clone()).disabled(self.proxy_locked(id)).on_click(cx.listener(move |this,_,_,cx|this.select_gemweb(id,row.clone(),cx)))
                            })));
                    }
                    if !self.group_management && a.provider == Provider::Antigravity {
                        panel=panel.child(div().text_xs().text_color(cx.theme().muted_foreground).child("Experimental Antigravity • credential JSON {cookie, api_key, auth_user}; provide your own authorized key"))
                            .child(Button::new("agy-list").label("Discover Antigravity conversations").disabled(self.proxy_locked(id)).on_click(cx.listener(move |this,_,_,cx|this.discover_agy(id,cx))))
                            .child(Button::new("agy-history").label("Refresh selected conversation").disabled(self.proxy_locked(id)||a.antigravity_conversation.is_none()).on_click(cx.listener(move |this,_,_,cx|this.refresh_history(id,cx))))
                            .child(v_flex().gap_1().children(self.agy_conversations.get(&id).into_iter().flatten().cloned().enumerate().map(|(i,row)|{
                                Button::new(SharedString::from(format!("agy-{i}"))).label(row.title.clone()).disabled(self.proxy_locked(id)).on_click(cx.listener(move |this,_,_,cx|this.select_agy(id,row.clone(),cx)))
                            })));
                    }
                    if !self.group_management && a.provider == Provider::Orca {
                        panel = panel
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child("Orca local CLI • selected executable, no shell"),
                            )
                            .child(
                                Button::new("orca-bots")
                                    .label("Discover local Orca bots")
                                    .disabled(self.proxy_locked(id))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.discover_orca(id, None, cx)
                                    })),
                            )
                            .child(
                                v_flex().gap_1().children(
                                    self.orca_bots
                                        .get(&id)
                                        .into_iter()
                                        .flatten()
                                        .cloned()
                                        .enumerate()
                                        .map(|(i, bot)| {
                                            Button::new(SharedString::from(format!("orca-bot-{i}")))
                                                .label(bot.clone())
                                                .disabled(self.proxy_locked(id))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.discover_orca(id, Some(bot.clone()), cx)
                                                }))
                                        }),
                                ),
                            )
                            .child(
                                v_flex().gap_1().children(
                                    self.orca_chats
                                        .get(&id)
                                        .into_iter()
                                        .flatten()
                                        .cloned()
                                        .enumerate()
                                        .map(|(i, chat)| {
                                            Button::new(SharedString::from(format!(
                                                "orca-chat-{i}"
                                            )))
                                            .label(chat.title.clone())
                                            .disabled(self.proxy_locked(id))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.select_orca(id, chat.clone(), cx)
                                            }))
                                        }),
                                ),
                            )
                            .child(
                                Button::new("orca-read")
                                    .label("Read selected chat snapshot")
                                    .disabled(self.proxy_locked(id) || a.orca_session.is_none())
                                    .on_click(
                                        cx.listener(move |this, _, _, cx| this.read_orca(id, cx)),
                                    ),
                            )
                            .child(
                                div()
                                    .id("orca-transcript")
                                    .max_h(px(240.))
                                    .overflow_y_scroll()
                                    .child(v_flex().gap_1().children(
                                        self.orca_transcripts.get(&id).into_iter().flatten().map(
                                            |m| {
                                                div()
                                                    .text_xs()
                                                    .child(format!("{:?}: {}", m.role, m.text))
                                            },
                                        ),
                                    )),
                            );
                    }
                    if !self.group_management && a.provider == Provider::Cue {
                        panel = panel
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child("Cue REST v2 • explicit Manus API key"),
                            )
                            .child(
                                Button::new("list-cue")
                                    .label("Discover Cue agents")
                                    .disabled(self.proxy_locked(id))
                                    .on_click(
                                        cx.listener(move |this, _, _, cx| {
                                            this.discover_cue(id, cx)
                                        }),
                                    ),
                            )
                            .child(
                                Button::new("refresh-cue")
                                    .label("Refresh Cue transcript")
                                    .disabled(self.proxy_locked(id) || a.cue_task.is_none())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.refresh_history(id, cx)
                                    })),
                            )
                            .child(
                                Button::new("stop-cue-remote")
                                    .label("Stop selected remote Cue task")
                                    .disabled(self.proxy_locked(id) || a.cue_task.is_none())
                                    .on_click(
                                        cx.listener(move |this, _, _, cx| this.stop_cue(id, cx)),
                                    ),
                            )
                            .child(
                                v_flex().gap_1().children(
                                    self.cue_agents
                                        .get(&id)
                                        .into_iter()
                                        .flatten()
                                        .cloned()
                                        .enumerate()
                                        .map(|(index, agent)| {
                                            let label = agent.name.clone();
                                            Button::new(SharedString::from(format!(
                                                "cue-agent-{index}"
                                            )))
                                            .label(label)
                                            .disabled(self.proxy_locked(id))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.select_cue(id, agent.clone(), cx)
                                            }))
                                        }),
                                ),
                            );
                    }
                    if !self.group_management && a.provider == Provider::DsBot {
                        panel = panel
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(
                                        "DS Bot Channel • explicit Cookie for configured origin",
                                    ),
                            )
                            .child(
                                Button::new("list-ds")
                                    .label("Discover DS Bot targets")
                                    .disabled(self.proxy_locked(id))
                                    .on_click(
                                        cx.listener(move |this, _, _, cx| this.discover_ds(id, cx)),
                                    ),
                            )
                            .child(
                                Button::new("refresh-ds")
                                    .label("Refresh DS Bot history")
                                    .disabled(self.proxy_locked(id) || a.ds_target.is_none())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.refresh_history(id, cx)
                                    })),
                            )
                            .child(
                                v_flex().gap_1().children(
                                    self.ds_targets
                                        .get(&id)
                                        .into_iter()
                                        .flatten()
                                        .cloned()
                                        .enumerate()
                                        .map(|(index, target)| {
                                            let label =
                                                format!("{:?}: {}", target.kind, target.name);
                                            Button::new(SharedString::from(format!(
                                                "ds-target-{index}"
                                            )))
                                            .label(label)
                                            .disabled(self.proxy_locked(id))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.select_ds(id, target.clone(), cx)
                                            }))
                                        }),
                                ),
                            );
                    }
                    if !self.group_management && a.provider == Provider::GrokBot {
                        panel = panel
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child("Experimental ConnectRPC • explicit access token"),
                            )
                            .child(
                                Button::new("list-grok")
                                    .label("Discover Grok Bot agents")
                                    .disabled(self.busy.contains_key(&id))
                                    .on_click(
                                        cx.listener(move |this, _, _, cx| this.grok_agents(id, cx)),
                                    ),
                            )
                            .child(
                                Button::new("refresh-grok")
                                    .label("Refresh transcript")
                                    .disabled(self.busy.contains_key(&id) || a.grok_agent.is_none())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.refresh_history(id, cx)
                                    })),
                            )
                            .child(
                                v_flex().gap_1().children(
                                    self.grok_agents
                                        .get(&id)
                                        .into_iter()
                                        .flatten()
                                        .cloned()
                                        .map(|agent| {
                                            let label = agent.name.clone();
                                            Button::new(SharedString::from(format!(
                                                "grok-agent-{}",
                                                agent.id
                                            )))
                                            .label(label)
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.select_grok(id, agent.clone(), cx)
                                            }))
                                        }),
                                ),
                            );
                    }
                }
            }
            Selection::Room(id) => {
                if let Some(r) = self.data.rooms.iter().find(|r| r.id == id) {
                    panel = self.room_dispatch_panel(r, panel, cx);
                    panel = self.room_members_panel(r, panel, cx);
                }
            }
            Selection::Workspace
            | Selection::LiveRuns
            | Selection::Mcp
            | Selection::Search
            | Selection::Schedules
            | Selection::Slack => {
                panel=panel.child(div().text_sm().child("Security boundary")).child(div().text_xs().text_color(cx.theme().muted_foreground).child("No automatic login or credential scraping. No hidden background dispatch. Unsupported adapters fail closed. Credentials are session-only."));
            }
        }
        panel
    }
}
impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.avatar_cache.sync(&self.data);
        self.invalidate_account_photo(window, cx);
        self.reconcile_account_notes(window, cx);
        self.reconcile_account_facts(window, cx);
        self.reconcile_goal_editor_scope();
        self.reconcile_page_editor_scope();
        self.reconcile_profile_create_scope();
        self.reconcile_other_profile_runtime_scope();
        self.reconcile_selected_runtime_scope();
        self.sync_quick_brief(window, cx);
        self.reconcile_schedule_name_edit();
        self.reconcile_verified_memory_path(cx);
        self.invalidate_native_completion_watch(cx);
        self.reconcile_live_bell();
        self.reconcile_live_activity();
        self.reconcile_group_bell();
        self.invalidate_native_tool_roster(cx);
        self.invalidate_dot_delete_review();
        self.invalidate_paused_schedule_run_review();
        if !self.workspace_artifacts || !self.artifact_route_ok() {
            if self.artifact_open.is_some() || self.artifact_final_target.is_some() {
                self.clear_artifact_source();
            }
        } else if self
            .artifact_open
            .as_ref()
            .is_some_and(|key| conclave::artifact_gallery::resolve(&self.data, key).is_none())
        {
            self.clear_artifact_source();
            self.status = "Artifact source changed; review the gallery again.".into();
        }
        if self
            .artifact_final_target
            .as_ref()
            .is_some_and(|key| !self.artifact_final_target_ok(key))
        {
            self.reset_artifact_final();
        }
        if self.other_profile_runtime_draft.is_some()
            && !self.other_profile_runtime_review_current()
        {
            self.clear_other_profile_runtime_review();
        }
        let primary_stale =
            self.dot_primary_observed
                .as_ref()
                .is_some_and(|(generation, observation)| {
                    !self.primary_observation_current(*generation, observation)
                })
                || self
                    .dot_primary_pending
                    .as_ref()
                    .is_some_and(|(a, generation, _)| {
                        !self.other_profile_runtime_route(a.id)
                            || self.data.account(a.id).ok() != Some(a)
                            || self.credentials.generation(a.id) != Some(*generation)
                    });
        if primary_stale {
            self.clear_primary_observation();
        }

        if self
            .schedule_calendar
            .as_ref()
            .is_some_and(|helper| !helper.route_matches(self))
        {
            self.schedule_calendar = None;
        }
        let workbench_narrow = window.viewport_size().width < px(1200.);
        self.direct_reader_compact = workbench_narrow;
        self.invalidate_direct_reader(window, cx);
        // The memory editor is intentionally ephemeral. Clear it whenever
        // the exact direct owner/pane is gone, including alternate navigation.
        self.reconcile_sealed_memory_render(window, cx);
        let memory_edit_has_state = self.sealed_memory.has_scope(cx)
            || self.local_memory_editor.pending()
            || self.dot_memory_edit_feedback.is_some()
            || self.dot_memory_source_review.is_some()
            || self.dot_memory_draft_origin.is_some()
            || self.dot_memory_save_review.is_some()
            || !self.dot_memory_source_path.read(cx).value().is_empty()
            || !self.dot_memory_edit_text.read(cx).value().is_empty()
            || !self.dot_memory_draft_path.read(cx).value().is_empty();
        let memory_edit_valid = match self.selection {
            Selection::Account(id) => {
                self.dot_memory_edit_route(id)
                    && self
                        .dot_memory_source_review
                        .as_ref()
                        .is_none_or(|r| r.matches(&self.data, id))
                    && self
                        .dot_memory_draft_origin
                        .as_ref()
                        .is_none_or(|r| r.matches(&self.data, id))
            }
            _ => false,
        };
        if memory_edit_has_state && !memory_edit_valid {
            self.clear_dot_memory_edit(window, cx);
        }

        self.invalidate_memory_migration(window, cx);
        self.invalidate_remote_preview_scope(window, cx);
        self.invalidate_direct_task_scope(window, cx);
        self.invalidate_direct_option_scope(window, cx);
        self.invalidate_saved_document(window, cx);
        self.invalidate_selected_export(window, cx);
        self.invalidate_library_url_scope(window, cx);
        self.invalidate_account_file_scope(window, cx);
        self.invalidate_group_text_reference(window, cx);
        self.invalidate_mixed_attachment(window, cx);
        self.invalidate_reply_files(window, cx);
        self.invalidate_signed_files(window, cx);
        if self.group_forward.as_ref().is_some_and(|review| {
            self.data
                .dot_group_message_deleted_at(review.draft().room(), review.draft().source().id)
                .is_some()
        }) {
            self.group_forward = None;
            self.status = "Remote contribution deleted. Forward review discarded.".into();
        }
        if self
            .html_export_review
            .as_ref()
            .is_some_and(|r| !r.matches_deletion_state(&self.data))
        {
            self.html_export_review = None;
            self.status = "Remote deletion changed the transcript. Review export again.".into();
        }
        if self
            .json_export_review
            .as_ref()
            .is_some_and(|r| !r.matches_deletion_state(&self.data))
        {
            self.json_export_review = None;
            self.status = "Remote deletion changed the transcript. Review export again.".into();
        }
        if self
            .search_results
            .hits
            .iter()
            .any(|hit| conclave::search::resolve(&self.data, &hit.source, hit.message).is_none())
        {
            self.search_results = Default::default();
            self.search_open = None;
        }
        self.sync_virtual_direct(window, cx);
        self.reconcile_tail_badge(window, cx);
        self.prune_direct_articles(cx);
        self.invalidate_direct_reader(window, cx);
        self.invalidate_selected_export(window, cx);
        if self
            .prompt_fill
            .as_ref()
            .is_some_and(|fill| !self.prompt_fill_scope_ok(fill, cx))
        {
            self.prompt_fill = None;
        }
        let inactive_selected_account = match self.selection {
            Selection::Account(id) => self
                .data
                .active_account(
                    id,
                    if self.group_management {
                        conclave::active_route::RouteUse::Management
                    } else {
                        conclave::active_route::RouteUse::Direct
                    },
                )
                .is_err(),
            _ => false,
        };
        // All model/view reconciliations above are finished. Group viewport
        // sync has no App/Context and changes only local scroll/projection
        // state; the frame-local matches stay exact for the immutable chat
        // and Find panel composed immediately below.
        let group_find_paint = self.sync_group_find(cx);
        self.sync_virtual_group();
        self.invalidate_group_links(window, cx);
        self.invalidate_unsent_edit(window, cx);
        self.reconcile_mention_keyboard(window, cx);
        self.reconcile_slash_keyboard(window, cx);
        let center = if self.app_settings_open {
            self.app_settings_view(workbench_narrow, cx)
                .into_any_element()
        } else if self.room_creating {
            self.room_form(cx).into_any_element()
        } else if inactive_selected_account {
            v_flex()
                .id("inactive-account-route")
                .p_5()
                .gap_2()
                .size_full()
                .child(
                    div()
                        .text_xl()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("No active conversation route"),
                )
                .child(div().text_sm().child(
                    "This account is unavailable for active chat. Its local records are preserved.",
                ))
                .test_support()
                .into_any_element()
        } else if self.group_management {
            let account = match self.selection {
                Selection::Account(id) => Some(id),
                _ => None,
            };
            let label = account
                .and_then(|id| self.data.account(id).ok())
                .map(|a| a.name.clone())
                .unwrap_or_default();
            let room = account.and_then(|id| match self.data.room_owner(id) {
                Ok(conclave::room_ownership::RoomOwner::Group(room)) => Some(room),
                _ => None,
            });
            v_flex().p_8().gap_4().size_full()
                .child(div().text_2xl().font_weight(FontWeight::BOLD).child(format!("Manage {label}")))
                .child(div().text_sm().child("This bot belongs to a group. The workbench contains settings only; no separate direct conversation or send action."))
                .when_some(room,|p,room|p.child(Button::new("return-to-owned-group").label("Return to group chat").on_click(cx.listener(move|this,_,w,cx|this.navigate(Selection::Room(room),w,cx)))))
                .into_any_element()
        } else {
            match self.selection {
                Selection::Workspace => self.dashboard(workbench_narrow, cx).into_any_element(),
                Selection::LiveRuns => self.live_runs_view(cx).into_any_element(),
                Selection::Mcp => self.mcp_view(cx).into_any_element(),
                Selection::Search => self.search_view(cx).into_any_element(),
                Selection::Schedules => self.schedules_view(cx).into_any_element(),
                Selection::Slack => self.slack_view(cx).into_any_element(),
                Selection::Account(id) => match self.data.account(id) {
                    Ok(a) if a.provider == Provider::Dot && self.dot_pane == DotPane::Native => {
                        self.native_view(id, a, cx).into_any_element()
                    }
                    Ok(a) => self
                        .chat(a.name.clone(), id, self.data.messages(id), false, None, cx)
                        .into_any_element(),
                    Err(_) => self.dashboard(workbench_narrow, cx).into_any_element(),
                },
                Selection::Room(id) => match self.data.rooms.iter().find(|r| r.id == id) {
                    Some(r) => self
                        .chat(
                            r.name.clone(),
                            id,
                            &r.messages,
                            true,
                            group_find_paint.as_ref(),
                            cx,
                        )
                        .into_any_element(),
                    None => self.dashboard(workbench_narrow, cx).into_any_element(),
                },
            }
        };
        let show_feedback =
            !self.status.trim().is_empty() && self.status != "Local workspace • ready";
        v_flex()
            .id("conclave-root")
            .track_focus(&self.shortcut_focus)
            .key_context("Conclave")
            .capture_key_down(cx.listener(|this, event, w, cx| {
                this.keyboard_workspace_jump(event, w, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenNewBot, w, cx| this.keyboard_open_new_bot(w, cx)))
            .on_action(cx.listener(|this, _: &OpenPalette, w, cx| this.open_command_palette(w, cx)))
            .on_action(
                cx.listener(|this, _: &OpenSearch, w, cx| this.navigate(Selection::Search, w, cx)),
            )
            .on_action(
                cx.listener(|this, _: &ToggleDetails, w, cx| this.keyboard_toggle_details(w, cx)),
            )
            .on_action(
                cx.listener(|this, _: &FindTranscript, w, cx| this.keyboard_find_transcript(w, cx)),
            )
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.sidebar(cx))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(
                                v_flex()
                                    .id("conversation-main-chat")
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .child(div().flex_1().min_h_0().min_w_0().child(center))
                                    .when(show_feedback, |lane| {
                                        lane.child(
                                            h_flex()
                                                .id("inline-status")
                                                .flex_shrink_0()
                                                .items_center()
                                                .gap_2()
                                                .px_4()
                                                .py_2()
                                                .border_t_1()
                                                .border_color(cx.theme().status_bar_border)
                                                .bg(cx.theme().status_bar)
                                                .child(
                                                    div()
                                                        .id("inline-status-text")
                                                        .role(gpui_kit::Role::Status)
                                                        .aria_label(self.status.clone())
                                                        .flex_1()
                                                        .min_w_0()
                                                        .text_xs()
                                                        .text_color(cx.theme().foreground)
                                                        .child(
                                                            self.status
                                                                .clone()
                                                                .test_text(self.status.clone()),
                                                        )
                                                        .test_support(),
                                                )
                                                .child(
                                                    Button::new("dismiss-inline-status")
                                                        .ghost()
                                                        .small()
                                                        .compact()
                                                        .label("×")
                                                        .accessibility_label("Dismiss status")
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.status.clear();
                                                            cx.notify();
                                                        })),
                                                )
                                                .test_support(),
                                        )
                                    })
                                    .test_support(),
                            )
                            .when_some(
                                self.direct_reader
                                    .as_ref()
                                    .filter(|_| !inactive_selected_account),
                                |main, reader| {
                                    main.child(self.direct_reader_panel(reader, window, cx))
                                },
                            ),
                    )
                    .when(
                        !self.app_settings_open
                            && !self.room_creating
                            && !inactive_selected_account
                            // Workspace (Overview and Artifacts) is its own
                            // canvas, not a selected conversation. Preserve
                            // the inspector preference for the next chat.
                            && !matches!(self.selection, Selection::Workspace | Selection::LiveRuns)
                            && (self.details_visible() || self.group_management),
                        |d| d.child(self.inspector_panel(workbench_narrow, cx)),
                    ),
            )
    }
}
fn bind_navigation_keys(cx: &mut App) {
    direct_reader::bind_keys(cx);
    saved_document::bind_keys(cx);
    let mac = cx.platform_info().is_mac();
    // BotArk's New bot shortcut is available in normal navigation and the
    // existing conversation input context, not arbitrary inspector/modal
    // editors whose composition state belongs to the component.
    let new_bot = if mac { "cmd-n" } else { "ctrl-n" };
    cx.bind_keys([
        KeyBinding::new(new_bot, OpenNewBot, Some("Conclave && !Input")),
        KeyBinding::new(new_bot, OpenNewBot, Some("ConclaveTranscript > Input")),
    ]);
    cx.bind_keys([
        KeyBinding::new(
            if mac { "cmd-k" } else { "ctrl-k" },
            OpenPalette,
            Some("Conclave"),
        ),
        KeyBinding::new(
            if mac { "cmd-shift-p" } else { "ctrl-shift-p" },
            OpenPalette,
            Some("Conclave"),
        ),
        KeyBinding::new(
            if mac { "cmd-shift-f" } else { "ctrl-shift-f" },
            OpenSearch,
            Some("Conclave"),
        ),
    ]);
    // GPUI's stock Input already binds Ctrl+F to its own text search.
    // Override it only inside the ordinary conversation tree, not Settings,
    // inspector editors, native/palette or other modal inputs.
    let find = if mac { "cmd-f" } else { "ctrl-f" };
    cx.bind_keys([
        KeyBinding::new(find, FindTranscript, Some("Conclave && !Input")),
        KeyBinding::new(find, FindTranscript, Some("ConclaveTranscript > Input")),
    ]);
    if !mac {
        cx.bind_keys([KeyBinding::new("ctrl-i", ToggleDetails, Some("Conclave"))]);
    }
}

fn main_window_options(bounds: WindowBounds) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(bounds),
        titlebar: Some(TitlebarOptions {
            title: Some("Conclave".into()),
            ..Default::default()
        }),
        // The Linux platform's set_app_identity sets the notification name,
        // not the Wayland toplevel app ID or X11 WM_CLASS. Match the packaged
        // AppImage desktop entry basename without changing either identity.
        #[cfg(target_os = "linux")]
        app_id: Some("conclave".into()),
        ..Default::default()
    }
}

#[cfg(all(test, target_os = "linux"))]
mod linux_window_identity_tests {
    use super::main_window_options;
    use gpui_kit::{Bounds, WindowBounds, px, size};
    use std::path::Path;

    #[test]
    fn main_window_identity_matches_packaged_desktop_entry() {
        let options = main_window_options(WindowBounds::Windowed(Bounds {
            origin: Default::default(),
            size: size(px(1260.), px(820.)),
        }));
        let desktop_path = Path::new("conclave.desktop");
        let desktop_basename = desktop_path.file_stem().unwrap().to_str().unwrap();
        assert_eq!(options.app_id.as_deref(), Some(desktop_basename));
        let desktop = include_str!("../../packaging/linux/conclave.desktop");
        let startup_class = desktop
            .lines()
            .find_map(|line| line.strip_prefix("StartupWMClass="));
        assert_eq!(startup_class, options.app_id.as_deref());
    }
}

fn main() {
    #[cfg(not(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64")))]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--internal-pdf-worker"))
    {
        std::process::exit(2);
    }
    #[cfg(all(feature = "pdf-preview", target_os = "linux", target_arch = "x86_64"))]
    if let Some(code) = conclave::pdf_worker::internal_worker_entry() {
        std::process::exit(i32::from(code));
    }
    use conclave::build_identity::{BuildIdentity, StandaloneFlag, standalone_flag};
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match standalone_flag(&args, false) {
        Some(StandaloneFlag::Version) => {
            println!("{}", BuildIdentity::compiled().line("conclave"));
            return;
        }
        Some(StandaloneFlag::Invalid | StandaloneFlag::Help) => {
            eprintln!("Use --version as a standalone flag.");
            std::process::exit(2);
        }
        None => {}
    }
    let opened = (|| -> conclave::Result<(Store, Snapshot)> {
        let store = Store::configured_path()?.lock()?;
        let data = store.load()?;
        Ok((store, data))
    })();
    let (store, data) = match opened {
        Ok(pair) => pair,
        Err(e) => {
            eprintln!("Conclave could not open workspace: {e}. Existing data was not changed.");
            std::process::exit(1);
        }
    };
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Startup {
        Pending,
        Opened,
        Failed,
    }
    let startup = std::rc::Rc::new(std::cell::Cell::new(Startup::Pending));
    let startup_in_app = startup.clone();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            // GPUI on Linux can automatically start headless. That is valid
            // for its test platform, but not for Conclave's desktop entry.
            #[cfg(target_os = "linux")]
            if cx.graphical_environment().is_none() {
                eprintln!(
                    "Conclave could not open its main window: no graphical session is connected."
                );
                startup_in_app.set(Startup::Failed);
                cx.spawn(async move |cx| {
                    cx.update(|cx| cx.quit());
                })
                .detach();
                return;
            }
            gpui_kit::init(cx);
            cx.set_app_identity(live_notices::APP_ID, "Conclave");
            bind_navigation_keys(cx);
            let opts =
                main_window_options(WindowBounds::centered(None, size(px(1260.), px(820.)), cx));
            let opening = gpui_kit::open_window(opts, cx, move |window, cx| {
                cx.new(|cx| View::new(store, data, window, cx))
            });
            cx.spawn(async move |cx| match opening.await {
                Ok(_) => startup_in_app.set(Startup::Opened),
                Err(error) => {
                    eprintln!("Conclave could not open its main window: {error:#}");
                    startup_in_app.set(Startup::Failed);
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });
    if startup.get() == Startup::Pending {
        eprintln!("Conclave exited before opening its main window.");
    }
    if startup.get() != Startup::Opened {
        std::process::exit(1);
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod desktop_smoke {
    use super::{DotImageDraft, Selection, View};
    use conclave::{Account, Delivery, Message, Provider, Role, Snapshot, Store};
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{
        AppContext as _, Bounds, Image, ImageFormat, WindowBounds, WindowOptions,
        component::{Theme, ThemeMode},
        px, size,
    };
    use std::sync::Arc;
    #[test]
    fn native_dot_offscreen_window() {
        // GPUI's debug test thread defaults to a 2 MiB stack. The actual
        // deeply nested native view needs a larger test-only rendering stack.
        std::thread::Builder::new()
            .name("conclave-render-fixture".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(render_dot_fixture)
            .expect("render test thread")
            .join()
            .expect("offscreen fixture completed");
    }
    fn render_dot_fixture() {
        let dir = tempfile::tempdir().expect("temporary synthetic workspace");
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut data = Snapshot::default();
        let a = Account::new(
            "Dot • Linux fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        let id = a.id;
        data.add_account(a).unwrap();
        let profile=conclave::dot::parse_profile(&serde_json::json!({"id":"fixture-dot","display_name":"Ada","messaging_room_id":"fixture-room","active_root_thread_id":"fixture-thread","is_primary":true})).unwrap();
        data.choose_dot(id, &profile).unwrap();
        let mut user = Message::new(
            Role::User,
            "Show the local Linux client".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        user.remote_id = Some("fixture-user".into());
        data.append(id, user).unwrap();
        let mut reply = Message::new(
            Role::Assistant,
            "# Synthetic local history\n\n**No live account is connected.** This is an _offline_ Markdown fixture.\n\n- [x] Native layout\n- [ ] Remote login\n\n| Item | Status |\n|---|---|\n| Runtime | fixture |\n\n```rust\nlet mode = \"offline\";\n```\n\n[Example](https://example.invalid) ![inert image](https://example.invalid/img.png)".into(),
            None,
            Delivery::Accepted,
        )
        .unwrap();
        reply.remote_id = Some("fixture-reply".into());
        reply.dot_attachments.push(conclave::dot::RemoteAttachment {
            attachment_id: Some("attachment-a".into()),
            file_id: Some("file-example".into()),
            name: Some("report.pdf".into()),
            mime_type: Some("application/pdf".into()),
        });
        data.append(id, reply).unwrap();
        store.save(&data).unwrap();
        let mut raw = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(120, 80, image::Rgb([49, 92, 81]))
            .write_to(&mut raw, image::ImageFormat::Png)
            .unwrap();
        let image = conclave::attachment::PreparedImage::decode(&raw.into_inner()).unwrap();
        let preview = Arc::new(Image::from_bytes(ImageFormat::Png, image.png().to_vec()));
        let target = data.account(id).unwrap().clone();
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
                    cx.new(move |cx| {
                        let mut view = View::new(store, data, window, cx);
                        view.selection = Selection::Account(id);
                        view.dots.insert(id, vec![profile]);
                        let source = view.image_source_pin(&target, cx).unwrap();
                        view.dot_image = Some(DotImageDraft {
                            target,
                            source,
                            image: Arc::new(image),
                            preview,
                        });
                        view
                    })
                },
            )
        });
        cx.run_until_parked();
        let handle = cx
            .update(|app| app.windows().last().copied())
            .expect("real GPUI window created");
        drop(opening);
        let scale = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                window.scale_factor()
            })
            .unwrap();
        cx.run_until_parked();
        let output = cx
            .capture_screenshot(handle)
            .expect("real WGPU offscreen render");
        assert!(scale.is_finite() && (1.0..=4.0).contains(&scale));
        assert_eq!(
            output.dimensions(),
            (
                (1400.0 * scale).round() as u32,
                (1000.0 * scale).round() as u32
            )
        );
        assert!(
            output.pixels().any(|p| p.0 != output.get_pixel(0, 0).0),
            "window cannot be a blank frame"
        );
        if let Some(path) = std::env::var_os("CONCLAVE_SMOKE_SCREENSHOT") {
            output.save(path).unwrap();
        }
        println!(
            "Conclave real offscreen window logical 1400x1000, physical {:?}, scale {scale}; synthetic local history; no credential",
            output.dimensions()
        );
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_group_text_reference_smoke.rs"]
mod desktop_group_text_reference_smoke;
#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_mcp_review_smoke.rs"]
mod desktop_mcp_review_smoke;
#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_navigation_smoke.rs"]
mod desktop_navigation_smoke;
#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_room_pin_smoke.rs"]
mod desktop_room_pin_smoke;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_sidebar_sections_smoke.rs"]
mod sidebar_sections_smoke;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_schedule_alias_smoke.rs"]
mod desktop_schedule_alias_smoke;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_schedule_name_edit_smoke.rs"]
mod desktop_schedule_name_edit_smoke;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_file_review_smoke.rs"]
mod desktop_file_review_smoke;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_outbox_smoke.rs"]
mod desktop_outbox_smoke;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_html_export_smoke.rs"]
mod desktop_html_export_smoke;

#[cfg(test)]
mod appearance_mapping_tests {
    use super::{AppearancePreference, appearance_dark};
    use gpui_kit::WindowAppearance;
    #[test]
    fn native_window_appearance_mapping_includes_vibrant_modes() {
        for (native, dark) in [
            (WindowAppearance::Light, false),
            (WindowAppearance::VibrantLight, false),
            (WindowAppearance::Dark, true),
            (WindowAppearance::VibrantDark, true),
        ] {
            assert_eq!(appearance_dark(AppearancePreference::System, native), dark);
            assert!(!appearance_dark(AppearancePreference::Light, native));
            assert!(appearance_dark(AppearancePreference::Dark, native));
        }
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_appearance_smoke.rs"]
mod desktop_appearance_smoke;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_dot_observation_smoke.rs"]
mod desktop_dot_observation_smoke;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_workspace_dashboard_smoke.rs"]
mod desktop_workspace_dashboard_smoke;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_workspace_dashboard_layout_smoke.rs"]
mod desktop_workspace_dashboard_layout_smoke;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_workspace_accounts_setup_smoke.rs"]
mod desktop_workspace_accounts_setup_smoke;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_layout_smoke.rs"]
mod desktop_layout_smoke;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_chat_layout_smoke.rs"]
mod desktop_chat_layout_smoke;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_account_clear_smoke.rs"]
mod desktop_account_clear_smoke;
#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_account_install_smoke.rs"]
mod desktop_account_install_smoke;
#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_settings_accounts_layout_smoke.rs"]
mod desktop_settings_accounts_layout_smoke;
#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
fn reveal_inspector_section(window: &mut Window, id: impl Into<ElementId>, cx: &mut App) {
    use gpui_kit::test::TestWindowExt;
    let id = id.into();
    if window.try_find(id.clone()).is_none() {
        return;
    }
    for _ in 0..18 {
        let target = window.find(id.clone());
        if target.visible() {
            return;
        }
        let scroller = window.find("workbench-scroll").bounds();
        let delta = if target.bounds().origin.y < scroller.origin.y {
            180.
        } else {
            -180.
        };
        window.scroll(
            "workbench-scroll",
            ScrollDelta::Pixels(point(px(0.), px(delta))),
            cx,
        );
    }
    assert!(
        window.find(id.clone()).visible(),
        "inspector section must be reachable: {id:?}"
    );
}
#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
fn open_inspector_section(window: &mut Window, id: impl Into<ElementId>, cx: &mut App) {
    use gpui_kit::test::TestWindowExt;
    let id = id.into();
    reveal_inspector_section(window, id.clone(), cx);
    if window.find(id.clone()).expanded() != Some(true) {
        window.click(id, cx);
    }
}
#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_inspector_hierarchy_smoke.rs"]
mod desktop_inspector_hierarchy_smoke;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_prompt_layout_smoke.rs"]
mod desktop_prompt_layout_smoke;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_header_toggle_smoke.rs"]
mod desktop_header_toggle_smoke;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_room_form_smoke.rs"]
mod desktop_room_form_smoke;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_add_form_accessibility_smoke.rs"]
mod desktop_add_form_accessibility_smoke;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_virtual_direct_smoke.rs"]
mod desktop_virtual_direct_smoke;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_group_scroller_layout_probe.rs"]
mod desktop_group_scroller_layout_probe;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_saved_document_smoke.rs"]
mod desktop_saved_document_smoke;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_prompt_transfer_smoke.rs"]
mod desktop_prompt_transfer_smoke;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_saved_audio_smoke.rs"]
mod desktop_saved_audio_smoke;
#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_saved_image_smoke.rs"]
mod desktop_saved_image_smoke;
#[cfg(all(
    test,
    feature = "desktop-smoke",
    feature = "pdf-preview",
    target_os = "linux",
    target_arch = "x86_64"
))]
#[path = "../gui_tests/conclave_saved_pdf_smoke.rs"]
mod desktop_saved_pdf_smoke;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_memory_draft_smoke.rs"]
mod desktop_memory_draft_smoke;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_memory_migration_smoke.rs"]
mod desktop_memory_migration_smoke;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_goal_editor_smoke.rs"]
mod desktop_goal_editor_smoke;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_selected_runtime_smoke.rs"]
mod desktop_selected_runtime_smoke;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_page_create_smoke.rs"]
mod desktop_page_create_smoke;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
#[path = "../gui_tests/conclave_profile_create_smoke.rs"]
mod desktop_profile_create_smoke;

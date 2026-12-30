//! The actual GPUI Kit Settings component owns navigation, search, resize and
//! group scrolling. Domain action handlers and exact account pins remain ours.
use super::*;
use conclave::{build_identity::BuildIdentity, room_ownership::RoomOwner};
use gpui_kit::component::{
    ActiveTheme as _,
    group_box::GroupBoxVariant,
    setting::{
        RenderOptions, SelectIndex, SettingField, SettingGroup, SettingItem, SettingPage,
        SettingSection, Settings,
    },
};

impl AppSettingsPage {
    const ALL: [Self; 7] = [
        Self::Overview,
        Self::Connections,
        Self::DotAccounts,
        Self::Vault,
        Self::General,
        Self::McpWorkspace,
        Self::Schedules,
    ];
    pub(super) fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(Self::Overview)
    }
    fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|p| *p == self)
            .unwrap_or_default()
    }
    fn title(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Connections => "Bot Connections",
            Self::DotAccounts => "ChatGPT Dot accounts",
            Self::Vault => "Password Vault",
            Self::General => "General & Security",
            Self::McpWorkspace => "MCP & Workspace",
            Self::Schedules => "Schedules",
        }
    }
    fn slug(self) -> &'static str {
        match self {
            Self::Overview => "overview",
            Self::Connections => "connections",
            Self::DotAccounts => "dot",
            Self::Vault => "vault",
            Self::General => "general",
            Self::McpWorkspace => "mcp-workspace",
            Self::Schedules => "schedules",
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct SettingsScopePin {
    page: AppSettingsPage,
    query: SharedString,
    generation: Id,
}

/// The native Settings row opens an existing manager; it never embeds
/// transport controls or implicitly starts a session.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsManager {
    Mcp,
    Schedules,
}
impl SettingsManager {
    fn page(self) -> AppSettingsPage {
        match self {
            Self::Mcp => AppSettingsPage::McpWorkspace,
            Self::Schedules => AppSettingsPage::Schedules,
        }
    }
    fn target(self) -> Selection {
        match self {
            Self::Mcp => Selection::Mcp,
            Self::Schedules => Selection::Schedules,
        }
    }
    fn button(self) -> (&'static str, &'static str) {
        match self {
            Self::Mcp => ("settings-open-mcp-manager", "Open MCP manager"),
            Self::Schedules => ("settings-open-schedule-manager", "Open schedules"),
        }
    }
    fn title(self) -> &'static str {
        match self {
            Self::Mcp => "Configured MCP servers",
            Self::Schedules => "Saved schedules",
        }
    }
    fn description(self) -> &'static str {
        match self {
            Self::Mcp => {
                "Open the existing local MCP manager to configure loopback servers. Connecting and invoking tools remain separate explicit actions."
            }
            Self::Schedules => {
                "Open the existing schedules manager to create, review or pause saved prompts. Opening it never runs a schedule."
            }
        }
    }
    fn keywords(self) -> [&'static str; 4] {
        match self {
            Self::Mcp => ["MCP & Workspace", "MCP manager", "servers", "tools"],
            Self::Schedules => ["Schedules", "scheduled prompts", "recurrence", "timing"],
        }
    }
}
#[derive(Clone, PartialEq, Eq)]
struct SettingsManagerPin {
    scope: SettingsScopePin,
    selection: Selection,
    navigation: Id,
    manager: SettingsManager,
}

/// Exact ephemeral target shown by one native Settings account row. Never
/// persist the pin or retain a credential value; generation is sufficient.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct SettingsAccountRowPin {
    scope: SettingsScopePin,
    account: Account,
    owner: RoomOwner,
    membership: Option<conclave::MemberEpoch>,
    group_name: Option<String>,
    credential_generation: Option<Id>,
    lifecycle_revision: Option<Id>,
}
impl SettingsAccountRowPin {
    pub(super) fn account_id(&self) -> Id {
        self.account.id
    }
}

/// Event callback for a Kit setting row. Render closures read the owner
/// immutably; this update runs only after actual activation.
pub(super) fn settings_click(
    weak: &WeakEntity<View>,
    action: impl Fn(&mut View, &mut Window, &mut Context<View>) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let weak = weak.clone();
    move |_, window, app| {
        let _ = weak.update(app, |view, cx| action(view, window, cx));
    }
}

/// The exact visible local facts and actions of one account row. Native
/// Settings filters custom items only by keywords; derive the row's filter
/// and action guard from these same labels, never from provider secrets or
/// remote route IDs. A session credential is not verified sign-in status.
struct SettingsAccountInfo {
    archived: bool,
    archive_visible: bool,
    owner_label: String,
    grouped: bool,
    conflict: bool,
    state: String,
    has_credential: bool,
    quarantine_count: usize,
    section_label: Option<String>,
}
impl SettingsAccountInfo {
    fn open_label(&self) -> &'static str {
        if self.grouped {
            "Open group"
        } else {
            "Open chat"
        }
    }
    fn clear_visible(&self, a: &Account) -> bool {
        !self.archived && a.provider == Provider::Dot && self.has_credential
    }
    fn remove_visible(&self, a: &Account) -> bool {
        !self.archived
            && a.provider == Provider::Dot
            && a.remote_room.is_none()
            && a.remote_profile.is_none()
            && a.local_session.is_none()
            && !self.grouped
            && !self.conflict
    }
    fn keywords(&self, a: &Account, page: AppSettingsPage) -> Vec<SharedString> {
        let mut words = vec![
            a.name.clone().into(),
            a.id.to_string().into(),
            a.provider.label().into(),
            page.title().into(),
            "local accounts".into(),
            self.owner_label.clone().into(),
            format!("{} · {}", a.provider.label(), self.owner_label).into(),
            self.state.clone().into(),
            format!("Local ID: {}", a.id).into(),
        ];
        if self.archived {
            words.push("Read local history".into());
            words.push("Review restore".into());
            if let Some(section) = &self.section_label {
                words.push(section.clone().into());
            }
            return words;
        }
        words.push(self.open_label().into());
        words.push("Settings".into());
        words.push("Rename locally".into());
        if self.archive_visible {
            words.push("Review archive".into());
        }
        if self.clear_visible(a) {
            words.push("Clear session credential".into());
        }
        if self.remove_visible(a) {
            words.push("Remove unused local Dot account".into());
        }
        if let Some(section) = &self.section_label {
            words.push(section.clone().into());
            words.push("Move section".into());
        }
        if self.quarantine_count > 0 {
            words.push(format!("Quarantined unsent ({})", self.quarantine_count).into());
        }
        words
    }
}

// Shared by both native SettingItems and their action scope; the query
// must expose the complete passphrase/action workflow, never one hidden half.
const VAULT_SEARCH_WORDS: [&str; 7] = [
    "Password Vault",
    "Passphrase",
    "credentials",
    "session credentials",
    "unlock",
    "save",
    "clear credentials",
];

impl View {
    pub(super) fn vault_settings_visible(&self, cx: &App) -> bool {
        let query = self.app_settings_state.read(cx).query(cx).to_lowercase();
        self.app_settings_open
            && self.app_settings_page(cx) == AppSettingsPage::Vault
            && VAULT_SEARCH_WORDS
                .iter()
                .any(|word| word.to_lowercase().contains(&query))
    }
    pub(super) fn discard_vault_passphrase(&self, w: &mut Window, cx: &mut Context<Self>) {
        // InputState::set_value clears editing history as well as the text.
        // Do not leave an undoable secret in an abandoned masked field.
        self.vault_pass
            .update(cx, |input, cx| input.set_value("", w, cx));
    }
    pub(super) fn leave_app_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.close_current_account_photo(w, cx);
        self.close_dot_batch_dialog(w, cx);
        self.close_remove_unused_review(w, cx);
        self.close_account_lifecycle_dialogs(w, cx);
        self.close_sections_review(w, cx);
        if self.app_settings_open {
            self.discard_vault_passphrase(w, cx);
            self.app_settings_scope_generation = Id::new_v4();
        }
        self.clear_quarantine_settings();
        self.app_settings_open = false;
    }
    fn vault_settings_scope_current(&self, pin: &SettingsScopePin, cx: &App) -> bool {
        self.vault_settings_visible(cx)
            && &self.app_settings_scope_pin(cx) == pin
            && !self.adding
            && !self.room_creating
            && self.command_palette.is_none()
            && self.workbench_tool.is_none()
            && self.rename_dialog.is_none()
            && self.clear_account_dialog.is_none()
            && self.remove_unused_dialog.is_none()
            && self.account_lifecycle_dialog.is_none()
            && self.archived_history_dialog.is_none()
            && self.sections_dialog.is_none()
            && self.install_account_dialog.is_none()
            && self.metadata_dialog.is_none()
            && self.dot_batch_dialog.is_none()
            && self.saved_document.is_none()
            && self.group_final_dialog.is_none()
            && self.room_caps_dialog.is_none()
            && self.room_rename_dialog.is_none()
            && self.memory_migration_dialog.is_none()
    }
    pub(super) fn vault_action_from_settings(
        &mut self,
        pin: &SettingsScopePin,
        save: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.vault_settings_scope_current(pin, cx) {
            self.vault_action(save, w, cx);
        }
    }
    pub(super) fn clear_session_credentials_from_settings(
        &mut self,
        pin: &SettingsScopePin,
        cx: &mut Context<Self>,
    ) {
        if self.vault_settings_scope_current(pin, cx) {
            self.clear_session_credentials(cx);
        }
    }
    fn settings_account_info(&self, a: &Account) -> SettingsAccountInfo {
        let id = a.id;
        let archived = self.data.is_account_archived(id);
        let owner = self.data.room_owner(id);
        let conflict = owner.is_err();
        let grouped = matches!(owner, Ok(RoomOwner::Group(_)));
        let owner_label = if archived {
            "Archived local account".into()
        } else {
            match owner {
                Ok(RoomOwner::Direct) => "Direct account".into(),
                Ok(RoomOwner::Group(room)) => format!(
                    "Group-owned · {}",
                    self.data
                        .rooms
                        .iter()
                        .find(|r| r.id == room)
                        .map_or("Unknown group", |r| r.name.as_str())
                ),
                Err(_) => "Ownership conflict — routing blocked".into(),
            }
        };
        let has_credential = !archived && self.credentials.contains(id);
        let mut state = if archived {
            "Local history retained · no active conversation".to_owned()
        } else if has_credential {
            "Session credential present".to_owned()
        } else {
            "No session credential".to_owned()
        };
        if self.proxy_locked(id) && !self.vault_busy {
            state.push_str(" · Local work pinned");
        }
        if !a.provider.supported() {
            state.push_str(" · Adapter unavailable");
        }
        let quarantine_count = if grouped {
            self.data
                .dot_unsent
                .items()
                .iter()
                .filter(|i| i.target().id == id && i.route_invalidated())
                .count()
        } else {
            0
        };
        let sections = self.data.local_sections();
        let section_label = (!sections.sections().is_empty()).then(|| {
            let name = sections
                .assigned_section(id)
                .and_then(|section| sections.section(section))
                .map_or("Bots (default)", |s| s.name());
            if archived {
                format!("Section after restore: {name}")
            } else if grouped {
                format!("Section after leaving group: {name}")
            } else if self.data.is_account_pinned(id) {
                format!("Section when unpinned: {name}")
            } else {
                format!("Section: {name}")
            }
        });
        SettingsAccountInfo {
            archived,
            archive_visible: self.archive_used_direct_account(id),
            owner_label,
            grouped,
            conflict,
            state,
            has_credential,
            quarantine_count,
            section_label,
        }
    }
    fn settings_account_accessible_name(&self, a: &Account) -> String {
        // Names need not be unique; duplicate display names receive the
        // exact local UUID already visible on the card, never a remote ID.
        let folded = a.name.to_lowercase();
        let duplicate = self
            .data
            .accounts
            .iter()
            .any(|other| other.id != a.id && other.name.to_lowercase() == folded);
        if duplicate {
            format!("{} ({}, local ID {})", a.name, a.provider.label(), a.id)
        } else {
            a.name.clone()
        }
    }
    pub(super) fn app_settings_page(&self, cx: &App) -> AppSettingsPage {
        AppSettingsPage::from_index(self.app_settings_state.read(cx).selected_index().page_ix)
    }
    pub(super) fn app_settings_scope_pin(&self, cx: &App) -> SettingsScopePin {
        SettingsScopePin {
            page: self.app_settings_page(cx),
            query: self.app_settings_state.read(cx).query(cx),
            generation: self.app_settings_scope_generation,
        }
    }
    pub(super) fn app_settings_account_visible(&self, id: Id, cx: &App) -> bool {
        let page = self.app_settings_page(cx);
        self.app_settings_open
            && matches!(
                page,
                AppSettingsPage::Connections | AppSettingsPage::DotAccounts
            )
            && self.data.account(id).is_ok_and(|a| {
                (page != AppSettingsPage::DotAccounts || a.provider == Provider::Dot) && {
                    let query = self.app_settings_state.read(cx).query(cx).to_lowercase();
                    query.is_empty()
                        || self
                            .settings_account_info(a)
                            .keywords(a, page)
                            .iter()
                            .any(|word| word.to_lowercase().contains(&query))
                }
            })
    }
    pub(super) fn settings_account_row_pin(
        &self,
        id: Id,
        cx: &App,
    ) -> Option<SettingsAccountRowPin> {
        if !self.app_settings_account_visible(id, cx) {
            return None;
        }
        let active = self
            .data
            .active_account(id, conclave::active_route::RouteUse::Management)
            .ok()?;
        let (membership, group_name) = match active.owner() {
            RoomOwner::Direct => (None, None),
            RoomOwner::Group(room) => {
                let group = self.data.rooms.iter().find(|r| r.id == room)?;
                (Some(group.member_epoch(id).ok()?), Some(group.name.clone()))
            }
        };
        Some(SettingsAccountRowPin {
            scope: self.app_settings_scope_pin(cx),
            account: active.account().clone(),
            owner: active.owner(),
            membership,
            group_name,
            credential_generation: self.credentials.generation(id),
            lifecycle_revision: self.data.account_lifecycle_revision(id).ok()?,
        })
    }
    pub(super) fn settings_account_row_current(
        &self,
        pin: &SettingsAccountRowPin,
        cx: &App,
    ) -> bool {
        !self.vault_busy
            && !self.adding
            && !self.room_creating
            && self.command_palette.is_none()
            && self.workbench_tool.is_none()
            && self.saved_document.is_none()
            && self.rename_dialog.is_none()
            && self.clear_account_dialog.is_none()
            && self.remove_unused_dialog.is_none()
            && self.account_lifecycle_dialog.is_none()
            && self.archived_history_dialog.is_none()
            && self.sections_dialog.is_none()
            && self.install_account_dialog.is_none()
            && self.metadata_dialog.is_none()
            && self.dot_batch_dialog.is_none()
            && self.group_final_dialog.is_none()
            && self.room_caps_dialog.is_none()
            && self.room_rename_dialog.is_none()
            && self.memory_migration_dialog.is_none()
            && self.settings_account_row_pin(pin.account_id(), cx).as_ref() == Some(pin)
    }
    pub(super) fn open_app_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.cancel_direct_task_scope(w, cx);
        self.cancel_direct_option_scope(w, cx);
        #[cfg(all(target_os = "linux", feature = "portal-open"))]
        self.cancel_reader_link_scope(w, cx);
        self.cancel_library_url_scope(w, cx);
        self.cancel_account_file_scope(w, cx);
        self.close_room_note_prompt(w, cx);
        self.close_unsent_edit(w, cx);
        self.close_group_links(w, cx);
        if self.group_text_reference_active() {
            self.status = "Close local text reference preparation and wait for its read before opening Settings.".into();
            cx.notify();
            return;
        }
        self.close_empty_room_removal(w, cx);
        self.close_group_queue_removal(w, cx);
        self.close_group_queue_resume(w, cx);
        self.close_mcp_import_dialog(w, cx);
        self.close_mcp_remove_dialog(w, cx);
        self.stop_dot_watch();
        self.clear_artifact_source();
        if !self.app_settings_open {
            self.invalidate_goal_editor_registration();
            self.invalidate_page_editor_scope();
            self.invalidate_profile_create_scope();
            self.invalidate_other_profile_runtime_scope();
            self.discard_dot_credential_draft(w, cx);
            self.discard_vault_passphrase(w, cx);
            self.clear_quarantine_settings();
            self.app_settings_scope_generation = Id::new_v4();
            self.app_settings_state.update(cx, |state, cx| {
                state.set_query("", w, cx);
                state.set_selected_index(SelectIndex::default(), cx);
            });
        }
        self.invalidate_schedule_authorization(w, cx);
        if !self.app_settings_open {
            self.direct_settings_scroll = virtual_direct::SettingsScrollPin::capture(self);
        }
        self.app_settings_open = true;
        self.app_settings_state
            .read(cx)
            .focus_handle(cx)
            .focus(w, cx);
        cx.notify();
    }
    /// Workspace card opens the native management surface only. In
    /// particular, it never navigates to a grouped bot's private chat or
    /// starts a watch; the exact account is found by its local UUID.
    pub(super) fn open_workspace_dot_accounts_settings(
        &mut self,
        account: Option<Id>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.app_settings_open || self.selection != Selection::Workspace {
            return;
        }
        self.open_app_settings(w, cx);
        if !self.app_settings_open {
            return;
        }
        self.select_app_settings(AppSettingsPage::DotAccounts, w, cx);
        if let Some(id) = account {
            self.app_settings_state.update(cx, |state, cx| {
                state.set_query(id.to_string(), w, cx);
            });
        }
        cx.notify();
    }

    fn select_app_settings(
        &mut self,
        page: AppSettingsPage,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_current_account_photo(w, cx);
        self.close_dot_batch_dialog(w, cx);
        self.close_remove_unused_review(w, cx);
        self.close_account_lifecycle_dialogs(w, cx);
        self.close_sections_review(w, cx);
        self.clear_quarantine_settings();
        self.app_settings_scope_generation = Id::new_v4();
        self.app_settings_state.update(cx, |state, cx| {
            state.set_query("", w, cx);
            state.set_selected_index(
                SelectIndex {
                    page_ix: page.index(),
                    group_ix: None,
                },
                cx,
            );
        });
        cx.notify();
    }

    fn settings_count(label: &'static str, count: usize) -> SettingItem {
        SettingItem::new(
            label,
            SettingField::render(move |_, _, _| div().text_sm().child(count.to_string())),
        )
        .id(SharedString::from(format!("settings-metric-{label}")))
        .keywords(["Overview", "Workspace"])
    }

    fn settings_action(
        title: &'static str,
        description: &'static str,
        id: &'static str,
        label: &'static str,
        weak: &WeakEntity<View>,
        action: impl Fn(&mut View, &mut Window, &mut Context<View>) + 'static,
    ) -> SettingItem {
        let click = settings_click(weak, action);
        // SettingField::render is a Fn called repeatedly, so share the click
        // handler instead of consuming it at a measurement/render pass.
        let click = std::rc::Rc::new(click);
        SettingItem::new(
            title,
            SettingField::render(move |_, _, _| {
                let click = click.clone();
                Button::new(id)
                    .small()
                    .label(label)
                    .on_click(move |e, w, cx| click(e, w, cx))
            }),
        )
        .id(SharedString::from(format!("settings-field-{id}")))
        .description(description)
    }

    fn settings_providers(&self, page: AppSettingsPage, weak: &WeakEntity<View>) -> SettingGroup {
        let mut counts: BTreeMap<&'static str, usize> = BTreeMap::new();
        for a in &self.data.accounts {
            *counts.entry(a.provider.label()).or_default() += 1;
        }
        counts.entry(Provider::Dot.label()).or_default();
        SettingGroup::new()
            .title("Providers")
            .items(counts.into_iter().map(|(provider, count)| {
                let weak = weak.clone();
                SettingItem::new(
                    provider,
                    SettingField::render(move |_, _, app| {
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(app.theme().muted_foreground)
                                    .child(format!("{count} local accounts")),
                            )
                            .when(provider == Provider::Dot.label(), |p| {
                                p.child(
                                    Button::new("app-settings-dot")
                                        .small()
                                        .label("Manage")
                                        .on_click(settings_click(&weak, |this, w, cx| {
                                            this.select_app_settings(
                                                AppSettingsPage::DotAccounts,
                                                w,
                                                cx,
                                            )
                                        })),
                                )
                            })
                    }),
                )
                .id(SharedString::from(format!(
                    "settings-provider-{}-{provider}",
                    page.slug()
                )))
                .keywords([page.title(), "Providers", "local accounts", provider])
            }))
    }

    fn settings_overview(
        &self,
        weak: &WeakEntity<View>,
        infos: &BTreeMap<Id, SettingsAccountInfo>,
    ) -> SettingPage {
        let grouped = infos.values().filter(|i| i.grouped).count();
        let conflicts = infos.values().filter(|i| i.conflict).count();
        let count = self
            .data
            .accounts
            .iter()
            .filter(|a| !self.data.is_account_archived(a.id) && self.credentials.contains(a.id))
            .count();
        let archived = self
            .data
            .accounts
            .iter()
            .filter(|a| self.data.is_account_archived(a.id))
            .count();
        let mut workspace = SettingGroup::new().title("Workspace").items([
            Self::settings_count("Accounts", self.data.accounts.len()),
            Self::settings_count("Session credentials", count),
            Self::settings_count("Groups", self.data.rooms.len()),
            Self::settings_count("Group-owned accounts", grouped),
        ]);
        if conflicts > 0 {
            workspace = workspace.item(Self::settings_count("Ownership conflicts", conflicts));
        }
        if archived > 0 {
            workspace = workspace.item(Self::settings_count("Archived local accounts", archived));
        }
        let create_weak = weak.clone();
        let actions = SettingGroup::new()
            .title("Actions")
            .item(Self::settings_action(
                "Bot Connections",
                "Manage locally configured accounts.",
                "app-settings-manage",
                "Manage all bots",
                weak,
                |this, w, cx| this.select_app_settings(AppSettingsPage::Connections, w, cx),
            ))
            .item(
                SettingItem::new(
                    "Multi-agent collaboration",
                    SettingField::render(move |_, _, app| {
                        let disabled = create_weak
                            .upgrade()
                            .is_none_or(|entity| entity.read(app).vault_busy);
                        Button::new("app-settings-create-group")
                            .small()
                            .label("Create group")
                            .disabled(disabled)
                            .on_click(settings_click(&create_weak, |this, w, cx| {
                                if this.app_settings_has_draft(cx) {
                                    this.status =
                                        "Finish or copy the current draft before creating a group."
                                            .into();
                                    cx.notify();
                                    return;
                                }
                                this.close_add_dialog(w, cx);
                                this.stop_dot_watch();
                                this.leave_app_settings(w, cx);
                                this.room_creating = true;
                                this.room_members.clear();
                                this.adding = false;
                                cx.notify();
                            }))
                    }),
                )
                .id("settings-create-group")
                .keywords(["Overview", "Groups", "Collaboration"]),
            );
        SettingPage::new(AppSettingsPage::Overview.title())
            .resettable(false)
            .description("Credential presence is not verified login or remote bot status.")
            .group(workspace)
            .group(actions)
            .group(self.settings_providers(AppSettingsPage::Overview, weak))
    }

    fn settings_account_row(
        &self,
        id: Id,
        page: AppSettingsPage,
        options: &RenderOptions,
        weak: &WeakEntity<View>,
        app: &App,
    ) -> AnyElement {
        if !self.app_settings_account_visible(id, app) || self.app_settings_page(app) != page {
            return div().into_any_element();
        }
        let Ok(a) = self.data.account(id) else {
            return div().into_any_element();
        };
        let info = self.settings_account_info(a);
        let accessible_name = self.settings_account_accessible_name(a);
        let row_pin = self.settings_account_row_pin(id, app).map(std::rc::Rc::new);
        let open_pin = row_pin.clone();
        let settings_pin = row_pin.clone();
        let rename_pin = row_pin.clone();
        let photo_pin = row_pin.clone();
        let disabled =
            row_pin.is_none() || info.conflict || self.vault_busy || options.is_disabled();
        let information = h_flex()
            .items_center()
            .gap_2()
            .flex_1()
            .min_w_0()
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
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(a.name.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(app.theme().muted_foreground)
                            .child(format!("{} · {}", a.provider.label(), info.owner_label)),
                    )
                    .child(div().text_xs().child(info.state.clone()))
                    .when_some(info.section_label.clone(), |p, label| {
                        p.child(
                            div()
                                .text_xs()
                                .text_color(app.theme().muted_foreground)
                                .child(label),
                        )
                    })
                    .child(
                        div()
                            .text_xs()
                            .text_color(app.theme().muted_foreground)
                            .truncate()
                            .child(format!("Local ID: {id}")),
                    ),
            );
        if info.archived {
            return div()
                .flex()
                .id(SharedString::from(format!("app-account-row-{id}")))
                .map(|p| {
                    if matches!(options.layout(), Axis::Vertical) {
                        p.flex_col()
                    } else {
                        p.flex_row().items_center()
                    }
                })
                .gap_2()
                .w_full()
                .min_w_0()
                .p_2()
                .child(information)
                .when_some(
                    self.lifecycle_settings_actions(
                        id,
                        &accessible_name,
                        options.is_disabled() || self.vault_busy,
                        weak,
                        app,
                    ),
                    |p, actions| p.child(actions),
                )
                .test_support()
                .into_any_element();
        }
        let remove_pin = row_pin.clone();
        let section_pin = row_pin.clone();
        let actions = div()
            .flex()
            .flex_shrink_0()
            .gap_1()
            .map(|p| {
                if matches!(options.layout(), Axis::Vertical) {
                    p.flex_row().flex_wrap().items_center()
                } else {
                    p.flex_col().items_end()
                }
            })
            .child(
                Button::new(SharedString::from(format!("app-account-open-{id}")))
                    .small()
                    .label(info.open_label())
                    .accessibility_label(format!("{} for {}", info.open_label(), accessible_name))
                    .disabled(disabled)
                    .on_click(settings_click(weak, move |this, w, cx| {
                        if let Some(pin) = &open_pin {
                            this.app_settings_account_route(pin, false, w, cx);
                        }
                    })),
            )
            .child(
                Button::new(SharedString::from(format!("app-account-settings-{id}")))
                    .small()
                    .label("Settings")
                    .accessibility_label(format!("Settings for {}", accessible_name))
                    .disabled(disabled)
                    .on_click(settings_click(weak, move |this, w, cx| {
                        if let Some(pin) = &settings_pin {
                            this.app_settings_account_route(pin, true, w, cx);
                        }
                    })),
            )
            .child(
                Button::new(SharedString::from(format!("app-account-rename-{id}")))
                    .small()
                    .ghost()
                    .label("Rename locally")
                    .accessibility_label(format!("Rename locally: {}", accessible_name))
                    .disabled(disabled || self.proxy_locked(id))
                    .on_click(settings_click(weak, move |this, w, cx| {
                        if let Some(pin) = &rename_pin {
                            this.open_account_rename(pin, w, cx);
                        }
                    })),
            )
            .when(a.provider == Provider::Dot, |p| {
                p.child(
                    Button::new(SharedString::from(format!("app-account-photo-{id}")))
                        .small()
                        .ghost()
                        .label("Photo…")
                        .accessibility_label(format!("Photo for {accessible_name}"))
                        .disabled(disabled)
                        .on_click(settings_click(weak, move |this, w, cx| {
                            if let Some(pin) = &photo_pin {
                                this.open_account_photo(pin, w, cx);
                            }
                        })),
                )
            })
            .when(info.clear_visible(a), |p| {
                p.child(
                    Button::new(SharedString::from(format!("app-account-clear-{id}")))
                        .small()
                        .ghost()
                        .label("Clear session credential")
                        .accessibility_label(format!(
                            "Clear session credential for {}",
                            accessible_name
                        ))
                        .disabled(disabled || !self.clear_account_route_idle(id, app))
                        .on_click(settings_click(weak, move |this, w, cx| {
                            if let Some(pin) = &row_pin {
                                this.open_account_clear(pin, w, cx);
                            }
                        })),
                )
            })
            .when(info.section_label.is_some(), |p| {
                p.child(self.section_assignment_button(
                    id,
                    section_pin,
                    &accessible_name,
                    disabled,
                    weak,
                ))
            })
            .when_some(
                self.lifecycle_settings_actions(id, &accessible_name, disabled, weak, app),
                |p, actions| p.child(actions),
            )
            .when(info.remove_visible(a), |p| {
                p.child(
                    Button::new(SharedString::from(format!(
                        "app-account-remove-unused-{id}"
                    )))
                    .small()
                    .ghost()
                    .label("Remove unused local")
                    .accessibility_label(format!(
                        "Remove unused local Dot account: {}",
                        accessible_name
                    ))
                    .disabled(disabled || !self.unused_dot_removal_idle(id, app))
                    .on_click(settings_click(weak, move |this, w, cx| {
                        if let Some(pin) = &remove_pin {
                            this.open_remove_unused_account(pin, w, cx);
                        }
                    })),
                )
            });
        // A long account name or narrow page keeps the actions on their own
        // line. The Kit owns scrolling and card/group composition.
        v_flex()
            .gap_1()
            .w_full()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .id(SharedString::from(format!("app-account-row-{id}")))
                    .map(|p| {
                        if matches!(options.layout(), Axis::Vertical) {
                            p.flex_col()
                        } else {
                            p.flex_row().items_center()
                        }
                    })
                    .gap_2()
                    .w_full()
                    .min_w_0()
                    .p_2()
                    .child(information)
                    .child(actions)
                    .test_support(),
            )
            .when_some(self.quarantine_settings_panel(id, weak, app), |p, panel| {
                p.child(panel)
            })
            .into_any_element()
    }

    fn settings_accounts_page(
        &self,
        page: AppSettingsPage,
        weak: &WeakEntity<View>,
        infos: &BTreeMap<Id, SettingsAccountInfo>,
    ) -> SettingPage {
        let mut accounts: Vec<_> = self
            .data
            .accounts
            .iter()
            .filter(|a| page != AppSettingsPage::DotAccounts || a.provider == Provider::Dot)
            .collect();
        accounts.sort_by(|a, b| {
            a.provider
                .label()
                .cmp(b.provider.label())
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                .then(a.id.cmp(&b.id))
        });
        let new_weak = weak.clone();
        let mut header = SettingGroup::new()
            .title(if page == AppSettingsPage::DotAccounts {
                "Local accounts"
            } else {
                "All bots"
            })
            .item(
                SettingItem::new(
                    "Local accounts",
                    SettingField::render({
                        let count = accounts.len();
                        move |_, _, app| {
                            let target = new_weak.upgrade().map(|entity| {
                                let view = entity.read(app);
                                (
                                    view.app_settings_scope_pin(app),
                                    view.data.local_sections().revision(),
                                    view.vault_busy,
                                )
                            });
                            let disabled = target.as_ref().is_none_or(|(_, _, busy)| *busy);
                            // Keep local account commands in the existing
                            // native toolbar. A second full setting row above
                            // the virtual account list costs a visible account
                            // action in compact windows.
                            h_flex()
                                .gap_2()
                                .items_center()
                                .flex_wrap()
                                .child(div().text_sm().child(format!("{count} total")))
                                .child(
                                    Button::new("app-settings-new-bot")
                                        .small()
                                        .primary()
                                        .label("New bot")
                                        .disabled(disabled)
                                        .on_click(settings_click(&new_weak, |this, w, cx| {
                                            this.open_add_dialog(w, cx)
                                        })),
                                )
                                .child(
                                    Button::new("app-settings-configure-sections")
                                        .small()
                                        .label("Sections")
                                        .accessibility_label("Configure sections")
                                        .tooltip("Organize local sidebar sections; group chats and routes are unchanged")
                                        .disabled(disabled)
                                        .on_click(settings_click(&new_weak, move |v, w, cx| {
                                            if let Some((scope, revision, _)) = &target {
                                                v.open_sections_configure(scope, *revision, w, cx);
                                            }
                                        })),
                                )
                        }
                    }),
                )
                .id(SharedString::from(format!(
                    "settings-new-bot-{}",
                    page.slug()
                )))
                .keywords([
                    page.title(),
                    "new bot",
                    "local accounts",
                    "Configure sections",
                    "local sidebar",
                    "sections",
                    "Organize accounts into local sidebar sections; group chats and routes are unchanged.",
                ]),
            );
        if page == AppSettingsPage::DotAccounts {
            let batch_weak = weak.clone();
            header = header.item(SettingItem::new(
                "Import multiple Dot accounts",
                SettingField::render(move |_, _, app| {
                    let pin = batch_weak.upgrade().map(|entity| entity.read(app).app_settings_scope_pin(app));
                    Button::new("app-settings-dot-batch").small().label("Import batch")
                        .disabled(pin.is_none())
                        .on_click(settings_click(&batch_weak, move |v, w, cx| {
                            if let Some(pin) = &pin { v.open_dot_batch_dialog(pin, w, cx); }
                        }))
                }),
            ).id("settings-dot-batch").description("Review a pasted batch of access-token credentials; create new local accounts only.")
             .keywords(["Dot Accounts", "import", "batch", "credentials"]));
            header = header.item(Self::settings_action(
                "Bot Connections",
                "Return to all locally configured bots.",
                "app-settings-provider-back",
                "Bot Connections",
                weak,
                |this, w, cx| this.select_app_settings(AppSettingsPage::Connections, w, cx),
            ));
        }
        if accounts.is_empty() {
            header = header.item(
                SettingItem::render(|_, _, app| {
                    div()
                        .text_sm()
                        .text_color(app.theme().muted_foreground)
                        .child("No accounts in this view. Add a new bot.")
                })
                .id(SharedString::from(format!(
                    "settings-empty-{}",
                    page.slug()
                )))
                .keywords([page.title(), "local accounts"]),
            );
        }
        let mut p = SettingPage::new(page.title())
            .resettable(false)
            .description("Local account configuration; no remote sign-in is attempted here.");
        if page == AppSettingsPage::Connections {
            p = p.group(self.settings_providers(page, weak));
        }
        p = p.group(header);
        // One native group per account keeps the Kit's group list virtualized.
        // Each page has distinct Settings item IDs; existing action IDs are
        // stable because only the active page's row is rendered.
        p.groups(accounts.into_iter().map(|a| {
            let id = a.id;
            let weak = weak.clone();
            SettingGroup::new().item(
                SettingItem::render(move |options, _, app| {
                    weak.upgrade().map_or_else(
                        || div().into_any_element(),
                        |entity| {
                            entity
                                .read(app)
                                .settings_account_row(id, page, options, &weak, app)
                        },
                    )
                })
                .id(SharedString::from(format!(
                    "settings-account-{}-{id}",
                    page.slug()
                )))
                .keywords(infos.get(&id).map_or_else(
                    || self.settings_account_info(a).keywords(a, page),
                    |info| info.keywords(a, page),
                )),
            )
        }))
    }

    fn settings_vault_page(&self, weak: &WeakEntity<View>) -> SettingPage {
        let input = self.vault_pass.clone();
        let actions_weak = weak.clone();
        SettingPage::new(AppSettingsPage::Vault.title())
            .resettable(false)
            .description("Encrypted local vault. Unlock or save only when you choose.")
            .group(
                SettingGroup::new()
                    .title("Credential vault")
                    .item(
                        SettingItem::new(
                            "Passphrase",
                            SettingField::render(move |_, _, _| Input::new(&input)),
                        )
                        .layout(Axis::Vertical)
                        .id("settings-vault-passphrase")
                        .keywords(VAULT_SEARCH_WORDS),
                    )
                    .item(
                        SettingItem::new(
                            "Session credentials",
                            SettingField::render(move |_, _, app| {
                                let (busy, blocked, pin) = actions_weak.upgrade().map(|e| {
                                    let v = e.read(app);
                                    (v.vault_busy, v.clear_credentials_blocked(), Some(v.app_settings_scope_pin(app)))
                                }).unwrap_or((true, true, None));
                                let unlock_pin = pin.clone();
                                let save_pin = pin.clone();
                                h_flex()
                                    .gap_2()
                                    .flex_wrap()
                                    .child(
                                        Button::new("vault-open")
                                            .label("Unlock")
                                            .disabled(busy)
                                            .on_click(settings_click(
                                                &actions_weak,
                                                move |this, w, cx| { if let Some(pin) = &unlock_pin { this.vault_action_from_settings(pin, false, w, cx); } },
                                            )),
                                    )
                                    .child(
                                        Button::new("vault-save")
                                            .label("Save")
                                            .disabled(busy)
                                            .on_click(settings_click(
                                                &actions_weak,
                                                move |this, w, cx| { if let Some(pin) = &save_pin { this.vault_action_from_settings(pin, true, w, cx); } },
                                            )),
                                    )
                                    .child(
                                        Button::new("vault-lock")
                                            .label("Clear session credentials")
                                            .disabled(blocked)
                                            .on_click(settings_click(
                                                &actions_weak,
                                                move |this, _, cx| { if let Some(pin) = &pin { this.clear_session_credentials_from_settings(pin, cx); } },
                                            )),
                                    )
                            }),
                        )
                        .layout(Axis::Vertical)
                        .id("settings-vault-actions")
                        .keywords(VAULT_SEARCH_WORDS),
                    ),
            )
    }
    fn copy_build_info(
        &mut self,
        pin: &SettingsScopePin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        use gpui_kit::component::WindowExt as _;
        if !self.app_settings_open
            || pin.page != AppSettingsPage::General
            || self.app_settings_scope_pin(cx) != *pin
            || self.vault_busy
            || !w.is_window_active()
            || !self.shortcut_focus.contains_focused(w, cx)
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || w.has_active_prompt()
        {
            return false;
        }
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
            BuildIdentity::compiled().line("Conclave"),
        ));
        true
    }

    fn settings_general_page(&self, weak: &WeakEntity<View>, cx: &App) -> SettingPage {
        let about_weak = weak.clone();
        let about_scope = self.app_settings_scope_pin(cx);
        let identity = BuildIdentity::compiled();
        let prompt_weak = weak.clone();
        let meta_weak = weak.clone();
        let notice_value = weak.clone();
        let notice_set = weak.clone();
        let notice_test = weak.clone();
        let notice_scope = self.app_settings_scope_pin(cx);
        let notice_previous = self.data.local_settings.dot_live_notifications;
        let notice_nonce = self.live_notice_toggle_nonce;
        let notice_test_pin = self.notification_test_pin(cx);
        let group_notice_value = weak.clone();
        let group_notice_set = weak.clone();
        let group_notice_scope = self.app_settings_scope_pin(cx);
        let group_notice_previous = self.data.local_settings.dot_group_notifications;
        let group_notice_nonce = self.group_notice_toggle_nonce;
        let weak = weak.clone();
        SettingPage::new(AppSettingsPage::General.title())
            .resettable(false)
            .description("Local preferences. No remote connection is attempted here.")
            .group(
                SettingGroup::new().title("Appearance").item(
                    SettingItem::new(
                        "Theme",
                        SettingField::render(move |_, _, app| {
                            let (appearance, busy) = weak
                                .upgrade()
                                .map(|e| {
                                    let v = e.read(app);
                                    (v.data.local_settings.appearance, v.vault_busy)
                                })
                                .unwrap_or((AppearancePreference::Light, true));
                            h_flex().gap_1().flex_wrap().children(
                                AppearancePreference::ALL.into_iter().map(|value| {
                                    let selected = appearance == value;
                                    let button = Button::new(SharedString::from(format!(
                                        "appearance-{}",
                                        value.label().to_ascii_lowercase()
                                    )))
                                    .small()
                                    .label(value.label())
                                    .disabled(busy)
                                    .aria_selected(selected)
                                    .on_click(
                                        settings_click(&weak, move |this, w, cx| {
                                            this.set_appearance(value, w, cx)
                                        }),
                                    );
                                    if selected { button.primary() } else { button }
                                }),
                            )
                        }),
                    )
                    .id("settings-theme")
                    .description(format!(
                        "Saved: {} · showing {}",
                        self.data.local_settings.appearance.label(),
                        if self.dark { "Dark" } else { "Light" }
                    ))
                    .keywords([
                        "General & Security",
                        "Appearance",
                        "Light",
                        "Dark",
                        "System",
                        "Theme",
                    ]),
                ),
            )
            .group(SettingGroup::new().title("Prompt library")
                .item(SettingItem::new("Manage prompt templates",SettingField::render(move|_,_,app|{
                    let disabled=prompt_weak.upgrade().is_none_or(|e|e.read(app).vault_busy);
                    Button::new("settings-prompt-library").small().label("Manage templates").disabled(disabled)
                        .on_click(settings_click(&prompt_weak,|view,w,cx|view.open_settings_prompt_library(w,cx)))
                })).id("settings-prompt-library-entry").description("Create, edit, pin and organize local prompt templates. Insertion into a chat draft is unavailable from Settings.")
                    .keywords(["General & Security","prompt library","templates","prompts"])))
            .group(SettingGroup::new().title("Desktop notifications")
                .item(SettingItem::new("New live Dot messages",SettingField::switch(
                    move |app|notice_value.upgrade().is_some_and(|e|e.read(app).data.local_settings.dot_live_notifications),
                    move|enabled,app|{let _=notice_set.update(app,|view,cx|view.set_dot_live_notifications(enabled,&notice_scope,notice_previous,notice_nonce,cx));}
                )).id("settings-dot-notifications").disabled(self.vault_busy)
                    .description("Opt in to generic desktop notices for newly observed assistant messages during explicit live observation, while Conclave is unfocused. No message text, names or account IDs leave Conclave.")
                    .keywords(["General & Security","notifications","desktop","live Dot"]))
                .item(SettingItem::new("New observed group messages",SettingField::switch(
                    move |app|group_notice_value.upgrade().is_some_and(|e|e.read(app).data.local_settings.dot_group_notifications),
                    move|enabled,app|{let _=group_notice_set.update(app,|view,cx|view.set_dot_group_notifications(enabled,&group_notice_scope,group_notice_previous,group_notice_nonce,cx));}
                )).id("settings-group-notifications").disabled(self.vault_busy)
                    .description("Generic notices for new public messages on existing group observations while Conclave is unfocused. Does not start observation or include message text, names or IDs. Back up your workspace before enabling if you may return to an older version.")
                    .keywords(["General & Security","notifications","desktop","group"]))
                .item(SettingItem::new("Test desktop notification",SettingField::render(move|_,_,app|{
                    let enabled=notice_test_pin.is_some()&&notice_test.upgrade().is_some_and(|e|e.read(app).notification_test_pin(app)==notice_test_pin);
                    let pin=notice_test_pin.clone();
                    Button::new("settings-notification-test").small().label("Request test").disabled(!enabled)
                        .on_click(settings_click(&notice_test,move|view,w,cx|{if let Some(pin)=pin.as_ref(){view.test_dot_notification(pin,w,cx);}}))
                    })).id("settings-notification-test-field")
                    .description("Desktop support and delivery depend on your system; no provider connection is made.")
                    .keywords(["General & Security","notifications","desktop","test"])))
            .group(SettingGroup::new().title("About")
                .item(SettingItem::new("Current version",SettingField::render(move|_,_,_|div().text_sm().child(format!("Conclave {}",identity.version()))))
                    .id("settings-current-version").keywords(["General & Security","version","about","build info"]))
                .item(SettingItem::new("Build source",SettingField::render(move|_,_,app|{
                    let disabled=about_weak.upgrade().is_none_or(|e|e.read(app).vault_busy);
                    let pin=about_scope.clone();
                    let source=identity.source_sha().unwrap_or("unrecorded");
                    h_flex().flex_wrap().gap_2()
                        .child(div().id("settings-build-source-value").test_support().text_sm().child(source.test_text(source)))
                        .child(Button::new("settings-copy-build-info").small().label("Copy build info").disabled(disabled)
                            .on_click(settings_click(&about_weak, move|view,w,cx|{view.copy_build_info(&pin,w,cx);})))
                })).id("settings-build-source").layout(Axis::Vertical)
                    .description("Recorded at build time, not a signature.")
                    .keywords(["General & Security","version","about","build info","source","SHA"])))
            .group(SettingGroup::new().title("Credential security")
                .item(SettingItem::new("Export sanitized workspace metadata",SettingField::render(move|_,_,app|{
                    let disabled=!cfg!(target_os="linux")||meta_weak.upgrade().is_none_or(|e|e.read(app).vault_busy);
                    Button::new("metadata-export-open").small().label("Review export").disabled(disabled)
                        .on_click(settings_click(&meta_weak,|view,w,cx|view.open_metadata_dialog(w,cx)))
                })).id("settings-export-metadata").description("Save a reviewed local JSON roster without credentials, messages or provider routes.")
                    .keywords(["General & Security","credential security","metadata","export","JSON"])))
    }

    fn settings_manager_pin(
        &self,
        manager: SettingsManager,
        cx: &App,
    ) -> Option<SettingsManagerPin> {
        if !self.app_settings_open
            || self.vault_busy
            || self.adding
            || self.room_creating
            || self.command_palette.is_some()
            || self.workbench_tool.is_some()
            || self.saved_document.is_some()
            || self.app_settings_has_draft(cx)
            || self.attachment_draft_pending(cx)
        {
            return None;
        }
        let scope = self.app_settings_scope_pin(cx);
        // Kit updates selected_index immediately, but its notify observer
        // advances our scope generation at the end of the App update. Do
        // not admit a manager action from that transitional unobserved page.
        if self.app_settings_scope_observed != (scope.page, scope.query.clone()) {
            return None;
        }
        let query = scope.query.to_lowercase();
        // Settings searches all pages by native title/description/keywords.
        // Match actual rendered item search semantics, never an unrelated row.
        let visible = if query.is_empty() {
            scope.page == manager.page()
        } else {
            manager.title().to_lowercase().contains(&query)
                || manager.description().to_lowercase().contains(&query)
                || manager
                    .keywords()
                    .iter()
                    .any(|word| word.to_lowercase().contains(&query))
        };
        visible.then_some(SettingsManagerPin {
            scope,
            selection: self.selection,
            navigation: self.profile_switch_route_generation,
            manager,
        })
    }
    fn open_settings_manager(
        &mut self,
        pin: &SettingsManagerPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        use gpui_kit::component::WindowExt as _;
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.settings_manager_pin(pin.manager, cx).as_ref() != Some(pin)
        {
            return false;
        }
        // Existing navigation owns all route, draft, review and cancellation
        // guards. Do not toggle Advanced or directly change selected state.
        self.navigate(pin.manager.target(), w, cx);
        !self.app_settings_open && self.selection == pin.manager.target()
    }
    fn settings_manager_page(
        &self,
        manager: SettingsManager,
        weak: &WeakEntity<View>,
    ) -> SettingPage {
        let weak = weak.clone();
        let count = match manager {
            SettingsManager::Mcp => self.data.mcp_servers.len(),
            SettingsManager::Schedules => self.data.schedules.len(),
        };
        let (id, label) = manager.button();
        SettingPage::new(manager.page().title())
            .resettable(false)
            .description("Local management. Opening the manager makes no provider or tool request.")
            .group(
                SettingGroup::new().title("Management").item(
                    SettingItem::new(
                        manager.title(),
                        SettingField::render(move |_, _, app| {
                            let pin = weak.upgrade().and_then(|entity| {
                                entity.read(app).settings_manager_pin(manager, app)
                            });
                            let disabled = pin.is_none();
                            h_flex()
                                .gap_2()
                                .flex_wrap()
                                .child(div().text_sm().child(count.to_string()))
                                .child(
                                    Button::new(id)
                                        .small()
                                        .label(label)
                                        .disabled(disabled)
                                        .on_click(settings_click(&weak, move |view, w, cx| {
                                            if let Some(pin) = pin.as_ref() {
                                                view.open_settings_manager(pin, w, cx);
                                            }
                                        })),
                                )
                        }),
                    )
                    .id(format!("settings-manager-{}", manager.page().slug()))
                    .description(manager.description())
                    .keywords(manager.keywords()),
                ),
            )
    }

    pub(super) fn app_settings_view(
        &self,
        narrow: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let weak = cx.weak_entity();
        // The native component constructs every page's searchable items.
        // Calculate shared local labels once, not twice per provider page.
        let infos: BTreeMap<_, _> = self
            .data
            .accounts
            .iter()
            .map(|a| (a.id, self.settings_account_info(a)))
            .collect();
        let native = Settings::new("conclave-native-settings")
            .state(&self.app_settings_state)
            .sidebar_width(px(if narrow { 155. } else { 200. }))
            .sidebar_size_range(px(140.)..px(320.))
            .with_group_variant(GroupBoxVariant::Outline)
            .page(self.settings_overview(&weak, &infos))
            .section(
                SettingSection::new("Bots")
                    .page(self.settings_accounts_page(AppSettingsPage::Connections, &weak, &infos))
                    .page(self.settings_accounts_page(AppSettingsPage::DotAccounts, &weak, &infos)),
            )
            .section(
                SettingSection::new("Preferences")
                    .page(self.settings_vault_page(&weak))
                    .page(self.settings_general_page(&weak, cx)),
            )
            .section(
                SettingSection::new("Workspace tools")
                    .page(self.settings_manager_page(SettingsManager::Mcp, &weak))
                    .page(self.settings_manager_page(SettingsManager::Schedules, &weak)),
            );
        v_flex().id("app-settings-page").size_full().min_h_0().min_w_0().gap_0()
            .child(h_flex().flex_shrink_0().px_4().py_3().gap_3().items_center().border_b_1().border_color(cx.theme().border)
                .child(Button::new("app-settings-back").small().label("Back").on_click(settings_click(&weak,|this,w,cx|{this.close_metadata_dialog(w,cx);this.close_workbench_tool(w,cx);this.leave_app_settings(w,cx);cx.notify();})))
                .child(div().flex_1().min_w_0().text_xl().font_weight(FontWeight::SEMIBOLD).child("Settings & accounts"))
                .child(Button::new("app-settings-accounts").small().label("Workspace overview").disabled(self.vault_busy)
                    .on_click(settings_click(&weak,|this,w,cx|{
                        if this.app_settings_has_draft(cx)&&(this.selection!=Selection::Workspace||this.group_management){this.status="Finish or copy the current draft and attachments before changing targets.".into();cx.notify();return;}
                        this.navigate(Selection::Workspace,w,cx);
                    }))))
            .child(div().flex_1().min_h_0().min_w_0().child(native))
            .test_support()
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
pub(super) fn has_settings_page(window: &Window, label: &str) -> bool {
    use gpui_kit::test::TestQueryExt as _;
    window
        .find_all_by_role(gpui_kit::Role::TreeItem)
        .iter()
        .any(|row| row.label() == Some(label) && row.visible())
}
#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
pub(super) fn click_settings_page(window: &mut Window, label: &str, cx: &mut App) {
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
    let row = window
        .find_all_by_role(gpui_kit::Role::TreeItem)
        .into_iter()
        .find(|row| row.label() == Some(label) && row.visible())
        .unwrap_or_else(|| panic!("Missing native settings page {label}"));
    let path = row.path();
    window.click(path[path.len() - 2].clone(), cx);
    window.render_frame(cx);
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod manager_navigation_tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc};
    #[::core::prelude::v1::test]
    fn native_settings_manager_navigation_standard_and_compact() {
        std::thread::Builder::new()
            .name("settings-manager-navigation".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                exercise(1440., 900.);
                exercise(1024., 768.);
            })
            .unwrap()
            .join()
            .unwrap();
    }
    fn exercise(width: f32, height: f32) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let data = Snapshot::default();
        store.save(&data).unwrap();
        let baseline = std::fs::read(store.path()).unwrap();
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
                        size: size(px(width), px(height)),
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
        // Every real native input event receives its own App update.
        // Do not batch multiple synthetic pointer clicks in one update:
        // GPUI coalesces notify effects until the outermost update ends.
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click("app-settings-open", cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(!view.read(cx).advanced_navigation);
            assert!(has_settings_page(w, "MCP & Workspace") && has_settings_page(w, "Schedules"));
            click_settings_page(w, "MCP & Workspace", cx);
            // The native state changes immediately; the scope observer has
            // not run yet. The manager must be unavailable in this interval.
            assert!(view.read(cx).app_settings_page(cx) == AppSettingsPage::McpWorkspace);
            assert!(
                view.read(cx)
                    .settings_manager_pin(SettingsManager::Mcp, cx)
                    .is_none()
            );
        })
        .unwrap();
        app.run_until_parked();
        let old = app
            .update_window(handle, |_, w, cx| {
                w.render_frame(cx);
                assert_ne!(w.find("settings-open-mcp-manager").disabled(), Some(true));
                let old = view
                    .read(cx)
                    .settings_manager_pin(SettingsManager::Mcp, cx)
                    .unwrap();
                click_settings_page(w, "Schedules", cx);
                view.update(cx, |v, cx| assert!(!v.open_settings_manager(&old, w, cx)));
                assert!(view.read(cx).app_settings_open);
                old
            })
            .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(view.read(cx).app_settings_page(cx) == AppSettingsPage::Schedules);
            click_settings_page(w, "MCP & Workspace", cx);
            view.update(cx, |v, cx| assert!(!v.open_settings_manager(&old, w, cx)));
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            view.update(cx, |v, cx| {
                assert!(!v.open_settings_manager(&old, w, cx));
                let fresh = v.settings_manager_pin(SettingsManager::Mcp, cx).unwrap();
                v.composer
                    .update(cx, |i, cx| i.set_value("Unsent local draft", w, cx));
                assert!(!v.open_settings_manager(&fresh, w, cx));
                assert_eq!(v.composer.read(cx).value().as_ref(), "Unsent local draft");
                v.composer.update(cx, |i, cx| i.set_value("", w, cx));
                v.dot_files_input
                    .update(cx, |i, cx| i.set_value("/nonexistent/fixture.txt", w, cx));
                assert!(!v.open_settings_manager(&fresh, w, cx));
                assert!(!v.dot_files_input.read(cx).value().is_empty());
                v.dot_files_input.update(cx, |i, cx| i.set_value("", w, cx));
            });
            w.render_frame(cx);
            w.click("settings-open-mcp-manager", cx);
            w.render_frame(cx);
            assert!(view.read(cx).selection == Selection::Mcp && !view.read(cx).app_settings_open);
            assert!(w.find("mcp-add").visible());
            assert!(!view.read(cx).advanced_navigation);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click("app-settings-open", cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            click_settings_page(w, "Schedules", cx);
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert_ne!(
                w.find("settings-open-schedule-manager").disabled(),
                Some(true)
            );
            w.click("settings-open-schedule-manager", cx);
            w.render_frame(cx);
            assert!(
                view.read(cx).selection == Selection::Schedules && !view.read(cx).app_settings_open
            );
            assert!(w.find("schedule-list").visible());
            let v = view.read(cx);
            assert!(
                !v.advanced_navigation
                    && v.busy.is_empty()
                    && v.mcp_sessions.is_empty()
                    && v.mcp_preview.is_none()
            );
            assert_eq!(std::fs::read(v.store.path()).unwrap(), baseline);
        })
        .unwrap();
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod build_info_native_tests {
    use super::*;
    use gpui_kit::{
        Bounds, HeadlessAppContext, WindowBounds, WindowOptions, component::WindowExt as _,
        test::TestWindowExt as _,
    };
    use std::{cell::RefCell, rc::Rc, sync::Arc};

    #[::core::prelude::v1::test]
    fn build_info_copy_is_exact_local_and_scope_fenced() {
        std::thread::Builder::new()
            .name("conclave-build-info".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                for (width, height) in [(1440., 900.), (1024., 768.)] {
                    exercise(width, height);
                }
            })
            .unwrap()
            .join()
            .unwrap();
    }

    fn exercise(width: f32, height: f32) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let data = Snapshot::default();
        store.save(&data).unwrap();
        let before = std::fs::read(&path).unwrap();
        let cell = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = cell.clone();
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
        app.run_until_parked();
        let handle = app.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        app.update_window(handle, |_, w, _cx| {
            w.activate_window();
        })
        .unwrap();
        app.run_until_parked();
        app.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.is_window_active());
            let open_about = |w: &mut Window, cx: &mut App| {
                w.click("app-settings-open", cx);
                click_settings_page(w, "General & Security", cx);
                let settings = view.read(cx).app_settings_state.clone();
                settings.update(cx, |state, cx| state.set_query("build info", w, cx));
                settings.read(cx).focus_handle(cx).focus(w, cx);
                w.render_frame(cx);
                assert!(w.find("settings-build-source-value").visible());
                assert!(w.find("settings-copy-build-info").visible());
                let source = BuildIdentity::compiled()
                    .source_sha()
                    .unwrap_or("unrecorded");
                assert!(
                    gpui_kit::base::test_support::texts(w)
                        .iter()
                        .any(|t| t.visible() && t.text() == source)
                );
            };
            let copy_value = |cx: &mut App| cx.read_from_clipboard().and_then(|i| i.text());
            let sentinel = |cx: &mut App| {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("sentinel".into()));
            };
            open_about(w, cx);
            let identity = BuildIdentity::compiled().line("Conclave");
            let stale = view.read(cx).app_settings_scope_pin(cx);
            sentinel(cx);
            w.click("settings-copy-build-info", cx);
            assert_eq!(copy_value(cx).as_deref(), Some(identity.as_str()));
            sentinel(cx);
            let cover = w.open_dialog(cx, |d, _, _| d.title("Synthetic covering dialog"));
            w.render_frame(cx);
            view.update(cx, |v, cx| assert!(!v.copy_build_info(&stale, w, cx)));
            assert_eq!(copy_value(cx).as_deref(), Some("sentinel"));
            w.close_dialog_by_id(cover, cx);
            w.render_frame(cx);
            w.click("app-settings-back", cx);
            open_about(w, cx);
            view.update(cx, |v, cx| {
                assert!(v.app_settings_scope_pin(cx) != stale);
                assert!(!v.copy_build_info(&stale, w, cx));
                let now = v.app_settings_scope_pin(cx);
                v.vault_busy = true;
                assert!(!v.copy_build_info(&now, w, cx));
                v.vault_busy = false;
                cx.notify();
            });
            assert_eq!(copy_value(cx).as_deref(), Some("sentinel"));
            w.render_frame(cx);
            w.click("settings-copy-build-info", cx);
            assert_eq!(copy_value(cx).as_deref(), Some(identity.as_str()));
            let v = view.read(cx);
            assert!(v.data.accounts.is_empty() && v.busy.is_empty());
            assert_eq!(std::fs::read(&path).unwrap(), before);
        })
        .unwrap();
    }
}

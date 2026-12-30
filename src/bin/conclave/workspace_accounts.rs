//! Workspace account setup card. Local prerequisites only; no transport
//! status, auth/health inference, connection probe or credential access.
use super::*;
use conclave::{
    MemberEpoch,
    room_ownership::{OwnershipConflict, RoomOwner},
};
use gpui_kit::component::WindowExt as _;

const MAX_SETUP_ROWS: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq)]
struct SetupIssues {
    missing_credential: bool,
    missing_profile: bool,
    missing_room: bool,
    ownership_conflict: bool,
}
impl SetupIssues {
    fn needs_setup(self) -> bool {
        self.missing_credential
            || self.missing_profile
            || self.missing_room
            || self.ownership_conflict
    }
    fn label(self) -> String {
        let mut reasons = Vec::new();
        if self.missing_credential {
            reasons.push("No session credential");
        }
        if self.missing_profile {
            reasons.push("No pinned Dot profile");
        }
        if self.missing_room {
            reasons.push("No pinned DM room");
        }
        if self.ownership_conflict {
            reasons.push("Ownership conflict");
        }
        reasons.join(" · ")
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct WorkspaceSetupScope {
    navigation: Id,
    lens: Id,
    settings: Id,
}

#[derive(Clone, PartialEq, Eq)]
struct SetupGroupRoster {
    room: Id,
    members: Vec<Id>,
    epochs: BTreeMap<Id, MemberEpoch>,
}

#[derive(Clone, PartialEq, Eq)]
enum SetupOwnerPin {
    Direct,
    Group(Id, MemberEpoch),
    /// Legacy conflict remains inspectable in Settings without selecting any
    /// one conversation owner. Preserve all implicated membership epochs.
    Conflict(OwnershipConflict, Vec<SetupGroupRoster>),
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct WorkspaceAccountSetupPin {
    scope: WorkspaceSetupScope,
    account: Account,
    owner: SetupOwnerPin,
    credential_generation: Option<Id>,
    lifecycle_revision: Option<Id>,
    issues: SetupIssues,
}

impl View {
    fn workspace_setup_scope(&self, cx: &App) -> Option<WorkspaceSetupScope> {
        if !self.artifact_route_ok()
            || self.workspace_artifacts
            || self.vault_busy
            || self.app_settings_has_draft(cx)
            || !self.composer.read(cx).value().is_empty()
            || self.attachment_draft_pending(cx)
            || self.dot_picker_request.is_some()
            || !self.secret.read(cx).value().is_empty()
            || !self.vault_pass.read(cx).value().is_empty()
            || self.dot_watch.is_some()
            || self.dot_live.is_some()
            || !self.dot_watch_leases.is_empty()
            || self.group_watch.is_some()
            || !self.group_observation_leases.is_empty()
        {
            return None;
        }
        Some(WorkspaceSetupScope {
            navigation: self.direct_scroll_generation,
            // The existing final/source opening generation rotates on lens
            // changes as well as actual Workspace navigation and Settings.
            lens: self.artifact_final_opening,
            settings: self.app_settings_scope_generation,
        })
    }
    fn workspace_setup_issues(&self, account: &Account, conflict: bool) -> SetupIssues {
        SetupIssues {
            missing_credential: !self.credentials.contains(account.id),
            missing_profile: account.remote_profile.is_none(),
            missing_room: account.remote_room.is_none(),
            ownership_conflict: conflict,
        }
    }
    fn workspace_setup_owner(
        &self,
        id: Id,
        conflict: Option<&OwnershipConflict>,
    ) -> Option<SetupOwnerPin> {
        match self.data.room_owner(id) {
            Ok(RoomOwner::Direct) if conflict.is_none() => Some(SetupOwnerPin::Direct),
            Ok(RoomOwner::Group(room)) if conflict.is_none() => {
                let group = self.data.rooms.iter().find(|r| r.id == room)?;
                Some(SetupOwnerPin::Group(room, group.member_epoch(id).ok()?))
            }
            Err(_) => {
                let conflict = conflict?.clone();
                let groups = conflict
                    .groups
                    .iter()
                    .map(|room| {
                        let r = self.data.rooms.iter().find(|r| r.id == *room)?;
                        Some(SetupGroupRoster {
                            room: r.id,
                            members: r.members.clone(),
                            epochs: r.member_epochs.clone(),
                        })
                    })
                    .collect::<Option<Vec<_>>>()?;
                Some(SetupOwnerPin::Conflict(conflict, groups))
            }
            _ => None,
        }
    }
    fn workspace_setup_pin_for(
        &self,
        account: &Account,
        conflict: Option<&OwnershipConflict>,
        cx: &App,
    ) -> Option<WorkspaceAccountSetupPin> {
        let scope = self.workspace_setup_scope(cx)?;
        let issues = self.workspace_setup_issues(account, conflict.is_some());
        if account.provider != Provider::Dot
            || self.data.is_account_archived(account.id)
            || !issues.needs_setup()
        {
            return None;
        }
        Some(WorkspaceAccountSetupPin {
            scope,
            account: account.clone(),
            owner: self.workspace_setup_owner(account.id, conflict)?,
            credential_generation: self.credentials.generation(account.id),
            lifecycle_revision: self.data.account_lifecycle_revision(account.id).ok()?,
            issues,
        })
    }
    pub(super) fn workspace_account_setup_pin(
        &self,
        id: Id,
        cx: &App,
    ) -> Option<WorkspaceAccountSetupPin> {
        let account = self.data.account(id).ok()?;
        let conflicts = self.data.room_ownership_conflicts();
        let conflict = conflicts.iter().find(|c| c.account == id);
        self.workspace_setup_pin_for(account, conflict, cx)
    }
    pub(super) fn open_workspace_account_setup(
        &mut self,
        pin: &WorkspaceAccountSetupPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self
                .workspace_account_setup_pin(pin.account.id, cx)
                .as_ref()
                != Some(pin)
        {
            return;
        }
        self.open_workspace_dot_accounts_settings(Some(pin.account.id), w, cx);
    }
    fn manage_workspace_dot_accounts(
        &mut self,
        scope: WorkspaceSetupScope,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.workspace_setup_scope(cx) != Some(scope)
        {
            return;
        }
        self.open_workspace_dot_accounts_settings(None, w, cx);
    }
    pub(super) fn workspace_accounts_setup_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let conflicts = self.data.room_ownership_conflicts();
        let mut needs: Vec<_> = self
            .data
            .accounts
            .iter()
            .filter(|a| a.provider == Provider::Dot && !self.data.is_account_archived(a.id))
            .filter_map(|a| {
                let conflict = conflicts.iter().find(|c| c.account == a.id);
                let issues = self.workspace_setup_issues(a, conflict.is_some());
                issues.needs_setup().then_some((a, issues, conflict))
            })
            .collect();
        needs.sort_by_cached_key(|(a, _, _)| (a.name.to_lowercase(), a.id));
        let total = self
            .data
            .accounts
            .iter()
            .filter(|a| a.provider == Provider::Dot && !self.data.is_account_archived(a.id))
            .count();
        let count = needs.len();
        let ready = total - count;
        let count_label = if total == 0 {
            "No Dot accounts yet.".to_owned()
        } else {
            format!("{count} need local setup · {total} Dot accounts")
        };
        let configured_label = format!("{ready}: Local prerequisites present; remote not checked");
        let scope = self.workspace_setup_scope(cx);
        let muted = cx.theme().muted_foreground;
        v_flex()
            .id("workspace-accounts-setup")
            .gap_1()
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        v_flex()
                            .min_w_0()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Accounts"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(count_label.clone().test_text(count_label)),
                            ),
                    )
                    .child(
                        Button::new("workspace-dot-accounts-manage")
                            .small()
                            .label("Manage Dot accounts")
                            .disabled(scope.is_none())
                            .on_click(cx.listener(move |this, _, w, cx| {
                                if let Some(scope) = scope {
                                    this.manage_workspace_dot_accounts(scope, w, cx)
                                }
                            })),
                    ),
            )
            .when(total > 0, |section| {
                section.child(
                    div()
                        .text_xs()
                        .text_color(muted)
                        .child(configured_label.clone().test_text(configured_label)),
                )
            })
            .children(
                needs
                    .into_iter()
                    .take(MAX_SETUP_ROWS)
                    .map(|(a, issues, conflict)| {
                        let pin = self.workspace_setup_pin_for(a, conflict, cx);
                        let id = a.id;
                        let reason = issues.label();
                        let owner_label = if issues.ownership_conflict {
                            "Routing blocked"
                        } else if matches!(self.data.room_owner(id), Ok(RoomOwner::Group(_))) {
                            "Group-owned"
                        } else {
                            "Direct account"
                        };
                        h_flex()
                            .id(SharedString::from(format!("workspace-account-setup-{id}")))
                            .min_w_0()
                            .p_2()
                            .border_1()
                            .border_color(cx.theme().border)
                            .rounded_md()
                            .gap_2()
                            .items_center()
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
                                            .font_weight(FontWeight::MEDIUM)
                                            .truncate()
                                            .child(a.name.clone().test_text(a.name.clone())),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(muted)
                                            .child(owner_label.to_owned().test_text(owner_label)),
                                    )
                                    .child(div().text_xs().child(reason.clone().test_text(reason))),
                            )
                            .child(
                                Button::new(SharedString::from(format!(
                                    "workspace-account-setup-review-{id}"
                                )))
                                .small()
                                .label("Review setup")
                                .accessibility_label(format!(
                                    "Review local setup for {} (local account {id})",
                                    a.name
                                ))
                                .disabled(pin.is_none())
                                .on_click(cx.listener(
                                    move |this, _, w, cx| {
                                        if let Some(pin) = pin.as_ref() {
                                            this.open_workspace_account_setup(pin, w, cx)
                                        }
                                    },
                                )),
                            )
                            .test_support()
                    }),
            )
            .when(count > MAX_SETUP_ROWS, |section| {
                section.child(div().text_xs().text_color(muted).child(format!(
                    "{} more. Manage Dot accounts to see all.",
                    count - MAX_SETUP_ROWS
                )))
            })
            .test_support()
    }
}

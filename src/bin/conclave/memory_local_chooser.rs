//! Session-only chooser/action pins for the local saved Markdown editor.
//! Selection never opens a source, pins an output, or accesses a provider.
use super::*;
use conclave::{active_route::RouteUse, dot_memory_snapshot::LocalMemorySourceSummary};
use gpui_kit::component::WindowExt as _;
use std::path::PathBuf;

#[derive(Clone, PartialEq, Eq)]
struct Fields {
    source: String,
    destination: String,
    edited_sha: [u8; 32],
}
impl Fields {
    fn capture(v: &View, cx: &App) -> Self {
        Self {
            source: v.dot_memory_source_path.read(cx).value().to_string(),
            destination: v.dot_memory_draft_path.read(cx).value().to_string(),
            edited_sha: ring::digest::digest(
                &ring::digest::SHA256,
                v.dot_memory_edit_text.read(cx).value().as_bytes(),
            )
            .as_ref()
            .try_into()
            .expect("SHA-256"),
        }
    }
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct ActionPin {
    account: Account,
    lifecycle: Option<Id>,
    credential: Option<Id>,
    route: Id,
    settings: Id,
    revision: Id,
    fields: Fields,
    origin: Option<LocalMemorySourceSummary>,
}
impl ActionPin {
    pub(super) fn account_id(&self) -> Id {
        self.account.id
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Choice {
    Source,
    Destination,
}
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Pending {
    action: ActionPin,
    choice: Choice,
}
pub(super) enum Failure {
    SelectionCount,
    Unavailable,
}
pub(super) struct EditorUi {
    revision: Id,
    observed: Option<Fields>,
    pending: Option<Pending>,
}
impl Default for EditorUi {
    fn default() -> Self {
        Self {
            revision: Id::new_v4(),
            observed: None,
            pending: None,
        }
    }
}
impl EditorUi {
    pub(super) fn pending(&self) -> bool {
        self.pending.is_some()
    }
    fn rotate(&mut self, fields: Fields) {
        self.revision = Id::new_v4();
        self.observed = Some(fields);
        self.pending = None;
    }
    #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
    pub(super) fn fixture_pending(&self) -> Option<Pending> {
        self.pending.clone()
    }
}
impl View {
    pub(super) fn reconcile_local_memory_fields(&mut self, changed: bool, cx: &App) {
        let fields = Fields::capture(self, cx);
        if changed || self.local_memory_editor.observed.as_ref() != Some(&fields) {
            self.local_memory_editor.rotate(fields);
        }
    }
    pub(super) fn retire_local_memory_action(&mut self, cx: &App) {
        let fields = Fields::capture(self, cx);
        self.local_memory_editor.rotate(fields);
    }
    pub(super) fn local_memory_action_pin(&self, id: Id, cx: &App) -> Option<ActionPin> {
        if !self.dot_memory_edit_allowed(id)
            || self.workbench_page != WorkbenchPage::Chat
            || self.workbench_section_closed.is_some()
            || self.room_creating
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || self.direct_reader.is_some()
            || self.memory_migration_dialog.is_some()
        {
            return None;
        }
        let account = self
            .data
            .active_account(id, RouteUse::Direct)
            .ok()?
            .account();
        if account.provider != Provider::Dot
            || !account
                .remote_profile
                .as_deref()
                .is_some_and(conclave::dot::valid_id)
            || !account
                .remote_room
                .as_deref()
                .is_some_and(conclave::dot::valid_id)
        {
            return None;
        }
        let origin = self.dot_memory_draft_origin.as_ref();
        if origin.is_some_and(|origin| !origin.matches(&self.data, id)) {
            return None;
        }
        Some(ActionPin {
            account: account.clone(),
            lifecycle: self.data.account_lifecycle_revision(id).ok()?,
            credential: self.credentials.generation(id),
            route: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
            revision: self.local_memory_editor.revision,
            fields: Fields::capture(self, cx),
            origin: origin.map(|origin| origin.summary().clone()),
        })
    }
    pub(super) fn local_memory_action_current(
        &self,
        pin: &ActionPin,
        w: &mut Window,
        cx: &mut App,
    ) -> bool {
        !w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
            && self.local_memory_action_pin(pin.account_id(), cx).as_ref() == Some(pin)
    }
    pub(super) fn local_memory_choice_allowed(
        &self,
        pin: &ActionPin,
        choice: Choice,
        cx: &App,
    ) -> bool {
        self.local_memory_action_pin(pin.account_id(), cx).as_ref() == Some(pin)
            && !self.local_memory_editor.pending()
            && !self.sealed_memory.lifecycle_work_pending(cx)
            && match choice {
                Choice::Source => pin.origin.is_none(),
                Choice::Destination => pin.origin.is_some(),
            }
    }
    pub(super) fn choose_local_memory_path(
        &mut self,
        pin: &ActionPin,
        choice: Choice,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.local_memory_action_current(pin, w, cx)
            || !self.local_memory_choice_allowed(pin, choice, cx)
        {
            return;
        }
        // New chooser retires old painted reviews, but does not alter any
        // edited text/origin or encrypted editor operation.
        match choice {
            Choice::Source => self.dot_memory_source_review = None,
            Choice::Destination => self.dot_memory_save_review = None,
        }
        self.retire_local_memory_action(cx);
        let Some(action) = self.local_memory_action_pin(pin.account_id(), cx) else {
            return;
        };
        let pending = Pending { action, choice };
        self.local_memory_editor.pending = Some(pending.clone());
        self.dot_memory_edit_feedback = Some((
            "Choose a local Markdown path. Nothing read or saved.".into(),
            false,
        ));
        cx.notify();
        match choice {
            Choice::Source => {
                let response = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some("Choose saved memory snapshot".into()),
                });
                cx.spawn_in(w, async move |weak, cx| {
                    let result = match response.await {
                        Ok(Ok(Some(paths))) if paths.len() == 1 => Ok(paths.into_iter().next()),
                        Ok(Ok(None)) => Ok(None),
                        Ok(Ok(Some(_))) => Err(Failure::SelectionCount),
                        _ => Err(Failure::Unavailable),
                    };
                    let _ = weak.update_in(cx, |v, w, cx| {
                        v.finish_local_memory_choice(&pending, result, w, cx)
                    });
                })
                .detach();
            }
            Choice::Destination => {
                let Some(dirs) = directories::BaseDirs::new() else {
                    self.finish_local_memory_choice(&pending, Err(Failure::Unavailable), w, cx);
                    return;
                };
                let response = cx.prompt_for_new_path(dirs.home_dir(), Some("memory-draft.md"));
                cx.spawn_in(w, async move |weak, cx| {
                    let result = match response.await {
                        Ok(Ok(path)) => Ok(path),
                        _ => Err(Failure::Unavailable),
                    };
                    let _ = weak.update_in(cx, |v, w, cx| {
                        v.finish_local_memory_choice(&pending, result, w, cx)
                    });
                })
                .detach();
            }
        }
    }
    pub(super) fn finish_local_memory_choice(
        &mut self,
        pending: &Pending,
        result: std::result::Result<Option<PathBuf>, Failure>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.local_memory_editor.pending.as_ref() != Some(pending) {
            return;
        }
        let current = self.local_memory_action_current(&pending.action, w, cx)
            && !self.sealed_memory.lifecycle_work_pending(cx);
        self.retire_local_memory_action(cx);
        if !current {
            cx.notify();
            return;
        }
        let feedback = match result {
            Ok(Some(path)) => {
                if let Some(value) = path.to_str().filter(|s| {
                    path.is_absolute() && s.len() <= 4096 && !s.chars().any(|c| {
                        c.is_control() || matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                    })
                }) {
                    let (field, previous) = match pending.choice {
                        Choice::Source => (&self.dot_memory_source_path, &pending.action.fields.source),
                        Choice::Destination => (&self.dot_memory_draft_path, &pending.action.fields.destination),
                    };
                    field.update(cx, |input, cx| input.set_value(value, w, cx));
                    if field.read(cx).value().as_ref() == value {
                        ("Path selected. Review before reading or saving.".into(), false)
                    } else {
                        field.update(cx, |input, cx| input.set_value(previous, w, cx));
                        ("Choose a path that can be represented exactly. Nothing read or saved.".into(), true)
                    }
                } else {
                    ("Choose one absolute local Markdown path. Nothing read or saved.".into(), true)
                }
            }
            Ok(None) => ("File chooser cancelled. Nothing read or saved.".into(), false),
            Err(Failure::SelectionCount) => ("Choose exactly one local Markdown file. Nothing read or saved.".into(), true),
            Err(Failure::Unavailable) => {
                #[cfg(target_os = "linux")]
                let message = "System file chooser unavailable. Check XDG desktop portal FileChooser support. Nothing read or saved.";
                #[cfg(not(target_os = "linux"))]
                let message = "System file chooser unavailable. Nothing read or saved.";
                (message.into(), true)
            }
        };
        self.local_memory_editor.observed = Some(Fields::capture(self, cx));
        self.dot_memory_edit_feedback = Some(feedback);
        cx.notify();
    }
}

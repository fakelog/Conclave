//! Exact session-only prompt-library row actions. A painted row is not a
//! reusable authorization for a different modal, route, or template revision.
use super::*;
use conclave::{MemberEpoch, RelayCaps, prompts::PromptTemplate, room_ownership::RoomOwner};
use gpui_kit::component::dialog::DialogId;
use std::rc::Rc;

#[derive(PartialEq, Eq)]
enum RoutePin {
    Account(
        Box<Account>,
        Option<RoomOwner>,
        Option<MemberEpoch>,
        Option<Id>,
    ),
    Group {
        name: String,
        mode: RoomMode,
        caps: RelayCaps,
        members: Vec<(Account, MemberEpoch, Option<RoomOwner>, Option<Id>)>,
        selected: BTreeSet<Id>,
    },
    Local,
}
#[derive(PartialEq, Eq)]
pub(super) struct LibraryScope {
    dialog: DialogId,
    selection: Selection,
    pane: DotPane,
    group_management: bool,
    settings: Option<app_settings::SettingsScopePin>,
    query: SharedString,
    category: Option<String>,
    route: RoutePin,
}
#[derive(PartialEq, Eq)]
pub(super) struct RowPin {
    scope: Rc<LibraryScope>,
    template: PromptTemplate,
}
impl RowPin {
    pub(super) fn new(scope: Rc<LibraryScope>, template: &PromptTemplate) -> Self {
        Self {
            scope,
            template: template.clone(),
        }
    }
    pub(super) fn template(&self) -> &PromptTemplate {
        &self.template
    }
    pub(super) fn dialog(&self) -> DialogId {
        self.scope.dialog
    }
}
#[derive(PartialEq, Eq)]
pub(super) struct EditorPin {
    scope: LibraryScope,
    revision: Id,
    fields: [SharedString; 5],
}
pub(super) struct DeleteReview {
    id: Id,
    row: Rc<RowPin>,
}
impl DeleteReview {
    pub(super) fn id(&self) -> Id {
        self.id
    }
    pub(super) fn matches_row(&self, row: &RowPin) -> bool {
        self.row.as_ref() == row
    }
}
impl View {
    pub(super) fn prompt_library_scope(&self, cx: &App) -> Option<LibraryScope> {
        if !self.prompt_tool_scope_ok(cx) {
            return None;
        }
        let (dialog, selection, WorkbenchPage::Prompts) = self.workbench_tool? else {
            return None;
        };
        let route = match selection {
            Selection::Account(id) => {
                let account = self.data.account(id).ok()?.clone();
                let owner = self.data.room_owner(id).ok();
                let epoch = match owner {
                    Some(RoomOwner::Group(room)) => Some(
                        self.data
                            .rooms
                            .iter()
                            .find(|r| r.id == room)?
                            .member_epoch(id)
                            .ok()?,
                    ),
                    _ => None,
                };
                RoutePin::Account(
                    Box::new(account),
                    owner,
                    epoch,
                    self.credentials.generation(id),
                )
            }
            Selection::Room(id) => {
                let room = self.data.rooms.iter().find(|r| r.id == id)?;
                let mut members = Vec::with_capacity(room.members.len());
                for member in &room.members {
                    members.push((
                        self.data.account(*member).ok()?.clone(),
                        room.member_epoch(*member).ok()?,
                        self.data.room_owner(*member).ok(),
                        self.credentials.generation(*member),
                    ));
                }
                let selected = self
                    .group_recipients
                    .as_ref()
                    .filter(|s| s.matches(&self.data, id))
                    .map(|s| s.selected.clone())
                    .unwrap_or_default();
                RoutePin::Group {
                    name: room.name.clone(),
                    mode: room.mode,
                    caps: room.caps,
                    members,
                    selected,
                }
            }
            _ => RoutePin::Local,
        };
        Some(LibraryScope {
            dialog,
            selection,
            pane: self.dot_pane,
            group_management: self.group_management,
            settings: self.prompt_settings_scope.clone(),
            query: self.prompt_query.read(cx).value(),
            category: self.prompt_category_filter.clone(),
            route,
        })
    }
    pub(super) fn prompt_editor_fields(&self, cx: &App) -> [SharedString; 5] {
        [
            self.prompt_title.read(cx).value(),
            self.prompt_description.read(cx).value(),
            self.prompt_alias.read(cx).value(),
            self.prompt_category.read(cx).value(),
            self.prompt_body.read(cx).value(),
        ]
    }
    pub(super) fn prompt_editor_pin(&self, cx: &App) -> Option<EditorPin> {
        self.prompt_editor_open.then_some(())?;
        Some(EditorPin {
            scope: self.prompt_library_scope(cx)?,
            revision: self.prompt_editor_revision,
            fields: self.prompt_editor_fields(cx),
        })
    }
    pub(super) fn prompt_editor_current(&self, pin: &EditorPin, cx: &App) -> bool {
        self.prompt_editor_pin(cx).as_ref() == Some(pin)
    }
    pub(super) fn prompt_editor_changed(&mut self, force: bool, cx: &mut Context<Self>) {
        let fields = self.prompt_editor_fields(cx);
        if force || fields != self.prompt_editor_observed {
            self.prompt_editor_observed = fields;
            self.prompt_editor_revision = Id::new_v4();
        }
        cx.notify();
    }
    pub(super) fn prompt_cancel_editor(
        &mut self,
        pin: &EditorPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.prompt_editor_current(pin, cx) {
            self.prompt_reset(w, cx);
        }
    }
    /// Also used for the existing editor's original-template revision guard.
    pub(super) fn prompt_row_scope_current(&self, pin: &RowPin, cx: &App) -> bool {
        self.prompt_library_scope(cx).as_ref() == Some(pin.scope.as_ref())
            && self.data.prompts.get(pin.template.id).ok() == Some(&pin.template)
    }
    pub(super) fn prompt_row_action_current(&self, pin: &RowPin, cx: &App) -> bool {
        !self.prompt_editor_open
            && self.prompt_fill.is_none()
            && self.prompt_transfer.is_none()
            && self.prompt_row_scope_current(pin, cx)
    }
    #[cfg(test)]
    pub(super) fn prompt_row_pin(&self, id: Id, cx: &App) -> Option<Rc<RowPin>> {
        let scope = Rc::new(self.prompt_library_scope(cx)?);
        Some(Rc::new(RowPin::new(scope, self.data.prompts.get(id).ok()?)))
    }
    pub(super) fn prompt_pin_row(&mut self, pin: &RowPin, pinned: bool, cx: &mut Context<Self>) {
        let result = (|| -> conclave::Result<()> {
            if !self.prompt_row_action_current(pin, cx) {
                return Err(Error::Conflict);
            }
            let mut next = self.data.clone();
            next.prompts
                .pin(pin.template.id, pinned, conclave::now_ms())?;
            self.store.save(&next)?;
            self.data = next;
            Ok(())
        })();
        self.status = match result {
            Ok(()) => "Local prompt library updated.".into(),
            Err(e) => format!("Prompt row changed: {e}. Select again."),
        };
        cx.notify();
    }
    pub(super) fn begin_prompt_delete(&mut self, pin: &Rc<RowPin>, cx: &mut Context<Self>) {
        if !self.prompt_row_action_current(pin, cx) {
            self.status = "Prompt row changed; select it again. Nothing deleted.".into();
            cx.notify();
            return;
        }
        self.prompt_delete_review = Some(DeleteReview {
            id: Id::new_v4(),
            row: pin.clone(),
        });
        cx.notify();
    }
    pub(super) fn confirm_prompt_delete(&mut self, expected: Id, cx: &mut Context<Self>) {
        let result = (|| -> conclave::Result<()> {
            let review = self
                .prompt_delete_review
                .as_ref()
                .filter(|review| review.id == expected)
                .ok_or(Error::Conflict)?;
            if !self.prompt_row_action_current(&review.row, cx) {
                return Err(Error::Conflict);
            }
            let mut next = self.data.clone();
            next.prompts.delete(review.row.template.id)?;
            self.store.save(&next)?;
            self.data = next;
            self.prompt_delete_review = None;
            Ok(())
        })();
        self.status = match result {
            Ok(()) => "Local prompt deleted.".into(),
            Err(e) => format!("Prompt deletion review changed: {e}. Nothing deleted."),
        };
        cx.notify();
    }
    pub(super) fn cancel_prompt_delete(&mut self, expected: Id, cx: &mut Context<Self>) {
        if self
            .prompt_delete_review
            .as_ref()
            .is_some_and(|review| review.id == expected)
        {
            self.prompt_delete_review = None;
            cx.notify();
        }
    }
}

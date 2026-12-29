//! Exact local page creation review. The existing account-wide POST remains
//! unchanged; no stale painted action may consume a different draft.
use super::*;
use conclave::{
    MemberEpoch,
    active_route::{RouteUse, WorkerRoutePin},
    dot::{PageDraft, PageLayout, PageReceipt},
    room_ownership::RoomOwner,
};
use gpui_kit::component::WindowExt as _;

#[derive(Clone, PartialEq, Eq)]
struct PageScope {
    account: Account,
    owner: RoomOwner,
    epoch: Option<MemberEpoch>,
    credential_generation: Option<Id>,
    navigation: Id,
    settings: Id,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct PageFormPin {
    scope: PageScope,
    form_revision: Id,
    preview_generation: Id,
    literal_title: String,
    layout: PageLayout,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct PageReviewPin {
    id: Id,
    form: PageFormPin,
}

pub(super) struct PageReview {
    pin: PageReviewPin,
    draft: PageDraft,
}
impl PageReview {
    pub(super) fn account_id(&self) -> Id {
        self.draft.account_id()
    }
}

struct PagePending {
    id: Id,
    scope: PageScope,
    cancel: Arc<AtomicBool>,
}

pub(super) struct PageEditor {
    form_revision: Id,
    form_title: String,
    preview_generation: Id,
    pending: Option<PagePending>,
}
impl PageEditor {
    pub(super) fn lifecycle_work_pending(&self) -> bool {
        self.pending.is_some()
    }
}
impl Default for PageEditor {
    fn default() -> Self {
        Self {
            form_revision: Id::new_v4(),
            form_title: String::new(),
            preview_generation: Id::new_v4(),
            pending: None,
        }
    }
}

impl View {
    fn page_scope(&self, id: Id) -> Option<PageScope> {
        if self.selection != Selection::Account(id)
            || self.dot_pane != DotPane::Library
            || !self.details_visible()
            || self.workbench_page != WorkbenchPage::Chat
            || self.workbench_section_closed.is_some()
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || self.direct_reader.is_some()
            || self.vault_busy
        {
            return None;
        }
        let active = self.data.active_account(id, RouteUse::Management).ok()?;
        let a = active.account();
        if a.provider != Provider::Dot {
            return None;
        }
        let epoch = match active.owner() {
            RoomOwner::Direct if !self.group_management => None,
            RoomOwner::Group(room) if self.group_management => Some(
                self.data
                    .rooms
                    .iter()
                    .find(|r| r.id == room)?
                    .member_epoch(id)
                    .ok()?,
            ),
            _ => return None,
        };
        Some(PageScope {
            account: a.clone(),
            owner: active.owner(),
            epoch,
            credential_generation: self.credentials.generation(id),
            navigation: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
        })
    }
    fn clear_page_review(&mut self) {
        self.page_editor.preview_generation = Id::new_v4();
        self.dot_page_draft = None;
    }
    pub(super) fn invalidate_page_editor_scope(&mut self) {
        self.clear_page_review();
        if let Some(pending) = self.page_editor.pending.take() {
            pending.cancel.store(true, Ordering::Release);
        }
    }
    pub(super) fn page_title_changed(&mut self, cx: &App) {
        let title = self.dot_page_title.read(cx).value().to_string();
        if self.page_editor.form_title != title {
            self.page_editor.form_title = title;
            self.page_editor.form_revision = Id::new_v4();
            self.clear_page_review();
        }
    }
    pub(super) fn reconcile_page_editor_scope(&mut self) {
        if self
            .page_editor
            .pending
            .as_ref()
            .is_some_and(|p| self.page_scope(p.scope.account.id).as_ref() != Some(&p.scope))
        {
            self.invalidate_page_editor_scope();
        } else if self
            .dot_page_draft
            .as_ref()
            .is_some_and(|r| self.page_scope(r.account_id()).as_ref() != Some(&r.pin.form.scope))
        {
            self.clear_page_review();
        }
    }
    pub(super) fn page_form_pin(&self, id: Id, cx: &App) -> Option<PageFormPin> {
        Some(PageFormPin {
            scope: self.page_scope(id)?,
            form_revision: self.page_editor.form_revision,
            preview_generation: self.page_editor.preview_generation,
            literal_title: self.dot_page_title.read(cx).value().to_string(),
            layout: self.dot_page_layout,
        })
    }
    fn page_form_action_current(
        &self,
        pin: &PageFormPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        !w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
            && !self.outbound_session_busy(pin.scope.account.id, false)
            && self.page_editor.pending.is_none()
            && self.page_form_pin(pin.scope.account.id, cx).as_ref() == Some(pin)
    }
    pub(super) fn select_page_layout(
        &mut self,
        pin: &PageFormPin,
        layout: PageLayout,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.page_form_action_current(pin, w, cx) && self.dot_page_layout != layout {
            self.dot_page_layout = layout;
            self.page_editor.form_revision = Id::new_v4();
            self.clear_page_review();
            cx.notify();
        }
    }
    pub(super) fn preview_dot_page(
        &mut self,
        pin: &PageFormPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.page_form_action_current(pin, w, cx) {
            return;
        }
        // A fresh explicit preview replaces the old one only when its
        // painted form, route and review generation still match.
        self.clear_page_review();
        self.dot_delete_draft = None;
        self.status = match PageDraft::new(&pin.scope.account, &pin.literal_title, pin.layout) {
            Ok(draft) => {
                self.dot_page_draft = Some(PageReview {
                    pin: PageReviewPin {
                        id: Id::new_v4(),
                        form: pin.clone(),
                    },
                    draft,
                });
                "Review account-wide page creation; no request sent.".into()
            }
            Err(e) => e.to_string(),
        };
        cx.notify();
    }
    fn page_review_current(&self, pin: &PageReviewPin, cx: &App) -> bool {
        let form = &pin.form;
        self.page_scope(form.scope.account.id).as_ref() == Some(&form.scope)
            && self.page_editor.form_revision == form.form_revision
            && self.dot_page_title.read(cx).value().as_ref() == form.literal_title.as_str()
            && self.dot_page_layout == form.layout
            && self.dot_page_draft.as_ref().is_some_and(|r| {
                r.pin == *pin
                    && r.draft.matches(&form.scope.account)
                    && r.draft.title() == form.literal_title.trim()
                    && r.draft.layout() == form.layout
            })
    }
    pub(super) fn page_review_pin(&self, cx: &App) -> Option<PageReviewPin> {
        self.dot_page_draft
            .as_ref()
            .filter(|r| self.page_review_current(&r.pin, cx))
            .map(|r| r.pin.clone())
    }
    pub(super) fn discard_page_review(
        &mut self,
        pin: &PageReviewPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !w.has_active_dialog(cx) && !w.has_active_sheet(cx) && self.page_review_current(pin, cx)
        {
            self.clear_page_review();
            cx.notify();
        }
    }
    pub(super) fn create_dot_page(
        &mut self,
        expected: &PageReviewPin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let scope = expected.form.scope.clone();
        let id = scope.account.id;
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.outbound_session_busy(id, false)
            || self.page_editor.pending.is_some()
            || !self.page_review_current(expected, cx)
        {
            return;
        }
        let Ok(pin) =
            WorkerRoutePin::capture(&self.data, &self.credentials, id, RouteUse::Management)
        else {
            return;
        };
        let Ok(Some(secret)) = pin.credential(&self.data, &self.credentials) else {
            return;
        };
        let Some(review) = self.dot_page_draft.take() else {
            return;
        };
        self.clear_page_review();
        self.dot_library_observed = None;
        self.dot_page_title
            .update(cx, |i, cx| i.set_value("", w, cx));
        self.page_title_changed(cx);
        let operation = Id::new_v4();
        let cancel = pin.cancellation();
        self.busy.insert(id, cancel.clone());
        self.page_editor.pending = Some(PagePending {
            id: operation,
            scope: scope.clone(),
            cancel: cancel.clone(),
        });
        self.status = "Creating one reviewed page in selected account…".into();
        cx.notify();
        let draft = review.draft;
        #[cfg(test)]
        {
            self.page_editor_fixture_attempts += 1;
            self.page_editor_fixture_last = Some((draft.title().to_owned(), draft.layout()));
        }
        let task = cx.background_executor().spawn(async move {
            #[cfg(test)]
            let result: conclave::Result<PageReceipt> = {
                drop(secret);
                drop(draft);
                cancel.store(true, Ordering::Release);
                Err(Error::Cancelled)
            };
            #[cfg(not(test))]
            let result: conclave::Result<PageReceipt> = pin.adapter().and_then(|adapter| {
                adapter.dot_create_page(pin.account(), Some(secret.as_str()), draft, &cancel)
            });
            (pin, result)
        });
        cx.spawn_in(w,async move|weak,cx|{
            let (pin,result)=task.await;
            let _=weak.update_in(cx,|this,w,cx|{
                let Some(current)=pin.retire_callback(&this.data,&this.credentials,&mut this.busy) else{return;};
                if !this.page_editor.pending.as_ref().is_some_and(|p|p.id==operation&&p.scope==scope&&pin.owns_lease(Some(&p.cancel))){
                    cx.notify();return;
                }
                this.page_editor.pending=None;
                if current.is_err()||this.page_scope(id).as_ref()!=Some(&scope)
                    || w.has_active_dialog(cx)||w.has_active_sheet(cx)
                {
                    this.status="Page creation not confirmed in current scope. Read library before another creation; no retry.".into();
                    cx.notify();return;
                }
                this.status=match result{
                    Ok(receipt)=>format!("Page accepted: {} • {}. Refresh account library.",receipt.id,receipt.requested_title),
                    Err(e)=>format!("Page creation not confirmed: {e}. Read library before trying again; no retry."),
                };
                cx.notify();
            });
        }).detach();
    }
    pub(super) fn page_create_panel(&self, id: Id, cx: &mut Context<Self>) -> impl IntoElement {
        let pin = self.page_form_pin(id, cx);
        let doc = pin.clone();
        let spatial = pin.clone();
        let confirm = self.page_review_pin(cx);
        let cancel = confirm.clone();
        let busy = self.outbound_session_busy(id, false) || self.page_editor.pending.is_some();
        let confirm_disabled = busy
            || confirm
                .as_ref()
                .is_none_or(|p| p.form.scope.credential_generation.is_none());
        v_flex()
            .gap_1()
            .child(Input::new(&self.dot_page_title))
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        Button::new("dot-page-doc")
                            .label(if self.dot_page_layout == PageLayout::Document {
                                "✓ Document"
                            } else {
                                "Document"
                            })
                            .disabled(busy || doc.is_none())
                            .on_click(cx.listener(move |this, _, w, cx| {
                                if let Some(pin) = doc.as_ref() {
                                    this.select_page_layout(pin, PageLayout::Document, w, cx)
                                }
                            })),
                    )
                    .child(
                        Button::new("dot-page-spatial")
                            .label(if self.dot_page_layout == PageLayout::Spatial {
                                "✓ Spatial"
                            } else {
                                "Spatial"
                            })
                            .disabled(busy || spatial.is_none())
                            .on_click(cx.listener(move |this, _, w, cx| {
                                if let Some(pin) = spatial.as_ref() {
                                    this.select_page_layout(pin, PageLayout::Spatial, w, cx)
                                }
                            })),
                    ),
            )
            .child(
                Button::new("dot-page-preview")
                    .label("Review new page")
                    .disabled(busy || pin.is_none())
                    .on_click(cx.listener(move |this, _, w, cx| {
                        if let Some(pin) = pin.as_ref() {
                            this.preview_dot_page(pin, w, cx)
                        }
                    })),
            )
            .when_some(
                self.dot_page_draft
                    .as_ref()
                    .filter(|r| self.page_review_current(&r.pin, cx)),
                |panel, r| {
                    panel
                        .child(div().text_xs().child(format!(
                            "Create {} page '{}' in account {}",
                            r.draft.layout().as_str(),
                            r.draft.title(),
                            r.pin.form.scope.account.name
                        )))
                        .child(
                            Button::new("dot-page-confirm")
                                .primary()
                                .label("Create reviewed page once")
                                .disabled(confirm_disabled)
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    if let Some(pin) = confirm.as_ref() {
                                        this.create_dot_page(pin, w, cx)
                                    }
                                })),
                        )
                        .child(
                            Button::new("dot-page-cancel")
                                .label("Discard review")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    if let Some(pin) = cancel.as_ref() {
                                        this.discard_page_review(pin, w, cx)
                                    }
                                })),
                        )
                },
            )
    }
}

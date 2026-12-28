//! Reviewed local Dot creation within the existing (single) New bot dialog.
use super::*;
use conclave::dot_account_create::{NewDotAccountReview, NewDotCredentialKind};
use gpui_kit::component::{ActiveTheme as _, dialog::DialogId};

#[derive(Clone, PartialEq, Eq)]
pub(super) struct AddOrigin {
    selection: Selection,
    management: bool,
    settings: Option<app_settings::SettingsScopePin>,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct AddAccountFormPin {
    provider: Provider,
    name: SharedString,
    endpoint: SharedString,
    model: SharedString,
    proxy: SharedString,
    workspace: SharedString,
    credential_kind: NewDotCredentialKind,
}
impl AddAccountFormPin {
    pub(super) fn account(&self) -> conclave::Result<Account> {
        let mut account = Account::new(&self.name, self.provider, &self.endpoint, &self.model)?;
        account.set_proxy(&self.proxy)?;
        if self.provider == Provider::Dot {
            account.set_dot_account_id(&self.workspace)?;
        }
        Ok(account)
    }
}

pub(super) struct AddDotReview {
    handle: DialogId,
    origin: AddOrigin,
    form: AddAccountFormPin,
    prepared: NewDotAccountReview,
}
impl AddDotReview {
    pub(super) fn new(
        handle: DialogId,
        origin: AddOrigin,
        form: AddAccountFormPin,
        prepared: NewDotAccountReview,
    ) -> Self {
        Self {
            handle,
            origin,
            form,
            prepared,
        }
    }
}
impl View {
    pub(super) fn current_add_origin(&self, cx: &App) -> AddOrigin {
        AddOrigin {
            selection: self.selection,
            management: self.group_management,
            settings: self
                .app_settings_open
                .then(|| self.app_settings_scope_pin(cx)),
        }
    }
    pub(super) fn add_form_pin(&self, cx: &App) -> AddAccountFormPin {
        AddAccountFormPin {
            provider: self.new_provider,
            name: self.name.read(cx).value(),
            endpoint: self.endpoint.read(cx).value(),
            model: self.model.read(cx).value(),
            proxy: self.new_proxy.read(cx).value(),
            workspace: self.add_dot_workspace.read(cx).value(),
            credential_kind: self.add_dot_credential_kind,
        }
    }
    pub(super) fn choose_add_dot_credential_kind(
        &mut self,
        handle: DialogId,
        kind: NewDotCredentialKind,
        cx: &mut Context<Self>,
    ) {
        if self.add_scope_current(handle, cx)
            && self.new_provider == Provider::Dot
            && self.add_review.is_none()
        {
            self.add_dot_credential_kind = kind;
            self.add_error = None;
            cx.notify();
        }
    }
    pub(super) fn add_dot_format_error(kind: NewDotCredentialKind, error: &Error) -> String {
        match error {
            Error::Invalid("select matching workspace before session JSON import") =>
                "Workspace required for session JSON: enter its account.id in ChatGPT workspace ID. No workspace is selected automatically.".into(),
            Error::Conflict =>
                "Credential workspace/account conflicts with the selected destination. Check the explicit workspace ID and token; no workspace is selected automatically.".into(),
            Error::Invalid("Dot credential workspace ID") =>
                "Invalid workspace ID in credential JSON. Use the exact account ID, or paste only the raw accessToken value.".into(),
            Error::Limit => "Credential exceeds the local input limit (64 KiB JSON / 16 KiB access token).".into(),
            Error::Invalid("Dot access token") =>
                "Invalid access token. Paste only accessToken without quotes or Bearer prefix; select a JSON format for an object. Refresh tokens are unsupported.".into(),
            Error::Invalid(_) => match kind {
                NewDotCredentialKind::AccessToken => "Invalid raw access token. Select a JSON format if pasting an object.".into(),
                NewDotCredentialKind::MinimalJson => "Invalid minimal credential JSON. Use a single accessToken/access_token and optional matching workspace ID only. For a full session record select ChatGPT session JSON.".into(),
                NewDotCredentialKind::SessionJson => "Invalid ChatGPT session JSON. Expected a single supported session object with accessToken and account.id; refresh tokens, cookies and extra credential fields are unsupported. Alternatively paste only accessToken as Raw access token.".into(),
            },
            _ => error.to_string(),
        }
    }
    pub(super) fn add_scope_current(&self, handle: DialogId, cx: &App) -> bool {
        self.adding
            && self.add_dialog == Some(handle)
            && !self.vault_busy
            && self.add_origin.as_ref() == Some(&self.current_add_origin(cx))
            && !self.app_settings_has_draft(cx)
    }
    pub(super) fn add_dot_review_id(&self) -> Option<Id> {
        self.add_review.as_ref().map(|r| r.prepared.account().id)
    }
    pub(super) fn add_review_current(&self, handle: DialogId, review_id: Id, cx: &App) -> bool {
        self.add_scope_current(handle, cx)
            && self.add_review.as_ref().is_some_and(|review| {
                review.handle == handle
                    && review.prepared.account().id == review_id
                    && self.add_origin.as_ref() == Some(&review.origin)
                    && self.add_form_pin(cx) == review.form
                    && self.add_secret.read(cx).value().is_empty()
                    && self.data.account(review.prepared.account().id).is_err()
                    && !self.credentials.contains(review.prepared.account().id)
            })
    }
    pub(super) fn back_add_dot_review(
        &mut self,
        handle: DialogId,
        review_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.add_dialog == Some(handle)
            && self.add_review.as_ref().is_some_and(|review| {
                review.handle == handle && review.prepared.account().id == review_id
            })
        {
            self.add_review = None;
            self.add_secret
                .update(cx, |input, cx| input.set_value("", w, cx));
            self.add_error = None;
            self.add_secret.read(cx).focus_handle(cx).focus(w, cx);
            cx.notify();
        }
    }
    pub(super) fn confirm_add_dot(
        &mut self,
        handle: DialogId,
        review_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.add_review_current(handle, review_id, cx) {
            if self.add_dialog == Some(handle) && self.add_dot_review_id() == Some(review_id) {
                self.back_add_dot_review(handle, review_id, w, cx);
                self.add_error = Some("New Dot review expired; enter the credential again.".into());
                cx.notify();
            }
            return;
        }
        let Some(review) = self.add_review.take() else {
            return;
        };
        match review
            .prepared
            .commit(&self.store, &mut self.data, &mut self.credentials, true)
        {
            Ok(id) => {
                self.close_add_dialog(w, cx);
                self.navigate_inner(Selection::Account(id), false, w, cx);
                self.inspector = true;
                self.status="Dot account added locally with a session-only credential. Remote authentication not checked.".into();
            }
            Err(error) => {
                self.add_error = Some(format!(
                    "New Dot account not confirmed: {error}. No credential installed; verify local metadata before retrying."
                ));
                self.status = "No session credential installed.".into();
            }
        }
        cx.notify();
    }
    pub(super) fn add_dot_review_body(&self, max_height: Pixels, cx: &App) -> AnyElement {
        let Some(review) = self.add_review.as_ref() else {
            return div().into_any_element();
        };
        let account = review.prepared.account();
        let muted = cx.theme().muted_foreground;
        v_flex().id("add-dot-review").gap_3().min_h_0().min_w_0().max_h(max_height).overflow_y_scroll()
            .child(div().font_weight(FontWeight::SEMIBOLD).child("Review new Dot account"))
            .child(div().text_sm().text_color(muted).child("Only local metadata will be saved. The reviewed credential is session-only and will not be displayed or verified remotely."))
            .children([
                ("Account",account.name.clone()),
                ("Local ID",account.id.to_string()),
                ("Provider",account.provider.label().into()),
                ("Endpoint",account.base_url.clone()),
                ("Model",if account.model.is_empty(){"Not applicable".into()}else{account.model.clone()}),
                ("Workspace",account.dot_account_id.clone().unwrap_or_else(|| "Default / not selected".into())),
                ("Network route",account.proxy.clone().unwrap_or_else(|| "Direct".into())),
                ("Credential format",review.prepared.kind().label().into()),
            ].into_iter().map(|(label,value)| v_flex().gap_1().min_w_0()
                .child(div().text_xs().text_color(muted).child(label))
                .child(div().text_sm().child(value))))
            .test_support().into_any_element()
    }
}

//! Preserve original explicit clipboard semantics in the two masked Dot fields.
//! The stock GPUI single-line engine otherwise removes tabs and normalizes
//! line breaks before the account's strict credential parser can see them.
use super::*;
use conclave::dot_credentials::{
    MAX_DOT_CREDENTIAL_JSON, normalize_single_line_dot_credential_paste,
};

fn insert_pasted_credential(
    input: &Entity<InputState>,
    clipboard: &ClipboardItem,
    w: &mut Window,
    cx: &mut Context<View>,
) -> conclave::Result<()> {
    let Some(text) = clipboard.text() else {
        return Ok(());
    };
    // No secondary clipboard read, diagnostics, or stored paste snapshot.
    let text = zeroize::Zeroizing::new(text);
    if text.is_empty() {
        return Ok(());
    }
    let (len, selected) = {
        let state = input.read(cx);
        if state.selections().len() != 1 {
            return Err(Error::Invalid("select one credential range"));
        }
        (state.text().len(), state.selected_range())
    };
    let whole = selected == (0..len);
    let normalized = normalize_single_line_dot_credential_paste(&text, whole)?;
    let new_len = len
        .checked_sub(selected.len())
        .and_then(|n| n.checked_add(normalized.len()))
        .ok_or(Error::Limit)?;
    if new_len > MAX_DOT_CREDENTIAL_JSON {
        return Err(Error::Limit);
    }
    // The validated exact text has no normalization-changing control
    // characters. Use the engine's atomic replacement (normal selection and
    // undo semantics) and consume this Paste action to avoid a second read.
    input.update(cx, |state, cx| state.replace(normalized.as_str(), w, cx));
    Ok(())
}

fn paste_error(error: &Error) -> &'static str {
    match error {
        Error::Limit => "Credential paste exceeds the 64 KiB local limit.",
        Error::Invalid("replace entire credential before multiline paste") => {
            "Select the entire credential before pasting multiline text."
        }
        Error::Invalid("embedded whitespace in raw credential paste") => {
            "Credential paste contains embedded tabs or line breaks. Paste one complete access token."
        }
        Error::Invalid("malformed Dot JSON") => {
            "Credential paste contains malformed or incomplete JSON. Paste one complete object."
        }
        Error::Invalid("Dot credential JSON") => {
            "Credential paste does not match the supported object format. Duplicate keys and credential bundles are unsupported."
        }
        _ => "Credential paste rejected. Existing input was not changed.",
    }
}

impl View {
    pub(super) fn paste_new_dot_credential(
        &mut self,
        handle: Option<gpui_kit::component::dialog::DialogId>,
        clipboard: &ClipboardItem,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !handle.is_some_and(|id| self.add_scope_current(id, cx))
            || self.new_provider != Provider::Dot
            || self.add_review.is_some()
        {
            return;
        }
        self.add_error = match insert_pasted_credential(&self.add_secret, clipboard, w, cx) {
            Ok(()) => None,
            Err(error) => Some(paste_error(&error).into()),
        };
        cx.notify();
    }

    pub(super) fn paste_existing_dot_credential(
        &mut self,
        id: Id,
        clipboard: &ClipboardItem,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.install_account_dialog.is_some() || !self.install_account_route_idle(id, cx) {
            return;
        }
        self.status = match insert_pasted_credential(&self.secret, clipboard, w, cx) {
            Ok(()) => "Credential draft pasted locally; review before installing.".into(),
            Err(error) => paste_error(&error).into(),
        };
        cx.notify();
    }
}

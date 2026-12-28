//! Explicit composer-only preparation; no dispatch or recipient mutation.
use super::*;
impl View {
    pub(super) fn group_brief_ready(&self, group: Id, cx: &App) -> bool {
        self.selection == Selection::Room(group)
            && !self.group_management
            && !self.app_settings_open
            && !self.adding
            && !self.room_creating
            && self.workbench_tool.is_none()
            && self.command_palette.is_none()
            && self.saved_document.is_none()
            && !self.vault_busy
            && !self.ownership_busy_ids().contains(&group)
            && self.group_forward.is_none()
            && self.prompt_fill.is_none()
            && !self.reply_intent_pending()
            && !self.restored_draft_stale()
            && !self.attachment_draft_pending(cx)
            && !self.native.has_draft(cx)
            && self.composer.read(cx).value().is_empty()
    }
    pub(super) fn prepare_group_brief(
        &mut self,
        presented: &GroupRecipients,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let group = presented.room;
        let result = (|| -> conclave::Result<String> {
            if !self.group_brief_ready(group, cx)
                || !self.group_forward_action_visible(group, w, cx)
                || &GroupRecipients::presented(&self.data, group, self.group_recipients.as_ref())?
                    != presented
            {
                return Err(Error::Conflict);
            }
            conclave::group_brief::prepare_group_brief(&self.data, group)
        })();
        match result {
            Ok(text) => {
                let end = text.len();
                self.composer.update(cx, |input, cx| {
                    input.set_value(text, w, cx);
                    input.set_selections(vec![(end..end, false)], cx);
                    input.focus_handle(cx).focus(w, cx);
                });
                self.status="Collaboration brief prepared locally. Add your task and explicitly choose recipients/send. Nothing sent.".into();
            }
            Err(e) => {
                self.status = format!(
                    "Collaboration brief not prepared: {e}. Draft and recipients unchanged."
                )
            }
        }
        cx.notify();
    }
}

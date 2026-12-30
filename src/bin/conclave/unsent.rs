//! Local unsent Dot queue UI; a reviewed claim hands exactly one journal row
//! to the existing adapter. There is deliberately no timer/automatic drain.
use super::*;
use conclave::dot_unsent::{QueueMove, QueueReview};
use gpui_kit::component::{ActiveTheme, WindowExt as _};
#[path = "unsent_edit.rs"]
pub(crate) mod unsent_edit;

#[derive(Clone, PartialEq, Eq)]
struct UnsentSendAction {
    opening: Id,
    account: Id,
    navigation: Id,
    settings: Id,
    pane: DotPane,
    page: WorkbenchPage,
    approval: String,
}

struct OpenedUnsentReview {
    action: UnsentSendAction,
    review: QueueReview,
}

#[derive(Default)]
pub(super) struct UnsentUi {
    pub(super) open: bool,
    review: Option<OpenedUnsentReview>,
    cancel: Option<(Id, Id)>,
}
impl UnsentUi {
    pub(super) fn lifecycle_review_pending(&self) -> bool {
        self.review.is_some() || self.cancel.is_some()
    }
}
impl View {
    fn unsent_account(&self, id: Id) -> Option<&Account> {
        if self.selection != Selection::Account(id)
            || self.group_management
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
            || self.dot_pane == DotPane::Native
            || self.data.require_direct_owner(id).is_err()
        {
            return None;
        }
        self.data
            .account(id)
            .ok()
            .filter(|a| a.provider == Provider::Dot)
    }
    pub(super) fn unsent_disabled_reason(
        &self,
        id: Id,
        cx: &Context<Self>,
    ) -> Option<&'static str> {
        if self.unsent_edit_dialog.is_some() {
            return Some("Finish or cancel the local unsent edit first");
        }
        let Some(a) = self.unsent_account(id) else {
            return Some("Queue is available only in direct Dot chat");
        };
        if self.reply_intent_pending() {
            return Some("Cancel reply selection before queueing");
        }
        if self.vault_busy {
            return Some("Credential operation in progress");
        }
        if a.remote_room.is_none() || a.remote_profile.is_none() {
            return Some("Select an exact Dot profile and room");
        }
        if self.native.has_draft(cx)
            || self.dot_image.is_some()
            || self.generic_files_pending(cx)
            || self.prompt_fill.is_some()
        {
            return Some("Queue accepts text only; finish or discard the pending preview");
        }
        if self.restored_draft_stale() {
            return Some("Copy or discard quarantined text first");
        }
        if self.composer.read(cx).value().trim().is_empty() {
            return Some("Enter text to queue");
        }
        None
    }
    /// The stock input emits PressEnter through deferred effects, without
    /// the original text or target. Admit and persist only the exact
    /// current local draft at the typed composer action, before later edits
    /// or navigation can change its meaning. Never send or start a worker.
    pub(super) fn keyboard_queue_unsent(
        &mut self,
        id: Id,
        action: &gpui_kit::component::input::Enter,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // This typed binding, not the separate platform modifier snapshot,
        // establishes the existing Ctrl/Cmd+Enter gesture.
        if !action.secondary
            || action.shift
            || self.selection != Selection::Account(id)
            || w.default_prevented()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || w.has_active_prompt()
            || !self.composer.read(cx).focus_handle(cx).is_focused(w)
            || self.composer.read(cx).is_composing()
        {
            return false;
        }
        // Preserve the current slash negative guard, including disabled
        // matching rows and a matching token not yet painted.
        if self.has_matching_slash_suggestions(cx) {
            return true;
        }
        if self.workbench_page != WorkbenchPage::Chat
            || self.saved_document.is_some()
            || self.direct_reader.is_some()
            || self.unsent_disabled_reason(id, cx).is_some()
        {
            return false;
        }
        self.enqueue_unsent_current(id, w, cx)
    }

    pub(super) fn enqueue_unsent(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        self.enqueue_unsent_current(id, w, cx);
    }
    fn enqueue_unsent_current(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.unsent_edit_dialog.is_some()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || w.has_active_prompt()
        {
            return false;
        }
        if !self.restored_draft_send_ok(cx) {
            return false;
        }
        if let Some(reason) = self.unsent_disabled_reason(id, cx) {
            self.status = reason.into();
            cx.notify();
            return false;
        }
        let text = self.composer.read(cx).value().to_string();
        let queued =
            match self
                .store
                .enqueue_dot_unsent(&mut self.data, id, &self.credentials, text)
            {
                Ok(_) => {
                    self.unsent_ui.open = true;
                    self.unsent_ui.review = None;
                    self.unsent_ui.cancel = None;
                    self.restored_draft = None;
                    self.composer.update(cx, |s, cx| s.set_value("", w, cx));
                    self.status = "Queued locally • nothing sent".into();
                    true
                }
                Err(e) => {
                    self.status = format!("Queue blocked: {e}");
                    false
                }
            };
        cx.notify();
        queued
    }
    pub(super) fn unsent_alias_lease(&self, id: Id) -> bool {
        self.data.account(id).is_ok_and(|a| {
            self.unsent_dispatches
                .values()
                .any(|(t, _)| t.id == id || conclave::room_dispatch_fence::dot_alias(t, a))
        })
    }
    fn unsent_busy(&self, target: &Account) -> bool {
        (self.reply_intent_pending() && self.selection == Selection::Account(target.id))
            || self.vault_busy
            || self
                .data
                .accounts
                .iter()
                .filter(|a| {
                    a.id == target.id || conclave::room_dispatch_fence::dot_alias(target, a)
                })
                .any(|a| {
                    self.proxy_locked(a.id)
                        || self.native.has_job_for(a.id)
                        || self.dot_live.as_ref().is_some_and(|(t, _)| {
                            t.id == a.id || conclave::room_dispatch_fence::dot_alias(t, a)
                        })
                })
    }
    fn open_unsent_review(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        if !self.unsent_ui.open
            || self.unsent_edit_dialog.is_some()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || w.has_active_prompt()
        {
            return;
        }
        self.unsent_ui.review = None;
        self.unsent_ui.cancel = None;
        if self.unsent_account(id).is_none() || self.vault_busy {
            return;
        }
        match self.data.preview_dot_unsent(id, &self.credentials) {
            Ok(review) => {
                let action = UnsentSendAction {
                    opening: Id::new_v4(),
                    account: id,
                    navigation: self.profile_switch_route_generation,
                    settings: self.app_settings_scope_generation,
                    pane: self.dot_pane,
                    page: self.workbench_page,
                    approval: review.approval_sha256().to_owned(),
                };
                self.unsent_ui.review = Some(OpenedUnsentReview { action, review });
            }
            Err(e) => self.status = format!("Queue review blocked: {e}"),
        }
        cx.notify();
    }
    fn move_unsent(&mut self, id: Id, item: Id, direction: QueueMove, cx: &mut Context<Self>) {
        if self.unsent_account(id).is_none() || self.vault_busy || self.unsent_edit_dialog.is_some()
        {
            return;
        }
        self.unsent_ui.review = None;
        self.unsent_ui.cancel = None;
        self.status = match self
            .store
            .move_dot_unsent(&mut self.data, id, item, direction)
        {
            Ok(()) => "Local queue reordered".into(),
            Err(e) => format!("Reorder blocked: {e}"),
        };
        cx.notify();
    }
    fn copy_unsent(&mut self, id: Id, item: Id, cx: &mut Context<Self>) {
        if self.unsent_account(id).is_none() || self.vault_busy || self.unsent_edit_dialog.is_some()
        {
            return;
        }
        if let Some(item) = self
            .data
            .dot_unsent
            .items()
            .iter()
            .find(|i| i.id() == item && i.target().id == id)
        {
            cx.write_to_clipboard(ClipboardItem::new_string(item.text().to_string()));
            self.status = "Unsent text copied locally".into();
            cx.notify();
        }
    }
    fn cancel_unsent(&mut self, id: Id, item: Id, cx: &mut Context<Self>) {
        if self.unsent_account(id).is_none() || self.vault_busy || self.unsent_edit_dialog.is_some()
        {
            return;
        }
        self.unsent_ui.review = None;
        if self.unsent_ui.cancel.take() == Some((id, item)) {
            self.status = match self.store.cancel_dot_unsent(&mut self.data, id, item, true) {
                Ok(()) => "Unsent item removed locally".into(),
                Err(e) => format!("Remove blocked: {e}"),
            };
        } else {
            self.unsent_ui.cancel = Some((id, item));
        }
        cx.notify();
    }
    fn unsent_send_action_current(
        &self,
        action: &UnsentSendAction,
        w: &mut Window,
        cx: &mut App,
    ) -> bool {
        self.unsent_ui.open
            && self.unsent_edit_dialog.is_none()
            && self.profile_switch_route_generation == action.navigation
            && self.app_settings_scope_generation == action.settings
            && self.dot_pane == action.pane
            && self.workbench_page == action.page
            && self.unsent_account(action.account).is_some()
            && !w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
            && !w.has_active_prompt()
            && self.unsent_ui.review.as_ref().is_some_and(|opened| {
                opened.action == *action && opened.review.approval_sha256() == action.approval
            })
    }

    fn discard_unsent_review(
        &mut self,
        action: &UnsentSendAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .unsent_ui
            .review
            .as_ref()
            .is_some_and(|opened| opened.action == *action)
            && !w.has_active_dialog(cx)
            && !w.has_active_sheet(cx)
            && !w.has_active_prompt()
        {
            self.unsent_ui.review = None;
            cx.notify();
        }
    }

    fn send_reviewed_unsent(
        &mut self,
        action: &UnsentSendAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A deferred click belongs only to the exact review that was painted,
        // even if another review has identical text and approval digest.
        if !self.unsent_send_action_current(action, w, cx) {
            return;
        }
        let id = action.account;
        let Some(OpenedUnsentReview { review, .. }) = self.unsent_ui.review.take() else {
            return;
        };
        let Some(target) = self.unsent_account(id).cloned() else {
            cx.notify();
            return;
        };
        // Independent queued text: never reinterpret current composer or attachments.
        if review.item().target() != &target
            || self.unsent_busy(&target)
            || self.native.has_draft(cx)
            || self.dot_image.is_some()
            || self.generic_files_pending(cx)
            || self.prompt_fill.is_some()
        {
            self.status = "Review expired or this route is busy; nothing sent".into();
            cx.notify();
            return;
        }
        let (pin, secret) = match self.capture_direct_text_worker(id) {
            Ok(worker) if worker.0.account() == &target => worker,
            _ => {
                self.status = "Credential or route changed; review again".into();
                cx.notify();
                return;
            }
        };
        let claim = match self.store.claim_dot_unsent(
            &mut self.data,
            &self.credentials,
            &review,
            review.approval_sha256(),
            false,
        ) {
            Ok(claim) => claim,
            Err(e) => {
                self.status = format!("Queue claim blocked: {e}; review again");
                cx.notify();
                return;
            }
        };
        let row = claim.message().clone();
        if claim.target() != pin.account() || !claim.matches_credential(&self.credentials) {
            self.status = "Claim persisted; exact route witness unavailable. Do not retry.".into();
            cx.notify();
            return;
        }
        self.launch_claimed_dot_text(pin, row, secret, true, cx);
    }
    fn toggle_unsent_panel(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.unsent_edit_dialog.is_some()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || w.has_active_prompt()
        {
            return false;
        }
        self.close_unsent_edit(w, cx);
        self.unsent_ui.open = !self.unsent_ui.open;
        self.unsent_ui.review = None;
        self.unsent_ui.cancel = None;
        cx.notify();
        true
    }
    pub(super) fn unsent_panel(&self, id: Id, cx: &mut Context<Self>) -> impl IntoElement {
        let items = self
            .data
            .dot_unsent
            .items()
            .iter()
            .filter(|i| i.target().id == id)
            .collect::<Vec<_>>();
        let count = items.len();
        let mut panel = v_flex().gap_1();
        if count == 0 {
            return panel;
        }
        panel = panel.child(
            Button::new("unsent-toggle")
                .small()
                .ghost()
                .label(format!(
                    "{} local unsent ({count})",
                    if self.unsent_ui.open { "Hide" } else { "Show" }
                ))
                .aria_expanded(self.unsent_ui.open)
                .on_click(cx.listener(|this, _, w, cx| {
                    this.toggle_unsent_panel(w, cx);
                })),
        );
        if !self.unsent_ui.open {
            return panel;
        }
        let preview = self.data.preview_dot_unsent(id, &self.credentials);
        let can_review = preview.is_ok() && !self.vault_busy;
        panel=panel.child(div().text_xs().text_color(cx.theme().muted_foreground).child("Local text only. Nothing is sent until you review and confirm the next item."))
            .child(Button::new("unsent-review-next").small().label("Review Send next").disabled(!can_review).tooltip(if can_review {"Review exact text and target"} else {"Set the credential or remove the invalidated first item"}).on_click(cx.listener(move|this,_,w,cx|this.open_unsent_review(id,w,cx))))
            .child(div().id("unsent-records").max_h(rems(10.)).overflow_y_scroll().child(v_flex().gap_1().children(items.iter().enumerate().map(|(ix,item)|{
                let key=item.id();
                let invalid=item.route_invalidated();
                let cancel=self.unsent_ui.cancel==Some((id,key));
                let edit=self.unsent_edit_button(item,cx);
                v_flex().id(SharedString::from(format!("unsent-row-{key}"))).gap_1().border_1().border_color(cx.theme().border).rounded_md().p_2()
                    .child(div().text_xs().child(format!("{} • {}",ix+1,if invalid {"Target changed; cannot send"}else{"Unsent locally"})))
                    .child(div().text_sm().child(item.text().chars().take(180).collect::<String>()))
                    .child(h_flex().gap_1().flex_wrap()
                        .child(Button::new(SharedString::from(format!("unsent-up-{key}"))).small().ghost().label("Up").disabled(ix==0||self.vault_busy).on_click(cx.listener(move|this,_,_,cx|this.move_unsent(id,key,QueueMove::Up,cx))))
                        .child(Button::new(SharedString::from(format!("unsent-down-{key}"))).small().ghost().label("Down").disabled(ix+1==count||self.vault_busy).on_click(cx.listener(move|this,_,_,cx|this.move_unsent(id,key,QueueMove::Down,cx))))
                        .when_some(edit,|p,b|p.child(b))
                        .child(Button::new(SharedString::from(format!("unsent-copy-{key}"))).small().ghost().label("Copy text").disabled(self.vault_busy).on_click(cx.listener(move|this,_,_,cx|this.copy_unsent(id,key,cx))))
                        .child(Button::new(SharedString::from(format!("unsent-cancel-{key}"))).small().label(if cancel{"Confirm remove unsent"}else{"Remove"}).disabled(self.vault_busy).on_click(cx.listener(move|this,_,_,cx|this.cancel_unsent(id,key,cx))))
                        .when(cancel,|p|p.child(Button::new(SharedString::from(format!("unsent-keep-{key}"))).small().ghost().label("Keep").on_click(cx.listener(|this,_,_,cx|{this.unsent_ui.cancel=None;cx.notify();})))))
                    .test_support()
            }))).test_support());
        if let Some(opened) = self
            .unsent_ui
            .review
            .as_ref()
            .filter(|r| r.review.item().target().id == id)
        {
            let review = &opened.review;
            let send_action = opened.action.clone();
            let cancel_action = opened.action.clone();
            let a = review.item().target();
            let stale = send_action.navigation != self.profile_switch_route_generation
                || send_action.settings != self.app_settings_scope_generation
                || send_action.pane != self.dot_pane
                || send_action.page != self.workbench_page
                || preview
                    .as_ref()
                    .ok()
                    .is_none_or(|v| v.approval_sha256() != review.approval_sha256());
            panel=panel.child(v_flex().id("unsent-review").gap_1().border_1().border_color(cx.theme().border).rounded_md().p_2()
                .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(format!("Send next to {}",a.name)))
                .child(div().text_xs().child(format!("Profile: {} • Room: {}",a.remote_profile.as_deref().unwrap_or(""),a.remote_room.as_deref().unwrap_or(""))))
                .child(div().text_xs().child(format!("Workspace: {} • local account {}",a.dot_account_id.as_deref().unwrap_or("credential default"),a.id)))
                .child(div().text_xs().child(format!("Proxy: {}",a.proxy.as_deref().unwrap_or("direct"))))
                .when(review.requires_credential_reauthorization(),|p|p.child(div().text_xs().child("Credential changed or app restarted. Confirm to authorize this exact text with the current credential.")))
                .when(stale,|p|p.child(div().text_xs().child("Review expired. Review the current head again.")))
                .child(div().id("unsent-exact-text").max_h(rems(7.)).overflow_y_scroll().child(div().text_sm().child(review.item().text().to_string()).test_text(review.item().text().to_string())).test_support())
                .child(h_flex().gap_1()
                    .child(Button::new("unsent-confirm-send").primary().small().label("Send reviewed text once").disabled(stale||self.unsent_busy(a)||self.native.has_draft(cx)||self.dot_image.is_some()||self.generic_files_pending(cx)||self.prompt_fill.is_some()).on_click(cx.listener(move|this,_,w,cx|this.send_reviewed_unsent(&send_action,w,cx))))
                    .child(Button::new("unsent-discard-review").small().ghost().label("Cancel review").on_click(cx.listener(move|this,_,w,cx|this.discard_unsent_review(&cancel_action,w,cx)))))
                .test_support());
        }
        panel
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::{
        component::{Theme, ThemeMode},
        test::TestWindowExt,
    };
    use std::{cell::RefCell, rc::Rc};
    #[::core::prelude::v1::test]
    fn native_unsent_queue_explicit_local_review_and_stale_fence() {
        std::thread::Builder::new()
            .name("unsent-smoke".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise)
            .unwrap()
            .join()
            .unwrap();
    }
    // visible() allows a sliver of the clipped row. The actual stock click
    // uses its full bounds center, which can move when confirmation wraps.
    fn reveal_unsent_pointer_center(w: &mut Window, key: &SharedString, cx: &mut App) {
        w.render_frame(cx);
        for _ in 0..18 {
            let target = w.find(key.clone());
            let pane = w.find("unsent-records").bounds();
            let center = target.bounds().center();
            let viewport = w.viewport_size();
            if target.visible()
                && center.x >= pane.origin.x + px(2.)
                && center.x <= pane.origin.x + pane.size.width - px(2.)
                && center.y >= pane.origin.y + px(2.)
                && center.y <= pane.origin.y + pane.size.height - px(2.)
                && center.x >= px(2.)
                && center.x <= viewport.width - px(2.)
                && center.y >= px(2.)
                && center.y <= viewport.height - px(2.)
            {
                return;
            }
            w.scroll(
                "unsent-records",
                ScrollDelta::Pixels(point(px(0.), pane.center().y - center.y)),
                cx,
            );
            w.render_frame(cx);
        }
        panic!(
            "Unsent pointer center is unreachable: {key}, target {:?}, queue {:?}",
            w.find(key.clone()).bounds(),
            w.find("unsent-records").bounds()
        );
    }
    fn exercise() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("queue.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut a =
            Account::new("Fixture", Provider::Dot, Provider::Dot.default_url(), "").unwrap();
        a.remote_profile = Some("fixture-profile".into());
        a.remote_room = Some("fixture-room".into());
        // Even a regression that erroneously entered Adapter::send cannot
        // connect to a real provider: every request uses this private local
        // socket as an explicit proxy, with no direct fallback. No requests
        // are accepted by the fixture listener.
        let isolated_proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        a.proxy = Some(format!("http://{}", isolated_proxy.local_addr().unwrap()));
        let id = a.id;
        let mut data = Snapshot::default();
        data.add_account(a).unwrap();
        let mut other = Account::new(
            "Second Fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        other.remote_profile = Some("other-profile".into());
        other.remote_room = Some("other-room".into());
        let other_id = other.id;
        data.add_account(other).unwrap();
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
                        size: size(px(1024.), px(900.)),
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
        let handle = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let v = cell.borrow_mut().take().unwrap();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click(SharedString::from(format!("account-{id}")), cx);
            for draft in [
                "first exact queue text",
                "second exact queue text",
                "third exact queue text",
            ] {
                v.update(cx, |v, cx| {
                    v.composer
                        .update(cx, |input, cx| input.set_value(draft, w, cx));
                    cx.notify();
                });
                w.render_frame(cx);
                assert!(w.find("queue-locally").visible());
                assert_ne!(w.find("queue-locally").disabled(), Some(true));
                w.click("queue-locally", cx);
                assert!(v.read(cx).composer.read(cx).value().is_empty());
            }
            assert!(v.read(cx).data.messages(id).is_empty());
            assert!(v.read(cx).busy.is_empty());
            let ids = v
                .read(cx)
                .data
                .dot_unsent
                .items()
                .iter()
                .map(|i| i.id())
                .collect::<Vec<_>>();
            assert_eq!(ids.len(), 3);
            let persisted: Snapshot =
                serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!(persisted.dot_unsent.items().len(), 3);
            // No credential is needed to queue, but review cannot be sent.
            assert_eq!(w.find("unsent-review-next").disabled(), Some(true));
            let third_up = SharedString::from(format!("unsent-up-{}", ids[2]));
            let before_y = w.find(third_up.clone()).bounds().origin.y;
            w.scroll(
                "unsent-records",
                ScrollDelta::Pixels(point(px(0.), px(-120.))),
                cx,
            );
            assert!(
                w.find(third_up.clone()).bounds().origin.y < before_y,
                "queue must own wheel scroll"
            );
            for _ in 0..4 {
                if w.find(third_up.clone()).visible() {
                    break;
                }
                w.scroll(
                    "unsent-records",
                    ScrollDelta::Pixels(point(px(0.), px(-120.))),
                    cx,
                );
            }
            assert!(
                w.find(third_up.clone()).visible(),
                "lower queue controls must be reachable"
            );
            assert_ne!(w.find(third_up.clone()).disabled(), Some(true));
            w.click(third_up, cx);
            assert_eq!(v.read(cx).data.dot_unsent.items()[1].id(), ids[2]);
            w.scroll(
                "unsent-records",
                ScrollDelta::Pixels(point(px(0.), px(500.))),
                cx,
            );
            let down = SharedString::from(format!("unsent-down-{}", ids[0]));
            assert!(w.find(down.clone()).visible());
            w.click(down, cx);
            assert_eq!(v.read(cx).data.dot_unsent.items()[0].id(), ids[2]);
            // Synthetic only. Do not open a provider connection; the only send
            // callback below has stale review and must return before claim.
            v.update(cx, |v, cx| {
                v.credentials.set(id, "FIXTURE_ONLY".into()).unwrap();
                cx.notify();
            });
            w.render_frame(cx);
            for _ in 0..100 {
                if w.find("unsent-review-next").focused() == Some(true) {
                    break;
                }
                w.press("tab", cx);
            }
            assert_eq!(w.find("unsent-review-next").focused(), Some(true));
            w.press("enter", cx);
            let review = v.read(cx).unsent_ui.review.as_ref().unwrap();
            assert_eq!(review.review.item().text(), "third exact queue text");
            assert!(review.review.requires_credential_reauthorization());
            assert!(w.try_find("unsent-exact-text").is_some());
            let old = review.action.clone();
            let before = std::fs::read(&path).unwrap();
            // Reopen the same head without even changing its approval digest.
            // The old painted confirm and cancel must not act on the new
            // user review, even though core would accept that newer review.
            w.click("unsent-review-next", cx);
            let current = v.read(cx).unsent_ui.review.as_ref().unwrap().action.clone();
            assert_eq!(current.approval, old.approval);
            assert_ne!(current.opening, old.opening);
            v.update(cx, |v, cx| {
                assert!(v.unsent_send_action_current(&current, w, cx));
                v.send_reviewed_unsent(&old, w, cx);
                v.discard_unsent_review(&old, w, cx);
                assert!(
                    v.unsent_ui
                        .review
                        .as_ref()
                        .is_some_and(|r| r.action == current)
                );
                assert!(v.busy.is_empty());
                assert!(v.data.messages(id).is_empty());
            });
            assert_eq!(std::fs::read(&path).unwrap(), before);
            let cover = w.open_dialog(cx, |d, _, _| d.title("Synthetic cover"));
            w.render_frame(cx);
            v.update(cx, |v, cx| {
                v.send_reviewed_unsent(&current, w, cx);
                assert!(
                    v.unsent_ui
                        .review
                        .as_ref()
                        .is_some_and(|r| r.action == current)
                );
                assert!(v.busy.is_empty());
            });
            w.close_dialog_by_id(cover, cx);
            assert_eq!(std::fs::read(&path).unwrap(), before);
            v.update(cx, |v, cx| {
                v.credentials.set(id, "FIXTURE_ROTATED".into()).unwrap();
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(w.find("unsent-confirm-send").disabled(), Some(true));
            v.update(cx, |v, cx| v.send_reviewed_unsent(&current, w, cx));
            assert!(v.read(cx).busy.is_empty());
            assert!(v.read(cx).data.messages(id).is_empty());
            assert_eq!(v.read(cx).data.dot_unsent.items().len(), 3);
            assert!(v.read(cx).status.contains("claim blocked"));
            let remove = SharedString::from(format!("unsent-cancel-{}", ids[1]));
            reveal_unsent_pointer_center(w, &remove, cx);
            assert_eq!(w.find(remove.clone()).label(), Some("Remove"));
            w.click(remove.clone(), cx);
            assert_eq!(v.read(cx).data.dot_unsent.items().len(), 3);
            assert_eq!(v.read(cx).unsent_ui.cancel, Some((id, ids[1])));
            w.render_frame(cx);
            assert_eq!(
                w.find(remove.clone()).label(),
                Some("Confirm remove unsent")
            );
            // The longer confirm label and Keep button can wrap the row.
            // Recalculate the actual painted center after that new geometry.
            reveal_unsent_pointer_center(w, &remove, cx);
            assert_ne!(w.find(remove.clone()).disabled(), Some(true));
            w.click(remove, cx);
            assert!(v.read(cx).unsent_ui.cancel.is_none());
            assert_eq!(v.read(cx).data.dot_unsent.items()[0].id(), ids[2]);
            assert_eq!(v.read(cx).data.dot_unsent.items().len(), 2);
            let persisted: Snapshot =
                serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!(persisted.dot_unsent.items()[0].id(), ids[2]);
            assert!(persisted.messages(id).is_empty());
            w.render_frame(cx);
            w.click("unsent-review-next", cx);
            assert!(v.read(cx).unsent_ui.review.is_some());
            w.click(SharedString::from(format!("account-{other_id}")), cx);
            assert!(v.read(cx).selection == Selection::Account(other_id));
            assert!(v.read(cx).unsent_ui.review.is_none());
            assert!(w.try_find("unsent-confirm-send").is_none());
            assert!(w.try_find("unsent-toggle").is_none());
            w.click(SharedString::from(format!("account-{id}")), cx);
            assert!(v.read(cx).unsent_ui.review.is_none());
            assert!(w.try_find("unsent-confirm-send").is_none());
            assert_eq!(v.read(cx).data.dot_unsent.items().len(), 2);
            v.update(cx, |v, cx| {
                v.credentials.remove(id);
                cx.notify();
            });
            assert!(v.read(cx).dot_live.is_none());
            assert!(v.read(cx).dot_watch.is_none());
        })
        .unwrap();
        cx.run_until_parked();
        let screen = cx.capture_screenshot(handle).unwrap();
        assert!(screen.pixels().any(|p| p.0 != screen.get_pixel(0, 0).0));
    }
}

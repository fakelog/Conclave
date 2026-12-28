//! Explicit local first step of BotArk MIT DotOrganizeMemory (deep mode,
//! dotClient.ts:2030-2038). The original prompt is not sent, no private
//! context is added, and the subsequent fast export remains separate.
use super::*;
use gpui_kit::component::WindowExt as _;

// Exact original MIT prompt (not a translation or a new API contract).
const ORGANIZE_PROMPT: &str = "请把你目前记得的所有关于我的信息整理成一份结构化的 Markdown 记忆快照（以 `# Dot 记忆快照` 开头，包含：1. 身份 2. 项目与技术栈 3. 语言与回复偏好 4. 待办与目标 5. 历史重要上下文），并区分我明确告诉你的信息与账号历史背景，方便我备份或跨账号迁移。";

#[derive(Clone, PartialEq, Eq)]
struct MemoryOrganizePin {
    account: Account,
    credential_generation: Id,
    navigation: Id,
    settings: Id,
    draft_revision: Id,
}

impl View {
    fn memory_organize_pin(&self, id: Id, cx: &App) -> Option<MemoryOrganizePin> {
        if self.selection != Selection::Account(id)
            || self.dot_pane != DotPane::Goals
            || !self.details_visible()
            || self.workbench_page != WorkbenchPage::Chat
            || self.workbench_section_closed.is_some()
            || self.group_management
            || self.app_settings_open
            || self.adding
            || self.room_creating
            || self.vault_busy
            || self.workbench_tool.is_some()
            || self.command_palette.is_some()
            || self.saved_document.is_some()
            || self.direct_reader.is_some()
            || self.memory_migration_dialog.is_some()
            || self.verified_memory_pending.is_some()
            || self.verified_memory_review.is_some()
            || self.direct_search.is_some()
            || !self.composer.read(cx).value().is_empty()
            || self.composer.read(cx).is_composing()
            || self.restored_draft.is_some()
            || self.prompt_fill.is_some()
            || self.reply_intent_pending()
            || self.attachment_draft_pending(cx)
            || self.generic_files_pending(cx)
            || self.native.has_draft(cx)
            || self.dot_watch.is_some()
            || self.direct_dot_send_blocked(id)
            || self
                .data
                .dot_unsent
                .items()
                .iter()
                .any(|item| item.target().id == id)
            || self.kept_drafts.entries().iter().any(|draft| {
                draft.pin().target() == conclave::local_drafts::DraftTarget::Direct(id)
            })
        {
            return None;
        }
        let account = self
            .data
            .active_account(id, conclave::active_route::RouteUse::Direct)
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
        Some(MemoryOrganizePin {
            account: account.clone(),
            credential_generation: self.credentials.generation(id)?,
            navigation: self.profile_switch_route_generation,
            settings: self.app_settings_scope_generation,
            draft_revision: self.dot_starter_draft_revision,
        })
    }

    fn prepare_memory_organize_request(
        &mut self,
        expected: &MemoryOrganizePin,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self.memory_organize_pin(expected.account.id, cx).as_ref() != Some(expected)
        {
            return false;
        }
        self.dot_starter_draft_revision = Id::new_v4();
        self.composer
            .update(cx, |input, cx| input.set_value(ORGANIZE_PROMPT, w, cx));
        self.composer.read(cx).focus_handle(cx).focus(w, cx);
        self.status =
            "Memory organization request prepared as a local chat draft; nothing sent.".into();
        cx.notify();
        true
    }

    pub(super) fn memory_organize_panel(&self, id: Id, cx: &mut Context<Self>) -> impl IntoElement {
        let pin = self.memory_organize_pin(id, cx);
        v_flex().gap_1()
            .child(Button::new("dot-memory-organize-prepare").small()
                .label("Prepare memory organization request")
                .disabled(pin.is_none())
                .tooltip("Insert the original Dot request into an empty direct chat draft; no send")
                .on_click(cx.listener(move |this, _, w, cx| {
                    if let Some(pin) = pin.as_ref() {
                        this.prepare_memory_organize_request(pin, w, cx);
                    }
                })))
            .child(div().text_xs().text_color(cx.theme().muted_foreground)
                .child("Prepare the original request to organize remembered information. Review and send it yourself; then use the separate verified history/export controls. No automatic send or extraction."))
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn native_memory_organize_inserts_only_exact_local_direct_draft() {
        for (width, height) in [(1440., 900.), (1024., 768.)] {
            std::thread::Builder::new()
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise(width, height))
                .unwrap()
                .join()
                .unwrap();
        }
    }

    fn exercise(width: f32, height: f32) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut ids = Vec::new();
        for (name, suffix) in [
            ("Memory fixture", "direct"),
            ("Other fixture", "other"),
            ("Grouped fixture", "grouped"),
        ] {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("profile-{suffix}"));
            a.remote_room = Some(format!("room-{suffix}"));
            ids.push(a.id);
            data.add_account(a).unwrap();
        }
        let (id, other, grouped) = (ids[0], ids[1], ids[2]);
        let group = data
            .create_owned_room("Synthetic group", vec![grouped], conclave::RoomMode::Manual)
            .unwrap();
        store.save(&data).unwrap();
        let baseline = std::fs::read(&path).unwrap();
        let capture = Rc::new(RefCell::new(None::<Entity<View>>));
        let slot = capture.clone();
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
                        size: size(px(width), px(height)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |w, cx| {
                    let v = cx.new(move |cx| View::new(store, data, w, cx));
                    *slot.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        cx.run_until_parked();
        let window = cx.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = capture.borrow_mut().take().unwrap();
        let old = cx
            .update_window(window, |_, w, cx| {
                view.update(cx, |v, cx| {
                    v.navigate(Selection::Account(id), w, cx);
                    v.credentials
                        .set(id, "synthetic-memory-organize".into())
                        .unwrap();
                    v.inspector = true;
                    assert!(v.open_inspector_pane(id, DotPane::Goals, w, cx));
                    cx.notify();
                });
                w.render_frame(cx);
                crate::reveal_inspector_section(w, "dot-memory-organize-prepare", cx);
                let old = view.read(cx).memory_organize_pin(id, cx).unwrap();
                w.click("dot-memory-organize-prepare", cx);
                let v = view.read(cx);
                assert_eq!(v.composer.read(cx).value().as_ref(), ORGANIZE_PROMPT);
                assert!(v.composer.read(cx).focus_handle(cx).is_focused(w));
                assert!(v.memory_organize_pin(id, cx).is_none());
                assert!(v.data.messages(id).is_empty() && v.data.dot_unsent.items().is_empty());
                assert!(v.busy.is_empty() && v.dot_live.is_none() && v.dot_watch.is_none());
                assert_eq!(std::fs::read(&path).unwrap(), baseline);
                old
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.composer
                    .update(cx, |i, cx| i.set_value("Existing literal draft", w, cx));
                assert!(!v.prepare_memory_organize_request(&old, w, cx));
                assert_eq!(
                    v.composer.read(cx).value().as_ref(),
                    "Existing literal draft"
                );
                v.composer.update(cx, |i, cx| i.set_value("", w, cx));
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                assert!(!v.prepare_memory_organize_request(&old, w, cx));
                let current = v.memory_organize_pin(id, cx).unwrap();
                v.navigate(Selection::Account(other), w, cx);
                v.navigate(Selection::Account(id), w, cx);
                assert!(v.open_inspector_pane(id, DotPane::Goals, w, cx));
                assert!(!v.prepare_memory_organize_request(&current, w, cx));
                let fresh = v.memory_organize_pin(id, cx).unwrap();
                v.credentials
                    .set(id, "synthetic-rotated-memory-organize".into())
                    .unwrap();
                assert!(!v.prepare_memory_organize_request(&fresh, w, cx));
                assert!(v.composer.read(cx).value().is_empty());
                v.navigate(Selection::Room(group), w, cx);
                v.manage_group_account(group, grouped, w, cx);
                v.credentials
                    .set(grouped, "synthetic-grouped-memory".into())
                    .unwrap();
                assert!(v.open_inspector_pane(grouped, DotPane::Goals, w, cx));
                assert!(v.group_management);
                assert!(v.memory_organize_pin(grouped, cx).is_none());
                assert!(!v.prepare_memory_organize_request(&fresh, w, cx));
                assert!(v.composer.read(cx).value().is_empty());
                assert!(v.busy.is_empty());
                assert_eq!(std::fs::read(&path).unwrap(), baseline);
            });
            w.render_frame(cx);
            assert!(w.try_find("dot-memory-organize-prepare").is_none());
        })
        .unwrap();
    }
}

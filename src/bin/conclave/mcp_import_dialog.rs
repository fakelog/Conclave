//! User-pasted local MCP configuration. Review and save only; no connection,
//! subprocess, workspace scan or tool invocation.
use super::*;
use conclave::mcp_import::{MAX_MCP_IMPORT_BYTES, McpImportReview};
use gpui_kit::component::{WindowExt as _, dialog::DialogId};

pub(super) struct McpImportDialog {
    handle: DialogId,
    input: Entity<TextareaState>,
    review: Option<McpImportReview>,
    error: Option<String>,
}
impl View {
    fn mcp_import_matches(&self, handle: DialogId) -> bool {
        self.mcp_import_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle)
    }
    fn mcp_import_current(&self, handle: DialogId) -> bool {
        self.mcp_scope_ok() && self.mcp_import_matches(handle)
    }
    fn clear_mcp_import_dialog(
        &mut self,
        handle: DialogId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.mcp_import_matches(handle) {
            let d = self.mcp_import_dialog.take().unwrap();
            d.input.update(cx, |input, cx| input.set_value("", w, cx));
            cx.notify();
        }
    }
    pub(super) fn close_mcp_import_dialog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(handle) = self.mcp_import_dialog.as_ref().map(|d| d.handle) {
            self.clear_mcp_import_dialog(handle, w, cx);
            w.close_dialog_by_id(handle, cx);
        }
    }
    pub(super) fn open_mcp_import_dialog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.mcp_import_dialog.is_some() || !self.mcp_action_visible(w, cx) {
            return;
        }
        let input = cx.new(|cx| {
            TextareaState::new(w, cx).placeholder(
                r#"{"mcpServers":{"local":{"url":"http://127.0.0.1:8787/mcp","type":"http"}}}"#,
            )
        });
        cx.observe(&input, |this, observed, cx| {
            if let Some(d) = this
                .mcp_import_dialog
                .as_mut()
                .filter(|d| d.input.entity_id() == observed.entity_id())
            {
                if d.review
                    .as_ref()
                    .is_some_and(|r| !r.current(&this.data, d.input.read(cx).value().as_ref()))
                {
                    d.review = None;
                }
                d.error = None;
            }
            cx.notify();
        })
        .detach();
        let weak = cx.weak_entity();
        let handle_cell = std::rc::Rc::new(std::cell::Cell::new(None));
        let close_id = handle_cell.clone();
        let focus_once = std::rc::Rc::new(std::cell::Cell::new(true));
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let Some(handle) = close_id.get() else {
                return dialog;
            };
            let body = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    if !v.mcp_import_matches(handle) {
                        return div().into_any_element();
                    }
                    if focus_once.replace(false)
                        && let Some(input) = v.mcp_import_dialog.as_ref().map(|d| d.input.clone())
                    {
                        let weak_focus = weak.clone();
                        window.defer(cx, move |w, cx| {
                            if weak_focus
                                .upgrade()
                                .is_some_and(|e| e.read(cx).mcp_import_matches(handle))
                            {
                                input.read(cx).focus_handle(cx).focus(w, cx);
                            }
                        });
                    }
                    v.mcp_import_body(cx).into_any_element()
                })
            });
            let footer = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    if !v.mcp_import_matches(handle) {
                        return div().into_any_element();
                    }
                    let d = v.mcp_import_dialog.as_ref().unwrap();
                    let input = d.input.read(cx).value();
                    let current = v.mcp_import_current(handle);
                    let review_id = d
                        .review
                        .as_ref()
                        .filter(|r| current && r.current(&v.data, input.as_ref()))
                        .map(McpImportReview::id);
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .child(Button::new("mcp-import-cancel").label("Cancel").on_click(
                            cx.listener(move |v, _, w, cx| {
                                if v.mcp_import_matches(handle) {
                                    v.close_mcp_import_dialog(w, cx);
                                }
                            }),
                        ))
                        .child(
                            Button::new("mcp-import-review")
                                .label("Review configuration")
                                .disabled(
                                    !current
                                        || input.trim().is_empty()
                                        || input.len() > MAX_MCP_IMPORT_BYTES,
                                )
                                .on_click(
                                    cx.listener(move |v, _, _, cx| v.review_mcp_import(handle, cx)),
                                ),
                        )
                        .child(
                            Button::new("mcp-import-confirm")
                                .primary()
                                .label("Add reviewed servers")
                                .disabled(review_id.is_none())
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    if let Some(review_id) = review_id {
                                        v.confirm_mcp_import_dialog(handle, review_id, w, cx);
                                    }
                                })),
                        )
                        .into_any_element()
                })
            });
            let on_close = weak.clone();
            dialog
                .title("Import MCP JSON")
                .width(window.rem_size() * 36.)
                .overlay_closable(false)
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .footer(footer.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, w, app| {
                    let _ = on_close.update(app, |v, cx| v.clear_mcp_import_dialog(handle, w, cx));
                })
        });
        handle_cell.set(Some(handle));
        self.mcp_import_dialog = Some(McpImportDialog {
            handle,
            input,
            review: None,
            error: None,
        });
        cx.notify();
    }
    fn mcp_import_body(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = v_flex().id("mcp-import-dialog-body").gap_2().test_support();
        let Some(d) = self.mcp_import_dialog.as_ref() else {
            return body;
        };
        body=body.child(div().text_sm().child("Paste strict JSON containing mcpServers or servers. Only literal loopback HTTP/HTTPS Streamable HTTP URLs with explicit ports and optional http/streamable-http type are supported. Global local list only. Do not paste credentials, headers or environment values. Accepted names and URLs are saved locally; nothing connects or starts."))
            .child(div().id("mcp-import-input").test_support().child(Textarea::new(&d.input).h(rems(8.)).aria_label("MCP JSON configuration").accessibility_id("conclave.mcp.import.json")));
        if !self.mcp_import_current(d.handle) {
            return body.child(
                div()
                    .text_sm()
                    .child("Workspace changed. Close and reopen this review."),
            );
        }
        let raw = d.input.read(cx).value();
        if raw.len() > MAX_MCP_IMPORT_BYTES {
            body = body.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child("Configuration exceeds 128 KiB."),
            );
        }
        if let Some(review) = &d.review {
            let summary = format!(
                "{} new local servers; no existing configuration will be overwritten.",
                review.additions().len()
            );
            body = body
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(summary.clone().test_text(summary)),
                )
                .child(
                    div()
                        .id("mcp-import-preview")
                        .max_h(rems(12.))
                        .overflow_y_scroll()
                        .child(
                            v_flex()
                                .gap_1()
                                .children(review.additions().iter().map(|server| {
                                    let name = server.name.clone();
                                    let endpoint = server.endpoint.clone();
                                    v_flex()
                                        .id(SharedString::from(format!(
                                            "mcp-import-row-{}",
                                            server.id
                                        )))
                                        .gap_1()
                                        .border_b_1()
                                        .border_color(cx.theme().border)
                                        .py_1()
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(FontWeight::MEDIUM)
                                                .child(name.clone().test_text(name)),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .child(endpoint.clone().test_text(endpoint)),
                                        )
                                        .test_support()
                                })),
                        )
                        .test_support(),
                );
            if !review.current(&self.data, raw.as_ref()) {
                body = body.child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("Review changed; review the current configuration again."),
                );
            }
        }
        if let Some(error) = &d.error {
            body = body.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(error.clone()),
            );
        }
        body
    }
    fn review_mcp_import(&mut self, handle: DialogId, cx: &mut Context<Self>) {
        if !self.mcp_import_current(handle) {
            return;
        }
        let d = self.mcp_import_dialog.as_ref().unwrap();
        let result = McpImportReview::prepare(&self.data, d.input.read(cx).value().as_ref());
        let d = self.mcp_import_dialog.as_mut().unwrap();
        match result {
            Ok(review) => {
                d.review = Some(review);
                d.error = None;
            }
            Err(e) => {
                d.review = None;
                d.error = Some(format!("MCP import unavailable: {e}. Nothing saved."));
            }
        }
        cx.notify();
    }
    pub(super) fn confirm_mcp_import_dialog(
        &mut self,
        handle: DialogId,
        review_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.mcp_import_current(handle)
            || !self
                .mcp_import_dialog
                .as_ref()
                .and_then(|d| d.review.as_ref())
                .is_some_and(|r| r.id() == review_id)
        {
            return;
        }
        let d = self.mcp_import_dialog.as_mut().unwrap();
        let raw = d.input.read(cx).value();
        let review = d.review.take().unwrap();
        match self
            .store
            .confirm_mcp_import(&mut self.data, review, review_id, raw.as_ref(), true)
        {
            Ok(count) => {
                self.status = format!(
                    "Imported {count} local MCP configurations. Nothing connected or started."
                );
                self.close_mcp_import_dialog(w, cx);
            }
            Err(e) => {
                d.error = Some(format!("Configuration not saved: {e}. Review again."));
                cx.notify();
            }
        }
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::View;
    use crate::Selection;
    use conclave::{Snapshot, Store};
    use gpui_kit::{
        AppContext as _, Bounds, Entity, WindowBounds, WindowOptions,
        component::{Theme, ThemeMode},
        px, size,
        test::TestWindowExt,
    };
    use std::{cell::RefCell, rc::Rc, sync::Arc};

    const VALID: &str = r#"{"mcpServers":{"Alpha":{"url":"http://127.0.0.1:1234/tools/../mcp","type":"http"},"Beta":{"url":"https://[::1]:8443/mcp"}}}"#;
    const INVALID: &str =
        r#"{"mcpServers":{"bad":{"command":"node","env":{"TOKEN":"SYNTHETIC_NOT_A_SECRET"}}}}"#;

    #[test]
    fn native_mcp_import_review_cancel_and_exact_commit() {
        std::thread::Builder::new()
            .name("mcp-import-fixture".into())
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
        let before = std::fs::read(store.path()).unwrap();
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
        cx.run_until_parked();
        let handle = cx.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = cell.borrow_mut().take().unwrap();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            w.click("advanced-navigation", cx);
            w.click("mcp-workspace", cx);
            assert!(view.read(cx).selection == Selection::Mcp);
            w.click("mcp-import-open", cx);
        })
        .unwrap();
        cx.run_until_parked();
        let (old_handle, old_review, input) = cx
            .update_window(handle, |_, w, cx| {
                w.render_frame(cx);
                assert!(w.find("mcp-import-dialog-body").visible());
                assert!(w.find("mcp-import-input").visible());
                assert_eq!(w.find("mcp-import-confirm").disabled(), Some(true));
                let input = view
                    .read(cx)
                    .mcp_import_dialog
                    .as_ref()
                    .unwrap()
                    .input
                    .clone();
                input.update(cx, |i, cx| i.set_value(INVALID, w, cx));
                w.render_frame(cx);
                w.click("mcp-import-review", cx);
                assert_eq!(w.find("mcp-import-confirm").disabled(), Some(true));
                let d = view.read(cx).mcp_import_dialog.as_ref().unwrap();
                assert!(d.review.is_none());
                assert!(!d.error.as_ref().unwrap().contains("SYNTHETIC_NOT_A_SECRET"));
                input.update(cx, |i, cx| i.set_value(VALID, w, cx));
                w.render_frame(cx);
                w.click("mcp-import-review", cx);
                let d = view.read(cx).mcp_import_dialog.as_ref().unwrap();
                let old_handle = d.handle;
                let first = d.review.as_ref().unwrap().id();
                assert!(w.find("mcp-import-preview").visible());
                assert!(w.find("mcp-import-confirm").visible());
                let painted = gpui_kit::base::test_support::texts(w);
                for expected in [
                    "Alpha",
                    "Beta",
                    "http://127.0.0.1:1234/mcp",
                    "https://[::1]:8443/mcp",
                ] {
                    assert!(
                        painted.iter().any(|t| t.text() == expected
                            && t.path().starts_with(w.find("mcp-import-preview").path())),
                        "missing exact reviewed endpoint: {expected}"
                    );
                }
                // Re-review same input; old confirmation cannot consume the new one.
                w.click("mcp-import-review", cx);
                let old_review = view
                    .read(cx)
                    .mcp_import_dialog
                    .as_ref()
                    .unwrap()
                    .review
                    .as_ref()
                    .unwrap()
                    .id();
                assert_ne!(first, old_review);
                view.update(cx, |v, cx| {
                    v.confirm_mcp_import_dialog(old_handle, first, w, cx);
                    assert_eq!(
                        v.mcp_import_dialog
                            .as_ref()
                            .unwrap()
                            .review
                            .as_ref()
                            .unwrap()
                            .id(),
                        old_review
                    );
                    assert!(v.data.mcp_servers.is_empty());
                    assert!(
                        v.mcp_sessions.is_empty() && v.mcp_tools.is_empty() && v.busy.is_empty()
                    );
                    assert_eq!(std::fs::read(v.store.path()).unwrap(), before);
                });
                w.press("escape", cx);
                (old_handle, old_review, input)
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(view.read(cx).mcp_import_dialog.is_none());
            assert!(input.read(cx).value().is_empty());
            assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), before);
            w.click("mcp-import-open", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let input = view
                .read(cx)
                .mcp_import_dialog
                .as_ref()
                .unwrap()
                .input
                .clone();
            assert!(input.read(cx).value().is_empty());
            input.update(cx, |i, cx| i.set_value(VALID, w, cx));
            w.render_frame(cx);
            w.click("mcp-import-review", cx);
            let d = view.read(cx).mcp_import_dialog.as_ref().unwrap();
            let new_review = d.review.as_ref().unwrap().id();
            assert_ne!(d.handle, old_handle);
            view.update(cx, |v, cx| {
                v.confirm_mcp_import_dialog(old_handle, old_review, w, cx);
                assert_eq!(
                    v.mcp_import_dialog
                        .as_ref()
                        .unwrap()
                        .review
                        .as_ref()
                        .unwrap()
                        .id(),
                    new_review
                );
                assert!(v.data.mcp_servers.is_empty());
            });
            w.render_frame(cx);
            assert!(w.find("mcp-import-confirm").visible());
            w.click("mcp-import-confirm", cx);
            assert!(view.read(cx).mcp_import_dialog.is_none());
            assert!(input.read(cx).value().is_empty());
            let v = view.read(cx);
            assert_eq!(v.data.mcp_servers.len(), 2);
            assert_eq!(v.store.load().unwrap().mcp_servers, v.data.mcp_servers);
            assert!(v.mcp_selected.is_none());
            assert!(v.mcp_sessions.is_empty() && v.mcp_tools.is_empty() && v.busy.is_empty());
        })
        .unwrap();
        cx.run_until_parked();
    }
}

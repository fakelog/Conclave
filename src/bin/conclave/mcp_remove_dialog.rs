//! Exact review of a local MCP configuration deletion. Dropping an idle
//! local session never sends a shutdown request or stops a server process.
use super::*;
use conclave::mcp_remove::McpRemovalReview;
use gpui_kit::component::{WindowExt as _, dialog::DialogId};

pub(super) struct McpRemovalDialog {
    handle: DialogId,
    review: McpRemovalReview,
}
impl View {
    fn mcp_removal_generation(&self, expected: &McpServer) -> conclave::Result<Option<Id>> {
        if let Some(session) = self.mcp_sessions.get(&expected.id) {
            if session.server() != expected {
                return Err(Error::Conflict);
            }
            Ok(Some(session.generation()))
        } else {
            Ok(None)
        }
    }
    pub(super) fn mcp_remove_button(&self, id: Id, cx: &mut Context<Self>) -> Option<Button> {
        let expected = self.data.mcp_servers.iter().find(|s| s.id == id)?.clone();
        let generation = self.mcp_removal_generation(&expected).ok();
        let disabled = self.vault_busy || self.busy.contains_key(&id) || generation.is_none();
        Some(
            Button::new("mcp-remove-open")
                .label("Remove local configuration")
                .disabled(disabled)
                .on_click(cx.listener(move |this, _, w, cx| {
                    if let Some(generation) = generation {
                        this.open_mcp_remove_dialog(&expected, generation, w, cx);
                    }
                })),
        )
    }
    fn open_mcp_remove_dialog(
        &mut self,
        expected: &McpServer,
        generation: Option<Id>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = expected.id;
        if self.mcp_remove_dialog.is_some()
            || !self.mcp_action_visible(w, cx)
            || self.vault_busy
            || self.mcp_selected != Some(id)
            || self.mcp_removal_generation(expected).ok() != Some(generation)
        {
            return;
        }
        let review = match McpRemovalReview::prepare(
            &self.data,
            id,
            generation,
            self.busy.contains_key(&id),
        ) {
            Ok(review) if review.server() == expected => review,
            _ => {
                self.status = "MCP configuration changed or is busy. Nothing removed.".into();
                cx.notify();
                return;
            }
        };
        let review_id = review.id();
        let name = expected.name.clone();
        let endpoint = expected.endpoint.clone();
        let weak = cx.weak_entity();
        let opening = std::rc::Rc::new(std::cell::Cell::new(None));
        let close_id = opening.clone();
        let handle=w.open_alert_dialog(cx,move|dialog,window,app|{
            let Some(handle)=close_id.get() else{return dialog;};
            let footer=weak.upgrade().map(|entity|entity.update(app,|v,cx|{
                h_flex().gap_2().flex_wrap()
                  .child(Button::new("mcp-remove-cancel").label("Cancel").on_click(cx.listener(move|v,_,w,cx|v.cancel_mcp_remove_dialog(handle,review_id,w,cx))))
                  .child(Button::new("mcp-remove-confirm").danger().label("Remove local configuration")
                      .disabled(!v.mcp_remove_current(handle,review_id))
                      .on_click(cx.listener(move|v,_,w,cx|v.confirm_mcp_remove_dialog(handle,review_id,w,cx))))
                  .into_any_element()
            }));
            let on_close=weak.clone();
            dialog.title("Remove local MCP configuration?")
              .width(window.rem_size()*32.)
              .description(v_flex().id("mcp-remove-review").gap_2()
                  .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(name.clone().test_text(name.clone())))
                  .child(div().id("mcp-remove-endpoint").max_h(rems(6.)).overflow_y_scroll().text_xs().child(endpoint.clone().test_text(endpoint.clone())))
                  .child(div().text_sm().child("Only this saved local configuration and its idle local session, tool list and review will be removed. Other servers remain unchanged. No request will be sent, and the server process will not be stopped."))
                  .test_support())
              .footer(footer.unwrap_or_else(||div().into_any_element()))
              .on_close(move|_,_,app|{
                  let _=on_close.update(app,|v,cx|{
                      if v.mcp_remove_matches(handle,review_id){
                          v.mcp_remove_dialog=None;
                          cx.notify();
                      }
                  });
              })
        });
        opening.set(Some(handle));
        self.mcp_remove_dialog = Some(McpRemovalDialog { handle, review });
        cx.notify();
    }
    fn mcp_remove_matches(&self, handle: DialogId, review_id: Id) -> bool {
        self.mcp_remove_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle && d.review.id() == review_id)
    }
    fn mcp_remove_current(&self, handle: DialogId, review_id: Id) -> bool {
        self.mcp_scope_ok()
            && !self.vault_busy
            && self.mcp_remove_dialog.as_ref().is_some_and(|d| {
                let expected = d.review.server();
                d.handle == handle
                    && d.review.id() == review_id
                    && self.mcp_selected == Some(expected.id)
                    && self
                        .mcp_removal_generation(expected)
                        .is_ok_and(|generation| {
                            d.review.current(
                                &self.data,
                                generation,
                                self.busy.contains_key(&expected.id),
                            )
                        })
            })
    }
    fn cancel_mcp_remove_dialog(
        &mut self,
        handle: DialogId,
        review_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.mcp_remove_matches(handle, review_id) {
            self.mcp_remove_dialog = None;
            w.close_dialog_by_id(handle, cx);
            cx.notify();
        }
    }
    pub(super) fn close_mcp_remove_dialog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some((handle, review_id)) = self
            .mcp_remove_dialog
            .as_ref()
            .map(|d| (d.handle, d.review.id()))
        {
            self.cancel_mcp_remove_dialog(handle, review_id, w, cx);
        }
    }
    fn confirm_mcp_remove_dialog(
        &mut self,
        handle: DialogId,
        review_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.mcp_remove_matches(handle, review_id) {
            return;
        }
        if !self.mcp_remove_current(handle, review_id) {
            self.status = "MCP removal review changed or is busy. Nothing removed.".into();
            cx.notify();
            return;
        }
        let d = self.mcp_remove_dialog.take().unwrap();
        let id = d.review.server().id;
        let generation = match self.mcp_removal_generation(d.review.server()) {
            Ok(generation) => generation,
            Err(_) => {
                w.close_dialog_by_id(handle, cx);
                cx.notify();
                return;
            }
        };
        self.status = match self.store.confirm_mcp_removal(
            &mut self.data,
            d.review,
            review_id,
            generation,
            self.busy.contains_key(&id),
            true,
        ) {
            Ok(()) => {
                self.mcp_sessions.remove(&id);
                self.mcp_tools.remove(&id);
                if self
                    .mcp_preview
                    .as_ref()
                    .is_some_and(|review| review.server().id == id)
                {
                    self.mcp_preview = None;
                }
                self.mcp_selected = None;
                self.mcp_tool = None;
                self.mcp_result.clear();
                self.mcp_args
                    .update(cx, |input, cx| input.set_value("{}", w, cx));
                "Local MCP configuration and idle session removed. No remote shutdown.".into()
            }
            Err(e) => format!("Local MCP configuration not removed: {e}. Review again."),
        };
        w.close_dialog_by_id(handle, cx);
        cx.notify();
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::View;
    use crate::{Selection, desktop_mcp_review_smoke::fixture};
    use conclave::{Snapshot, Store};
    use gpui_kit::{
        AppContext as _, Bounds, Entity, SharedString, WindowBounds, WindowOptions,
        component::{Theme, ThemeMode},
        px, size,
        test::TestWindowExt,
    };
    use std::{
        cell::RefCell,
        rc::Rc,
        sync::{Arc, atomic::AtomicBool},
    };

    #[test]
    fn native_mcp_remove_exact_idle_session_and_keep_other() {
        std::thread::Builder::new()
            .name("mcp-remove-fixture".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise)
            .unwrap()
            .join()
            .unwrap();
    }
    fn exercise() {
        // These listeners serve only synthetic initialize/list and terminate
        // before the GUI opens; there is no remote Stop or tools/call path.
        let (server, session, tools, replacement, replacement_tools) = fixture();
        let (other, other_session, other_tools, _, _) = fixture();
        let id = server.id;
        let other_id = other.id;
        let other_generation = other_session.generation();
        let endpoint = server.endpoint.clone();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut data = Snapshot::default();
        data.mcp_servers.extend([server, other.clone()]);
        store.save(&data).unwrap();
        let original = std::fs::read(store.path()).unwrap();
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
                        size: size(px(1024.), px(768.)),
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
            view.update(cx, |v, cx| {
                v.mcp_sessions.insert(id, session);
                v.mcp_tools.insert(id, tools);
                v.mcp_sessions.insert(other_id, other_session);
                v.mcp_tools.insert(other_id, other_tools);
                cx.notify();
            });
            w.render_frame(cx);
            w.click(SharedString::from(format!("mcp-{id}")), cx);
            w.click("mcp-tool-echo", cx);
            view.update(cx, |v, cx| {
                v.mcp_args
                    .update(cx, |i, cx| i.set_value(r#"{"fixture":"value"}"#, w, cx));
                v.mcp_result = "Synthetic result".into();
                cx.notify();
            });
            w.render_frame(cx);
            w.click("mcp-prepare", cx);
            assert!(view.read(cx).mcp_preview.is_some());
            assert!(w.find("mcp-remove-open").visible());
            w.click("mcp-remove-open", cx);
        })
        .unwrap();
        cx.run_until_parked();
        let (old_handle, old_review) = cx
            .update_window(handle, |_, w, cx| {
                w.render_frame(cx);
                let d = view.read(cx).mcp_remove_dialog.as_ref().unwrap();
                let pin = (d.handle, d.review.id());
                assert!(w.find("mcp-remove-review").visible());
                assert!(w.find("mcp-remove-confirm").visible());
                let painted = gpui_kit::base::test_support::texts(w);
                assert!(painted.iter().any(|t| t.text() == endpoint
                    && t.path().starts_with(w.find("mcp-remove-review").path())));
                assert_ne!(w.find("mcp-remove-confirm").disabled(), Some(true));
                w.click("mcp-remove-cancel", cx);
                assert!(view.read(cx).mcp_remove_dialog.is_none());
                assert!(view.read(cx).mcp_preview.is_some());
                assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), original);
                w.click("mcp-remove-open", cx);
                pin
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            let d = view.read(cx).mcp_remove_dialog.as_ref().unwrap();
            let (current_handle, current_review) = (d.handle, d.review.id());
            assert_ne!(old_handle, current_handle);
            assert_ne!(old_review, current_review);
            view.update(cx, |v, cx| {
                v.confirm_mcp_remove_dialog(old_handle, old_review, w, cx);
                v.cancel_mcp_remove_dialog(old_handle, old_review, w, cx);
                assert_eq!(
                    v.mcp_remove_dialog.as_ref().unwrap().review.id(),
                    current_review
                );
                // A worker lease or replacement connection invalidates the
                // exact painted review, never removing a live/new session.
                v.busy.insert(id, Arc::new(AtomicBool::new(false)));
                v.confirm_mcp_remove_dialog(current_handle, current_review, w, cx);
                assert_eq!(v.data.mcp_servers.len(), 2);
                v.busy.remove(&id);
                v.mcp_sessions.insert(id, replacement);
                v.mcp_tools.insert(id, replacement_tools);
                v.confirm_mcp_remove_dialog(current_handle, current_review, w, cx);
                assert_eq!(v.data.mcp_servers.len(), 2);
                assert_eq!(std::fs::read(v.store.path()).unwrap(), original);
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(w.find("mcp-remove-confirm").disabled(), Some(true));
            w.click("mcp-remove-cancel", cx);
            w.click("mcp-remove-open", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert_ne!(w.find("mcp-remove-confirm").disabled(), Some(true));
            w.click("mcp-remove-confirm", cx);
            let v = view.read(cx);
            assert!(
                v.mcp_remove_dialog.is_none()
                    && v.mcp_selected.is_none()
                    && v.mcp_tool.is_none()
                    && v.mcp_preview.is_none()
            );
            assert!(v.mcp_result.is_empty());
            assert_eq!(v.mcp_args.read(cx).value().as_ref(), "{}");
            assert_eq!(v.data.mcp_servers, vec![other.clone()]);
            assert_eq!(v.store.load().unwrap().mcp_servers, vec![other]);
            assert!(!v.mcp_sessions.contains_key(&id) && !v.mcp_tools.contains_key(&id));
            assert_eq!(
                v.mcp_sessions.get(&other_id).unwrap().generation(),
                other_generation
            );
            assert!(v.mcp_tools.contains_key(&other_id));
            assert!(v.busy.is_empty());
        })
        .unwrap();
        cx.run_until_parked();
    }
}

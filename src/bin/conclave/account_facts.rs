//! Private local short facts, distinct from free-form notes and Dot memory.
use super::*;
use conclave::account_facts::{
    AccountFactReview, AccountFactScope, MAX_ACCOUNT_FACT_UNITS, MAX_ACCOUNT_FACTS,
};
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, dialog::DialogId, form::Field};

#[derive(Clone, PartialEq, Eq)]
struct FactPin {
    scope: AccountFactScope,
    navigation: Id,
    route_generation: Id,
    settings: Id,
    credential: Option<Id>,
    pane: DotPane,
}

#[derive(Clone)]
struct ReviewedFact {
    change: AccountFactReview,
    // For Add the exact painted raw input is preserved, while the saved
    // short fact is explicitly previewed trimmed. Forget has no input.
    raw: Option<SharedString>,
}

pub(super) struct AccountFactsDialog {
    handle: DialogId,
    pin: Arc<FactPin>,
    input: Option<Entity<InputState>>,
    review: Option<ReviewedFact>,
    error: Option<String>,
}

impl View {
    fn account_fact_pin(&self, id: Id) -> Option<FactPin> {
        if !self.account_notes_route_ok(id) {
            return None;
        }
        Some(FactPin {
            scope: AccountFactScope::capture(&self.data, id).ok()?,
            navigation: self.profile_switch_route_generation,
            route_generation: self.account_fact_scope_generation,
            settings: self.app_settings_scope_generation,
            credential: self.credentials.generation(id),
            pane: self.dot_pane,
        })
    }
    fn account_fact_edit_idle(&self) -> bool {
        self.signed_files_dialog.is_none() && self.signed_files_lease.is_none()
    }
    fn account_fact_pin_current(&self, pin: &FactPin) -> bool {
        self.account_fact_edit_idle()
            && self.account_fact_pin(pin.scope.account().id).as_ref() == Some(pin)
    }
    fn account_facts_matches(&self, handle: DialogId) -> bool {
        self.account_facts_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle)
    }
    pub(super) fn close_account_facts(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = self.account_facts_dialog.take() {
            w.close_dialog_by_id(d.handle, cx);
            cx.notify();
        }
    }
    pub(super) fn reconcile_account_facts(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .account_facts_dialog
            .as_ref()
            .is_some_and(|d| !self.account_fact_pin_current(&d.pin))
        {
            self.close_account_facts(w, cx);
        }
    }
    pub(super) fn account_facts_section(&self, id: Id, cx: &mut Context<Self>) -> impl IntoElement {
        let pin = self.account_fact_pin(id).map(Arc::new);
        let count = pin.as_ref().map_or(0, |p| p.scope.facts().len());
        let editable = pin.is_some() && self.account_fact_edit_idle();
        let add_pin = pin.clone();
        self.inspector_card("account-facts-card", cx)
            .child(div().font_weight(FontWeight::SEMIBOLD).child("Private short facts"))
            .child(div().text_xs().text_color(cx.theme().muted_foreground)
                .child("Local reference only. Separate from notes and remote Dot memory; never sent or included in prompts, groups or transcript exports."))
            .when(count == 0, |p| p.child(div().text_xs().text_color(cx.theme().muted_foreground).child("No private facts")))
            .when_some(pin, |p, pin| {
                p.children(pin.scope.facts().iter().map(|fact| {
                    let fact_id = fact.id();
                    let text = SharedString::from(fact.text().to_owned());
                    let row_pin = pin.clone();
                    h_flex().w_full().min_w_0().items_start().gap_1()
                        .child(div().flex_1().min_w_0().text_xs().whitespace_normal().child(text.clone()).test_text(text))
                        .child(Button::new(SharedString::from(format!("account-fact-forget-{fact_id}")))
                            .small().ghost().label("Forget")
                            .disabled(!editable)
                            .accessibility_label("Review removal of private short fact")
                            .on_click(cx.listener(move |v,_,w,cx| v.open_account_fact_dialog(&row_pin,Some(fact_id),w,cx))))
                }))
            })
            .child(h_flex().gap_1().flex_wrap().justify_between()
                .child(div().text_xs().text_color(cx.theme().muted_foreground).child(format!("{count} / {MAX_ACCOUNT_FACTS}")))
                .child(Button::new("account-facts-add").small().label("Add fact")
                    .disabled(!editable || count >= MAX_ACCOUNT_FACTS)
                    .on_click(cx.listener(move |v,_,w,cx| {
                        if let Some(pin)=add_pin.as_ref(){v.open_account_fact_dialog(pin,None,w,cx)}
                    }))))
    }
    fn account_fact_review_current(&self, d: &AccountFactsDialog, cx: &App) -> bool {
        self.account_fact_pin_current(&d.pin)
            && d.review.as_ref().is_some_and(|r| {
                r.change.current(&self.data)
                    && match (&d.input, &r.raw) {
                        (Some(input), Some(raw)) => input.read(cx).value() == *raw,
                        (None, None) => r.change.is_forget(),
                        _ => false,
                    }
            })
    }
    fn open_account_fact_dialog(
        &mut self,
        pin: &Arc<FactPin>,
        fact: Option<Id>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.account_facts_dialog.is_some()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || !self.account_fact_pin_current(pin)
        {
            return;
        }
        let (input, review) = if let Some(fact) = fact {
            let Ok(change) = AccountFactReview::prepare_forget(&self.data, &pin.scope, fact) else {
                return;
            };
            (None, Some(ReviewedFact { change, raw: None }))
        } else {
            if pin.scope.facts().len() >= MAX_ACCOUNT_FACTS {
                return;
            }
            let input = cx.new(|cx| InputState::new(w, cx).placeholder("Short private reference"));
            cx.observe(&input, |v, observed, cx| {
                if let Some(d) = v.account_facts_dialog.as_mut().filter(|d| {
                    d.input
                        .as_ref()
                        .is_some_and(|i| i.entity_id() == observed.entity_id())
                }) {
                    if d.review
                        .as_ref()
                        .is_some_and(|r| r.raw.as_ref() != Some(&observed.read(cx).value()))
                    {
                        d.review = None;
                    }
                    d.error = None;
                }
                cx.notify();
            })
            .detach();
            (Some(input), None)
        };
        let weak = cx.weak_entity();
        let cell = std::rc::Rc::new(std::cell::Cell::new(None));
        let close_id = cell.clone();
        let focus_once = std::rc::Rc::new(std::cell::Cell::new(true));
        let removing = fact.is_some();
        let handle = w.open_dialog(cx, move |dialog, window, app| {
            let Some(handle) = close_id.get() else {
                return dialog;
            };
            let body = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    if !v.account_facts_matches(handle) {
                        return div().into_any_element();
                    }
                    if focus_once.replace(false)
                        && let Some(input) = v
                            .account_facts_dialog
                            .as_ref()
                            .and_then(|d| d.input.clone())
                    {
                        let weak_focus = weak.clone();
                        window.defer(cx, move |w, cx| {
                            if weak_focus
                                .upgrade()
                                .is_some_and(|e| e.read(cx).account_facts_matches(handle))
                            {
                                input.read(cx).focus_handle(cx).focus(w, cx);
                            }
                        });
                    }
                    v.account_fact_body(cx).into_any_element()
                })
            });
            let footer = weak.upgrade().map(|entity| {
                entity.update(app, |v, cx| {
                    if !v.account_facts_matches(handle) {
                        return div().into_any_element();
                    }
                    let d = v.account_facts_dialog.as_ref().unwrap();
                    let ready = v.account_fact_pin_current(&d.pin);
                    let current = d
                        .review
                        .as_ref()
                        .filter(|_| v.account_fact_review_current(d, cx));
                    let review_id = current.map(|r| r.change.id());
                    let raw = d.input.as_ref().map(|i| i.read(cx).value());
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .child(Button::new("account-fact-cancel").label("Cancel").on_click(
                            cx.listener(move |v, _, w, cx| {
                                if v.account_facts_matches(handle) {
                                    v.close_account_facts(w, cx)
                                }
                            }),
                        ))
                        .when_some(raw, |p, raw| {
                            let valid = !raw.trim().is_empty()
                                && raw.len() <= MAX_ACCOUNT_FACT_UNITS * 3
                                && raw.trim().encode_utf16().count() <= MAX_ACCOUNT_FACT_UNITS
                                && !raw.chars().any(char::is_control);
                            p.child(
                                Button::new("account-fact-review")
                                    .label("Review fact")
                                    .disabled(!ready || !valid || review_id.is_some())
                                    .on_click(cx.listener(move |v, _, _, cx| {
                                        v.review_account_fact(handle, &raw, cx)
                                    })),
                            )
                        })
                        .child(
                            Button::new("account-fact-confirm")
                                .label(if removing {
                                    "Forget reviewed fact"
                                } else {
                                    "Save reviewed fact"
                                })
                                .when(removing, |b| b.danger())
                                .when(!removing, |b| b.primary())
                                .disabled(!ready || review_id.is_none())
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    if let Some(review_id) = review_id {
                                        v.confirm_account_fact(handle, review_id, w, cx)
                                    }
                                })),
                        )
                        .into_any_element()
                })
            });
            let on_close = weak.clone();
            dialog
                .title(if removing {
                    "Forget private fact?"
                } else {
                    "Add private fact"
                })
                .width(window.rem_size() * 32.)
                .overlay_closable(false)
                .child(body.unwrap_or_else(|| div().into_any_element()))
                .footer(footer.unwrap_or_else(|| div().into_any_element()))
                .on_close(move |_, _, app| {
                    let _ = on_close.update(app, |v, cx| {
                        if v.account_facts_matches(handle) {
                            v.account_facts_dialog = None;
                            cx.notify();
                        }
                    });
                })
        });
        cell.set(Some(handle));
        self.account_facts_dialog = Some(AccountFactsDialog {
            handle,
            pin: pin.clone(),
            input,
            review,
            error: None,
        });
        cx.notify();
    }
    fn account_fact_body(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = v_flex().id("account-fact-dialog").gap_3().test_support();
        let Some(d) = self.account_facts_dialog.as_ref() else {
            return panel;
        };
        panel
            .child(div().text_sm().child(format!("Private local reference for {}",d.pin.scope.account().name)))
            .child(div().text_xs().text_color(cx.theme().muted_foreground)
                .child("Only this local account's fact list changes. Nothing is sent, injected into prompts or synced to Dot."))
            .when_some(d.input.as_ref(),|p,input| p.child(Field::new().label("Short fact").required(true)
                .child(Input::new(input).id("account-fact-input").aria_label("Private short fact"))))
            .when_some(d.review.as_ref(), |p,r| {
                let text=SharedString::from(r.change.fact().text().to_owned());
                p.child(v_flex().id("account-fact-reviewed").gap_1().border_1().border_color(cx.theme().border).rounded_md().p_2()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(if r.change.is_forget(){"Forget exactly this local fact"}else{"Save exactly this local fact"}))
                    .child(div().text_sm().whitespace_normal().child(text.clone()).test_text(text))
                    .test_support())
            })
            .when_some(d.error.as_ref(),|p,e|p.child(div().text_sm().text_color(cx.theme().danger).child(e.clone())))
    }
    fn review_account_fact(
        &mut self,
        handle: DialogId,
        raw: &SharedString,
        cx: &mut Context<Self>,
    ) {
        if !self.account_facts_matches(handle) {
            return;
        }
        let result = (|| -> conclave::Result<_> {
            let d = self.account_facts_dialog.as_ref().ok_or(Error::Conflict)?;
            let input = d.input.as_ref().ok_or(Error::Conflict)?;
            if !self.account_fact_pin_current(&d.pin) || input.read(cx).value() != *raw {
                return Err(Error::Conflict);
            }
            let change = AccountFactReview::prepare_add(
                &self.data,
                &d.pin.scope,
                raw.as_ref(),
                conclave::now_ms(),
            )?;
            Ok(ReviewedFact {
                change,
                raw: Some(raw.clone()),
            })
        })();
        let d = self.account_facts_dialog.as_mut().unwrap();
        match result {
            Ok(r) => {
                d.review = Some(r);
                d.error = None;
            }
            Err(e) => {
                d.review = None;
                d.error = Some(format!("Fact not reviewed: {e}"));
            }
        }
        cx.notify();
    }
    fn confirm_account_fact(
        &mut self,
        handle: DialogId,
        id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.account_facts_matches(handle) {
            return;
        }
        let Some(d) = self.account_facts_dialog.as_ref() else {
            return;
        };
        let Some(r) = d.review.as_ref().filter(|r| r.change.id() == id).cloned() else {
            return;
        };
        if !self.account_fact_review_current(d, cx) {
            return;
        }
        let removing = r.change.is_forget();
        match self.store.save_account_fact(&mut self.data, r.change, id) {
            Ok(()) => {
                self.status = if removing {
                    "Private local fact forgotten."
                } else {
                    "Private local fact saved."
                }
                .into();
                self.close_account_facts(w, cx);
            }
            Err(e) => {
                if let Some(d) = self.account_facts_dialog.as_mut() {
                    d.review = None;
                    d.error = Some(format!("Fact not changed: {e}. Cancel and review again."));
                }
                cx.notify();
            }
        }
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn native_private_short_facts_exact_review_and_direct_privacy() {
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
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut state = Snapshot::default();
        let mut ids = vec![];
        for name in ["Private A", "Private B"] {
            let a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            ids.push(a.id);
            state.add_account(a).unwrap();
        }
        let (a, b) = (ids[0], ids[1]);
        store.save(&state).unwrap();
        let path = store.path().to_owned();
        let baseline = std::fs::read(&path).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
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
                    let v = cx.new(move |cx| View::new(store, state, w, cx));
                    *capture.borrow_mut() = Some(v.clone());
                    v
                },
            )
        });
        cx.run_until_parked();
        let window = cx.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate(Selection::Account(a), w, cx);
                v.inspector = true;
                v.dot_pane = DotPane::Chat;
                cx.notify();
            });
        })
        .unwrap();
        cx.run_until_parked();
        let settle = |cx: &mut gpui_kit::HeadlessAppContext| {
            cx.advance_clock(std::time::Duration::from_secs(1));
            cx.run_until_parked();
        };
        let open = |cx: &mut gpui_kit::HeadlessAppContext, id: SharedString| {
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                // Reveal the actual pointer center, not merely a clipped
                // sliver of the inspector action.
                for _ in 0..18 {
                    let target = w.find(id.clone());
                    let pane = w.find("workbench-scroll").bounds();
                    let center = target.bounds().center();
                    if target.visible()
                        && center.y >= pane.origin.y + px(2.)
                        && center.y <= pane.origin.y + pane.size.height - px(2.)
                    {
                        assert_ne!(target.disabled(), Some(true));
                        w.click(id.clone(), cx);
                        return;
                    }
                    w.scroll(
                        "workbench-scroll",
                        gpui_kit::ScrollDelta::Pixels(point(px(0.), pane.center().y - center.y)),
                        cx,
                    );
                    w.render_frame(cx);
                }
                panic!("private fact action not reachable: {id}");
            })
            .unwrap();
            settle(cx);
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                assert!(w.find("account-fact-dialog").visible());
            })
            .unwrap();
        };
        let add_input = |cx: &mut gpui_kit::HeadlessAppContext, text: &str| {
            cx.update_window(window, |_, w, cx| {
                w.click("account-fact-input", cx);
                w.press("ctrl-a", cx);
                w.input(text, cx);
            })
            .unwrap();
            cx.run_until_parked();
        };
        let review = |cx: &mut gpui_kit::HeadlessAppContext| {
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                w.click("account-fact-review", cx);
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, w, cx| {
                w.render_frame(cx);
                assert!(w.find("account-fact-reviewed").visible());
                let d = view.read(cx).account_facts_dialog.as_ref().unwrap();
                (d.handle, d.review.as_ref().unwrap().change.id())
            })
            .unwrap()
        };
        open(&mut cx, "account-facts-add".into());
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                let before = v.account_facts_dialog.as_ref().unwrap().handle;
                // A stale header Details command must not hide the owner
                // of a live local facts modal.
                assert!(v.inspector);
                v.toggle_conversation_details(w, cx);
                assert!(v.inspector);
                assert_eq!(v.account_facts_dialog.as_ref().unwrap().handle, before);
            });
        })
        .unwrap();
        add_input(&mut cx, "old reviewed fact");
        let (handle, old) = review(&mut cx);
        let text = "Exact private fact — только локально";
        add_input(&mut cx, text);
        let (_, fresh) = review(&mut cx);
        assert_ne!(old, fresh);
        let fid = cx
            .update_window(window, |_, w, cx| {
                view.update(cx, |v, cx| {
                    v.confirm_account_fact(handle, old, w, cx);
                    assert_eq!(
                        v.account_facts_dialog
                            .as_ref()
                            .unwrap()
                            .review
                            .as_ref()
                            .unwrap()
                            .change
                            .id(),
                        fresh
                    );
                    assert!(v.data.account_facts(a).unwrap().is_empty());
                });
                assert_eq!(std::fs::read(&path).unwrap(), baseline);
                w.render_frame(cx);
                assert!(
                    gpui_kit::base::test_support::texts(w)
                        .iter()
                        .any(|t| t.visible() && t.text() == text)
                );
                w.click("account-fact-confirm", cx);
                let v = view.read(cx);
                assert!(v.account_facts_dialog.is_none());
                let facts = v.data.account_facts(a).unwrap();
                assert_eq!(facts.len(), 1);
                assert_eq!(facts[0].text(), text);
                assert_eq!(v.store.load().unwrap().account_facts(a).unwrap(), facts);
                assert!(v.data.account_facts(b).unwrap().is_empty());
                assert_eq!(v.data.account_note(a).unwrap(), None);
                facts[0].id()
            })
            .unwrap();
        settle(&mut cx);
        let added = std::fs::read(&path).unwrap();
        let forget = SharedString::from(format!("account-fact-forget-{fid}"));
        open(&mut cx, forget.clone());
        cx.update_window(window, |_, w, cx| {
            assert!(w.find("account-fact-reviewed").visible());
            assert!(
                gpui_kit::base::test_support::texts(w)
                    .iter()
                    .any(|t| t.visible() && t.text() == text)
            );
            w.click("account-fact-cancel", cx);
            assert_eq!(std::fs::read(&path).unwrap(), added);
        })
        .unwrap();
        settle(&mut cx);
        open(&mut cx, forget.clone());
        cx.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                let d = v.account_facts_dialog.as_ref().unwrap();
                let handle = d.handle;
                let review = d.review.as_ref().unwrap().change.id();
                // Credential None→synthetic→None is still a route transition,
                // and cannot revive the earlier reviewed local removal.
                v.credentials
                    .set(a, "synthetic-local-fact-test-only".into())
                    .unwrap();
                v.reconcile_local_drafts();
                v.credentials.remove(a);
                v.reconcile_local_drafts();
                v.confirm_account_fact(handle, review, w, cx);
                assert_eq!(v.data.account_facts(a).unwrap()[0].id(), fid);
                v.reconcile_account_facts(w, cx);
                assert!(v.account_facts_dialog.is_none());
            });
            assert_eq!(std::fs::read(&path).unwrap(), added);
        })
        .unwrap();
        settle(&mut cx);
        open(&mut cx, forget.clone());
        let group = cx
            .update_window(window, |_, w, cx| {
                view.update(cx, |v, cx| {
                    let d = v.account_facts_dialog.as_ref().unwrap();
                    let handle = d.handle;
                    let review = d.review.as_ref().unwrap().change.id();
                    let group = v
                        .data
                        .create_owned_room("Group fixture", vec![a, b], RoomMode::Manual)
                        .unwrap();
                    v.confirm_account_fact(handle, review, w, cx);
                    assert!(v.data.account_facts(a).is_err());
                    v.reconcile_account_facts(w, cx);
                    assert!(v.account_facts_dialog.is_none());
                    v.navigate(Selection::Room(group), w, cx);
                    group
                })
            })
            .unwrap();
        settle(&mut cx);
        cx.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("account-facts-add").is_none());
            assert!(
                !gpui_kit::base::test_support::texts(w)
                    .iter()
                    .any(|t| t.text() == text)
            );
            assert_eq!(std::fs::read(&path).unwrap(), added);
            view.update(cx, |v, cx| {
                v.data.remove_owned_member(group, a).unwrap();
                v.navigate(Selection::Account(a), w, cx);
                v.inspector = true;
                v.dot_pane = DotPane::Chat;
                cx.notify();
            });
        })
        .unwrap();
        settle(&mut cx);
        open(&mut cx, forget);
        cx.update_window(window, |_, w, cx| {
            w.click("account-fact-confirm", cx);
            let v = view.read(cx);
            assert!(v.account_facts_dialog.is_none());
            assert!(v.data.account_facts(a).unwrap().is_empty());
            assert!(v.store.load().unwrap().account_facts(a).unwrap().is_empty());
            assert!(v.data.account_note(a).unwrap().is_none());
            assert!(
                v.data.messages(a).is_empty()
                    && v.credentials.is_empty()
                    && v.busy.is_empty()
                    && v.dot_live.is_none()
            );
            assert!(v.data.rooms.iter().all(|r| r.messages.is_empty()));
            assert!(v.composer.read(cx).value().is_empty());
        })
        .unwrap();
    }
}

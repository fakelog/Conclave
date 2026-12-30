//! One original durable plain Direct Dot text claim (ordinary or reviewed
//! locally queued). No background retry, fallback, or fabricated reply.
use super::*;
use conclave::active_route::{RouteUse, WorkerRoutePin};
use zeroize::Zeroizing;

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
pub(super) struct TestClaim {
    pin: WorkerRoutePin,
    row: Message,
    queued: bool,
}

impl View {
    pub(super) fn capture_direct_text_worker(
        &self,
        id: Id,
    ) -> conclave::Result<(WorkerRoutePin, Zeroizing<String>)> {
        let pin = WorkerRoutePin::capture(&self.data, &self.credentials, id, RouteUse::Direct)?;
        if pin.account().provider != Provider::Dot || self.busy.contains_key(&id) {
            return Err(Error::Conflict);
        }
        let secret = pin
            .credential(&self.data, &self.credentials)?
            .ok_or(Error::MissingCredential)?;
        Ok((pin, secret))
    }

    pub(super) fn send_plain_dot_text(
        &mut self,
        id: Id,
        text: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let claim = (|| -> conclave::Result<_> {
            let (pin, secret) = self.capture_direct_text_worker(id)?;
            let row = Message::new(Role::User, text, None, Delivery::Sending)?;
            self.store
                .claim_dot_text_message(&mut self.data, id, row.clone())?;
            Ok((pin, secret, row))
        })();
        let (pin, secret, row) = match claim {
            Ok(claim) => claim,
            Err(e) => {
                self.status = format!("Send blocked: {e}");
                cx.notify();
                return;
            }
        };
        self.restored_draft = None;
        self.composer.update(cx, |s, cx| s.set_value("", w, cx));
        self.launch_claimed_dot_text(pin, row, secret, false, cx);
    }

    /// Both callers already committed the exact Sending row synchronously,
    /// with a pin captured before that claim. Register the same cancellation
    /// witness before any transport. Send exactly one immutable row rather
    /// than a mutable conversation-wide history selection.
    pub(super) fn launch_claimed_dot_text(
        &mut self,
        pin: WorkerRoutePin,
        row: Message,
        secret: Zeroizing<String>,
        queued: bool,
        cx: &mut Context<Self>,
    ) {
        let id = pin.account().id;
        if self.busy.contains_key(&id)
            || self
                .data
                .messages(id)
                .iter()
                .filter(|message| message.id == row.id)
                .ne(std::iter::once(&row))
            || pin
                .credential(&self.data, &self.credentials)
                .ok()
                .flatten()
                .is_none_or(|current| current.as_str() != secret.as_str())
        {
            self.status =
                "Text claim persisted; original worker could not be admitted. Do not retry.".into();
            cx.notify();
            return;
        }
        let flag = pin.cancellation();
        let target = pin.account().clone();
        self.busy.insert(id, flag.clone());
        if queued {
            self.unsent_dispatches
                .insert(id, (target.clone(), flag.clone()));
        }
        self.status = if queued {
            "Sending reviewed queued text • no automatic retries"
        } else {
            "Sending • no automatic retries"
        }
        .into();
        cx.notify();
        #[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
        if self.dot_text_test_hold_worker {
            // Synthetic stock-action fixture intercepts only after the
            // durable claim and exact real lease. No secret retained.
            assert!(self.dot_text_test_worker.is_none());
            self.dot_text_test_worker = Some(TestClaim { pin, row, queued });
            return;
        }
        let wire_row = row.clone();
        let task = cx.background_executor().spawn(async move {
            Adapter::for_account(&target)?.send(
                &target,
                Some(secret.as_str()),
                std::slice::from_ref(&wire_row),
                wire_row.id,
                &flag,
            )
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.complete_claimed_dot_text(&pin, &row, result, queued);
                cx.notify();
            });
        })
        .detach();
    }

    /// No completion can clear a replacement lease or revive a consumed
    /// queued row. A genuine current challenge installs the ephemeral hold
    /// before disk retirement so a failed write cannot reopen automatic work.
    /// The core completion alone commits Unknown and pauses future slots.
    fn complete_claimed_dot_text(
        &mut self,
        pin: &WorkerRoutePin,
        row: &Message,
        result: conclave::Result<SendOutcome>,
        queued: bool,
    ) {
        let id = pin.account().id;
        let current = pin
            .require_current_callback(&self.data, &self.credentials, self.busy.get(&id))
            .is_ok();
        let challenge = self.data.current_dot_text_challenge_account(
            &self.credentials,
            pin,
            self.busy.get(&id),
            row,
            &result,
        );
        if let Some(account) = challenge
            && let Some(scope) =
                dot_challenge_hold::HoldScope::capture(&self.data, &self.credentials, account)
        {
            self.record_current_schedule_challenge(scope);
        }
        let completion = self.store.finish_dot_text_message(
            &mut self.data,
            &self.credentials,
            &mut self.busy,
            pin,
            row,
            result,
        );
        let status = match completion {
            Ok(report) => {
                if queued
                    && self
                        .unsent_dispatches
                        .get(&id)
                        .is_some_and(|(target, lease)| {
                            target == pin.account() && pin.owns_lease(Some(lease))
                        })
                {
                    self.unsent_dispatches.remove(&id);
                }
                if let Some(account) = report.challenge_account {
                    self.dot_challenge_holds.schedule_pause_committed(account);
                    "Text delivery Unknown; Dot challenge reported. Future schedules for this account are paused. Complete manual verification if requested; no retry.".into()
                } else if report.delivery == Delivery::Accepted {
                    if queued {
                        "Queued text accepted • not a reply"
                    } else {
                        "Accepted by provider. Refresh history for replies."
                    }
                    .into()
                } else {
                    "Text delivery Unknown • never automatically retried".into()
                }
            }
            Err(e) if challenge.is_some() => format!(
                "Dot challenge reported; pause not saved: {e}. Automatic schedules are blocked this session. Explicitly pause enabled schedules before closing or restarting; no retry."
            ),
            Err(e) => format!("Text completion could not be persisted: {e}. Do not retry."),
        };
        // An old callback may still retire only its own original row Unknown;
        // it must not overwrite the status of another route or replacement.
        if current && self.selection == Selection::Account(id) {
            self.status = status;
        }
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use conclave::schedule::Schedule;
    use gpui_kit::{HeadlessAppContext, test::TestWindowExt as _};
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn native_plain_and_reviewed_unsent_dot_text_challenge_exact_callback() {
        std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(|| {
                for queued in [false, true] {
                    for mode in 0..4 {
                        exercise(queued, mode);
                    }
                }
            })
            .unwrap()
            .join()
            .unwrap();
    }

    fn exercise(queued: bool, mode: u8) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        proxy.set_nonblocking(true).unwrap();
        let dot = |name: &str| {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("fixture-profile-{name}"));
            a.remote_room = Some(format!("fixture-room-{name}"));
            // Even a regression cannot connect to a real provider.
            a.proxy = Some(format!("http://{}", proxy.local_addr().unwrap()));
            a
        };
        let a = dot("A");
        let b = dot("B");
        let aid = a.id;
        let bid = b.id;
        let mut data = Snapshot::default();
        data.add_account(a.clone()).unwrap();
        data.add_account(b.clone()).unwrap();
        let now = conclave::now_ms();
        let sid = data
            .add_schedule(Schedule::new(a, "future", "local text", now, 120, Some(120)).unwrap())
            .unwrap();
        let other = data
            .add_schedule(Schedule::new(b, "other", "other text", now, 120, Some(120)).unwrap())
            .unwrap();
        let other_before = data
            .schedules
            .iter()
            .find(|s| s.id == other)
            .unwrap()
            .clone();
        store.save(&data).unwrap();
        let capture = Rc::new(RefCell::new(None::<Entity<View>>));
        let slot = capture.clone();
        let mut app = HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        app.update(gpui_kit::init);
        let opening = app.update(move |cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Default::default(),
                        size: if queued {
                            size(px(1024.), px(768.))
                        } else {
                            size(px(1440.), px(900.))
                        },
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |w, cx| {
                    let view = cx.new(move |cx| View::new(store, data, w, cx));
                    *slot.borrow_mut() = Some(view.clone());
                    view
                },
            )
        });
        app.run_until_parked();
        let handle = app.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = capture.borrow_mut().take().unwrap();
        app.update_window(handle, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.dot_text_test_hold_worker = true;
                v.navigate_inner_with_mode(
                    Selection::Account(aid),
                    false,
                    NavigationMode::LocalHistory,
                    w,
                    cx,
                );
                v.stop_dot_watch();
                v.credentials
                    .set(aid, "SYNTHETIC_TEXT_ONLY".into())
                    .unwrap();
                v.composer
                    .update(cx, |s, cx| s.set_value("exact reviewed text", w, cx));
                cx.notify();
            });
            w.render_frame(cx);
            assert!(w.find("send").visible());
            if queued {
                w.click("queue-locally", cx);
                assert!(view.read(cx).data.messages(aid).is_empty());
                let first = view.read(cx).data.dot_unsent.items()[0].id();
                view.update(cx, |v, cx| {
                    v.composer
                        .update(cx, |s, cx| s.set_value("second queued text", w, cx));
                    cx.notify();
                });
                w.render_frame(cx);
                w.click("queue-locally", cx);
                view.update(cx, |v, cx| {
                    v.composer
                        .update(cx, |s, cx| s.set_value("independent draft", w, cx));
                    cx.notify();
                });
                w.render_frame(cx);
                assert!(w.find("unsent-review-next").visible());
                w.click("unsent-review-next", cx);
                w.render_frame(cx);
                assert_ne!(w.find("unsent-confirm-send").disabled(), Some(true));
                w.click("unsent-confirm-send", cx);
                assert_eq!(view.read(cx).data.messages(aid)[0].id, first);
                assert_eq!(view.read(cx).data.dot_unsent.items().len(), 1);
            } else {
                assert_ne!(w.find("send").disabled(), Some(true));
                w.click("send", cx);
            }
            let preserved_queue = view.read(cx).data.dot_unsent.clone();
            view.update(cx, |v, cx| {
                let original = v
                    .dot_text_test_worker
                    .take()
                    .expect("actual stock action must admit one original worker");
                assert_eq!(original.queued, queued);
                assert_eq!(original.row.text, "exact reviewed text");
                assert_eq!(v.data.messages(aid), std::slice::from_ref(&original.row));
                assert!(original.pin.owns_lease(v.busy.get(&aid)));
                if queued {
                    assert!(
                        v.unsent_dispatches
                            .get(&aid)
                            .is_some_and(|(_, lease)| original.pin.owns_lease(Some(lease)))
                    );
                }
                let durable: Snapshot =
                    serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                assert_eq!(durable.messages(aid), std::slice::from_ref(&original.row));
                let replacement = Arc::new(AtomicBool::new(false));
                if mode == 1 {
                    v.busy.insert(aid, replacement.clone());
                    if queued {
                        v.unsent_dispatches
                            .insert(aid, (original.pin.account().clone(), replacement.clone()));
                    }
                    v.status = "replacement status".into();
                } else if mode == 2 {
                    let mut changed = v.data.clone();
                    changed
                        .accounts
                        .iter_mut()
                        .find(|a| a.id == bid)
                        .unwrap()
                        .name = "newer fixture".into();
                    v.store.save(&changed).unwrap();
                }
                let before = std::fs::read(&path).unwrap();
                // The exact callback receives typed synthetic challenge or
                // an ordinary forbidden control. No actual transport.
                v.complete_claimed_dot_text(
                    &original.pin,
                    &original.row,
                    Err(if mode == 3 {
                        Error::Http(403)
                    } else {
                        Error::DotChallenge
                    }),
                    queued,
                );
                assert_eq!(v.data.dot_unsent, preserved_queue);
                assert_eq!(v.data.messages(aid).len(), 1);
                assert!(v.data.messages(aid)[0].remote_id.is_none());
                assert_eq!(
                    v.data.schedules.iter().find(|s| s.id == other).unwrap(),
                    &other_before
                );
                if mode == 0 {
                    assert_eq!(v.data.messages(aid)[0].delivery, Delivery::Unknown);
                    assert!(v.dot_challenge_holds.blocks_automatic(aid));
                    assert!(!v.dot_challenge_holds.schedule_pause_pending(aid));
                    assert!(
                        v.data
                            .schedules
                            .iter()
                            .find(|s| s.id == sid)
                            .unwrap()
                            .next_at_ms
                            .is_none()
                    );
                    assert!(v.busy.is_empty() && v.unsent_dispatches.is_empty());
                    let durable: Snapshot =
                        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                    assert_eq!(durable.messages(aid), v.data.messages(aid));
                    assert_eq!(durable.schedules, v.data.schedules);
                    assert_eq!(durable.dot_unsent, preserved_queue);
                } else if mode == 1 {
                    assert_eq!(v.data.messages(aid)[0].delivery, Delivery::Unknown);
                    assert!(!v.dot_challenge_holds.blocks_automatic(aid));
                    assert!(
                        v.data
                            .schedules
                            .iter()
                            .find(|s| s.id == sid)
                            .unwrap()
                            .next_at_ms
                            .is_some()
                    );
                    assert!(Arc::ptr_eq(v.busy.get(&aid).unwrap(), &replacement));
                    if queued {
                        assert!(Arc::ptr_eq(
                            &v.unsent_dispatches.get(&aid).unwrap().1,
                            &replacement
                        ));
                    }
                    assert_eq!(v.status, "replacement status");
                } else if mode == 2 {
                    assert_eq!(v.data.messages(aid)[0].delivery, Delivery::Sending);
                    assert!(v.dot_challenge_holds.blocks_automatic(aid));
                    assert!(v.dot_challenge_holds.schedule_pause_pending(aid));
                    assert!(original.pin.owns_lease(v.busy.get(&aid)));
                    assert_eq!(std::fs::read(&path).unwrap(), before);
                    assert!(v.status.contains("pause not saved"));
                    assert!(v.status.contains("before closing or restarting"));
                } else {
                    assert_eq!(v.data.messages(aid)[0].delivery, Delivery::Unknown);
                    assert!(!v.dot_challenge_holds.blocks_schedule(aid));
                    assert!(
                        v.data
                            .schedules
                            .iter()
                            .find(|s| s.id == sid)
                            .unwrap()
                            .next_at_ms
                            .is_some()
                    );
                    assert!(v.busy.is_empty() && v.unsent_dispatches.is_empty());
                    let durable: Snapshot =
                        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                    assert_eq!(durable.messages(aid), v.data.messages(aid));
                    assert_eq!(durable.schedules, v.data.schedules);
                    assert_eq!(durable.dot_unsent, preserved_queue);
                }
                assert!(!v.dot_challenge_holds.blocks_automatic(bid));
                assert_eq!(
                    v.composer.read(cx).value().as_ref(),
                    if queued { "independent draft" } else { "" }
                );
                cx.notify();
            });
            w.render_frame(cx);
        })
        .unwrap();
        assert_eq!(
            proxy.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}

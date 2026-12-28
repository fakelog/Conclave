//! Explicit one-shot pinned-note review for one addressed manual Dot turn.
//! Confirmation queues local text only. It never starts observation or sends.
use super::*;
use conclave::{room_note_prompt::RoomNotePromptReview, room_notes::RoomNoteScope};
use gpui_kit::component::{WindowExt as _, dialog::DialogId};

pub(super) struct RoomNotePromptDialog {
    handle: DialogId,
    review: RoomNotePromptReview,
    recipients: GroupRecipients,
    base: SharedString,
    preview: Entity<TextareaState>,
    invalidated: bool,
    error: Option<String>,
}
impl View {
    fn room_note_prompt_route_ok(&self, group: Id, cx: &App) -> bool {
        self.room_caps_route_ok(group)
            && self.group_watch.is_none()
            && self.inspector
            && self.workbench_page == WorkbenchPage::Chat
            && self.room_notes_closed != Some(group)
            && self.saved_document.is_none()
            && self.rename_dialog.is_none()
            && self.clear_account_dialog.is_none()
            && self.remove_unused_dialog.is_none()
            && self.sections_dialog.is_none()
            && self.install_account_dialog.is_none()
            && self.metadata_dialog.is_none()
            && self.dot_batch_dialog.is_none()
            && self.group_final_dialog.is_none()
            && self.room_caps_dialog.is_none()
            && self.room_rename_dialog.is_none()
            && self.room_move_dialog.is_none()
            && self.room_notes_dialog.is_none()
            && self.room_remove_empty_dialog.is_none()
            && self.memory_migration_dialog.is_none()
            && self.schedule_delete_dialog.is_none()
            && self.mcp_import_dialog.is_none()
            && self.mcp_remove_dialog.is_none()
            && !self.group_text_reference_active()
            && self.prompt_fill.is_none()
            && !self.reply_intent_pending()
            && !self.restored_draft_stale()
            && !self.attachment_draft_pending(cx)
            && !self.native.has_draft(cx)
            && self.dot_watch.is_none()
            && self.dot_live.is_none()
    }
    fn note_prompt_targets(
        &self,
        group: Id,
        base: &str,
    ) -> conclave::Result<(GroupRecipients, Vec<Id>)> {
        // Resolve ONLY the user's unmodified composer text. Exact @aliases
        // take precedence; otherwise explicit checked chips are required.
        // Never pass the appended literal note to the routing parser.
        let presented =
            GroupRecipients::presented(&self.data, group, self.group_recipients.as_ref())?;
        let targets = composer_group_targets(&self.data, group, base, Some(&presented))?;
        if targets.len() != 1 {
            return Err(Error::Invalid("choose exactly one explicit recipient"));
        }
        Ok((presented, targets))
    }
    fn note_prompt_blocked_reason(&self, group: Id, cx: &App) -> Option<&'static str> {
        if self.group_watch.is_some() {
            return Some("Stop group observation first.");
        }
        if !self.room_note_prompt_route_ok(group, cx) {
            return Some("Finish other reviews, files or observations first.");
        }
        let base = self.composer.read(cx).value();
        if base.trim().is_empty() {
            return Some("Write a group prompt first.");
        }
        let Ok((_, targets)) = self.note_prompt_targets(group, &base) else {
            return Some("Choose exactly one explicit recipient or exact @alias in your draft.");
        };
        let Some(r) = self.data.rooms.iter().find(|r| r.id == group) else {
            return Some("Group no longer available.");
        };
        if r.mode != RoomMode::Manual {
            return Some("Use a manual group for this review.");
        }
        let busy = self.room_caps_busy_ids();
        if r.active.is_some()
            || !r.queue.is_empty()
            || busy.contains(&group)
            || r.members.iter().any(|m| busy.contains(m))
        {
            return Some("Wait for all group work and observer leases to finish.");
        }
        let target = targets[0];
        let Ok(a) = self.data.account(target) else {
            return Some("Recipient changed.");
        };
        if a.provider != Provider::Dot
            || !self.credentials.contains(target)
            || a.remote_profile.is_none()
            || a.remote_room.is_none()
        {
            return Some(
                "Choose one owned Dot with an exact profile, room and session credential.",
            );
        }
        let Ok(Some(note)) = self.data.room_note(group) else {
            return Some("No pinned group note.");
        };
        if base
            .len()
            .saturating_add("\n\nPinned notes:\n".len())
            .saturating_add(note.len())
            > conclave::MAX_TEXT
        {
            return Some("Prompt plus pinned note exceeds the text limit.");
        }
        None
    }
    pub(super) fn room_note_prompt_button(
        &self,
        group: Id,
        scope: Option<RoomNoteScope>,
        cx: &mut Context<Self>,
    ) -> Button {
        let reason = self.note_prompt_blocked_reason(group, cx);
        Button::new("room-note-prompt-review")
            .small()
            .label("Review note with draft")
            .accessibility_label("Review pinned note for this one group prompt")
            .disabled(reason.is_some() || scope.is_none() || self.room_note_prompt_dialog.is_some())
            .tooltip(reason.unwrap_or("Review exact outgoing text and one recipient; queue only"))
            .on_click(cx.listener(move |v, _, w, cx| {
                if let Some(scope) = scope.as_ref() {
                    v.open_room_note_prompt(scope, w, cx);
                }
            }))
    }
    fn open_room_note_prompt(
        &mut self,
        scope: &RoomNoteScope,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.room_note_prompt_dialog.is_some()
            || w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
        {
            return;
        }
        let group = scope.room();
        let result =
            (|| -> conclave::Result<(RoomNotePromptReview, GroupRecipients, SharedString)> {
                if self.note_prompt_blocked_reason(group, cx).is_some()
                    || !scope.matches(&self.data)
                {
                    return Err(Error::Conflict);
                }
                let base = self.composer.read(cx).value();
                let (recipients, targets) = self.note_prompt_targets(group, &base)?;
                let review = RoomNotePromptReview::prepare(
                    &self.data,
                    &self.credentials,
                    group,
                    &targets,
                    &base,
                    &self.room_caps_busy_ids(),
                )?;
                Ok((review, recipients, base))
            })();
        let (review, recipients, base) = match result {
            Ok(prepared) => prepared,
            Err(e) => {
                self.status = format!("Pinned note review unavailable: {e}. Draft unchanged.");
                cx.notify();
                return;
            }
        };
        let preview =
            cx.new(|cx| TextareaState::new(w, cx).default_value(review.preview().to_owned()));
        let review_id = review.id();
        let weak = cx.weak_entity();
        let opening = std::rc::Rc::new(std::cell::Cell::new(None));
        let close_id = opening.clone();
        let handle=w.open_dialog(cx,move|dialog,window,app|{
            let Some(handle)=close_id.get() else { return dialog; };
            let Some(entity)=weak.upgrade() else { return dialog; };
            let v=entity.read(app);
            let Some(d)=v.room_note_prompt_dialog.as_ref().filter(|d|d.handle==handle&&d.review.id()==review_id) else { return dialog; };
            let current=v.room_note_prompt_current(d,app);
            let recipient=d.review.target().name.clone();let original_preview=d.preview.clone();let count=d.review.preview().len();
            let error=d.error.clone();
            let cancel=weak.clone();let confirm=weak.clone();let closed=weak.clone();
            dialog.title("Review pinned note prompt")
                .width(window.rem_size()*36.).overlay_closable(false)
                .child(v_flex().id("room-note-prompt-dialog").gap_2().test_support()
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child(format!("Recipient: {recipient}")))
                    .child(div().text_sm().child("Queueing saves this text in local group history and a pending turn. Send next separately dispatches it to the selected bot and records the outgoing journal. Restart clears pending turns and pauses the group; no automatic resend."))
                    .child(div().text_xs().child(format!("Exact outgoing text • {count} bytes. Review any private text or paths; nothing is read from files.")))
                    .child(div().id("room-note-prompt-preview").test_support().child(Textarea::new(&original_preview).readonly(true).h(rems(13.)).aria_label("Exact reviewed outgoing group prompt").accessibility_id("conclave.group.note-prompt.preview")))
                    .when(!current,|p|p.child(div().text_sm().child("Review changed or is no longer available. Cancel and reopen; original draft retained.")))
                    .when_some(error,|p,error|p.child(div().text_sm().child(error))))
                .footer(h_flex().gap_2().flex_wrap()
                    .child(Button::new("room-note-prompt-cancel").label("Cancel").on_click(move|_,w,app|{let _=cancel.update(app,|v,cx|v.close_room_note_prompt_exact(handle,review_id,w,cx));}))
                    .child(Button::new("room-note-prompt-confirm").primary().label("Queue reviewed prompt").disabled(!current).on_click(move|_,w,app|{let _=confirm.update(app,|v,cx|v.confirm_room_note_prompt(handle,review_id,w,cx));})))
                .on_close(move|_,_,app|{let _=closed.update(app,|v,cx|{if v.room_note_prompt_dialog.as_ref().is_some_and(|d|d.handle==handle&&d.review.id()==review_id){v.room_note_prompt_dialog=None;cx.notify();}});})
        });
        opening.set(Some(handle));
        self.room_note_prompt_dialog = Some(RoomNotePromptDialog {
            handle,
            review,
            recipients,
            base,
            preview,
            invalidated: false,
            error: None,
        });
        cx.notify();
    }
    pub(super) fn invalidate_room_note_prompt_draft(&mut self, cx: &App) {
        let base = self.composer.read(cx).value();
        if let Some(d) = self.room_note_prompt_dialog.as_mut()
            && d.base != base
        {
            d.invalidated = true;
        }
    }
    fn room_note_prompt_current(&self, d: &RoomNotePromptDialog, cx: &App) -> bool {
        if d.invalidated
            || !self.room_note_prompt_route_ok(d.review.room(), cx)
            || d.preview.read(cx).value().as_ref() != d.review.preview()
        {
            return false;
        }
        let base = self.composer.read(cx).value();
        let Ok((recipients, targets)) = self.note_prompt_targets(d.review.room(), &base) else {
            return false;
        };
        recipients == d.recipients
            && d.review
                .resolve(
                    &self.data,
                    &self.credentials,
                    d.review.room(),
                    &targets,
                    &base,
                    &self.room_caps_busy_ids(),
                )
                .is_ok()
    }
    fn close_room_note_prompt_exact(
        &mut self,
        handle: DialogId,
        review_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .room_note_prompt_dialog
            .as_ref()
            .is_some_and(|d| d.handle == handle && d.review.id() == review_id)
        {
            self.room_note_prompt_dialog = None;
            w.close_dialog_by_id(handle, cx);
            cx.notify();
        }
    }
    pub(super) fn close_room_note_prompt(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some((handle, id)) = self
            .room_note_prompt_dialog
            .as_ref()
            .map(|d| (d.handle, d.review.id()))
        {
            self.close_room_note_prompt_exact(handle, id, w, cx);
        }
    }
    fn confirm_room_note_prompt(
        &mut self,
        handle: DialogId,
        review_id: Id,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = self
            .room_note_prompt_dialog
            .as_ref()
            .filter(|d| d.handle == handle && d.review.id() == review_id)
        else {
            return;
        };
        if !self.room_note_prompt_current(d, cx) {
            return;
        }
        let group = d.review.room();
        let outgoing = (|| -> conclave::Result<(Id, String)> {
            let base = self.composer.read(cx).value();
            let (recipients, targets) = self.note_prompt_targets(group, &base)?;
            if recipients != d.recipients {
                return Err(Error::Conflict);
            }
            let resolved = d.review.resolve(
                &self.data,
                &self.credentials,
                group,
                &targets,
                &base,
                &self.room_caps_busy_ids(),
            )?;
            Ok((resolved.target(), resolved.body().to_owned()))
        })();
        let result = outgoing.and_then(|(target, exact)| {
            let mut next = self.data.clone();
            next.rooms
                .iter_mut()
                .find(|r| r.id == group)
                .ok_or(Error::NotFound)?
                .submit(exact, &[target])?;
            self.store.save(&next)?;
            self.data = next;
            Ok(())
        });
        match result {
            Ok(()) => {
                self.close_room_note_prompt_exact(handle, review_id, w, cx);
                self.restored_draft = None;
                self.composer
                    .update(cx, |input, cx| input.set_value("", w, cx));
                self.group_recipients = None;
                self.status="Exact reviewed prompt queued locally for one recipient. Nothing sent; use Send next.".into();
            }
            Err(e) => {
                if let Some(d) = self.room_note_prompt_dialog.as_mut() {
                    d.invalidated = true;
                    d.error = Some(format!(
                        "Queue change not confirmed: {e}. Original draft retained; verify workspace before retrying."
                    ));
                }
            }
        }
        // Intentionally no drive_room, set_group_watch or provider operation.
        cx.notify();
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod tests {
    use super::*;
    use conclave::room_notes::RoomNoteReview;
    use gpui_kit::{
        component::{Theme, ThemeMode},
        test::TestWindowExt,
    };
    use std::{cell::RefCell, rc::Rc};
    const NOTE: &str = "Pinned constraint 😀\n@Peer @unknown [FINAL]\nKeep exact 文本";
    const DRAFT: &str = "Review this task";
    const ADDRESSED: &str = "@Alpha Review this task";
    #[::core::prelude::v1::test]
    fn native_pinned_note_prompt_exact_queue_no_dispatch() {
        std::thread::Builder::new()
            .name("pinned-note-review".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(exercise)
            .unwrap()
            .join()
            .unwrap();
    }
    fn exercise() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("workspace.json");
        let store = Store::new(path.clone()).lock().unwrap();
        let mut data = Snapshot::default();
        let mut ids = Vec::new();
        for name in ["Alpha", "Peer"] {
            let mut a = Account::new(name, Provider::Dot, Provider::Dot.default_url(), "").unwrap();
            a.remote_profile = Some(format!("fixture-profile-{name}"));
            a.remote_room = Some(format!("fixture-room-{name}"));
            ids.push(a.id);
            data.add_account(a).unwrap();
        }
        let [alpha, peer]: [Id; 2] = ids.try_into().unwrap();
        data.append(
            alpha,
            Message::new(
                Role::Assistant,
                "PRIVATE DIRECT SENTINEL".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
        let group = data
            .create_owned_room("Pinned note fixture", vec![alpha, peer], RoomMode::Manual)
            .unwrap();
        let scope = RoomNoteScope::capture(&data, group).unwrap();
        let note = RoomNoteReview::prepare(&data, &scope, Some(NOTE)).unwrap();
        store.save_room_note(&mut data, &note).unwrap();
        let baseline = std::fs::read(&path).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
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
        let window = cx.update(|app| app.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        let alpha_chip = SharedString::from(format!("group-recipient-{alpha}"));
        let peer_chip = SharedString::from(format!("group-recipient-{peer}"));
        let set_base = |cx: &mut gpui_kit::HeadlessAppContext, text: &str| {
            cx.update_window(window, |_, w, app| {
                view.update(app, |v, cx| {
                    v.composer
                        .update(cx, |i, cx| i.set_value(text.to_owned(), w, cx))
                });
            })
            .unwrap();
            cx.run_until_parked();
        };
        let open = |cx: &mut gpui_kit::HeadlessAppContext| {
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                crate::open_inspector_section(w, "room-notes-section", app);
                crate::reveal_inspector_section(w, "room-note-prompt-review", app);
                assert!(w.find("room-note-prompt-review").visible());
                assert_ne!(w.find("room-note-prompt-review").disabled(), Some(true));
                w.click("room-note-prompt-review", app);
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window, |_, w, app| {
                w.render_frame(app);
                assert!(w.find("room-note-prompt-dialog").visible());
                assert!(w.find("room-note-prompt-preview").visible());
                let d = view.read(app).room_note_prompt_dialog.as_ref().unwrap();
                assert_eq!(d.preview.read(app).value().as_ref(), d.review.preview());
                assert_eq!(d.review.target().id, alpha);
                assert!(!d.review.preview().contains("PRIVATE DIRECT SENTINEL"));
                assert!(!d.review.preview().contains("fixture-profile-Alpha"));
                (d.handle, d.review.id())
            })
            .unwrap()
        };
        let cancel = |cx: &mut gpui_kit::HeadlessAppContext| {
            cx.update_window(window, |_, w, app| {
                w.click("room-note-prompt-cancel", app);
                assert!(view.read(app).room_note_prompt_dialog.is_none());
            })
            .unwrap();
            cx.advance_clock(std::time::Duration::from_secs(1));
            cx.run_until_parked();
        };
        // Select actual group; explicitly stop its timer before installing any
        // synthetic session keys so no transport can start in this fixture.
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click(SharedString::from(format!("room-{group}")), app);
            assert!(view.read(app).selection == Selection::Room(group));
            if !view.read(app).inspector {
                w.click("toggle-inspector", app);
            }
            w.render_frame(app);
            crate::open_inspector_section(w, "room-dispatch-section", app);
            crate::reveal_inspector_section(w, "observe-group", app);
            assert!(view.read(app).group_watch.is_some());
            w.click("observe-group", app);
            assert!(view.read(app).group_watch.is_none());
        })
        .unwrap();
        cx.run_until_parked();
        let generation = cx
            .update_window(window, |_, w, app| {
                let generation_id = view.update(app, |v, cx| {
                    assert!(v.group_watch.is_none() && v.group_observation_leases.is_empty());
                    v.credentials
                        .set(alpha, "synthetic-alpha-key".into())
                        .unwrap();
                    v.credentials
                        .set(peer, "synthetic-peer-key".into())
                        .unwrap();
                    cx.notify();
                    v.credentials.generation(alpha)
                });
                w.render_frame(app);
                crate::open_inspector_section(w, "room-notes-section", app);
                crate::reveal_inspector_section(w, "room-note-prompt-review", app);
                assert_eq!(w.find("room-note-prompt-review").disabled(), Some(true));
                generation_id
            })
            .unwrap();
        set_base(&mut cx, DRAFT);
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            assert_eq!(w.find("room-note-prompt-review").disabled(), Some(true));
            w.click(alpha_chip.clone(), app);
            w.click(peer_chip.clone(), app);
            w.render_frame(app);
            assert_eq!(w.find("room-note-prompt-review").disabled(), Some(true));
            w.click(peer_chip.clone(), app);
            assert_eq!(
                view.read(app).group_recipients.as_ref().unwrap().selected,
                BTreeSet::from([alpha])
            );
        })
        .unwrap();
        cx.run_until_parked();
        let stale = open(&mut cx);
        cx.update_window(window, |_, w, app| {
            let d = view.read(app).room_note_prompt_dialog.as_ref().unwrap();
            assert_eq!(
                d.review.preview(),
                format!("{DRAFT}\n\nPinned notes:\n{NOTE}")
            );
            assert!(w.find("room-note-prompt-confirm").visible());
            assert_ne!(w.find("room-note-prompt-confirm").disabled(), Some(true));
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
        })
        .unwrap();
        cancel(&mut cx);
        let draft_review = open(&mut cx);
        set_base(&mut cx, "Changed draft");
        set_base(&mut cx, DRAFT);
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            assert_eq!(w.find("room-note-prompt-confirm").disabled(), Some(true));
            view.update(app, |v, cx| {
                assert!(v.room_note_prompt_dialog.as_ref().unwrap().invalidated);
                v.confirm_room_note_prompt(draft_review.0, draft_review.1, w, cx);
            });
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
            assert_eq!(view.read(app).composer.read(app).value().as_ref(), DRAFT);
        })
        .unwrap();
        cancel(&mut cx);
        let target_review = open(&mut cx);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                let mut pin = GroupRecipients::capture(&v.data, group).unwrap();
                pin.toggle(peer).unwrap();
                v.group_recipients = Some(pin);
                cx.notify();
            });
            w.render_frame(app);
            assert_eq!(w.find("room-note-prompt-confirm").disabled(), Some(true));
            view.update(app, |v, cx| {
                v.confirm_room_note_prompt(target_review.0, target_review.1, w, cx)
            });
            assert_eq!(std::fs::read(&path).unwrap(), baseline);
        })
        .unwrap();
        cancel(&mut cx);
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click(peer_chip.clone(), app);
            w.click(alpha_chip.clone(), app);
        })
        .unwrap();
        cx.run_until_parked();
        let note_review = open(&mut cx);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                for text in ["Different note", NOTE] {
                    let scope = RoomNoteScope::capture(&v.data, group).unwrap();
                    let edit = RoomNoteReview::prepare(&v.data, &scope, Some(text)).unwrap();
                    v.store.save_room_note(&mut v.data, &edit).unwrap();
                }
                cx.notify();
            });
            w.render_frame(app);
            assert_eq!(w.find("room-note-prompt-confirm").disabled(), Some(true));
            let now = std::fs::read(&path).unwrap();
            view.update(app, |v, cx| {
                v.confirm_room_note_prompt(note_review.0, note_review.1, w, cx)
            });
            assert_eq!(std::fs::read(&path).unwrap(), now);
            assert!(view.read(app).data.rooms[0].queue.is_empty());
        })
        .unwrap();
        cancel(&mut cx);
        let _ = open(&mut cx);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| v.navigate(Selection::Workspace, w, cx));
            assert!(view.read(app).room_note_prompt_dialog.is_none());
            assert!(view.read(app).selection == Selection::Room(group));
            assert_eq!(view.read(app).composer.read(app).value().as_ref(), DRAFT);
        })
        .unwrap();
        cx.advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        // Explicit caption alias takes precedence over two selected chips.
        set_base(&mut cx, ADDRESSED);
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            w.click(peer_chip.clone(), app);
            assert_eq!(
                view.read(app).group_recipients.as_ref().unwrap().selected,
                BTreeSet::from([alpha, peer])
            );
        })
        .unwrap();
        cx.run_until_parked();
        let before_queue = std::fs::read(&path).unwrap();
        let fresh = open(&mut cx);
        assert_ne!(fresh.1, stale.1);
        cx.update_window(window, |_, w, app| {
            view.update(app, |v, cx| {
                v.confirm_room_note_prompt(stale.0, stale.1, w, cx)
            });
            assert_eq!(std::fs::read(&path).unwrap(), before_queue);
            let expected = format!("{ADDRESSED}\n\nPinned notes:\n{NOTE}");
            assert_eq!(
                view.read(app)
                    .room_note_prompt_dialog
                    .as_ref()
                    .unwrap()
                    .review
                    .preview(),
                expected
            );
            w.render_frame(app);
            assert_ne!(w.find("room-note-prompt-confirm").disabled(), Some(true));
            w.click("room-note-prompt-confirm", app);
            let v = view.read(app);
            assert!(v.room_note_prompt_dialog.is_none());
            assert!(v.composer.read(app).value().is_empty());
            assert!(v.group_recipients.is_none());
            let r = &v.data.rooms[0];
            assert_eq!(r.queue.len(), 1);
            assert_eq!(r.queue[0].member, alpha);
            assert_eq!(r.queue[0].prompt, expected);
            assert!(r.active.is_none());
            assert_eq!(r.messages.len(), 1);
            assert_eq!(r.messages[0].text, expected);
            assert!(!r.messages[0].final_deliverable);
            assert_eq!(v.data.room_note(group).unwrap(), Some(NOTE));
            assert_eq!(v.data.messages(alpha)[0].text, "PRIVATE DIRECT SENTINEL");
            assert!(v.data.messages(peer).is_empty());
            assert_eq!(v.credentials.generation(alpha), generation);
            assert!(
                v.group_watch.is_none()
                    && v.group_observation_leases.is_empty()
                    && v.busy.is_empty()
            );
            // Verify the exact durable queue bytes before Store::load's
            // intentional crash-recovery projection clears queued work.
            let persisted_bytes = std::fs::read(&path).unwrap();
            assert_eq!(persisted_bytes, serde_json::to_vec_pretty(&v.data).unwrap());
            let persisted: Snapshot = serde_json::from_slice(&persisted_bytes).unwrap();
            persisted.validate().unwrap();
            assert_eq!(
                serde_json::to_value(persisted).unwrap(),
                serde_json::to_value(&v.data).unwrap()
            );
            // A restarted process must never implicitly dispatch this queue.
            // Only queue/paused recovery changes; retained text and all other
            // durable records still agree, and load itself does not rewrite.
            let recovered = v.store.load().unwrap();
            let mut expected_recovery = v.data.clone();
            expected_recovery.rooms[0].queue.clear();
            expected_recovery.rooms[0].paused = Some(conclave::room::PauseReason::DeliveryUnknown);
            assert_eq!(
                serde_json::to_value(recovered).unwrap(),
                serde_json::to_value(expected_recovery).unwrap()
            );
            assert_eq!(std::fs::read(&path).unwrap(), persisted_bytes);
        })
        .unwrap();
        cx.advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        cx.update_window(window, |_, w, app| {
            w.render_frame(app);
            crate::open_inspector_section(w, "room-dispatch-section", app);
            crate::reveal_inspector_section(w, "next-group-target", app);
            assert!(w.find("next-group-target").visible());
        })
        .unwrap();
    }
}

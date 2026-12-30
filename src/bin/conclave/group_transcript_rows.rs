//! Shared eager group transcript row renderers. No viewport changes in this
//! pass. Read-only paint data is borrowed; only exact existing action pins
//! and a weak View reference escape in click handlers.
use super::*;
use conclave::artifact_gallery::{
    GroupAttachmentFrameIndex, GroupAttachmentPaintIndex, GroupReplyPin, GroupReplyScope,
};

pub(super) struct GroupRowActions {
    owner: WeakEntity<View>,
}
impl GroupRowActions {
    pub(super) fn new(owner: WeakEntity<View>) -> Self {
        Self { owner }
    }
    pub(super) fn owner(&self) -> WeakEntity<View> {
        self.owner.clone()
    }
    /// The same weak update semantics as GPUI Context::listener, available
    /// to an immutable renderer called from a plain App layout callback.
    pub(super) fn listener<E: ?Sized>(
        &self,
        f: impl Fn(&mut View, &E, &mut Window, &mut Context<View>) + 'static,
    ) -> impl Fn(&E, &mut Window, &mut App) + 'static {
        let owner = self.owner.clone();
        move |event, window, app| {
            let _ = owner.update(app, |view, cx| f(view, event, window, cx));
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum GroupAttachmentIndex<'a> {
    Borrowed(&'a GroupAttachmentPaintIndex<'a>),
    Frame {
        index: &'a GroupAttachmentFrameIndex,
        frame: Id,
    },
}
impl<'a> GroupAttachmentIndex<'a> {
    pub(super) fn resolve(
        self,
        data: &'a Snapshot,
        group: Id,
        row: Id,
    ) -> Option<(GroupReplyPin, &'a Message, [u8; 32])> {
        match self {
            Self::Borrowed(index) => index.resolve(group, row),
            Self::Frame { index, frame } => index.resolve(data, frame, group, row),
        }
    }
}

pub(super) struct GroupPublicPaint<'a> {
    pub(super) group: Id,
    pub(super) room: Option<&'a conclave::Room>,
    pub(super) current: Option<Id>,
    pub(super) rich_start: usize,
    pub(super) busy: bool,
    pub(super) reply_scope: Option<&'a GroupReplyScope>,
    pub(super) attachment_index: Option<GroupAttachmentIndex<'a>>,
}

impl View {
    pub(super) fn render_retained_group_section(
        &self,
        r: &conclave::Room,
        member: Id,
        actions: &GroupRowActions,
        cx: &App,
    ) -> Option<Div> {
        let id = r.id;
        let account = self.data.account(member).ok()?;
        let limit = self.room_history_limits.get(&member).copied().unwrap_or(0);
        let (total, rows) = self.retained_member_rows(r, member, limit);
        if total == 0 {
            return None;
        }
        let shown = rows.len();
        Some(
            v_flex()
                .w_full()
                .max_w(px(780.))
                .gap_1()
                .py_1()
                .px_2()
                .rounded_md()
                .mb_2()
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            v_flex().flex_1().min_w_0().gap_1().child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(cx.theme().muted_foreground)
                                    .truncate()
                                    .child(if limit == 0 {
                                        format!(
                                            "{} · {total} retained messages · local only",
                                            account.name
                                        )
                                    } else {
                                        format!(
                                            "{} · {shown} of {total} retained · local only",
                                            account.name
                                        )
                                    }),
                            ),
                        )
                        .when(total > shown && limit < 200, |bar| {
                            bar.child(
                                Button::new(SharedString::from(format!(
                                    "expand-group-history-{member}"
                                )))
                                .small()
                                .label(if limit == 0 {
                                    "Show history"
                                } else {
                                    "Show 20 older"
                                })
                                .on_click(actions.listener(move |this, _, _, cx| {
                                    this.expand_group_history(id, member, true, cx)
                                })),
                            )
                        })
                        .when(limit > 0, |bar| {
                            bar.child(
                                Button::new(SharedString::from(format!(
                                    "collapse-group-history-{member}"
                                )))
                                .small()
                                .label("Hide history")
                                .on_click(actions.listener(move |this, _, _, cx| {
                                    this.expand_group_history(id, member, false, cx)
                                })),
                            )
                        }),
                )
                .when(limit > 0, |p| {
                    p.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Never sent to other bots or used as group context."),
                    )
                })
                .when(total > 200 && limit == 200, |p| {
                    p.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("200-message display bound; full history is preserved locally."),
                    )
                })
                .children(rows.into_iter().map(|m| {
                    v_flex()
                        .id(SharedString::from(format!("group-retained-row-{}", m.id)))
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("{:?} · {:?}", m.role, m.delivery)),
                        )
                        .child(
                            div().text_sm().child(
                                conclave::export::current_transcript_row(
                                    &self.data,
                                    conclave::export_html::TranscriptTarget::DirectAccount(member),
                                    m,
                                )
                                .text
                                .clone(),
                            ),
                        )
                        .test_support()
                })),
        )
    }
    pub(super) fn render_group_public_row(
        &self,
        index: usize,
        m: &Message,
        previous: Option<&Message>,
        paint: &GroupPublicPaint<'_>,
        actions: &GroupRowActions,
        cx: &App,
    ) -> AnyElement {
        let id = paint.group;
        let colors = cx.theme().color_tokens();
        let target = conclave::export_html::TranscriptTarget::Group(id);
        let author = match m.role {
            Role::User => "You".into(),
            Role::System => "System".into(),
            Role::Assistant => m
                .member
                .and_then(|id| {
                    self.data
                        .accounts
                        .iter()
                        .find(|a| a.id == id)
                        .map(|a| a.name.clone())
                })
                .unwrap_or_else(|| "Agent".into()),
        };
        let first_in_run = index == 0
            || previous.is_none_or(|prev| prev.role != m.role || prev.member != m.member);
        let deleted = conclave::export::is_remote_deleted(&self.data, target, m);
        let assistant = m.role == Role::Assistant;
        let user = m.role == Role::User;
        let presentation = (!deleted && user)
            .then(|| paint.room?.reference_presentation(m))
            .flatten();
        let cards = presentation.as_ref().and_then(|p| {
            self.group_reference_cards(paint.room?, m, p, paint.current == Some(m.id), actions, cx)
        });
        h_flex()
            .w_full()
            .max_w(px(780.))
            .min_w_0()
            .gap(px(12.))
            .items_start()
            .mt(px(20.))
            .when(assistant && !m.final_deliverable, |row| {
                row.child(div().w(px(28.)).flex_shrink_0().mt(px(2.)).when(
                    first_in_run,
                    |avatar| {
                        avatar.child(
                            div()
                                .id(SharedString::from(format!("group-run-avatar-{}", m.id)))
                                .child(
                                    self.avatar_cache
                                        .avatar(m.member, author.clone())
                                        .with_size(px(28.)),
                                )
                                .test_support(),
                        )
                    },
                ))
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .items_start()
                    .when(user, |column| column.items_end())
                    .when(m.role == Role::System, |column| column.items_center())
                    .when(assistant, |column| {
                        column.child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::MEDIUM)
                                .mb_1()
                                .child(author.clone()),
                        )
                    })
                    .child(
                        v_flex()
                            .id(SharedString::from(format!("chat-message-{}", m.id)))
                            .min_w_0()
                            .max_w(relative(if m.final_deliverable || !user {
                                1.0
                            } else {
                                0.76
                            }))
                            .when(m.final_deliverable, |bubble| bubble.w_full())
                            .px(px(16.))
                            .py(px(if assistant { 12. } else { 8. }))
                            .rounded(px(if user { 20. } else { 18. }))
                            .border_1()
                            .border_color(cx.theme().border)
                            .when(m.final_deliverable, |bubble| {
                                bubble.border_1().border_color(cx.theme().primary)
                            })
                            .when(paint.current == Some(m.id), |bubble| {
                                bubble.border_2().border_color(colors.ring).child(
                                    div()
                                        .id("group-search-current")
                                        .text_xs()
                                        .child("Current search match")
                                        .test_support(),
                                )
                            })
                            .bg(if user {
                                colors.secondary
                            } else {
                                colors.surface
                            })
                            .text_color(if user {
                                colors.secondary_foreground
                            } else {
                                colors.surface_foreground
                            })
                            .gap_1()
                            .child({
                                let body = if cards.is_some() {
                                    presentation.as_ref().map(|p| p.caption)
                                } else {
                                    None
                                }
                                .unwrap_or_else(|| conclave::artifact_gallery::group_reply_text(m));
                                let code_body = (!deleted
                                    && m.role == Role::Assistant
                                    && index >= paint.rich_start
                                    && body.contains("```"))
                                .then(|| paint.reply_scope?.pin(m))
                                .flatten()
                                .and_then(|pin| {
                                    self.render_group_code_body(pin, body, colors, actions)
                                });
                                code_body
                                    .or_else(|| {
                                        // Keep the existing fenced-code path unchanged. Only an
                                        // exact current stamped public Dot contribution may gain
                                        // passive rich structure in this bounded recent tail.
                                        if deleted
                                            || m.role != Role::Assistant
                                            || m.delivery != Delivery::Accepted
                                            || index < paint.rich_start
                                            || body.contains("```")
                                        {
                                            return None;
                                        }
                                        let rich =
                                            conclave_markdown::render_group_passive_if_structured(
                                                body,
                                                colors,
                                                colors.surface_foreground,
                                            )?;
                                        let pin = paint.reply_scope?.pin(m)?;
                                        pin.current_dot_author(&self.data)?;
                                        Some(
                                            div().w_full().child(
                                                rich.id(SharedString::from(format!(
                                                    "group-markdown-body-{}",
                                                    m.id
                                                )))
                                                .test_support(),
                                            ),
                                        )
                                    })
                                    .unwrap_or_else(|| {
                                        let body = body.to_owned();
                                        div()
                                            .text_size(px(14.))
                                            .line_height(px(22.))
                                            .child(body.clone().test_text(body))
                                    })
                            })
                            .children(m.dot_attachments.iter().map(|att| {
                                h_flex()
                                    .gap_2()
                                    .flex_wrap()
                                    .items_center()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(format!(
                                                "Remote attachment: {} • {} • {}",
                                                att.name.as_deref().unwrap_or("unnamed"),
                                                att.mime_type.as_deref().unwrap_or("unknown type"),
                                                att.file_id
                                                    .as_deref()
                                                    .or(att.attachment_id.as_deref())
                                                    .unwrap_or("unidentified")
                                            )),
                                    )
                                    .when_some(
                                        (!deleted)
                                            .then(|| {
                                                self.group_attachment_save_button(
                                                    id,
                                                    m,
                                                    att,
                                                    paint.attachment_index,
                                                    actions,
                                                )
                                            })
                                            .flatten(),
                                        |row, button| row.child(button),
                                    )
                                    .when_some(
                                        (!deleted)
                                            .then(|| {
                                                self.group_attachment_preview_button(
                                                    id,
                                                    m,
                                                    att,
                                                    paint.attachment_index,
                                                    actions,
                                                )
                                            })
                                            .flatten(),
                                        |row, button| row.child(button),
                                    )
                            }))
                            .when_some(m.dot_file_upload.as_ref(), |element, journal| {
                                element
                                    .when(m.text.is_empty(), |p| {
                                        p.child(
                                            div()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .child("Files only (no caption)"),
                                        )
                                    })
                                    .children(journal.files.iter().map(|file| {
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(format!(
                                                "File: {} • {} • {} bytes • SHA-256 {}",
                                                file.name, file.mime_type, file.bytes, file.sha256
                                            ))
                                    }))
                            })
                            .when_some(m.image.as_ref(), |element, image| {
                                element
                                    .when(m.text.is_empty(), |p| {
                                        p.child(
                                            div()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .child("Image only (no caption)"),
                                        )
                                    })
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(format!(
                                                "Image: {}×{} • {} bytes • stored only as metadata",
                                                image.width, image.height, image.bytes
                                            )),
                                    )
                            })
                            .test_support(),
                    )
                    .when_some(cards, |column, cards| column.child(cards))
                    .when_some(
                        paint
                            .reply_scope
                            .filter(|_| !deleted)
                            .and_then(|s| s.pin(m)),
                        |column, pin| column.child(self.group_reply_actions(pin, m, actions)),
                    )
                    .when(
                        !deleted
                            && m.role == Role::Assistant
                            && m.delivery == Delivery::Accepted
                            && m.member.is_some(),
                        |column| {
                            let pin = paint.reply_scope.and_then(|scope| scope.pin(m));
                            let author = m.member;
                            column.child(
                                h_flex().flex_wrap().gap_1().children(
                                    self.data
                                        .rooms
                                        .iter()
                                        .filter(|r| r.id == id)
                                        .flat_map(|r| r.members.iter())
                                        .filter_map(|target| {
                                            if Some(*target) == author {
                                                return None;
                                            }
                                            let account = self.data.account(*target).ok()?;
                                            Some(self.manual_group_forward_button(
                                                pin.as_ref(),
                                                m,
                                                account,
                                                paint.busy,
                                                actions,
                                            ))
                                        }),
                                ),
                            )
                        },
                    )
                    .child(
                        div()
                            .px(px(6.))
                            .mt_1()
                            .min_h(px(20.))
                            .text_size(px(11.))
                            .line_height(px(16.))
                            .text_color(cx.theme().muted_foreground)
                            .child(format!("{:?}", m.delivery)),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(all(test, feature = "desktop-smoke", target_os = "linux"))]
mod markdown_tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use std::{cell::RefCell, rc::Rc};

    #[::core::prelude::v1::test]
    fn native_public_group_markdown_short_and_virtual_exact_source() {
        for long in [false, true] {
            std::thread::Builder::new()
                .name(format!("group-passive-markdown-{long}"))
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise(long))
                .unwrap()
                .join()
                .unwrap();
        }
    }
    fn exercise(long: bool) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let path = store.path().to_owned();
        let mut data = Snapshot::default();
        let mut account = Account::new(
            "Markdown author",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some("fixture-profile".into());
        account.remote_room = Some("fixture-room".into());
        let member = account.id;
        data.add_account(account.clone()).unwrap();
        let make = |remote: &str, text: &str| {
            conclave::dot::verified_message_for_desktop_fixture(&account,&serde_json::json!({
            "id":remote,"room_id":"fixture-room","account_user_id":"fixture-dot-member","created_at":"2026-01-02T00:00:10Z",
            "content":{"text":text}
        })).unwrap()
        };
        let private = data
            .append(
                member,
                make("private-before-group", "# Private literal history"),
            )
            .unwrap();
        let group = data
            .create_owned_room("Markdown group", vec![member], conclave::RoomMode::Manual)
            .unwrap();
        data.rooms[0]
            .member_epochs
            .get_mut(&member)
            .unwrap()
            .joined_at_ms = 1;
        let projection =
            conclave::room_async_projection::RoomProjection::capture(&data, member, group, 1)
                .unwrap();
        let text = "# Public report\n\n**Exact** summary\n\n- One\n- Two\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n\n[Inert](https://example.invalid) ![image](https://example.invalid/p.png) <img src=\"file:///example\">";
        projection
            .merge_celsius(
                &mut data,
                conclave::dot_celsius::CelsiusObservation {
                    account: member,
                    profile: "fixture-profile".into(),
                    room: "fixture-room".into(),
                    event: conclave::dot_celsius::CelsiusEvent::Message {
                        message: Box::new(make("public-markdown", text)),
                        update: false,
                    },
                },
            )
            .unwrap();
        let public = data.rooms[0].messages[0].id;
        let source = data.rooms[0].projection_provenance[&public].source_id;
        // Legacy/unknown contributions remain plain; do not infer provenance.
        let legacy = Message::new(
            Role::Assistant,
            "# Legacy literal".into(),
            Some(member),
            Delivery::Accepted,
        )
        .unwrap();
        let legacy_id = legacy.id;
        let unknown = Message::new(
            Role::Assistant,
            "# Unknown literal".into(),
            Some(member),
            Delivery::Unknown,
        )
        .unwrap();
        let unknown_id = unknown.id;
        data.rooms[0].messages.extend([legacy, unknown]);
        if long {
            for index in 0..conclave::group_timeline::VIRTUAL_GROUP_THRESHOLD {
                data.rooms[0].messages.push(
                    Message::new(
                        Role::System,
                        format!("Cached public filler {index}"),
                        None,
                        Delivery::Accepted,
                    )
                    .unwrap(),
                );
            }
        }
        store.save(&data).unwrap();
        let baseline = std::fs::read(&path).unwrap();
        let slot = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = slot.clone();
        let mut app = gpui_kit::HeadlessAppContext::with_platform(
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
                        size: size(px(1440.), px(900.)),
                    })),
                    focus: false,
                    show: false,
                    ..Default::default()
                },
                cx,
                move |w, cx| {
                    let view = cx.new(move |cx| View::new(store, data, w, cx));
                    *capture.borrow_mut() = Some(view.clone());
                    view
                },
            )
        });
        app.run_until_parked();
        let window = app.update(|cx| cx.windows().last().copied()).unwrap();
        drop(opening);
        let view = slot.borrow_mut().take().unwrap();
        let rich = |id: Id| SharedString::from(format!("group-markdown-body-{id}"));
        let row = |id: Id| SharedString::from(format!("chat-message-{id}"));
        app.update_window(window, |_, w, cx| {
            view.update(cx, |v, cx| {
                v.navigate(Selection::Room(group), w, cx);
                v.set_group_watch(None);
                v.room_history_limits.insert(member, 20);
                cx.notify();
            });
            w.render_frame(cx);
            assert_eq!(view.read(cx).virtual_group.is_some(), long);
            // This fixture explicitly inspects the retained section at the
            // beginning of the transcript before testing its public row.
            view.update(cx, |v, cx| {
                if let Some(t) = v.virtual_group.as_ref() {
                    t.state().scroll_to(ListOffset {
                        item_ix: 0,
                        offset_in_item: px(0.),
                    });
                } else {
                    v.group_eager_follow = false;
                    v.group_find_scroll.set_offset(point(px(0.), px(0.)));
                }
                cx.notify();
            });
            w.render_frame(cx);
            assert!(
                w.find(SharedString::from(format!("group-retained-row-{private}")))
                    .visible()
            );
            assert!(w.try_find(rich(private)).is_none());
        })
        .unwrap();
        app.run_until_parked();
        let reveal = |app: &mut gpui_kit::HeadlessAppContext, id: Id| {
            app.update_window(window, |_, w, cx| {
                view.update(cx, |v, cx| {
                    v.request_group_reveal(group, id, virtual_group::GroupReveal::Goal);
                    cx.notify();
                });
                w.render_frame(cx);
            })
            .unwrap();
            app.run_until_parked();
        };
        reveal(&mut app, public);
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.find(row(public)).visible());
            assert!(w.find(rich(public)).visible());
            assert!(w.try_find(rich(legacy_id)).is_none());
            assert!(w.try_find(rich(unknown_id)).is_none());
            view.update(cx, |v, cx| {
                // Canonical mismatch alone must invalidate rendering and
                // measurement while the durable public message stays local.
                let canonical = v
                    .data
                    .conversations
                    .get_mut(&member)
                    .unwrap()
                    .messages
                    .iter_mut()
                    .find(|m| m.id == source)
                    .unwrap();
                canonical.text.push_str(" changed source only");
                cx.notify();
            });
        })
        .unwrap();
        app.run_until_parked();
        reveal(&mut app, public);
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.find(row(public)).visible());
            assert!(w.try_find(rich(public)).is_none());
            assert!(
                gpui_kit::base::test_support::texts(w)
                    .iter()
                    .any(|t| t.visible() && t.text() == text)
            );
            view.update(cx, |v, cx| {
                let canonical = v
                    .data
                    .conversations
                    .get_mut(&member)
                    .unwrap()
                    .messages
                    .iter_mut()
                    .find(|m| m.id == source)
                    .unwrap();
                canonical.text = text.into();
                cx.notify();
            });
        })
        .unwrap();
        app.run_until_parked();
        reveal(&mut app, public);
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.find(rich(public)).visible());
            view.update(cx, |v, cx| {
                // Same verified historical route's tombstone redacts the
                // public source and removes the rich body entirely.
                let page =
                    conclave::dot::tombstone_page_for_desktop_fixture(&account, "public-markdown")
                        .unwrap();
                projection.merge_page(&mut v.data, page).unwrap();
                cx.notify();
            });
        })
        .unwrap();
        app.run_until_parked();
        reveal(&mut app, public);
        app.update_window(window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.find(row(public)).visible());
            assert!(w.try_find(rich(public)).is_none());
            assert!(
                gpui_kit::base::test_support::texts(w)
                    .iter()
                    .any(|t| t.visible() && t.text() == conclave::export::REMOTE_DELETED_NOTICE)
            );
            let v = view.read(cx);
            assert!(v.credentials.is_empty() && v.busy.is_empty() && v.group_watch.is_none());
        })
        .unwrap();
        assert_eq!(std::fs::read(path).unwrap(), baseline);
    }
}

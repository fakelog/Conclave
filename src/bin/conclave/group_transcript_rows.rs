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
                            gpui_kit::component::avatar::Avatar::new()
                                .name(author.clone())
                                .with_size(px(28.)),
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
                                let body = conclave::artifact_gallery::group_reply_text(m);
                                let code_body = (!deleted
                                    && m.role == Role::Assistant
                                    && index >= paint.rich_start
                                    && body.contains("```"))
                                .then(|| paint.reply_scope?.pin(m))
                                .flatten()
                                .and_then(|pin| {
                                    self.render_group_code_body(pin, body, colors, actions)
                                });
                                code_body.unwrap_or_else(|| {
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

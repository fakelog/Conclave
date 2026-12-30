//! Local long-report card inside the existing direct assistant row.
//! The original row pin controls expansion and the already-shipped Reader.
use super::direct_copy::{CopyRowAction, DirectCopyPin};
use super::*;
use conclave::article::{Report, classify};
use gpui_kit::{base::ColorTokens, component::WindowExt as _};

const MAX_EXPANDED: usize = 64;
const MAX_PREVIEW_BYTES: usize = 8192;
fn preview(text: &str, collapsed: bool) -> &str {
    if !collapsed || text.len() <= MAX_PREVIEW_BYTES {
        return text;
    }
    let mut end = MAX_PREVIEW_BYTES;
    while !text.is_char_boundary(end) {
        end -= 1
    }
    &text[..end]
}
impl View {
    pub(super) fn prune_direct_articles(&mut self, cx: &mut Context<Self>) {
        let stale = self
            .direct_article_expanded
            .iter()
            .filter_map(|(id, pin)| {
                self.resolve_current_direct_row(pin, cx)
                    .filter(|m| classify(&m.text).is_some_and(|meta| meta.collapsible))
                    .is_none()
                    .then_some(*id)
            })
            .collect::<Vec<_>>();
        for id in stale {
            self.direct_article_expanded.remove(&id);
            if let Some(timeline) = self.virtual_direct.as_ref() {
                timeline.remeasure_article(id, cx);
            }
        }
    }
    fn toggle_direct_article(
        &mut self,
        pin: &DirectCopyPin,
        expected: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if w.has_active_dialog(cx)
            || w.has_active_sheet(cx)
            || self
                .resolve_current_direct_row(pin, cx)
                .is_none_or(|m| classify(&m.text).is_none_or(|meta| !meta.collapsible))
        {
            return false;
        }
        let id = pin.message_id();
        if (self.direct_article_expanded.get(&id) == Some(pin)) != expected {
            return false;
        }
        if expected {
            self.direct_article_expanded.remove(&id);
        } else {
            if self.direct_article_expanded.len() >= MAX_EXPANDED {
                self.status = "Collapse an expanded article before opening another.".into();
                cx.notify();
                return false;
            }
            self.direct_article_expanded.insert(id, pin.clone());
        }
        if let Some(timeline) = self.virtual_direct.as_ref() {
            timeline.remeasure_article(id, cx);
        }
        cx.notify();
        true
    }
}
fn expand_button(
    action: Option<(&CopyRowAction, &DirectCopyPin)>,
    id: SharedString,
    label: String,
    expected: bool,
    outline: bool,
) -> Button {
    let callback = action.map(|(a, p)| (a.owner(), p.clone()));
    Button::new(id)
        .small()
        .compact()
        .label(label)
        .when(outline, |b| b.outline())
        .when(!outline, |b| b.ghost())
        .aria_expanded(expected)
        .disabled(callback.is_none())
        .on_click(move |_, w, app| {
            if let Some((owner, pin)) = callback.as_ref() {
                let _ = owner.update(app, |v, cx| v.toggle_direct_article(pin, expected, w, cx));
            }
        })
}
fn read_button(
    action: Option<(&CopyRowAction, &DirectCopyPin)>,
    id: SharedString,
    label: &'static str,
    primary: bool,
) -> Button {
    let callback = action.map(|(a, p)| (a.owner(), p.clone()));
    Button::new(id)
        .small()
        .compact()
        .label(label)
        .when(primary, |b| b.primary())
        .when(!primary, |b| b.ghost())
        .tooltip("Read in side panel")
        .accessibility_label("Read in side panel")
        .disabled(callback.is_none())
        .on_click(move |_, w, app| {
            if let Some((owner, pin)) = callback.as_ref() {
                let _ = owner.update(app, |v, cx| v.open_direct_reader(pin, w, cx));
            }
        })
}
pub(super) fn render_card(
    action: Option<(&CopyRowAction, &DirectCopyPin)>,
    m: &Message,
    meta: Report,
    rich: bool,
    colors: ColorTokens,
) -> impl IntoElement {
    let id = m.id;
    let title = super::direct_reader::title(&m.text);
    let expanded = meta.collapsible && action.is_some_and(|(a, p)| a.expanded(p));
    let collapsed = meta.collapsible && !expanded;
    let caption = format!("Markdown article · {} characters", meta.units);
    let body = preview(&m.text, collapsed);
    let shortened = body.len() != m.text.len();
    let title_callback = action.map(|(a, p)| (a.owner(), p.clone()));
    v_flex()
        .id(SharedString::from(format!("direct-article-{id}")))
        .w_full()
        .min_w_0()
        .gap_1()
        .child(
            h_flex()
                .id(SharedString::from(format!("direct-article-header-{id}")))
                .w_full()
                .min_w_0()
                .items_center()
                .gap_1()
                .flex_wrap()
                .pb_1()
                .border_b_1()
                .border_color(colors.border)
                .child(
                    Button::new(SharedString::from(format!("direct-article-title-{id}")))
                        .ghost()
                        .small()
                        .flex_1()
                        .min_w_0()
                        .h(rems(3.))
                        .accessibility_label(format!("Read {title} in side panel"))
                        .disabled(title_callback.is_none())
                        .child(
                            h_flex()
                                .w_full()
                                .min_w_0()
                                .items_center()
                                .gap_2()
                                .child(
                                    gpui_kit::component::Icon::new(
                                        gpui_kit::assets::IconName::FileText,
                                    )
                                    .small()
                                    .flex_shrink_0(),
                                )
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .items_start()
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .truncate()
                                                .child(title),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(colors.muted_foreground)
                                                .truncate()
                                                .child(caption),
                                        ),
                                ),
                        )
                        .on_click(move |_, w, app| {
                            if let Some((owner, pin)) = title_callback.as_ref() {
                                let _ = owner.update(app, |v, cx| v.open_direct_reader(pin, w, cx));
                            }
                        }),
                )
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .gap_1()
                        .items_center()
                        .when(meta.collapsible, |bar| {
                            bar.child(expand_button(
                                action,
                                SharedString::from(format!("direct-article-expand-{id}")),
                                if expanded {
                                    "Collapse preview".into()
                                } else {
                                    "Expand full text".into()
                                },
                                expanded,
                                true,
                            ))
                        })
                        .child(read_button(
                            action,
                            SharedString::from(format!("direct-article-read-{id}")),
                            "Read",
                            true,
                        )),
                )
                .test_support(),
        )
        .child(
            div()
                .id(SharedString::from(format!("direct-article-body-{id}")))
                .w_full()
                .min_w_0()
                .py_1()
                .when(collapsed, |p| p.max_h(px(340.)).overflow_hidden())
                .child(if rich {
                    conclave_markdown::render(body, colors, colors.surface_foreground)
                } else {
                    div()
                        .text_size(px(14.))
                        .line_height(px(24.))
                        .child(body.to_owned().test_text(body.to_owned()))
                })
                .test_support(),
        )
        .when(collapsed, |card| {
            card.child(
                v_flex()
                    .id(SharedString::from(format!(
                        "direct-article-preview-strip-{id}"
                    )))
                    .border_t_1()
                    .border_color(colors.border)
                    .pt_1()
                    .gap_1()
                    .when(shortened, |bar| {
                        bar.child(
                            div()
                                .text_xs()
                                .text_color(colors.muted_foreground)
                                .child("Bounded preview. Expand or Read for the full exact text."),
                        )
                    })
                    .child(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .flex_wrap()
                            .justify_between()
                            .gap_1()
                            .child(expand_button(
                                action,
                                SharedString::from(format!("direct-article-expand-bottom-{id}")),
                                format!("Expand full text ({} characters)", meta.units),
                                false,
                                false,
                            ))
                            .child(read_button(
                                action,
                                SharedString::from(format!("direct-article-read-bottom-{id}")),
                                "Open in side panel",
                                false,
                            )),
                    )
                    .test_support(),
            )
        })
        .test_support()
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
    fn native_direct_article_expand_collapsed_reader_and_exact_anchor() {
        for (width, height, retained) in [(1440., 900., false), (1024., 768., true)] {
            std::thread::Builder::new()
                .name(format!("article-{width}"))
                .stack_size(64 * 1024 * 1024)
                .spawn(move || exercise(width, height, retained))
                .unwrap()
                .join()
                .unwrap();
        }
    }
    #[::core::prelude::v1::test]
    fn native_direct_article_compact960_reader_controls_are_reachable() {
        std::thread::Builder::new()
            .name("article-compact960".into())
            .stack_size(64 * 1024 * 1024)
            .spawn(|| exercise(960., 768., true))
            .unwrap()
            .join()
            .unwrap();
    }
    fn exercise(width: f32, height: f32, retained: bool) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("workspace.json"))
            .lock()
            .unwrap();
        let mut data = Snapshot::default();
        let mut account = Account::new(
            "Article fixture",
            Provider::Dot,
            Provider::Dot.default_url(),
            "",
        )
        .unwrap();
        account.remote_profile = Some("article-profile".into());
        account.remote_room = Some("article-room".into());
        let aid = account.id;
        data.add_account(account).unwrap();
        let user = data
            .append(
                aid,
                Message::new(
                    Role::User,
                    format!("# User text\n{}", "x".repeat(801)),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        let text = format!(
            "# Exact article report\n\n{}",
            "A separate paragraph with native text and a bounded local preview.\n\n".repeat(28)
        );
        let article = data
            .append(
                aid,
                Message::new(Role::Assistant, text.clone(), None, Delivery::Accepted).unwrap(),
            )
            .unwrap();
        let short = data
            .append(
                aid,
                Message::new(
                    Role::Assistant,
                    "Short answer".into(),
                    None,
                    Delivery::Accepted,
                )
                .unwrap(),
            )
            .unwrap();
        let unknown = data
            .append(
                aid,
                Message::new(Role::Assistant, text.clone(), None, Delivery::Unknown).unwrap(),
            )
            .unwrap();
        if retained {
            for i in 0..=virtual_direct::VIRTUAL_THRESHOLD {
                data.append(
                    aid,
                    Message::new(
                        Role::Assistant,
                        format!("Filler {i}"),
                        None,
                        Delivery::Accepted,
                    )
                    .unwrap(),
                )
                .unwrap();
            }
        }
        store.save(&data).unwrap();
        let baseline = std::fs::read(store.path()).unwrap();
        let cell = Rc::new(RefCell::new(None::<Entity<View>>));
        let capture = cell.clone();
        let mut cx = gpui_kit::HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(gpui_kit::init);
        cx.update(|cx| {
            Theme::change(ThemeMode::Light, None, cx);
            bind_navigation_keys(cx);
        });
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
        let el = |prefix: &str, id: Id| SharedString::from(format!("{prefix}-{id}"));
        let (pin, collapsed_height) = cx
            .update_window(handle, |_, w, cx| {
                w.set_view_retention(false);
                w.render_frame(cx);
                w.click(el("account", aid), cx);
                w.render_frame(cx);
                assert_eq!(view.read(cx).virtual_direct.is_some(), retained);
                view.update(cx, |v, cx| {
                    v.toggle_direct_search(aid, w, cx);
                    v.direct_search_query
                        .update(cx, |input, cx| input.set_value("User text", w, cx));
                    v.direct_search_changed(cx);
                });
                w.render_frame(cx);
                view.update(cx, |v, cx| v.toggle_direct_search(aid, w, cx));
                w.render_frame(cx);
                for other in [user, short, unknown] {
                    assert!(w.try_find(el("direct-article", other)).is_none());
                }
                // Actual pointer scroll reaches the header after the previous user row.
                for _ in 0..12 {
                    if w.try_find(el("direct-article-expand", article))
                        .is_some_and(|r| r.visible())
                    {
                        break;
                    }
                    w.scroll(
                        "messages",
                        ScrollDelta::Pixels(point(px(0.), px(-220.))),
                        cx,
                    );
                }
                assert!(w.find(el("direct-article-header", article)).visible());
                assert!(w.find(el("direct-article-expand", article)).visible());
                assert_eq!(
                    w.find(el("direct-article-expand", article)).expanded(),
                    Some(false)
                );
                assert!(
                    w.try_find(el("direct-article-preview-strip", article))
                        .is_some()
                );
                let height = w
                    .find(el("direct-article-body", article))
                    .bounds()
                    .size
                    .height;
                assert!(height <= px(341.));
                let anchor = view
                    .read(cx)
                    .virtual_direct
                    .as_ref()
                    .map(|t| t.state().read(cx).logical_scroll_top().item_ix);
                let pin = view.update(cx, |v, cx| {
                    v.direct_copy_action(aid, cx)
                        .unwrap()
                        .pin(
                            v.data
                                .messages(aid)
                                .iter()
                                .find(|m| m.id == article)
                                .unwrap(),
                        )
                        .unwrap()
                });
                w.click(el("direct-article-expand", article), cx);
                w.render_frame(cx);
                assert!(view.read(cx).direct_article_expanded.get(&article) == Some(&pin));
                assert_eq!(
                    w.find(el("direct-article-expand", article)).expanded(),
                    Some(true)
                );
                assert!(
                    w.try_find(el("direct-article-preview-strip", article))
                        .is_none()
                );
                assert!(
                    w.find(el("direct-article-body", article))
                        .bounds()
                        .size
                        .height
                        > height
                );
                assert_eq!(
                    view.read(cx).virtual_direct.as_ref().map(|t| t
                        .state()
                        .read(cx)
                        .logical_scroll_top()
                        .item_ix),
                    anchor
                );
                view.update(cx, |v, cx| {
                    assert!(!v.toggle_direct_article(&pin, false, w, cx))
                });
                w.click(el("direct-article-expand", article), cx);
                w.render_frame(cx);
                assert!(view.read(cx).direct_article_expanded.is_empty());
                assert_eq!(
                    w.find(el("direct-article-body", article))
                        .bounds()
                        .size
                        .height,
                    height
                );
                assert_eq!(
                    w.find(el("direct-article-expand", article)).expanded(),
                    Some(false)
                );
                w.click(el("direct-article-read", article), cx);
                (pin, height)
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.find("direct-reader-panel").visible());
            crate::direct_reader::assert_reader_header_geometry(w);
            w.click("direct-reader-close", cx);
            w.render_frame(cx);
            assert!(view.read(cx).direct_reader.is_none());
            // Bottom action is independently reachable in the collapsed card.
            for _ in 0..12 {
                if w.try_find(el("direct-article-read-bottom", article))
                    .is_some_and(|r| r.visible())
                {
                    break;
                }
                w.scroll(
                    "messages",
                    ScrollDelta::Pixels(point(px(0.), px(-160.))),
                    cx,
                );
            }
            assert!(w.find(el("direct-article-read-bottom", article)).visible());
            w.click(el("direct-article-read-bottom", article), cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, w, cx| {
            assert!(view.read(cx).direct_reader.is_some());
            crate::direct_reader::assert_reader_header_geometry(w);
            w.click("direct-reader-close", cx);
            view.update(cx, |v, cx| {
                assert!(v.toggle_direct_article(&pin, false, w, cx));
                // Same UUID changed content cannot preserve the old display pin.
                v.data
                    .conversations
                    .get_mut(&aid)
                    .unwrap()
                    .messages
                    .iter_mut()
                    .find(|m| m.id == article)
                    .unwrap()
                    .text = text.clone() + " Changed.";
                cx.notify();
            });
            w.render_frame(cx);
            assert!(view.read(cx).direct_article_expanded.is_empty());
            view.update(cx, |v, cx| {
                assert!(!v.toggle_direct_article(&pin, false, w, cx))
            });
            let fresh = view.update(cx, |v, cx| {
                let p = v
                    .direct_copy_action(aid, cx)
                    .unwrap()
                    .pin(
                        v.data
                            .messages(aid)
                            .iter()
                            .find(|m| m.id == article)
                            .unwrap(),
                    )
                    .unwrap();
                assert!(v.toggle_direct_article(&p, false, w, cx));
                p
            });
            // Existing matches-only route hides this exact article.
            view.update(cx, |v, cx| {
                v.toggle_direct_search(aid, w, cx);
                v.direct_search_query.update(cx, |input, cx| {
                    input.set_value("unmatched fingerprint", w, cx)
                });
                v.direct_search_changed(cx);
                v.toggle_direct_search_filter(cx);
            });
            w.render_frame(cx);
            assert!(view.read(cx).direct_article_expanded.is_empty());
            assert!(w.try_find(el("direct-article", article)).is_none());
            view.update(cx, |v, cx| {
                assert!(!v.toggle_direct_article(&fresh, false, w, cx))
            });
            view.update(cx, |v, cx| {
                v.toggle_direct_search_filter(cx);
                assert!(v.toggle_direct_article(&fresh, false, w, cx));
                v.data
                    .conversations
                    .get_mut(&aid)
                    .unwrap()
                    .messages
                    .iter_mut()
                    .find(|m| m.id == article)
                    .unwrap()
                    .text = conclave::export::REMOTE_DELETED_NOTICE.into();
                cx.notify();
            });
            w.render_frame(cx);
            assert!(view.read(cx).direct_article_expanded.is_empty());
            assert!(w.try_find(el("direct-article", article)).is_none());
            view.update(cx, |v, cx| {
                assert!(!v.toggle_direct_article(&fresh, false, w, cx));
                v.navigate(Selection::Workspace, w, cx);
                v.navigate(Selection::Account(aid), w, cx);
                assert!(!v.toggle_direct_article(&fresh, false, w, cx));
                assert!(v.direct_article_expanded.is_empty());
            });
            assert!(view.read(cx).credentials.is_empty() && view.read(cx).busy.is_empty());
            assert!(collapsed_height > px(0.));
            assert_eq!(std::fs::read(view.read(cx).store.path()).unwrap(), baseline);
        })
        .unwrap();
        cx.run_until_parked();
    }
}

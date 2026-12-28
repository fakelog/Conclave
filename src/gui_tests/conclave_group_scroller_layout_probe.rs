//! Phase B0 only: native GPUI Kit virtual list reads its own entity during
//! layout, never updates it during paint. No production routing or transport.
use conclave::{
    Account, Delivery, Id, Message, Provider, Role, RoomMode, Snapshot,
    artifact_gallery::{GroupReplyPin, GroupReplyScope},
};
use gpui_kit::{
    App, AppContext as _, Bounds, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, Styled as _, WeakEntity, Window, WindowBounds,
    WindowOptions,
    base::{TestSupportExt as _, TestTextExt as _},
    component::{
        Sizable as _,
        button::{Button, ButtonVariants as _},
        message_scroller::{MessageScroller, MessageScrollerState},
        v_flex,
    },
    div, px, size,
    test::TestWindowExt,
};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    rc::Rc,
    sync::Arc,
};

#[derive(Clone)]
struct PaintedAction {
    room: Id,
    generation: Id,
    row: GroupReplyPin,
}
type Click = Rc<dyn Fn(&mut Window, &mut App)>;
struct LayoutProbe {
    model: Snapshot,
    room: Id,
    generation: Id,
    scroller: Entity<MessageScrollerState>,
    watched: Id,
    seen: Rc<RefCell<BTreeSet<Id>>>,
    reads: Rc<Cell<usize>>,
    held: Rc<RefCell<Option<Click>>>,
    accepted: Vec<Id>,
}
impl LayoutProbe {
    fn apply(&mut self, pin: &PaintedAction) -> bool {
        if self.room != pin.room || self.generation != pin.generation {
            return false;
        }
        let Some(row) = pin.row.resolve(&self.model) else {
            return false;
        };
        self.accepted.push(row.id);
        true
    }
}
fn weak_click(owner: WeakEntity<LayoutProbe>, pin: PaintedAction) -> Click {
    Rc::new(move |_, app| {
        let _ = owner.update(app, |probe, cx| {
            if probe.apply(&pin) {
                cx.notify();
            }
        });
    })
}
fn row_id(id: Id) -> SharedString {
    SharedString::from(format!("layout-read-row-{id}"))
}
fn action_id(id: Id) -> SharedString {
    SharedString::from(format!("layout-read-action-{id}"))
}
impl Render for LayoutProbe {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let owner = cx.weak_entity();
        let generation = self.generation;
        let room = self.room;
        let reads = self.reads.clone();
        let seen = self.seen.clone();
        let held = self.held.clone();
        let watched = self.watched;
        v_flex().size_full().child(
            MessageScroller::new(
                "layout-read-scroller",
                self.scroller.clone(),
                move |index, _, app| {
                    // This is the same entity whose Render produced this
                    // MessageScroller. If its render borrow is still held,
                    // read() will panic; never work around it by update().
                    let Some(entity) = owner.upgrade() else {
                        return div().into_any_element();
                    };
                    let probe = entity.read(app);
                    if probe.room != room || probe.generation != generation {
                        return div().into_any_element();
                    }
                    let Some(group) = probe.model.rooms.iter().find(|g| g.id == room) else {
                        return div().into_any_element();
                    };
                    let Some(row) = group.messages.get(index) else {
                        return div().into_any_element();
                    };
                    let Some(pin) = GroupReplyScope::capture(&probe.model, room)
                        .and_then(|scope| scope.pin(row))
                    else {
                        return div().into_any_element();
                    };
                    // Only the public row is painted, no traversal or copy
                    // of the canonical member transcript. Instrumentation is
                    // external to the owner; there is no owner mutation here.
                    reads.set(reads.get() + 1);
                    seen.borrow_mut().insert(row.id);
                    let click = weak_click(
                        owner.clone(),
                        PaintedAction {
                            room,
                            generation,
                            row: pin,
                        },
                    );
                    if row.id == watched {
                        *held.borrow_mut() = Some(click.clone());
                    }
                    v_flex()
                        .id(row_id(row.id))
                        .w_full()
                        .h(px(80.))
                        .child(div().child(row.text.clone().test_text(row.text.clone())))
                        .child(
                            Button::new(action_id(row.id))
                                .small()
                                .ghost()
                                .label("Review exact public row")
                                .on_click(move |_, w, app| click(w, app)),
                        )
                        .test_support()
                        .into_any_element()
                },
            )
            .jump_button(false)
            .size_full(),
        )
    }
}

#[test]
fn native_message_scroller_reads_own_entity_and_weak_exact_action() {
    std::thread::Builder::new()
        .name("group-scroller-layout-probe".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(exercise)
        .unwrap()
        .join()
        .unwrap();
}
fn exercise() {
    let mut model = Snapshot::default();
    let account = Account::new(
        "Synthetic owner",
        Provider::Dot,
        Provider::Dot.default_url(),
        "",
    )
    .unwrap();
    let member = account.id;
    model.add_account(account).unwrap();
    let private = model
        .append(
            member,
            Message::new(
                Role::Assistant,
                "retained private sentinel (not a virtual public row)".into(),
                None,
                Delivery::Accepted,
            )
            .unwrap(),
        )
        .unwrap();
    let room = model
        .create_owned_room("Probe group", vec![member], RoomMode::Manual)
        .unwrap();
    let mut ids = Vec::new();
    for index in 0..600 {
        let row = Message::new(
            Role::Assistant,
            format!("Public synthetic row {index}"),
            Some(member),
            Delivery::Accepted,
        )
        .unwrap();
        ids.push(row.id);
        model.rooms[0].messages.push(row);
    }
    model.validate().unwrap();
    let first = ids[0];
    let middle = ids[420];
    let reads = Rc::new(Cell::new(0));
    let seen = Rc::new(RefCell::new(BTreeSet::new()));
    let held = Rc::new(RefCell::new(None::<Click>));
    let slot = Rc::new(RefCell::new(None::<Entity<LayoutProbe>>));
    let capture = slot.clone();
    let probe_reads = reads.clone();
    let probe_seen = seen.clone();
    let probe_held = held.clone();
    let mut cx = gpui_kit::HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(gpui_kit::assets::Assets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(gpui_kit::init);
    let opening = cx.update(move |app| {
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
            app,
            move |_, app| {
                let state = app.new(|cx| MessageScrollerState::new(600, cx));
                state.update(app, |state, cx| state.scroll_to_item(0, cx));
                let probe = app.new(|_| LayoutProbe {
                    model,
                    room,
                    generation: Id::new_v4(),
                    scroller: state,
                    watched: middle,
                    seen: probe_seen,
                    reads: probe_reads,
                    held: probe_held,
                    accepted: Vec::new(),
                });
                *capture.borrow_mut() = Some(probe.clone());
                probe
            },
        )
    });
    cx.run_until_parked();
    let window = cx.update(|app| app.windows().last().copied()).unwrap();
    drop(opening);
    let probe = slot.borrow_mut().take().unwrap();
    cx.update_window(window, |_, w, app| {
        w.render_frame(app);
        assert!(w.find(row_id(first)).visible());
        assert!(w.try_find(row_id(middle)).is_none());
        assert!(w.try_find(row_id(private)).is_none());
        assert!(probe.read(app).accepted.is_empty());
        assert!(reads.get() > 0 && !seen.borrow().is_empty());
        assert!(seen.borrow().len() < 600);
        assert!(!seen.borrow().contains(&private));

        reads.set(0);
        seen.borrow_mut().clear();
        let state = probe.read(app).scroller.clone();
        state.update(app, |s, cx| s.scroll_to_item(420, cx));
        w.render_frame(app);
        assert!(w.find(row_id(middle)).visible());
        assert!(w.try_find(row_id(first)).is_none());
        assert!(w.try_find(row_id(private)).is_none());
        assert!(reads.get() > 0 && seen.borrow().contains(&middle));
        assert!(seen.borrow().len() < 600);
        assert!(!seen.borrow().contains(&private));
        assert!(probe.read(app).accepted.is_empty());
        let old = held.borrow().as_ref().unwrap().clone();
        w.click(action_id(middle), app);
        assert_eq!(probe.read(app).accepted, vec![middle]);

        // Same group and UUID, changed exact route generation. Invoke the
        // actual previously painted callback, not an ID lookup or new pin.
        probe.update(app, |probe, cx| {
            probe.generation = Id::new_v4();
            cx.notify();
        });
        old(w, app);
        assert_eq!(probe.read(app).accepted, vec![middle]);
        w.render_frame(app);
        assert!(w.find(row_id(middle)).visible());
        let old_source = held.borrow().as_ref().unwrap().clone();
        // Same route and same public UUID, changed source revision.
        probe.update(app, |probe, cx| {
            probe.model.rooms[0].messages[420].text = "Corrected public source".into();
            cx.notify();
        });
        old_source(w, app);
        assert_eq!(probe.read(app).accepted, vec![middle]);
        w.render_frame(app);
        w.click(action_id(middle), app);
        assert_eq!(probe.read(app).accepted, vec![middle, middle]);
        assert_eq!(probe.read(app).model.messages(member)[0].id, private);
        assert!(w.try_find(row_id(private)).is_none());
    })
    .unwrap();
    cx.run_until_parked();
}

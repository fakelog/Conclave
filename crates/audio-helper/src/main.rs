//! Isolated native PipeWire worker prototype. Only an already-pinned Unix FD.
#![forbid(unsafe_code)]
use conclave_audio_helper::{
    config, local_socket, play,
    registry::{Graph, SinkPin},
    request,
};
use pipewire as pw;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn err(s: &'static str) -> Box<dyn std::error::Error> {
    std::io::Error::other(s).into()
}
fn run(fixture: bool, req: Option<request::Request>) -> Result<()> {
    let runtime = config::validate()?;
    let socket = local_socket::connect(&runtime)?;
    let peer = socket.peer;
    conclave_audio_helper::boundary::lock_connected()?;
    let mainloop = pw::main_loop::MainLoopBox::new(None)?;
    let context = pw::context::ContextBox::new(mainloop.loop_(), None)?;
    let core = context.connect_fd(socket.fd, None)?;
    let registry = core.get_registry()?;
    let graph = Rc::new(RefCell::new(Graph::default()));
    let g = graph.clone();
    let remove = graph.clone();
    let _registry_listener = registry
        .add_listener_local()
        .global(move |obj| g.borrow_mut().observe(obj))
        .global_remove(move |id| remove.borrow_mut().remove(id))
        .register();
    let cookie = Rc::new(Cell::new(None));
    let cookie_cb = cookie.clone();
    let done = Rc::new(Cell::new(false));
    let done_cb = done.clone();
    let failed = Rc::new(Cell::new(false));
    let failed_cb = failed.clone();
    let pending = core.sync(0)?;
    let _core_listener = core
        .add_listener_local()
        .info(move |info| cookie_cb.set(Some(info.cookie())))
        .done(move |id, seq| {
            if id == pw::core::PW_ID_CORE && seq == pending {
                done_cb.set(true);
            }
        })
        .error(move |_, _, _, _| failed_cb.set(true))
        .register();
    let deadline = Instant::now() + Duration::from_secs(3);
    while !done.get() && !failed.get() && Instant::now() < deadline {
        if mainloop
            .loop_()
            .iterate(pw::loop_::Timeout::Finite(Duration::from_millis(20)))
            < 0
        {
            return Err(err("PipeWire loop failed"));
        }
    }
    if !done.get() || failed.get() {
        return Err(err("PipeWire graph unavailable"));
    }
    let cookie = cookie
        .get()
        .ok_or_else(|| err("PipeWire identity unavailable"))?;
    if let Some(req) = req {
        if req.header.target.peer != peer
            || req.header.target.cookie != cookie
            || !graph.borrow().exact_sink(&req.header.target, fixture)
        {
            return Err(err("Reviewed output changed"));
        }
        play::play(&core, mainloop.loop_(), graph, failed, req, fixture)?;
    } else {
        let out: Vec<SinkPin> = graph.borrow().sinks(&peer, cookie, fixture);
        serde_json::to_writer(std::io::stdout().lock(), &out)?;
    }
    Ok(())
}
fn main() {
    if conclave_audio_helper::boundary::prepare(cfg!(feature = "fixture-null")).is_err() {
        std::process::exit(1);
    }
    let args: Vec<_> = std::env::args().skip(1).collect();
    let fixture = cfg!(feature = "fixture-null");
    let (probe_arg, play_arg) = if fixture {
        ("--fixture-probe-v1", "--fixture-play-v1")
    } else {
        ("--probe-v1", "--play-v1")
    };
    let req = if args.as_slice() == [probe_arg] {
        None
    } else if args.as_slice() == [play_arg] {
        match request::decode(std::io::stdin().lock()) {
            Ok(req) => Some(req),
            Err(_) => std::process::exit(2),
        }
    } else {
        std::process::exit(2);
    };
    if run(fixture, req).is_err() {
        eprintln!("Local PipeWire unavailable");
        std::process::exit(1);
    }
}

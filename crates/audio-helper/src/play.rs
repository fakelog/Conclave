//! Bounded PCM streaming to the exact observed sink on the existing core.
use crate::{
    registry::{Graph, SinkPin},
    request::Request,
};
use pipewire::{self as pw, properties::properties, spa};
use std::{
    cell::{Cell, RefCell},
    io::{self, Write},
    rc::Rc,
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn fail() -> Box<dyn std::error::Error> {
    io::Error::other("Reviewed playback route or format unavailable").into()
}
fn iterate(loop_: &pw::loop_::Loop) -> Result<()> {
    if loop_.iterate(pw::loop_::Timeout::Finite(Duration::from_millis(20))) < 0 {
        return Err(fail());
    }
    Ok(())
}
fn route(graph: &Graph, pin: &SinkPin, node: u32, fixture: bool) -> bool {
    node != u32::MAX
        && graph.exact_sink(pin, fixture)
        && graph.linked_only_to_count(node, pin.node, if fixture { 2 } else { 1 })
}
pub fn play(
    core: &pw::core::Core,
    loop_: &pw::loop_::Loop,
    graph: Rc<RefCell<Graph>>,
    failed: Rc<Cell<bool>>,
    req: Request,
    fixture: bool,
) -> Result<()> {
    let pin = req.header.target;
    let rate = req.header.rate;
    let channels = req.header.channels as u32;
    let frames = req.header.frames;
    let stride = channels as usize * 2;
    let mut props = properties! {
        *pw::keys::MEDIA_TYPE => "Audio",
        *pw::keys::MEDIA_CATEGORY => "Playback",
        *pw::keys::MEDIA_ROLE => "Media",
        "node.name" => "conclave-reviewed-playback",
        "target.object" => pin.serial.to_string(),
        "node.dont-fallback" => "true",
        "node.dont-move" => "true",
        "node.dont-reconnect" => "true",
    };
    // Only the isolated no-session-manager fixture needs to configure its
    // own adapter DSP ports. The production stream keeps host policy.
    if fixture && cfg!(feature = "fixture-null") {
        props.insert(
            "adapter.auto-port-config",
            "{ mode = dsp monitor = false control = false position = preserve }",
        );
    }
    let stream = pw::stream::StreamBox::new(core, "Conclave saved audio", props)?;
    let gate = Rc::new(Cell::new(false));
    let format = Rc::new(Cell::new(false));
    let offset = Rc::new(Cell::new(0usize));
    let drained = Rc::new(Cell::new(false));
    let f = format.clone();
    let ffailed = failed.clone();
    let pcm = req.pcm;
    let cb_gate = gate.clone();
    let cb_format = format.clone();
    let cb_offset = offset.clone();
    let cb_failed = failed.clone();
    let cb_graph = graph.clone();
    let cb_pin = pin.clone();
    let cb_drained = drained.clone();
    let _listener = stream
        .add_local_listener_with_user_data(pcm)
        .param_changed(move |_, _, id, pod| {
            if id != spa::param::ParamType::Format.as_raw() {
                return;
            }
            let mut info = spa::param::audio::AudioInfoRaw::new();
            if pod.is_some_and(|p| info.parse(p).is_ok())
                && info.rate() == rate
                && info.channels() == channels
                && info.format() == spa::param::audio::AudioFormat::S16LE
            {
                f.set(true);
            } else {
                if f.get() {
                    ffailed.set(true);
                }
                f.set(false);
            }
        })
        .process(move |stream, pcm| {
            if let Some(mut b) = stream.dequeue_buffer() {
                let datas = b.datas_mut();
                if datas.len() != 1 {
                    cb_failed.set(true);
                    return;
                }
                let d = &mut datas[0];
                let mut n = 0;
                if cb_gate.get() && cb_format.get() && !cb_failed.get() {
                    if !route(&cb_graph.borrow(), &cb_pin, stream.node_id(), fixture) {
                        cb_failed.set(true);
                    } else if let Some(slice) = d.data() {
                        let pos = cb_offset.get();
                        n = (slice.len().min(4096 * stride).min(pcm.len() - pos) / stride) * stride;
                        slice[..n].copy_from_slice(&pcm[pos..pos + n]);
                        cb_offset.set(pos + n);
                    } else {
                        cb_failed.set(true);
                    }
                }
                let chunk = d.chunk_mut();
                *chunk.offset_mut() = 0;
                *chunk.stride_mut() = stride as i32;
                *chunk.size_mut() = n as u32;
            }
        })
        .drained(move |_, _| cb_drained.set(true))
        .register()?;
    let mut info = spa::param::audio::AudioInfoRaw::new();
    info.set_format(spa::param::audio::AudioFormat::S16LE);
    info.set_rate(rate);
    info.set_channels(channels);
    let mut positions = [0; spa::param::audio::MAX_CHANNELS];
    if channels == 1 {
        positions[0] = spa::sys::SPA_AUDIO_CHANNEL_MONO;
    } else {
        positions[0] = spa::sys::SPA_AUDIO_CHANNEL_FL;
        positions[1] = spa::sys::SPA_AUDIO_CHANNEL_FR;
    }
    info.set_position(positions);
    let value = spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &spa::pod::Value::Object(spa::pod::Object {
            type_: spa::sys::SPA_TYPE_OBJECT_Format,
            id: spa::sys::SPA_PARAM_EnumFormat,
            properties: info.into(),
        }),
    )?
    .0
    .into_inner();
    let mut params = [spa::pod::Pod::from_bytes(&value).ok_or_else(fail)?];
    stream.connect(
        spa::utils::Direction::Output,
        None,
        pw::stream::StreamFlags::AUTOCONNECT
            | pw::stream::StreamFlags::INACTIVE
            | pw::stream::StreamFlags::MAP_BUFFERS
            | pw::stream::StreamFlags::DONT_RECONNECT,
        &mut params,
    )?;
    let outcome = (|| {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut announced = false;
        while Instant::now() < deadline && !failed.get() {
            iterate(loop_)?;
            let node = stream.node_id();
            if fixture && !announced && node != u32::MAX {
                println!("{{\"phase\":\"waiting-for-link\",\"node\":{node}}}");
                io::stdout().flush()?;
                announced = true;
            }
            if route(&graph.borrow(), &pin, node, fixture) {
                break;
            }
            if matches!(stream.state(), pw::stream::StreamState::Error(_)) {
                return Err(fail());
            }
        }
        if failed.get() || !route(&graph.borrow(), &pin, stream.node_id(), fixture) {
            return Err(fail());
        }
        gate.set(true);
        stream.set_active(true)?;
        let deadline =
            Instant::now() + Duration::from_secs((frames as u64).div_ceil(rate as u64) + 5);
        let mut finishing = false;
        while Instant::now() < deadline
            && !failed.get()
            && route(&graph.borrow(), &pin, stream.node_id(), fixture)
        {
            iterate(loop_)?;
            if matches!(
                stream.state(),
                pw::stream::StreamState::Error(_) | pw::stream::StreamState::Unconnected
            ) {
                return Err(fail());
            }
            if !finishing && offset.get() == frames * stride && format.get() {
                drained.set(false);
                stream.flush(true)?;
                finishing = true;
            }
            if finishing
                && drained.get()
                && !failed.get()
                && route(&graph.borrow(), &pin, stream.node_id(), fixture)
            {
                println!("{{\"frames_submitted\":{frames},\"drained\":true}}");
                return Ok(());
            }
        }
        Err(fail())
    })();
    gate.set(false);
    if outcome.is_err() {
        let _ = stream.flush(false);
    }
    let _ = stream.disconnect();
    outcome
}

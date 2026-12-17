use super::AudioDevice;
use anyhow::{anyhow, bail, Result};
use futures_util::Stream;
use libpulse_binding as pulse;
use libpulse_simple_binding as psimple;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};
use std::thread;
use std::time::{Duration, Instant};
use tracing::{error, info, warn};

use psimple::Simple;
use pulse::callbacks::ListResult;
use pulse::context::Context;
use pulse::def::BufferAttr;
use pulse::mainloop::standard::{IterateResult, Mainloop};
use pulse::operation::{Operation, State as OperationState};
use pulse::sample::{Format, Spec};
use pulse::stream::Direction;
use pulse::time::MicroSeconds;

pub fn get_input_devices() -> Result<Vec<AudioDevice>> {
    list_devices(false)
}

pub fn get_output_devices() -> Result<Vec<AudioDevice>> {
    list_devices(true)
}

/// Sinks when `outputs`, otherwise non-monitor sources.
fn list_devices(outputs: bool) -> Result<Vec<AudioDevice>> {
    let mut pulse = Pulse::connect()?;
    let introspect = pulse.context.introspect();

    let default = Rc::new(RefCell::new(None));
    let d = default.clone();
    pulse.wait(introspect.get_server_info(move |info| {
        let name = match outputs {
            true => &info.default_sink_name,
            false => &info.default_source_name,
        };
        *d.borrow_mut() = name.as_deref().map(str::to_owned);
    }))?;

    let entries = Rc::new(RefCell::new(Vec::new()));
    let failed = Rc::new(Cell::new(false));
    let (e, f) = (entries.clone(), failed.clone());
    if outputs {
        pulse.wait(introspect.get_sink_info_list(move |r| match r {
            ListResult::Item(i) => e.borrow_mut().push((
                i.name.as_deref().map(str::to_owned),
                i.description.as_deref().map(str::to_owned),
            )),
            ListResult::End => {}
            ListResult::Error => f.set(true),
        }))?;
    } else {
        pulse.wait(introspect.get_source_info_list(move |r| match r {
            ListResult::Item(i) if i.monitor_of_sink.is_none() => e.borrow_mut().push((
                i.name.as_deref().map(str::to_owned),
                i.description.as_deref().map(str::to_owned),
            )),
            ListResult::Item(_) | ListResult::End => {}
            ListResult::Error => f.set(true),
        }))?;
    }
    if failed.get() {
        bail!("PulseAudio failed to list {}", if outputs { "sinks" } else { "sources" });
    }

    let default = default.take();
    Ok(entries
        .take()
        .into_iter()
        .map(|(name, description)| {
            let id = name.expect("PulseAudio sinks and sources are always named");
            AudioDevice {
                name: description.unwrap_or_else(|| id.clone()), // Pulse descriptions are optional
                is_default: default.as_ref() == Some(&id),
                id,
            }
        })
        .collect())
}

pub struct SpeakerInput {
    simple: Simple,
    route: Route,
    reading: String,
    sample_rate: u32,
}

/// The selected source while something feeds it, else the default: a virtual mic stays silent while its app (OBS) is closed.
struct Route {
    selected: Option<String>,
    default: &'static str,
    stream_name: &'static str,
}

const REROUTE_EVERY: Duration = Duration::from_secs(1);

impl SpeakerInput {
    pub fn new(device_id: Option<String>) -> Result<Self> {
        Self::open(Route {
            selected: named(device_id).map(|id| format!("{id}.monitor")),
            default: "@DEFAULT_MONITOR@",
            stream_name: "System Audio Capture",
        })
    }

    pub fn microphone(device_id: Option<String>) -> Result<Self> {
        Self::open(Route {
            selected: named(device_id),
            default: "@DEFAULT_SOURCE@",
            stream_name: "Microphone Capture",
        })
    }

    fn open(route: Route) -> Result<Self> {
        let reading = route.target(&mut Pulse::connect()?)?;
        if route.selected.as_ref().is_some_and(|s| *s != reading) {
            info!(selected = ?route.selected, reading, "selected source is unfed, capturing the default");
        }
        Ok(Self {
            simple: route.open(&reading)?,
            route,
            reading,
            sample_rate: SPEC.rate,
        })
    }

    pub fn stream(self) -> SpeakerStream {
        let shared = Arc::new(Mutex::new(Shared {
            queue: VecDeque::new(),
            waker: None,
            stop: false,
            error: None,
        }));
        let producer_shared = shared.clone();
        let producer =
            thread::spawn(move || capture(self.simple, self.route, self.reading, producer_shared));
        SpeakerStream {
            shared,
            producer: Some(producer),
            sample_rate: self.sample_rate,
        }
    }
}

fn named(device_id: Option<String>) -> Option<String> {
    device_id.filter(|id| !id.is_empty() && id != "default")
}

// Pulse resamples to the requested rate, so this is what the stream delivers.
const SPEC: Spec = Spec {
    format: Format::F32le,
    channels: 1,
    rate: 44_100,
};

impl Route {
    fn target(&self, pulse: &mut Pulse) -> Result<String> {
        let Some(selected) = &self.selected else {
            return Ok(self.default.to_owned());
        };
        let graph = Graph::read(pulse)?;
        // PipeWire-pulse silently records from the default source when the target is missing.
        let source = graph
            .sources
            .iter()
            .find(|s| s.name == *selected)
            .ok_or_else(|| anyhow!("PulseAudio source {selected} not found"))?;
        Ok(match graph.fed(source, 0) {
            true => selected.clone(),
            false => self.default.to_owned(),
        })
    }

    fn open(&self, source: &str) -> Result<Simple> {
        let attr = BufferAttr {
            maxlength: u32::MAX,
            tlength: u32::MAX,
            prebuf: u32::MAX,
            minreq: u32::MAX,
            fragsize: SPEC.usec_to_bytes(MicroSeconds(20_000)).try_into().unwrap(), // server default (~2s) lags VAD behind speech
        };
        Simple::new(
            None,
            "pluely",
            Direction::Record,
            Some(source),
            self.stream_name,
            &SPEC,
            None,
            Some(&attr),
        )
        .map_err(|e| anyhow!("Failed to open PulseAudio source {source}: {e}"))
    }
}

struct SourceNode {
    index: u32,
    name: String,
    monitor_of: Option<u32>,
    link_group: Option<String>, // PipeWire loopbacks share it between their capture stream and their virtual source
}

/// Who feeds whom: sinks with a playback stream, and the source each loopback captures.
struct Graph {
    sources: Vec<SourceNode>,
    fed_sinks: HashSet<u32>,
    loopback_reads: HashMap<String, u32>,
}

impl Graph {
    fn read(pulse: &mut Pulse) -> Result<Self> {
        let introspect = pulse.context.introspect();
        let failed = Rc::new(Cell::new(false));
        let sources = Rc::new(RefCell::new(Vec::new()));
        let (s, f) = (sources.clone(), failed.clone());
        pulse.wait(introspect.get_source_info_list(move |r| match r {
            ListResult::Item(i) => s.borrow_mut().push(SourceNode {
                index: i.index,
                name: i.name.as_deref().expect("PulseAudio sources are always named").to_owned(),
                monitor_of: i.monitor_of_sink,
                link_group: i.proplist.get_str("node.link-group"),
            }),
            ListResult::End => {}
            ListResult::Error => f.set(true),
        }))?;
        let fed_sinks = Rc::new(RefCell::new(HashSet::new()));
        let (s, f) = (fed_sinks.clone(), failed.clone());
        pulse.wait(introspect.get_sink_input_info_list(move |r| match r {
            ListResult::Item(i) => {
                s.borrow_mut().insert(i.sink);
            }
            ListResult::End => {}
            ListResult::Error => f.set(true),
        }))?;
        let loopback_reads = Rc::new(RefCell::new(HashMap::new()));
        let (s, f) = (loopback_reads.clone(), failed.clone());
        pulse.wait(introspect.get_source_output_info_list(move |r| match r {
            ListResult::Item(i) => {
                if let Some(g) = i.proplist.get_str("node.link-group") {
                    s.borrow_mut().insert(g, i.source);
                }
            }
            ListResult::End => {}
            ListResult::Error => f.set(true),
        }))?;
        if failed.get() {
            bail!("PulseAudio failed to list the audio graph");
        }
        Ok(Self {
            sources: sources.take(),
            fed_sinks: fed_sinks.take(),
            loopback_reads: loopback_reads.take(),
        })
    }

    fn fed(&self, source: &SourceNode, hops: usize) -> bool {
        assert!(hops <= self.sources.len(), "loopback cycle through {}", source.name);
        match (source.monitor_of, &source.link_group) {
            (Some(sink), _) => self.fed_sinks.contains(&sink),
            (None, Some(group)) => self
                .loopback_reads
                .get(group)
                .and_then(|i| self.sources.iter().find(|s| s.index == *i))
                .is_some_and(|upstream| self.fed(upstream, hops + 1)),
            (None, None) => true, // hardware
        }
    }
}

struct Shared {
    queue: VecDeque<f32>,
    waker: Option<Waker>,
    stop: bool,
    error: Option<String>,
}

fn capture(mut simple: Simple, route: Route, mut reading: String, shared: Arc<Mutex<Shared>>) {
    const MAX_QUEUED: usize = 131_072;
    let mut buffer = [0u8; 4096];
    let (mut pulse, mut checked) = (None, Instant::now());
    while !shared.lock().unwrap().stop {
        let read = simple.read(&mut buffer);
        let mut reroute = || -> Result<()> {
            if route.selected.is_none() || checked.elapsed() < REROUTE_EVERY {
                return Ok(());
            }
            checked = Instant::now();
            let pulse = match &mut pulse {
                Some(p) => p,
                None => pulse.insert(Pulse::connect()?),
            };
            let target = route.target(pulse)?;
            if target != reading {
                info!(from = reading, to = target, "capture source rerouted");
                simple = route.open(&target)?;
                reading = target;
            }
            Ok(())
        };
        let rerouted = reroute();
        let mut s = shared.lock().unwrap();
        match (read, rerouted) {
            (Err(e), _) => {
                error!("[capture] PulseAudio read error: {e}");
                s.error = Some(format!("PulseAudio capture failed: {e}"));
            }
            (Ok(()), rerouted) => {
                s.queue.extend(
                    buffer
                        .chunks_exact(4)
                        .map(|c| f32::from_le_bytes(c.try_into().unwrap())),
                );
                if s.queue.len() > MAX_QUEUED {
                    let dropped = s.queue.len() - MAX_QUEUED;
                    s.queue.drain(..dropped);
                    warn!("[capture] Linux buffer overflow - dropped {dropped} samples");
                }
                if let Err(e) = rerouted {
                    error!("[capture] reroute failed: {e:#}");
                    s.error = Some(format!("{e:#}"));
                }
            }
        }
        let failed = s.error.is_some();
        let waker = s.waker.take();
        drop(s);
        if let Some(w) = waker {
            w.wake();
        }
        if failed {
            return;
        }
    }
}

pub struct SpeakerStream {
    shared: Arc<Mutex<Shared>>,
    producer: Option<thread::JoinHandle<()>>,
    sample_rate: u32,
}

impl SpeakerStream {
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn error(&self) -> Option<anyhow::Error> {
        self.shared
            .lock()
            .unwrap()
            .error
            .as_ref()
            .map(|e| anyhow!("{e}"))
    }
}

impl Drop for SpeakerStream {
    fn drop(&mut self) {
        self.shared.lock().unwrap().stop = true;
        if let Some(h) = self.producer.take() {
            h.join().expect("pulse capture thread panicked");
        }
    }
}

impl Stream for SpeakerStream {
    type Item = f32;

    fn poll_next(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> Poll<Option<Self::Item>> {
        let mut s = self.shared.lock().unwrap();
        if let Some(sample) = s.queue.pop_front() {
            return Poll::Ready(Some(sample));
        }
        if s.error.is_some() {
            return Poll::Ready(None);
        }
        s.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

struct Pulse {
    context: Context, // must drop before `mainloop`
    mainloop: Mainloop,
}

impl Pulse {
    fn connect() -> Result<Self> {
        let mainloop =
            Mainloop::new().ok_or_else(|| anyhow!("Failed to create PulseAudio mainloop"))?;
        let mut context = Context::new(&mainloop, "pluely")
            .ok_or_else(|| anyhow!("Failed to create PulseAudio context"))?;
        context
            .connect(None, pulse::context::FlagSet::NOFLAGS, None)
            .map_err(|e| anyhow!("Failed to connect to PulseAudio: {e}"))?;
        let mut this = Self { context, mainloop };
        loop {
            this.iterate()?;
            match this.context.get_state() {
                pulse::context::State::Ready => return Ok(this),
                pulse::context::State::Failed | pulse::context::State::Terminated => {
                    return Err(anyhow!("PulseAudio context failed"))
                }
                _ => {}
            }
        }
    }

    fn iterate(&mut self) -> Result<()> {
        match self.mainloop.iterate(true) {
            IterateResult::Success(_) => Ok(()),
            IterateResult::Quit(r) => Err(anyhow!("PulseAudio mainloop quit ({})", r.0)),
            IterateResult::Err(e) => Err(anyhow!("PulseAudio mainloop failed: {e}")),
        }
    }

    fn wait<G: ?Sized>(&mut self, op: Operation<G>) -> Result<()> {
        loop {
            match op.get_state() {
                OperationState::Running => self.iterate()?,
                OperationState::Done => return Ok(()),
                OperationState::Cancelled => {
                    return Err(anyhow!("PulseAudio operation cancelled"))
                }
            }
        }
    }
}

impl Drop for Pulse {
    fn drop(&mut self) {
        self.context.disconnect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speaker::SpeakerInput;
    use futures_util::StreamExt;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Duration;

    /// Serializes tests that load sinks or open streams: under parallel runs a kill intermittently left the stream running (issue 15).
    static LIVE_PULSE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    /// Private sink per test, so tests never touch the user's real devices.
    struct NullSink {
        name: String,
        module: u32,
    }

    impl NullSink {
        fn new() -> Self {
            static N: AtomicU32 = AtomicU32::new(0);
            let name = format!(
                "cluers_test_{}_{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            );
            let mut pulse =
                Pulse::connect().expect("tests need a running Pulse-compatible server");
            let module = Rc::new(Cell::new(pulse::def::INVALID_INDEX));
            let m = module.clone();
            let op = pulse.context.introspect().load_module(
                "module-null-sink",
                &format!("sink_name={name}"),
                move |idx| m.set(idx),
            );
            pulse.wait(op).unwrap();
            assert_ne!(module.get(), pulse::def::INVALID_INDEX, "load module-null-sink");
            Self {
                name,
                module: module.get(),
            }
        }

        fn monitor(&self) -> String {
            format!("{}.monitor", self.name)
        }
    }

    impl Drop for NullSink {
        fn drop(&mut self) {
            let mut pulse = Pulse::connect().unwrap();
            let ok = Rc::new(Cell::new(false));
            let o = ok.clone();
            let op = pulse
                .context
                .introspect()
                .unload_module(self.module, move |s| o.set(s));
            pulse.wait(op).unwrap();
            assert!(ok.get(), "unload module {}", self.module);
        }
    }

    /// A playback stream of silence into the sink: what makes a sink count as fed.
    struct Feed {
        stop: Arc<std::sync::atomic::AtomicBool>,
        thread: Option<thread::JoinHandle<()>>,
    }

    impl NullSink {
        fn feed(&self) -> Feed {
            let spec = Spec {
                format: Format::F32le,
                channels: 1,
                rate: 44_100,
            };
            let simple = Simple::new(
                None,
                "cluers-test",
                Direction::Playback,
                Some(&self.name),
                "feed",
                &spec,
                None,
                None,
            )
            .expect("open playback into the test sink");
            let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let s = stop.clone();
            let thread = thread::spawn(move || {
                while !s.load(Ordering::Relaxed) {
                    simple.write(&[0u8; 4096]).expect("write silence");
                }
            });
            Feed {
                stop,
                thread: Some(thread),
            }
        }
    }

    impl Drop for Feed {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            self.thread.take().unwrap().join().unwrap();
        }
    }

    /// Virtual source reading the sink's monitor through a loopback, like a PipeWire virtual mic.
    struct RemapSource {
        name: String,
        module: u32,
    }

    impl RemapSource {
        fn of(sink: &NullSink) -> Self {
            let name = format!("{}_src", sink.name);
            let mut pulse = Pulse::connect().unwrap();
            let module = Rc::new(Cell::new(pulse::def::INVALID_INDEX));
            let m = module.clone();
            let op = pulse.context.introspect().load_module(
                "module-remap-source",
                &format!("master={} source_name={name}", sink.monitor()),
                move |idx| m.set(idx),
            );
            pulse.wait(op).unwrap();
            assert_ne!(module.get(), pulse::def::INVALID_INDEX, "load module-remap-source");
            Self {
                name,
                module: module.get(),
            }
        }
    }

    impl Drop for RemapSource {
        fn drop(&mut self) {
            let mut pulse = Pulse::connect().unwrap();
            let op = pulse
                .context
                .introspect()
                .unload_module(self.module, |_| {});
            pulse.wait(op).unwrap();
        }
    }

    /// Name of the source this process's `stream_name` capture reads, once there is one.
    fn source_of(stream_name: &str) -> Option<String> {
        let mut pulse = Pulse::connect().unwrap();
        let introspect = pulse.context.introspect();
        let pid = std::process::id().to_string();
        let index = Rc::new(Cell::new(None));
        let (i, stream_name) = (index.clone(), stream_name.to_owned());
        let op = introspect.get_source_output_info_list(move |r| {
            if let ListResult::Item(o) = r {
                let p = |k| o.proplist.get_str(k);
                if p("media.name").as_deref() == Some(&stream_name)
                    && p("application.process.id").as_deref() == Some(&pid)
                {
                    i.set(Some(o.source));
                }
            }
        });
        pulse.wait(op).unwrap();
        let index = index.get()?;
        let name = Rc::new(RefCell::new(None));
        let n = name.clone();
        let op = introspect.get_source_info_by_index(index, move |r| {
            if let ListResult::Item(s) = r {
                *n.borrow_mut() = s.name.as_deref().map(str::to_owned);
            }
        });
        pulse.wait(op).unwrap();
        name.take()
    }

    fn default_source(monitor: bool) -> String {
        let mut pulse = Pulse::connect().unwrap();
        let name = Rc::new(RefCell::new(None));
        let n = name.clone();
        let op = pulse.context.introspect().get_server_info(move |info| {
            *n.borrow_mut() = match monitor {
                true => info.default_sink_name.as_deref().map(|s| format!("{s}.monitor")),
                false => info.default_source_name.as_deref().map(str::to_owned),
            };
        });
        pulse.wait(op).unwrap();
        name.take().expect("server has defaults")
    }

    /// Polls until the capture named `stream_name` reads `want`, with the stream driven meanwhile.
    async fn reads(stream: &mut crate::speaker::SpeakerStream, stream_name: &str, want: &str) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        loop {
            let _ = tokio::time::timeout(Duration::from_millis(100), stream.next()).await; // only drains; liveness is asserted by the source check
            let got = source_of(stream_name);
            if got.as_deref() == Some(want) {
                return;
            }
            assert!(tokio::time::Instant::now() < deadline, "{stream_name} reads {got:?}, want {want}");
        }
    }

    #[tokio::test]
    async fn unfed_output_is_captured_from_the_default_until_fed() {
        let serial = LIVE_PULSE.lock().await;
        let sink = NullSink::new();
        let mut stream = SpeakerInput::new_with_device(Some(sink.name.clone()))
            .unwrap()
            .stream();
        let default = default_source(true);
        reads(&mut stream, "System Audio Capture", &default).await;
        let feed = sink.feed();
        reads(&mut stream, "System Audio Capture", &sink.monitor()).await;
        drop(feed);
        reads(&mut stream, "System Audio Capture", &default).await;
        assert!(stream.error().is_none());
        drop(stream);
        drop(sink);
        drop(serial);
    }

    #[tokio::test]
    async fn virtual_mic_of_an_unfed_sink_is_captured_from_the_default() {
        let serial = LIVE_PULSE.lock().await;
        let sink = NullSink::new();
        let mic = RemapSource::of(&sink);
        let mut stream = SpeakerInput::microphone(Some(mic.name.clone()))
            .unwrap()
            .stream();
        reads(&mut stream, "Microphone Capture", &default_source(false)).await;
        let feed = sink.feed();
        reads(&mut stream, "Microphone Capture", &mic.name).await;
        drop(stream);
        drop(feed);
        drop(mic);
        drop(sink);
        drop(serial);
    }

    fn kill_captures_of(source_name: &str) {
        let mut pulse = Pulse::connect().unwrap();
        let mut introspect = pulse.context.introspect();

        let source = Rc::new(Cell::new(None));
        let s = source.clone();
        let op = introspect.get_source_info_by_name(source_name, move |r| {
            if let ListResult::Item(i) = r {
                s.set(Some(i.index));
            }
        });
        pulse.wait(op).unwrap();
        let source = source.get().expect("monitor source exists");

        let outputs = Rc::new(RefCell::new(Vec::new()));
        let o = outputs.clone();
        let op = introspect.get_source_output_info_list(move |r| {
            if let ListResult::Item(i) = r {
                if i.source == source {
                    o.borrow_mut().push(i.index);
                }
            }
        });
        pulse.wait(op).unwrap();
        let outputs = outputs.take();
        assert!(!outputs.is_empty(), "capture stream attached to {source_name}");

        for idx in outputs {
            let ok = Rc::new(Cell::new(false));
            let k = ok.clone();
            let op = introspect.kill_source_output(idx, move |s| k.set(s));
            pulse.wait(op).unwrap();
            assert!(ok.get(), "kill source output {idx}");
        }
    }

    #[test]
    fn constructors_error_for_missing_device() {
        let missing = || Some("cluers-no-such-device".to_owned());
        for (name, opened) in [
            ("monitor", SpeakerInput::new_with_device(missing()).is_ok()),
            ("microphone", SpeakerInput::microphone(missing()).is_ok()),
        ] {
            assert!(!opened, "{name} opened a missing device");
        }
    }

    #[tokio::test]
    async fn microphone_delivers_samples_from_named_source() {
        let serial = LIVE_PULSE.lock().await;
        let sink = NullSink::new();
        let feed = sink.feed();
        let mut stream = SpeakerInput::microphone(Some(sink.monitor()))
            .unwrap()
            .stream();
        tokio::time::timeout(Duration::from_secs(5), stream.next())
            .await
            .expect("capture delivers samples")
            .expect("stream alive");
        drop(stream);
        drop(feed);
        drop(sink);
        drop(serial);
    }

    #[test]
    fn new_opens_default_monitor() {
        SpeakerInput::new().unwrap();
    }

    #[tokio::test]
    async fn stream_ends_with_error_when_capture_is_killed() {
        let serial = LIVE_PULSE.lock().await;
        let sink = NullSink::new();
        let feed = sink.feed();
        let mut stream = SpeakerInput::new_with_device(Some(sink.name.clone()))
            .unwrap()
            .stream();

        tokio::time::timeout(Duration::from_secs(5), stream.next())
            .await
            .expect("capture delivers samples")
            .expect("stream alive");

        kill_captures_of(&sink.monitor());

        tokio::time::timeout(Duration::from_secs(5), async {
            while stream.next().await.is_some() {}
        })
        .await
        .expect("stream ends after its capture is killed");
        assert!(stream.error().is_some());
        drop(stream);
        drop(feed);
        drop(sink);
        drop(serial);
    }

    /// Counts waits instead of timing them, so machine load cannot fail it: ~40 per second with the 20ms fragsize, at most ~2 with the ~2s server default.
    #[tokio::test]
    async fn delivers_audio_in_small_fragments() {
        use futures_util::FutureExt;
        let serial = LIVE_PULSE.lock().await;
        let sink = NullSink::new();
        let feed = sink.feed();
        let mut stream = SpeakerInput::new_with_device(Some(sink.name.clone()))
            .unwrap()
            .stream();
        let hang_guard = Duration::from_secs(5);
        tokio::time::timeout(hang_guard, stream.next())
            .await
            .expect("capture delivers samples")
            .expect("stream alive");
        let mut fragments = 0;
        for _ in 0..44_100 {
            let sample = match stream.next().now_or_never() {
                Some(sample) => sample,
                None => {
                    fragments += 1;
                    tokio::time::timeout(hang_guard, stream.next())
                        .await
                        .expect("capture keeps delivering")
                }
            };
            sample.expect("stream alive");
        }
        assert!(fragments >= 10, "{fragments} fragments in one second of audio");
        drop(stream);
        drop(feed);
        drop(sink);
        drop(serial);
    }

    #[test]
    fn null_sink_listed_as_output_only() {
        let serial = LIVE_PULSE.blocking_lock();
        let sink = NullSink::new();
        assert!(get_output_devices()
            .unwrap()
            .iter()
            .any(|d| d.id == sink.name));
        assert!(!get_input_devices()
            .unwrap()
            .iter()
            .any(|d| d.id == sink.monitor()));
        drop(sink);
        drop(serial);
    }
}

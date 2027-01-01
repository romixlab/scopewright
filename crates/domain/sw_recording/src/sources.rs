//! The session's sources: every stream a device under a role serves and every property it lets a host observe, as
//! `session.sources.list` lists them and `capture.record` opens them. The channels of its converter are sources too,
//! read again and again while they record (ADC-1). A sound card's input under a role (DEV-19)
//! has one source, its samples ([SOUND_SOURCE]), which a recording takes from the endpoint itself, not through the mount.
//!
//! The sources that give samples, values or items are inputs (`readings_of`): `session.inputs` tells what they are and
//! their level without a recording (REC-16, REC-17). [Inputs] keeps what the process knows of them beside their
//! devices. A sound card that has a role and is found but not open is listed too (`closed`).

mod closed;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use closed::away_sound;
pub use closed::closed_sound;
pub(crate) use closed::{ClosedCard, Opening, closed_cards, connect_closed};

mod connection;
mod lacking;
mod missing;
mod modules;

pub(crate) use connection::Connection;
pub(crate) use modules::{Module, module_mark, slot_of_source};

use lacking::Lacking;
pub use lacking::listed;
pub(crate) use lacking::opened;
pub use missing::missing;

use crate::host::RecordHost;
use crate::marks;
use crate::waiting::Lanes;
use core::future::poll_fn;
use core::task::{Context, Poll};
use futures_channel::mpsc::Receiver;
use futures_channel::oneshot;
use futures_lite::StreamExt as _;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, Weak};
use sw_actors::clipped;
use sw_adc::{Converter, Timer};
use sw_api_types::{SessionTime, SourceRefOwned};
use sw_devices::{
    Blocked, DeviceStream, DeviceStreams, Feed, InputReadings, ReadingClock, SOUND_KEY_PREFIX, SoundInput, StreamReadings, StreamsError,
    device_streams,
};
use sw_session_api::{
    ChangeKind, InputFormat, RecordBlock, SOURCE_NAME_MAX, SOURCES_MAX, SourceInfoOwned, SourceKind, SourceTakesOwned, WhenBack,
};
use sw_session_host::host::Clock;
use sw_session_host::lock::locked;
use sw_session_host::mounts::Presences;
use sw_session_host::recorders::source_ref;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, Error};
use wire_weaver::slot::{MountBackend as _, MountCell};
use wire_weaver::ww_api::mount::MountPresenceOwned;
use ww_api::prelude::MaxLen;
use ww_self::ApiBundleOwned;
use ww_si::{Count, Micros, Nanos};

/// A device under a role with its streams, its converter with the channels, or a module in a slot of it. A role with several
/// is there several times.
pub struct Streaming {
    pub role: String,
    /// What answers at the paths of `streams` and `clock`.
    pub device: Arc<dyn ByPath>,
    /// The slot of the device, which tells when it leaves and comes back.
    pub(crate) mount: Arc<MountCell>,
    /// The hash of the API the device itself serves: for a converter another than `hash`; for a module its [module_mark].
    pub(crate) served: Vec<u8>,
    /// The module of the device these are the streams of; `None` for the device's own.
    pub(crate) module: Option<Module>,
    pub(crate) api: Arc<ApiBundleOwned>,
    /// The hash of `api`; empty when the device tells none.
    pub(crate) hash: Vec<u8>,
    pub streams: Vec<DeviceStream>,
    /// The path of the method that tells the device's time.
    pub(crate) clock: Option<Vec<u32>>,
    /// The endpoint of a sound card's input: its one stream is [SOUND_SOURCE].
    pub sound: Option<Arc<dyn SoundInput>>,
}

impl Streaming {
    /// The entry of the devices it is: the role, or for a module `<role>.<slot>`.
    pub(crate) fn entry(&self) -> String {
        self.module.as_ref().map_or_else(|| self.role.clone(), |module| module.entry(&self.role))
    }
}

/// The one source of a sound card's input: its samples.
pub const SOUND_SOURCE: &str = "samples";

/// The devices under a role that tell their streams; one that does not is logged and left out, so it hides no other.
pub async fn streaming<H: RecordHost>(process: &H, cx: &CallContext) -> Vec<Streaming> {
    let mut all = Vec::new();
    for (role, device) in process.devices().mounted() {
        all.extend(served_by(process, cx, role, device).await);
    }
    all
}

/// The device under `role` as [streaming] gives it, no other device asked; empty while nothing is there.
pub(crate) async fn streaming_under<H: RecordHost>(process: &H, cx: &CallContext, role: &str) -> Vec<Streaming> {
    match slot_of(process, role) {
        Some(device) => served_by(process, cx, role.to_owned(), device).await,
        None => Vec::new(),
    }
}

/// The slot of `role`; `None` before its first device.
fn slot_of<H: RecordHost>(process: &H, role: &str) -> Option<Arc<MountCell>> {
    let mut slots = process.devices().mounted().into_iter();
    slots.find_map(|(mounted, device)| (mounted == role).then_some(device))
}

/// The device in the slot `device` of `role` as [own] gives it, and the modules loaded in its slots.
async fn served_by<H: RecordHost>(process: &H, cx: &CallContext, role: String, device: Arc<MountCell>) -> Vec<Streaming> {
    let modules = modules::streaming(process, cx, &role).await;
    let mut all = own(process, cx, role, device).await;
    all.extend(modules);
    all
}

/// The device in the slot `device` of `role` with its streams, and its converter with the channels. Empty for a device
/// that does not tell them, which is logged, and for an empty slot.
async fn own<H: RecordHost>(process: &H, cx: &CallContext, role: String, device: Arc<MountCell>) -> Vec<Streaming> {
    let Some(hash) = api_hash(&device) else { return Vec::new() };
    let sound = sound_of(process, &role);
    let DeviceStreams { api, streams, left_out, gaps, clock } = match device_streams(&*device, cx).await {
        Ok(streams) => streams,
        Err(e) => {
            marks::no_streams(&role, &e);
            return Vec::new();
        }
    };
    gaps.iter().for_each(|gap| marks::no_streams(&role, &gap.why));
    if left_out.get() > 0 {
        marks::properties_left_out(&role, left_out);
    }
    let channels = match &sound {
        Some(_) => None,
        None => channels(process, cx, &role, device.clone(), &hash, &api, clock.clone()).await,
    };
    let streams = if sound.is_some() { vec![samples()] } else { streams };
    let (mount, served) = (device.clone(), hash.clone());
    let registers = crate::timers::streaming(process, &role, &mount, &served);
    let delays = crate::delay_tracks::streaming(process, &role, &mount, &served);
    let device = Arc::new(Filled::new(device, &streams));
    let whole = Streaming {
        role,
        device,
        mount,
        served,
        module: None,
        api,
        hash,
        streams,
        clock,
        sound,
    };
    core::iter::once(whole).chain(channels).chain(registers).chain(delays).collect()
}

/// The channels of the converter of `device`, under `role`; `None` for a device without one, or whose converter does
/// not tell its channels, which is logged.
async fn channels<H: RecordHost>(
    process: &H,
    cx: &CallContext,
    role: &str,
    mount: Arc<MountCell>,
    served: &[u8],
    api: &ApiBundleOwned,
    clock: Option<Vec<u32>>,
) -> Option<Streaming> {
    let timer = Arc::new(SessionTimer(process.clock().clone()));
    let converter = match Converter::of(mount.clone(), api, cx, timer).await {
        Ok(converter) => converter?.read_every(channel_period(process)),
        Err(e) => {
            marks::no_streams(role, &StreamsError::Device(e));
            return None;
        }
    };
    if converter.left_out().get() > 0 {
        marks::properties_left_out(role, converter.left_out());
    }
    Some(Streaming {
        role: role.to_owned(),
        streams: converter.streams(),
        device: Arc::new(converter),
        mount,
        served: served.to_vec(),
        module: None,
        api: sw_adc::tracks::api(),
        hash: sw_adc::tracks::hash(),
        clock,
        sound: None,
    })
}

/// How often the settings have a converter's channel read while it records.
fn channel_period<H: RecordHost>(process: &H) -> Micros<u32> {
    let every = process.adc_read_every();
    Micros::new(every.get().saturating_mul(1_000))
}

/// The session's clock as it paces the readings of a converter and of the inputs.
struct SessionTimer(Arc<dyn Clock>);

impl Timer for SessionTimer {
    fn now(&self) -> Nanos<i64> {
        Nanos::new(self.0.now().raw())
    }

    fn sleep_until(&self, at: Nanos<i64>) -> BoxFuture<'static, ()> {
        self.0.sleep_until(SessionTime::new(at))
    }
}

impl ReadingClock for SessionTimer {
    fn now(&self) -> SessionTime {
        self.0.now()
    }

    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()> {
        self.0.sleep_until(at)
    }
}

/// A device whose streams with arguments open without any: each with the arguments its [DeviceStream] has.
struct Filled<D> {
    device: D,
    /// The path of each such stream, with its arguments.
    arguments: Vec<(Vec<u32>, Vec<u8>)>,
}

impl<D> Filled<D> {
    fn new(device: D, streams: &[DeviceStream]) -> Self {
        let with = streams.iter().filter(|stream| !stream.arguments.is_empty());
        let arguments = with.map(|stream| (stream.path.clone(), stream.arguments.clone())).collect();
        Self { device, arguments }
    }
}

impl<D: ByPath> ByPath for Filled<D> {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        self.device.api()
    }

    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        let op = match op {
            PathOp::Open(given) if given.is_empty() => {
                let known = self.arguments.iter().find(|(at, _)| at == path);
                PathOp::Open(known.map(|(_, arguments)| arguments.clone()).unwrap_or_default())
            }
            op => op,
        };
        self.device.request(cx, path, op)
    }
}

/// The sound card's input under `role`, while the hub's port has it open.
pub fn sound_of<H: RecordHost>(process: &H, role: &str) -> Option<Arc<dyn SoundInput>> {
    let key = process.devices().key_of(role).filter(|key| key.starts_with(SOUND_KEY_PREFIX))?;
    let hub = locked(process.hub()).clone()?;
    hub.sound(&key)
}

/// The samples of a sound card's input, as its one stream.
pub(crate) fn samples() -> DeviceStream {
    DeviceStream {
        name: SOUND_SOURCE.to_owned(),
        path: Vec::new(),
        keys: Vec::new(),
        feed: Feed::Stream,
        series: true,
        blocked: None,
        arguments: Vec::new(),
    }
}

/// Whether `stream` is an input: it gives samples, values or items, and a recording can open it. A property that is
/// neither a number nor taken in samples is none: a setting or a state.
fn is_input(stream: &DeviceStream) -> bool {
    stream.blocked.is_none() && (stream.is_measured() || matches!(stream.feed, Feed::Stream))
}

/// What `stream` of `device` tells as an input and its levels; `None` for one that is no input. A sound card reads
/// itself, any other stream is read through [stream_readings].
pub(crate) fn readings_of<H: RecordHost>(process: &H, device: &Streaming, stream: &DeviceStream) -> Option<Arc<dyn InputReadings>> {
    if !is_input(stream) {
        return None;
    }
    if let Some(sound) = &device.sound {
        let clock = Arc::clone(process.clock());
        return Some(Arc::clone(sound).readings(source_ref(&device.role, stream), Arc::new(move || clock.now())));
    }
    Some(stream_readings(process, device, stream))
}

/// The readings of `stream` of `device`, the same for every caller while the device stays connected, so that its
/// readers and its recording share one stream of the device.
pub(crate) fn stream_readings<H: RecordHost>(process: &H, device: &Streaming, stream: &DeviceStream) -> Arc<StreamReadings> {
    let source = source_ref(&device.role, stream);
    let connection = device.connection();
    let mut streams = locked(&process.inputs().streams);
    // what an earlier connection gave ends with it
    streams.retain(|shared| shared.connection.is_open());
    let same = |shared: &&SharedStream| {
        let here = connection.as_ref().is_some_and(|connection| connection.is(&shared.connection));
        here && shared.source == source
    };
    if let Some(shared) = streams.iter().find(same) {
        return Arc::clone(&shared.readings);
    }
    let clock = Arc::new(SessionTimer(Arc::clone(process.clock())));
    let (from, api) = (Arc::clone(&device.device), Arc::clone(&device.api));
    let readings = Arc::new(StreamReadings::new(source.clone(), from, api, stream.clone(), clock));
    // a device that left meanwhile has no connection to share a stream of
    if let Some(connection) = connection {
        streams.retain(|shared| shared.source != source);
        if streams.len() >= STREAMS_MAX {
            streams.remove(0);
        }
        streams.push(SharedStream { source, connection, readings: Arc::clone(&readings) });
    }
    readings
}

/// Most streams whose readings are shared: every source a session lists. Past it the oldest is shared no more; its
/// readers go on.
const STREAMS_MAX: usize = SOURCES_MAX;

/// Most devices whose [WhenBack] is kept.
pub(crate) const WHEN_BACK_MAX: usize = 256;

/// What the process keeps of its inputs beside their devices.
#[derive(Default)]
pub struct Inputs {
    /// The streams read or recorded, one per source.
    streams: Mutex<Vec<SharedStream>>,
    /// The key of the device last seen under each role, at most one per slot.
    keys: Mutex<BTreeMap<String, String>>,
    /// What happens when a device comes back, by its key; one that is not here resumes.
    back: Mutex<BTreeMap<String, WhenBack>>,
    /// The recordings that wait for their device.
    waits: Arc<Mutex<Waits>>,
    /// The closed sound cards being opened.
    opening: Opening,
    /// The inputs that are not on their devices.
    lacking: Lacking,
    /// The registers read on a timer (I2C-6).
    pub(crate) registers: crate::timers::Registers,
    /// The CAN frames sent on a timer (CAN-7).
    pub(crate) can_timers: crate::can_timers::CanTimers,
    /// How far the recorded sources are behind (REC-26).
    pub(crate) delays: crate::delay_tracks::DelayTracks,
}

/// The readings of a stream over one connection of its device.
struct SharedStream {
    source: SourceRefOwned,
    connection: Connection,
    readings: Arc<StreamReadings>,
}

/// The recordings that wait for their device, each numbered.
#[derive(Default)]
struct Waits {
    next: u64,
    waiting: Vec<Waiting>,
}

/// A source whose recording waits, as it is told while its device tells nothing.
#[derive(Clone)]
pub struct Away {
    /// The source, by [away].
    pub info: SourceInfoOwned,
    /// What a sound card records at.
    pub(crate) format: Option<InputFormat>,
    /// The lanes it goes on on.
    pub(crate) lanes: Option<Lanes>,
}

/// A recording of a source that waits.
struct Waiting {
    id: u64,
    away: Away,
    /// Ends the wait.
    stop: oneshot::Sender<()>,
}

/// The key the choices of the device under `role` are kept by: the hub's, which follows it to another role. An empty
/// role answers with the device last there; a device not from the hub is known by its role.
pub(crate) fn device_key<H: RecordHost>(process: &H, role: &str) -> String {
    let mut keys = locked(&process.inputs().keys);
    if let Some(key) = process.devices().key_of(role) {
        if keys.get(role) != Some(&key) {
            keys.insert(role.to_owned(), key.clone());
        }
        return key;
    }
    keys.get(role).cloned().unwrap_or_else(|| role.to_owned())
}

impl Inputs {
    /// What happens when the device of `key` is unplugged while it records and comes back (REC-19).
    #[must_use]
    pub fn when_back(&self, key: &str) -> WhenBack {
        locked(&self.back).get(key).copied().unwrap_or(WhenBack::Resume)
    }

    /// Sets [Self::when_back]; whether there was room for it, at most [WHEN_BACK_MAX] devices.
    #[must_use]
    pub(crate) fn set_when_back(&self, key: &str, then: WhenBack) -> bool {
        let mut back = locked(&self.back);
        if then == WhenBack::Resume {
            // what a device does without an entry
            back.remove(key);
            return true;
        }
        if back.len() >= WHEN_BACK_MAX && !back.contains_key(key) {
            return false;
        }
        back.insert(key.to_owned(), then);
        true
    }

    /// Tells `away` as waiting for its device until the [Wait] is dropped or ended. There is one per source that
    /// records, so [RECORD_SOURCES_MAX](sw_capture_api::RECORD_SOURCES_MAX) of each session bounds them.
    pub(crate) fn wait(&self, away: Away) -> Wait {
        let (stop, stopped) = oneshot::channel();
        let mut waits = locked(&self.waits);
        let id = waits.next;
        waits.next += 1;
        waits.waiting.push(Waiting { id, away, stop });
        Wait { waits: Arc::clone(&self.waits), id, stopped }
    }

    /// The sources whose recording waits for their device.
    pub(crate) fn waiting(&self) -> Vec<SourceRefOwned> {
        locked(&self.waits).waiting.iter().map(|wait| wait.away.info.source.clone()).collect()
    }

    /// The same sources, as they are told while their device is away.
    pub fn away(&self) -> Vec<Away> {
        locked(&self.waits).waiting.iter().map(|wait| wait.away.clone()).collect()
    }

    /// Ends the waits of the sources `ended` names.
    pub(crate) fn stop_waiting(&self, ended: impl Fn(&SourceRefOwned) -> bool) {
        let stopped: Vec<_> = locked(&self.waits).waiting.extract_if(.., |wait| ended(&wait.away.info.source)).collect();
        for wait in stopped {
            // a recording that went on meanwhile listens no more
            wait.stop.send(()).ok();
        }
    }
}

/// A recording that waits for its device, told as waiting while this lives.
pub(crate) struct Wait {
    waits: Arc<Mutex<Waits>>,
    id: u64,
    stopped: oneshot::Receiver<()>,
}

impl Wait {
    /// Ready once a caller ended the wait: the recording does not go on by itself.
    pub(crate) async fn stopped(&mut self) {
        // the sender goes only by a send: it is held until then, or until this drops
        (&mut self.stopped).await.ok();
    }
}

impl Drop for Wait {
    fn drop(&mut self) {
        locked(&self.waits).waiting.retain(|wait| wait.id != self.id);
    }
}

/// The name of the work of [follow].
const FOLLOWER: &str = "sw-sources";

/// Notes from now on when the sources are others, as the devices under the roles come and go. Once per process, and
/// nothing before its first device.
pub fn follow<H: RecordHost>(process: &Arc<H>) {
    let Some(arrivals) = process.devices().arrivals() else { return };
    let work = noted(Arc::downgrade(process), arrivals);
    if let Err(error) = process.tasks().spawn(FOLLOWER, Box::pin(work)) {
        marks::sources_not_followed(&error);
    }
}

/// Notes each change of the sources until the session ends.
async fn noted<H: RecordHost>(process: Weak<H>, mut arrivals: Receiver<Presences>) {
    let mut roles = Vec::new();
    while poll_fn(|cx| poll_moved(&mut arrivals, &mut roles, cx)).await.is_some() {
        let Some(live) = process.upgrade() else { return };
        live.note(ChangeKind::Sources);
    }
}

/// A role whose device is followed.
struct Followed {
    presences: Presences,
    /// The API that made its sources; `None` while it has none.
    hash: Option<Vec<u8>>,
}

/// Ready once a role has another API than before, `None` when the session ended.
fn poll_moved(arrivals: &mut Receiver<Presences>, roles: &mut Vec<Followed>, cx: &mut Context<'_>) -> Poll<Option<()>> {
    while let Poll::Ready(arrival) = arrivals.poll_next(cx) {
        let Some(presences) = arrival else { return Poll::Ready(None) };
        roles.push(Followed { presences, hash: None });
    }
    let mut moved = false;
    for role in roles {
        while let Poll::Ready(Some(presence)) = role.presences.poll_next(cx) {
            let hash = presence.ok().and_then(served);
            moved |= hash != role.hash;
            role.hash = hash;
        }
    }
    if moved { Poll::Ready(Some(())) } else { Poll::Pending }
}

/// The hash of the API `device` serves; `None` while nothing is there, or in a state of a later wire version.
fn api_hash(device: &MountCell) -> Option<Vec<u8>> {
    served(device.presence())
}

fn served(presence: MountPresenceOwned) -> Option<Vec<u8>> {
    match presence {
        MountPresenceOwned::Up { hash, .. } => Some(hash.no_docs.hash),
        MountPresenceOwned::Absent | MountPresenceOwned::Unknown(_) => None,
    }
}

/// `stream` of the device under `role`, as `session.sources.list` lists it, `takes` telling how its
/// channels are recorded.
pub fn source_info(role: &str, stream: &DeviceStream, takes: Option<SourceTakesOwned>) -> SourceInfoOwned {
    let name = clipped(&format!("{role} {}", stream.name), SOURCE_NAME_MAX);
    SourceInfoOwned {
        source: source_ref(role, stream),
        name: MaxLen::new(name).expect("clipped to SOURCE_NAME_MAX"),
        kind: match stream.feed {
            _ if stream.is_measured() => SourceKind::Meter,
            Feed::Property { .. } => SourceKind::Property,
            Feed::Stream => SourceKind::Port,
        },
        live: true,
        blocked: stream.blocked.map(block),
        takes,
    }
}

/// `stream` of the device under `role`, which is away or not open: not live.
pub fn away(role: &str, stream: &DeviceStream, takes: Option<SourceTakesOwned>) -> SourceInfoOwned {
    SourceInfoOwned { live: false, ..source_info(role, stream, takes) }
}

fn block(blocked: Blocked) -> RecordBlock {
    match blocked {
        Blocked::Arguments => RecordBlock::Arguments,
        Blocked::WireLine => RecordBlock::WireLine,
    }
}

/// Leaves the last observable properties of `devices` out past `max` sources, so that they hide no stream; a stream is
/// never left out.
pub fn keep_within(devices: &mut [Streaming], max: usize) {
    let is_property = |stream: &DeviceStream| matches!(stream.feed, Feed::Property { .. });
    let streams = devices.iter().flat_map(|device| &device.streams).filter(|stream| !is_property(stream)).count();
    let mut room = max.saturating_sub(streams);
    for device in devices {
        let listed = device.streams.len();
        device.streams.retain(|stream| {
            let kept = !is_property(stream) || room > 0;
            room -= usize::from(kept && is_property(stream));
            kept
        });
        let left_out = listed - device.streams.len();
        if left_out > 0 {
            marks::properties_left_out(&device.role, Count::new(left_out as u64));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_lite::future::block_on;

    /// A device that answers a request to open a stream with the arguments it got.
    struct Echo;

    impl ByPath for Echo {
        fn api(&self) -> Option<Arc<ApiBundleOwned>> {
            None
        }

        fn request<'a>(&'a self, _: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
            let answer = match op {
                PathOp::Open(arguments) => Ok(PathAnswer::Bytes(arguments)),
                op => Err(wire_weaver::by_path::not_done(&op, path)),
            };
            Box::pin(core::future::ready(answer))
        }
    }

    #[test]
    fn a_stream_opens_with_the_arguments_it_is_listed_with() {
        let edges = DeviceStream { path: vec![1, 0, 7], arguments: vec![0xC0, 0], ..samples() };
        let plain = DeviceStream { path: vec![2], ..samples() };
        let device = Filled::new(Echo, &[edges, plain]);
        let opened = |path: &[u32], given: Vec<u8>| {
            let answer = block_on(device.request(&CallContext::local(), path, PathOp::Open(given))).expect("the device opens it");
            answer.into_bytes().expect("the echo")
        };
        assert_eq!(opened(&[1, 0, 7], Vec::new()), [0xC0, 0], "a recording gives none");
        assert_eq!(opened(&[1, 0, 7], vec![0x40, 0]), [0x40, 0], "given ones stay");
        assert_eq!(opened(&[2], Vec::new()), Vec::<u8>::new(), "a stream without arguments");
    }

    #[test]
    fn a_property_that_is_no_number_and_a_blocked_stream_are_no_inputs() {
        let property = |series| DeviceStream { feed: Feed::Property { batched: false }, series, ..samples() };
        let sampled = DeviceStream { feed: Feed::Property { batched: true }, ..property(false) };
        let blocked = DeviceStream { blocked: Some(Blocked::Arguments), ..samples() };
        let told = [samples(), property(true), sampled, property(false), blocked].map(|stream| is_input(&stream));
        assert_eq!(told, [true, true, true, false, false]);
    }

    #[test]
    fn a_wait_is_told_until_it_ends_or_its_recording_goes_on() {
        let inputs = Inputs::default();
        let [one, other] = ["mic0", "mic1"].map(|role| source_ref(role, &samples()));
        let away = |role| Away { info: away(role, &samples(), None), format: None, lanes: None };
        let mut wait = inputs.wait(away("mic0"));
        let goes_on = inputs.wait(away("mic1"));
        assert_eq!(inputs.waiting(), [one.clone(), other]);
        drop(goes_on);
        assert_eq!(inputs.waiting(), [one.clone()], "the other recording went on");
        inputs.stop_waiting(|source| *source == one);
        block_on(wait.stopped());
        assert!(inputs.waiting().is_empty(), "ended by a caller");
    }

    #[test]
    fn a_device_resumes_until_it_is_told_to_wait_and_the_choices_are_bounded() {
        let inputs = Inputs::default();
        assert_eq!(inputs.when_back("a"), WhenBack::Resume);
        assert!(inputs.set_when_back("a", WhenBack::Wait));
        assert_eq!((inputs.when_back("a"), inputs.when_back("b")), (WhenBack::Wait, WhenBack::Resume));
        for nth in 1..WHEN_BACK_MAX {
            assert!(inputs.set_when_back(&nth.to_string(), WhenBack::Wait), "room for {nth}");
        }
        assert!(!inputs.set_when_back("one more", WhenBack::Wait), "no room");
        assert!(inputs.set_when_back("a", WhenBack::Resume), "a known device is set again");
        assert!(inputs.set_when_back("one more", WhenBack::Wait), "it left its room");
    }
}

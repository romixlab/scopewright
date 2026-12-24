//! The session's sources: every stream a device under a role serves and every property it lets a host observe, as
//! `session.sources.list` lists them and `capture.record` opens them. The channels of its converter are sources too,
//! read again and again while they record (ADC-1). A sound card's input under a role (DEV-19)
//! has one source, its samples ([SOUND_SOURCE]), which a recording takes from the endpoint itself, not through the mount.

mod missing;

pub(crate) use missing::missing;

use crate::devices::Presences;
use crate::host::Clock;
use crate::locked;
use crate::marks;
use crate::process::Process;
use core::future::poll_fn;
use core::task::{Context, Poll};
use futures_channel::mpsc::Receiver;
use futures_lite::StreamExt as _;
use std::sync::{Arc, Weak};
use sw_actors::clipped;
use sw_adc::{Converter, Timer};
use sw_api_types::{RoleOwned, SessionTime, SourceRefOwned};
use sw_devices::{Blocked, DeviceStream, DeviceStreams, Feed, SOUND_KEY_PREFIX, SoundInput, StreamsError, device_streams};
use sw_session_api::{ChangeKind, RecordBlock, SOURCE_NAME_MAX, SourceInfoOwned, SourceKind, SourceTakesOwned};
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, Error};
use wire_weaver::slot::{MountBackend as _, MountCell};
use wire_weaver::ww_api::mount::MountPresenceOwned;
use ww_api::prelude::MaxLen;
use ww_self::ApiBundleOwned;
use ww_si::{Micros, Nanos};

/// A device under a role with its streams, or its converter with the channels. A role with both is there twice.
pub(crate) struct Streaming {
    pub(crate) role: String,
    /// What answers at the paths of `streams` and `clock`.
    pub(crate) device: Arc<dyn ByPath>,
    /// The slot of the device, which tells when it leaves and comes back.
    pub(crate) mount: Arc<MountCell>,
    /// The hash of the API the device itself serves: for a converter another than `hash`.
    pub(crate) served: Vec<u8>,
    pub(crate) api: Arc<ApiBundleOwned>,
    /// The hash of `api`; empty when the device tells none.
    pub(crate) hash: Vec<u8>,
    pub(crate) streams: Vec<DeviceStream>,
    /// The path of the method that tells the device's time.
    pub(crate) clock: Option<Vec<u32>>,
    /// The endpoint of a sound card's input: its one stream is [SOUND_SOURCE].
    pub(crate) sound: Option<Arc<dyn SoundInput>>,
}

/// The one source of a sound card's input: its samples.
pub(crate) const SOUND_SOURCE: &str = "samples";

/// The devices under a role that tell their streams; one that does not is logged and left out, so it hides no other.
pub(crate) async fn streaming(process: &Process, cx: &CallContext) -> Vec<Streaming> {
    let mut all = Vec::new();
    for (role, device) in process.devices.mounted() {
        let Some(hash) = api_hash(&device) else { continue };
        let sound = sound_of(process, &role);
        match device_streams(&*device, cx).await {
            Ok(DeviceStreams { api, streams, left_out, gaps, clock }) => {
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
                let device = Arc::new(Filled::new(device, &streams));
                all.push(Streaming { role, device, mount, served, api, hash, streams, clock, sound });
                all.extend(channels);
            }
            Err(e) => marks::no_streams(&role, &e),
        }
    }
    all
}

/// The channels of the converter of `device`, under `role`; `None` for a device without one, or whose converter does
/// not tell its channels, which is logged.
async fn channels(
    process: &Process,
    cx: &CallContext,
    role: &str,
    mount: Arc<MountCell>,
    served: &[u8],
    api: &ApiBundleOwned,
    clock: Option<Vec<u32>>,
) -> Option<Streaming> {
    let timer = Arc::new(SessionTimer(process.clock.clone()));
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
        api: sw_adc::tracks::api(),
        hash: sw_adc::tracks::hash(),
        clock,
        sound: None,
    })
}

/// How often the settings have a converter's channel read while it records.
fn channel_period(process: &Process) -> Micros<u32> {
    let every = locked(&process.tape_settings).adc_read_every;
    Micros::new(every.get().saturating_mul(1_000))
}

/// The session's clock as it paces the readings of a converter.
struct SessionTimer(Arc<dyn Clock>);

impl Timer for SessionTimer {
    fn now(&self) -> Nanos<i64> {
        Nanos::new(self.0.now().raw())
    }

    fn sleep_until(&self, at: Nanos<i64>) -> BoxFuture<'static, ()> {
        self.0.sleep_until(SessionTime::new(at))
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
pub(crate) fn sound_of(process: &Process, role: &str) -> Option<Arc<dyn SoundInput>> {
    let key = process.devices.key_of(role).filter(|key| key.starts_with(SOUND_KEY_PREFIX))?;
    let hub = crate::lock::locked(&process.hub).clone()?;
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

/// The name of the work of [follow].
const FOLLOWER: &str = "sw-sources";

/// Notes from now on when the sources are others, as the devices under the roles come and go. Once per process, and
/// nothing before its first device.
pub(crate) fn follow(process: &Arc<Process>) {
    let Some(arrivals) = process.devices.arrivals() else { return };
    let work = noted(Arc::downgrade(process), arrivals);
    if let Err(error) = process.tasks.spawn(FOLLOWER, Box::pin(work)) {
        marks::sources_not_followed(&error);
    }
}

/// Notes each change of the sources until the session ends.
async fn noted(process: Weak<Process>, mut arrivals: Receiver<Presences>) {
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
pub(crate) fn source_info(role: &str, stream: &DeviceStream, takes: Option<SourceTakesOwned>) -> SourceInfoOwned {
    let name = clipped(&format!("{role} {}", stream.name), SOURCE_NAME_MAX);
    SourceInfoOwned {
        source: source_ref(role, stream),
        name: MaxLen::new(name).expect("clipped to SOURCE_NAME_MAX"),
        kind: match stream.feed {
            _ if stream.series => SourceKind::Meter,
            Feed::Property { .. } => SourceKind::Property,
            Feed::Stream => SourceKind::Port,
        },
        live: true,
        blocked: stream.blocked.map(block),
        takes,
    }
}

/// The name of `stream` of the device under `role` on the wire.
pub(crate) fn source_ref(role: &str, stream: &DeviceStream) -> SourceRefOwned {
    SourceRefOwned {
        role: RoleOwned(MaxLen::new(role.to_owned()).expect("a mounted role is valid")),
        path: MaxLen::new(stream.name.clone()).expect("sw_devices lists no path longer than SOURCE_PATH_MAX"),
    }
}

fn block(blocked: Blocked) -> RecordBlock {
    match blocked {
        Blocked::Arguments => RecordBlock::Arguments,
        Blocked::WireLine => RecordBlock::WireLine,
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
}

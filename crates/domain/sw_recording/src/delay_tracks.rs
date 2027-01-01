//! How far each recorded source is behind, as a track that can be recorded beside it (REC-26).
//!
//! While a source records, `session.sources.list` has a second one beside it, named after it
//! ([track_name](sw_delay::track_name)). `capture.record` of that one writes the delay every [EVERY] onto a track
//! of its own, kept with the recording; `capture.stop` ends it alone, and a stop of the source ends both.
//!
//! The delay is the middle one of the samples since the last value, so a track shows a short stall that the numbers over
//! the last seconds hide. While nothing new is measured no value is written.

use crate::host::RecordHost;
use crate::streaming::Streaming;
use std::sync::{Arc, Mutex, OnceLock};
use sw_api_types::{SOURCE_PATH_MAX, SessionTime};
use sw_capture::Tick;
use sw_delay::{Delays, Reader, track_name};
use sw_devices::{DeviceStream, Feed};
use sw_jobs::Host as _;
use sw_session_host::Clock;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp, encode, no_item};
use wire_weaver::call::{BoxFuture, Error, ItemStream, item_stream};
use wire_weaver::observe::{Observation, ObserveMode, ObserveProperty, ObserveRefusal, ObserveRefused, Observed};
use wire_weaver::slot::MountCell;
use ww_api::prelude::*;
use ww_self::ApiBundleOwned;
use ww_si::prefix::Micro;
use ww_si::units::Second;
use ww_si::{Fixed, Micros, Nanos, Rounding};

ww_codegen!(crate::delay_tracks::DelayTracksApi, bundle = "no_docs");

/// The delays of the recorded sources as a recording takes them.
#[ww_api_root]
#[effect(read)]
pub trait DelayTracksApi {
    /// The sources, each numbered by its name.
    ww_impl!(source[]: SourceDelayApi);
}

/// The delay of one source.
#[ww_trait]
#[effect(read)]
pub trait SourceDelayApi {
    /// How far what is drawn of the source is behind: the parts that are known, together.
    property!(ro+observe delay: Fixed<Second, Micro, i64>);
}

/// The id of `source[]` in [DelayTracksApi].
const SOURCE: u32 = 0;

/// The id of the delay in [SourceDelayApi].
// spirit-level: allow(unit-suffix, exact-units-quantity) the id of a property on the wire, not a time
const DELAY: u32 = 0;

/// The time between two values of a track.
const EVERY: Micros<u32> = Micros::new(100_000);

/// The delays of the sources the sessions record, as last looked at. A clone is the same.
#[derive(Clone, Default)]
pub(crate) struct DelayTracks(Arc<Mutex<Vec<Delays>>>);

impl DelayTracks {
    /// Takes those of the open sessions, at most as many as a process keeps open.
    fn look<H: RecordHost>(&self, process: &H) {
        let delays: Vec<Delays> = process.sessions().iter().map(|session| session.tapes().captures().delays().clone()).collect();
        *locked(&self.0) = delays;
    }

    /// The sources recorded of the device under `role` whose delay has a track of its own.
    fn of(&self, role: &str) -> Vec<Reader> {
        let sessions = locked(&self.0).clone();
        let mut found: Vec<Reader> = Vec::new();
        for reader in sessions.iter().flat_map(Delays::readers).filter(|reader| reader.role() == role) {
            let is_known = found.iter().any(|known| number(known.name()) == number(reader.name()));
            if !is_known && track_name(reader.name()).len() <= SOURCE_PATH_MAX {
                found.push(reader);
            }
        }
        found
    }
}

/// The number of the source `name` in [DelayTracksApi]: the FNV-1a hash of its name, the same each time it records.
fn number(name: &str) -> u32 {
    name.bytes().fold(0x811c_9dc5, |hash, byte| (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193))
}

/// The track of the source `reader` reads.
fn stream(reader: &Reader) -> DeviceStream {
    DeviceStream {
        name: track_name(reader.name()),
        path: vec![SOURCE, number(reader.name()), DELAY],
        keys: Vec::new(),
        feed: Feed::Property { batched: false },
        series: true,
        blocked: None,
        arguments: Vec::new(),
    }
}

/// The delays of the sources recorded of the device in the slot `mount` of `role`, whose own API has the hash `served`, as
/// sources beside its own; `None` while nothing of it records.
pub(crate) fn streaming<H: RecordHost>(process: &H, role: &str, mount: &Arc<MountCell>, served: &[u8]) -> Option<Streaming> {
    let tracks = process.inputs().delays.clone();
    tracks.look(process);
    let streams: Vec<_> = tracks.of(role).iter().map(stream).collect();
    if streams.is_empty() {
        return None;
    }
    let device = Measured {
        role: role.to_owned(),
        tracks,
        mount: mount.clone(),
        clock: process.clock().clone(),
    };
    Some(Streaming {
        role: role.to_owned(),
        device: Arc::new(device),
        mount: mount.clone(),
        served: served.to_vec(),
        module: None,
        api: api(),
        hash: hash(),
        streams,
        // a value stands where it was measured, by the session's clock
        clock: None,
        sound: None,
    })
}

/// What serves the delays of the sources of one device as properties to observe; any other request goes to the device.
struct Measured {
    role: String,
    tracks: DelayTracks,
    mount: Arc<MountCell>,
    clock: Arc<dyn Clock>,
}

impl Measured {
    fn observe(&self, level: &[u32], asked: &[ObserveProperty]) -> Result<PathAnswer, Error> {
        let &[SOURCE, source] = level else {
            return Err(no_item(level));
        };
        let mut readers = self.tracks.of(&self.role).into_iter();
        let reader = readers.find(|reader| number(reader.name()) == source).ok_or_else(|| no_item(level))?;
        let (mut granted, mut refused) = (Vec::new(), Vec::new());
        for property in asked {
            let reason = match property.index {
                DELAY if granted.is_empty() => {
                    // its own time holds, whatever is asked for
                    granted.push(ObserveProperty { index: DELAY, mode: ObserveMode::Periodic { every: EVERY } });
                    continue;
                }
                DELAY => ObserveRefusal::Duplicate,
                _ => ObserveRefusal::NoSuchIndex,
            };
            refused.push(ObserveRefused { index: property.index, reason });
        }
        let updates = if granted.is_empty() {
            Box::pin(futures_lite::stream::empty())
        } else {
            Values::of(reader, self.clock.clone()).updates()
        };
        Ok(PathAnswer::Observed(Observation { granted, refused, updates }))
    }
}

impl ByPath for Measured {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        Some(api())
    }

    // spirit-level: allow(near-duplicate-fns) each device in front of another passes on what it does not serve itself
    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        match op {
            PathOp::Observe(asked) => Box::pin(core::future::ready(self.observe(path, &asked))),
            op => self.mount.request(cx, path, op),
        }
    }
}

/// The values of one track.
struct Values {
    reader: Reader,
    clock: Arc<dyn Clock>,
    /// Up to when the samples are told.
    told: Tick,
}

impl Values {
    fn of(reader: Reader, clock: Arc<dyn Clock>) -> Self {
        let told = Tick(clock.now().raw());
        Self { reader, clock, told }
    }

    /// The updates, until the source records no more.
    fn updates(self) -> ItemStream<Observed> {
        item_stream(futures_lite::stream::unfold(self, Self::next))
    }

    async fn next(mut self) -> Option<(Result<Observed, Error>, Self)> {
        let every: Nanos<i64> = EVERY.convert().expect("100 ms fit in i64 nanoseconds");
        while !self.reader.is_over() {
            let due = self.clock.now().raw().saturating_add(every.get());
            self.clock.sleep_until(SessionTime::new(Nanos::new(due))).await;
            let now = Tick(self.clock.now().raw());
            let delay = self.reader.since(self.told, now);
            self.told = now;
            if let Some(delay) = delay {
                return Some((value(delay), self));
            }
        }
        None
    }
}

/// `delay` as an update of its property.
fn value(delay: Nanos<i64>) -> Result<Observed, Error> {
    let whole: Option<Micros<i64>> = delay.convert_rounded(Rounding::Floor);
    Ok(Observed::Value {
        index: DELAY,
        t: None,
        value: encode(&whole.expect("microseconds of an i64 of nanoseconds fit in an i64"))?,
    })
}

/// [DelayTracksApi] as data, decoded once.
fn api() -> Arc<ApiBundleOwned> {
    static API: OnceLock<Arc<ApiBundleOwned>> = OnceLock::new();
    let decoded = || {
        let mut bundle = ApiBundleOwned::from_ww_bytes_owned(&DELAY_TRACKS_API_BUNDLE).expect("the crate's own bundle decodes");
        ww_self::generics::prepare(&mut bundle).expect("the crate's own generics instantiate");
        Arc::new(bundle)
    };
    API.get_or_init(decoded).clone()
}

/// The hash of [api], which a tape names it by.
fn hash() -> Vec<u8> {
    ww_self::hash::api_hash(&DELAY_TRACKS_API_BUNDLE).to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_capture::TrackId;
    use wire_weaver::by_path::item_at;

    #[test]
    fn a_track_names_the_delay_in_the_api_its_recording_carries() {
        let delays = Delays::default();
        let _meter = delays.meter("pw0", "plug.current", TrackId(1));
        let readers = delays.readers();
        let track = stream(&readers[0]);
        assert_eq!(track.name, "plug.current (how far behind)");
        assert_eq!(item_at(&api(), &track.path).expect("a property of a source").ident.as_str(), "delay");
    }

    #[test]
    fn only_what_records_now_and_has_room_for_its_name_has_a_track() {
        let delays = Delays::default();
        let long = "x".repeat(SOURCE_PATH_MAX);
        let current = delays.meter("pw0", "plug.current", TrackId(1));
        let _others = [
            delays.meter("pw1", "plug.current", TrackId(2)),
            delays.meter("pw0", &long, TrackId(3)),
        ];
        let tracks = DelayTracks(Arc::new(Mutex::new(vec![delays])));
        let names = || tracks.of("pw0").iter().map(|reader| reader.name().to_owned()).collect::<Vec<_>>();
        assert_eq!(names(), ["plug.current"]);
        drop(current);
        assert_eq!(names(), [""; 0], "its recording stopped");
    }
}

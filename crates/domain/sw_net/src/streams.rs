//! Which connection each packet of a capture is of.
//!
//! No dissector knows it: it follows from all the packets before. The decoder of the capture counts the connections and
//! writes the number of each packet's in its TCP and UDP headers, on tracks of their own at the time of the packet. The
//! run of a decoder names the frames track it read, as that of a packet lane does, so the headers of a frames track are
//! found from it.

use crate::Filter;
use crate::places::LANES_DEEP_MAX;
use eventfull_time::{At, Rounding};
use sw_api_types::TrackRef;
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture::eventfull_store::{EventItem, JoinedReads, JoinedRun, Store, StoreError};
use sw_capture::{RunId, Tick, TrackId};
use sw_net_items::ITEMS_CRATE;
use sw_net_items::{CONNECTION_PATH, FRAME_PATH, FlowProtocol, Frame, FrameNumber, StreamNumber, TCP_PATH, Tcp, UDP_PATH, Udp};
use ww_api::prelude::DeserializeShrinkWrap as _;
use ww_tape::{ItemsOwned, TrackDefOwned};

/// A connection, as the headers of its packets name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stream {
    /// Its protocol; each counts its own connections.
    pub protocol: FlowProtocol,
    /// Its number among those of the protocol.
    pub number: StreamNumber,
}

/// Why the connections of a frames track's packets are not known.
#[derive(Debug)]
pub enum NoStreams {
    /// No decoder read the track.
    NotDecoded,
    /// The decoder still reads it.
    Decoding,
    /// The headers have no place on the clock of the packets.
    Unplaced,
    /// The store does not read.
    Store(StoreError),
}

impl core::fmt::Display for NoStreams {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NotDecoded => f.write_str("no network decoder read these packets, so their connections are not known: attach one"),
            Self::Decoding => f.write_str("the connections are still being read: try again once the decoder is done"),
            Self::Unplaced => f.write_str("the headers of these packets have no place on their clock"),
            Self::Store(error) => write!(f, "the store failed: {error}"),
        }
    }
}

impl core::error::Error for NoStreams {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Store(error) => Some(error),
            Self::NotDecoded | Self::Decoding | Self::Unplaced => None,
        }
    }
}

impl From<StoreError> for NoStreams {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

/// The connections of the packets of one frames track.
pub struct Streams {
    /// The decoder's run, held open while it is read, with the headers that came late to it.
    run: JoinedRun,
    /// Its tracks of headers that name a connection.
    headers: Vec<(FlowProtocol, TrackId)>,
    /// What to add to a tick of the frames track for the tick of a header.
    shift: i64,
}

impl core::fmt::Debug for Streams {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Streams").field("headers", &self.headers).finish_non_exhaustive()
    }
}

impl Streams {
    /// The connections of the packets of `frames`, from the decoder that read it, or that read what its packets were
    /// taken from.
    ///
    /// # Errors
    ///
    /// [NoStreams] where no decoder read it to its end.
    pub fn of(store: &Store, frames: TrackRef) -> Result<Self, NoStreams> {
        let mut read = frames;
        for _ in 0..LANES_DEEP_MAX {
            if let Some((run, headers)) = decoded(store, read)? {
                let shift = shift(store, frames, (run, headers.first().map(|(_, track)| *track)))?;
                return Ok(Self { run: store.read_joined(run)?, headers, shift });
            }
            read = frames_of(store, read.run)?.ok_or(NoStreams::NotDecoded)?;
        }
        Err(NoStreams::NotDecoded)
    }

    /// The headers to walk through.
    ///
    /// # Errors
    ///
    /// The store's.
    pub fn headers(&self) -> Result<Headers<'_>, StoreError> {
        let reads = self.headers.iter().map(|(protocol, track)| Ok((*protocol, self.run.events(*track)?)));
        Ok(Headers {
            reads: reads.collect::<Result<_, StoreError>>()?,
            shift: self.shift,
        })
    }
}

/// The headers of a capture, by protocol.
pub struct Headers<'s> {
    reads: Vec<(FlowProtocol, JoinedReads<'s>)>,
    shift: i64,
}

impl Headers<'_> {
    /// A walk through the headers beside the packets from tick `from` of the frames track on.
    ///
    /// # Errors
    ///
    /// The store's.
    pub fn walk(&self, from: Tick) -> Result<Walk<'_>, StoreError> {
        let mut lanes = Vec::with_capacity(self.reads.len());
        for (protocol, reads) in &self.reads {
            let first = reads.lower_bound(from.0.saturating_add(self.shift))?;
            let items: Items<'_> = Box::new(reads.iter_items(first..reads.end())?);
            lanes.push(Lane { protocol: *protocol, items, next: None });
        }
        Ok(Walk {
            lanes,
            shift: self.shift,
            at: None,
            here: Vec::new(),
            found: Vec::new(),
        })
    }
}

type Items<'r> = Box<dyn Iterator<Item = Result<EventItem, StoreError>> + 'r>;

/// The headers of one protocol as a walk reads them.
struct Lane<'r> {
    protocol: FlowProtocol,
    items: Items<'r>,
    /// The next header, once it was read but is of a later packet.
    next: Option<EventItem>,
}

impl Lane<'_> {
    /// The next header that starts at `at`; those before it are passed over.
    fn next_at(&mut self, at: i64) -> Result<Option<EventItem>, StoreError> {
        loop {
            let item = match self.next.take() {
                Some(item) => item,
                None => match self.items.next().transpose()? {
                    Some(item) => item,
                    None => return Ok(None),
                },
            };
            if item.start == at {
                return Ok(Some(item));
            }
            if item.start > at {
                self.next = Some(item);
                return Ok(None);
            }
        }
    }
}

/// A walk through a capture's headers in step with its packets, which are asked for in the order of their time.
pub struct Walk<'r> {
    lanes: Vec<Lane<'r>>,
    shift: i64,
    /// The tick of the packets asked for last.
    at: Option<Tick>,
    /// The connections named at that tick, by packet.
    here: Vec<(FrameNumber, Stream)>,
    /// Those of the packet asked for last.
    found: Vec<Stream>,
}

impl Walk<'_> {
    /// The connections that the packet `number` at tick `at` of the frames track is of: none, or one for each of its TCP
    /// and UDP headers. `at` is never before that of the last call.
    ///
    /// # Errors
    ///
    /// The store's.
    pub fn of(&mut self, at: Tick, number: FrameNumber) -> Result<&[Stream], StoreError> {
        if self.at != Some(at) {
            self.at = Some(at);
            self.here.clear();
            for lane in &mut self.lanes {
                while let Some(item) = lane.next_at(at.0.saturating_add(self.shift))? {
                    self.here.extend(named(lane.protocol, &item.payload));
                }
            }
        }
        self.found.clear();
        self.found.extend(self.here.iter().filter(|(of, _)| *of == number).map(|(_, stream)| *stream));
        Ok(&self.found)
    }
}

/// Whether `frame`, at tick `at` of its track, passes `filter`; `walk` goes with a filter that asks for the connections.
///
/// # Errors
///
/// The store's.
pub fn passes(filter: &Filter, packet: (Tick, &Frame<'_>), walk: Option<&mut Walk<'_>>) -> Result<bool, StoreError> {
    Ok(judge(filter, packet, walk)? == Some(true))
}

/// As [passes]; `None` where a part of `filter` that another language works out gives no answer for the packet.
///
/// # Errors
///
/// The store's.
pub fn judge(filter: &Filter, (at, frame): (Tick, &Frame<'_>), walk: Option<&mut Walk<'_>>) -> Result<Option<bool>, StoreError> {
    let streams = match walk {
        Some(walk) => walk.of(at, frame.number)?,
        None => &[],
    };
    Ok(filter.judge(frame, streams))
}

/// The packet and the connection that the header `item` of `protocol` names; `None` for one of no connection.
fn named(protocol: FlowProtocol, item: &[u8]) -> Option<(FrameNumber, Stream)> {
    let (frame, number) = match protocol {
        FlowProtocol::Tcp => Tcp::from_ww_bytes(item).ok().map(|header| (header.frame, header.stream)),
        FlowProtocol::Udp => Udp::from_ww_bytes(item).ok().map(|header| (header.frame, header.stream)),
        FlowProtocol::Unknown(_) => None,
    }?;
    Some((frame, Stream { protocol, number: number? }))
}

/// Whether the items of `def` are those of `path` among this app's.
fn holds(def: &TrackDefOwned, path: &str) -> bool {
    let (ItemsOwned::ShrinkWrap(item) | ItemsOwned::WireWeaver { item: Some(item), .. }) = &def.items else {
        return false;
    };
    item.krate.crate_id.as_str() == ITEMS_CRATE && item.path.as_str() == path
}

/// The run of a decoder that read `frames` to its end, with its tracks of headers that name a connection; `None` where no
/// decoder read it.
fn decoded(store: &Store, frames: TrackRef) -> Result<Option<(RunId, Vec<(FlowProtocol, TrackId)>)>, NoStreams> {
    let state = store.project().state();
    let of_project = state.runs.iter().filter(|(_, run)| !run.hidden && !run.removed).map(|(id, _)| *id);
    let mut is_decoding = false;
    for run in of_project.chain(store.unsaved_runs()) {
        let has_read = |record: eventfull_core::RunRecordOwned| {
            let of_run = record.inputs.into_iter().filter(|input| input.run == frames.run);
            of_run.flat_map(|input| input.tracks).any(|track| track.identity.id() == frames.track)
        };
        if !store.run_record(run).is_ok_and(has_read) {
            continue;
        }
        let described = store.described(run)?;
        let headers: Vec<_> = [(FlowProtocol::Tcp, TCP_PATH), (FlowProtocol::Udp, UDP_PATH)]
            .into_iter()
            .filter_map(|(protocol, path)| {
                let def = described.tracks.values().find(|def| holds(def, path))?;
                Some((protocol, track_def_id(def)))
            })
            .collect();
        if headers.is_empty() {
            continue;
        }
        if !store.is_written(run) {
            return Ok(Some((run, headers)));
        }
        is_decoding = true;
    }
    if is_decoding { Err(NoStreams::Decoding) } else { Ok(None) }
}

/// The frames track that `run`, a decoder's or a packet lane's, was made from; `None` for a run made from none.
///
/// # Errors
///
/// The store's.
pub fn frames_of(store: &Store, run: RunId) -> Result<Option<TrackRef>, StoreError> {
    let record = store.run_record(run)?;
    let read = record.inputs.iter().flat_map(|input| {
        let tracks = input.tracks.iter();
        tracks.map(|track| TrackRef { run: input.run, track: track.identity.id() })
    });
    for track in read {
        if is_frames(store, track)? {
            return Ok(Some(track));
        }
    }
    Ok(None)
}

/// Whether the items of `track` are captured frames.
///
/// # Errors
///
/// The store's.
pub fn is_frames(store: &Store, track: TrackRef) -> Result<bool, StoreError> {
    is_of(store, track, FRAME_PATH)
}

/// Whether the items of `track` are connections.
///
/// # Errors
///
/// The store's.
// spirit-level: allow(near-duplicate-fns) two names for one call of `is_of`, which holds what they share
pub fn is_connections(store: &Store, track: TrackRef) -> Result<bool, StoreError> {
    is_of(store, track, CONNECTION_PATH)
}

/// Whether the items of `track` are those of `path` among this app's.
fn is_of(store: &Store, track: TrackRef, path: &str) -> Result<bool, StoreError> {
    let described = store.described(track.run)?;
    Ok(described.track_by_id(track.track).is_some_and(|def| holds(def, path)))
}

/// What to add to a tick of `frames` for that of the same moment on `track` of `run`.
fn shift(store: &Store, frames: TrackRef, (run, track): (RunId, Option<TrackId>)) -> Result<i64, NoStreams> {
    let graph = store.clock_graph()?;
    let clock = |run: RunId, track: TrackId| -> Result<_, NoStreams> {
        let described = store.described(run)?;
        let clock = described.track_by_id(track).and_then(|def| described.clocks.get(&def.clock.get()));
        let clock = clock.ok_or(NoStreams::Unplaced)?;
        Ok(graph.names().name(run, clock.key()))
    };
    let (from, to) = (clock(frames.run, frames.track)?, clock(run, track.ok_or(NoStreams::Unplaced)?)?);
    if from == to {
        return Ok(0);
    }
    let zero = graph
        .convert(At::new(from, Tick(0)), to, Rounding::NearestEven)
        .map_err(|_no_route| NoStreams::Unplaced)?;
    Ok(zero.mapped.at.tick.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_capture::EventsTrack;
    use sw_late_testkit::LateTrack;
    use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
    use ww_si::{Bytes, Index};

    /// The header of packet `frame`, of the connection `stream`.
    fn header(frame: u64, stream: u32) -> Vec<u8> {
        let header = Udp {
            frame: FrameNumber::try_new(frame).expect("from 1"),
            stream: Some(Index::new(stream)),
            source_port: 5000,
            destination_port: 53,
            length: Bytes::new(12),
        };
        header.to_ww_bytes_owned().expect("a header encodes")
    }

    #[test]
    fn a_header_that_came_late_names_the_connection_of_its_packet() {
        let shape = EventsTrack {
            label: "udp",
            dimensions: &[],
            item_crate: sw_net_items::ITEMS_VERSION,
            item_path: UDP_PATH,
            item_wire: sw_net_items::WIRE,
            spans: false,
        };
        let mut made = LateTrack::new(&shape);
        made.push(10, &header(1, 7));
        made.push(30, &header(3, 7));
        made.push_late(20, &header(2, 8));
        let made = made.close();
        let run = made.captures.store().read_joined(made.run).expect("the run reads");
        let reads = run.events(made.track).expect("the track reads");
        let headers = Headers { reads: vec![(FlowProtocol::Udp, reads)], shift: 0 };
        let mut walk = headers.walk(Tick(0)).expect("it reads");
        let streams = [(10, 1), (20, 2), (30, 3)].map(|(at, number)| {
            let number = FrameNumber::try_new(number).expect("from 1");
            let found = walk.of(Tick(at), number).expect("it reads");
            found.iter().map(|stream| stream.number.get()).collect::<Vec<_>>()
        });
        assert_eq!(streams, [vec![7], vec![8], vec![7]]);
    }
}

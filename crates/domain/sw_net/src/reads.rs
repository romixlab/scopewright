//! The reads of the packets of a frames track.

use crate::line::Line;
use crate::tree::{cut, tree};
use crate::{Filter, FilterError};
use sw_api_types::{LookupError, TrackRef};
use sw_capture_api::{CaptureError, ItemPlace};
use sw_net_api::{NetErrorOwned, PACKET_BYTES_MAX, PACKETS_PAGE_MAX, PacketDetailOwned, PacketLineOwned, PacketPageOwned};
use sw_net_items::ITEMS_CRATE;
use sw_net_items::{FRAME_PATH, Frame};
use sw_reader::PlacedItem;
use sw_session_host::calls::invalid;
use sw_track_reads::{Opened, Placed, TrackHost, find, tick, time, unread};
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::{DeserializeShrinkWrap as _, MaxLen};
use ww_si::{Bytes, Count, Index};

/// Most packets one page looks at. A filter that few pass gives short pages rather than a long wait.
pub const SCAN_MAX: usize = 20_000;

/// What a read answers.
pub type Reply<T> = Result<T, CallError<NetErrorOwned>>;

/// The page of at most `limit` packets of `track` that pass the filter `text`, after the packet `after`.
///
/// # Errors
///
/// [NetErrorOwned::BadFilter] and [NetErrorOwned::NotYet] for the filter, [NetErrorOwned::NotPackets] for another track, a
/// [LookupError] for one that is not there.
pub fn packets(session: &impl TrackHost, track: TrackRef, text: &str, (after, limit): (Option<ItemPlace>, u16)) -> Reply<PacketPageOwned> {
    let filter = Filter::parse(text).map_err(|error| refused(&error))?;
    let mut page = Page::new(track, after, limit)?;
    let placed = frames(session, track)?;
    let opened = Opened::new(&placed).map_err(of_capture)?;
    let from = page.after.map_or(sw_capture::Tick(i64::MIN), |(at, _)| at);
    let items = opened
        .reader
        .items(&(from..sw_capture::Tick(i64::MAX)))
        .map_err(|error| of_capture(unread(&error)))?;
    let mut is_more = false;
    for item in items {
        let item = item.map_err(|error| of_capture(unread(&error)))?;
        if page.is_full() {
            is_more = true;
            break;
        }
        page.look(&item, &filter)?;
    }
    Ok(PacketPageOwned {
        packets: MaxLen::new(page.lines).expect("at most PACKETS_PAGE_MAX"),
        next: page.last.filter(|_| is_more),
        looked_at: Count::new(page.looked_at),
    })
}

/// A page as it fills.
struct Page {
    track: TrackRef,
    /// The tick and the place in it of the packet it goes on from.
    after: Option<(sw_capture::Tick, u64)>,
    /// Most lines it takes.
    limit: usize,
    lines: Vec<PacketLineOwned>,
    looked_at: u32,
    /// The packet looked at last.
    last: Option<ItemPlace>,
}

impl Page {
    /// An empty page of at most `limit` packets of `track` after the packet `after`.
    fn new(track: TrackRef, after: Option<ItemPlace>, limit: u16) -> Reply<Self> {
        let limit = usize::from(limit).min(PACKETS_PAGE_MAX);
        if limit == 0 {
            return Err(invalid(3, "a page holds at least one"));
        }
        if after.is_some_and(|after| after.track != track) {
            return Err(invalid(2, "the cursor is of another track"));
        }
        let after = after.map(|after| (tick(after.at), after.nth.get()));
        Ok(Self { track, after, limit, lines: Vec::new(), looked_at: 0, last: None })
    }

    /// Whether it has its lines, or looked at as many packets as one page does.
    fn is_full(&self) -> bool {
        self.lines.len() >= self.limit || self.looked_at as usize >= SCAN_MAX
    }

    /// Looks at the packet `item`, unless an earlier page did, and takes it in where it passes `filter`.
    fn look(&mut self, item: &PlacedItem, filter: &Filter) -> Reply<()> {
        if self.after.is_some_and(|after| (item.start, item.nth) <= after) {
            return Ok(());
        }
        self.looked_at += 1;
        let place = place(self.track, item);
        self.last = Some(place);
        let frame = Frame::from_ww_bytes(&item.payload).map_err(|error| not_a_frame(&error))?;
        if filter.passes(&frame) {
            self.lines.push(line(place, &frame));
        }
        Ok(())
    }
}

/// The packet at `packet` in full.
///
/// # Errors
///
/// As [packets].
pub fn packet(session: &impl TrackHost, packet: ItemPlace) -> Reply<PacketDetailOwned> {
    let placed = frames(session, packet.track)?;
    let opened = Opened::new(&placed).map_err(of_capture)?;
    let found = opened.reader.item(tick(packet.at), packet.nth.get()).map_err(|error| of_capture(unread(&error)))?;
    let found = found.ok_or(CallError::Api(NetErrorOwned::Lookup { lookup: LookupError::UnknownItem }))?;
    let frame = Frame::from_ww_bytes(&found.payload).map_err(|error| not_a_frame(&error))?;
    let tree = tree(&frame);
    let data = frame.data.as_slice();
    let bytes = data.get(..PACKET_BYTES_MAX).unwrap_or(data).to_vec();
    Ok(PacketDetailOwned {
        line: line(place(packet.track, &found), &frame),
        rows: MaxLen::new(tree.rows).expect("at most PACKET_ROWS_MAX"),
        is_whole: !tree.is_cut,
        bytes: MaxLen::new(bytes).expect("cut to PACKET_BYTES_MAX"),
        kept: Bytes::new(u32::try_from(data.len()).unwrap_or(u32::MAX)),
    })
}

/// Whether the items of the track found are captured frames.
fn is_of_track(placed: &Placed) -> bool {
    placed.kind().is_some_and(|kind| kind.krate == ITEMS_CRATE && kind.path == FRAME_PATH)
}

/// Finds the frames track `track`.
fn frames(session: &impl TrackHost, track: TrackRef) -> Reply<Placed> {
    let placed = find(session, track).map_err(of_capture)?;
    if is_of_track(&placed) {
        Ok(placed)
    } else {
        Err(CallError::Api(NetErrorOwned::NotPackets))
    }
}

/// Where `item` stands on `track`.
fn place(track: TrackRef, item: &PlacedItem) -> ItemPlace {
    ItemPlace { track, at: time(item.start), nth: Index::new(item.nth) }
}

/// The line of `frame` at `packet`.
fn line(packet: ItemPlace, frame: &Frame<'_>) -> PacketLineOwned {
    let line = Line::of(frame);
    PacketLineOwned {
        packet,
        number: frame.number,
        at: packet.at,
        source: cut(&line.source),
        destination: cut(&line.destination),
        protocol: cut(&line.protocol),
        length: frame.length,
        info: cut(&line.info),
        is_damaged: line.is_damaged,
    }
}

/// The answer to a filter that does not run.
pub(crate) fn refused(error: &FilterError) -> CallError<NetErrorOwned> {
    CallError::Api(match error {
        FilterError::Wrong { at, why } => NetErrorOwned::BadFilter { at: *at, why: cut(why) },
        FilterError::NotYet { at, what } => NetErrorOwned::NotYet { at: *at, what: cut(what) },
    })
}

/// Whether the filter `text` runs.
///
/// # Errors
///
/// What is wrong with it.
pub fn check(text: &str) -> Reply<()> {
    Filter::parse(text).map(|_| ()).map_err(|error| refused(&error))
}

/// The answer to an item of a frames track that is no frame: the file is damaged.
fn not_a_frame(error: &impl core::fmt::Debug) -> CallError<NetErrorOwned> {
    Error::internal(format!("an item of the track is no frame: {error:?}")).into()
}

/// A read of `capture` that failed, as this area tells it.
fn of_capture(error: CallError<CaptureError>) -> CallError<NetErrorOwned> {
    match error {
        CallError::Api(CaptureError::Lookup { lookup }) => CallError::Api(NetErrorOwned::Lookup { lookup }),
        CallError::Api(other) => Error::unavailable(other.to_string()).into(),
        CallError::Common(error) => CallError::Common(error),
        other => Error::internal(other.to_string()).into(),
    }
}

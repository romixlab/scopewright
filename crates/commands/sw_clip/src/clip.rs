//! The clip of a span: what of the tracks goes in, and its copy onto a run of its own.

use crate::room::Room;
use crate::write::{on_clip, write};
use core::iter::Peekable;
use core::ops::Range;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use sw_api_types::{LimitError, SessionTime, TrackId, TrackRef};
use sw_capture::eventfull_store::{Store, StoreError};
use sw_capture::{Tick, TickSpan};
use sw_capture_api::{CaptureError, SPAN_TRACKS_MAX, SpanSpecOwned, TRACKS_PAGE_MAX, TrackFilterOwned, TrackKind};
use sw_reader::{ALL_TIME, PlacedItem};
use sw_session::{FileRun, TapeError, TrackCopy};
use sw_session_host::calls::{invalid, wrong_state};
use sw_settings::Bytes;
use sw_track_reads::{Opened, Placed, Reply, TrackHost, find, ticks, too_many, tracks, unread};
use wire_weaver::call::{CallError, Error};
use ww_si::Count;
use ww_si::units::Item;

/// Most items one saved span copies.
const SPAN_ITEMS_MAX: Count<Item, u32> = Count::new(1 << 28);
/// Most items of one track that began before the span and last into it.
const LEADS_MAX: usize = 1 << 16;
/// Most signals of a bank counted as what it was before the span; the copy has them all.
const LEAD_SIGNALS_MAX: Count<Item, u32> = Count::new(1 << 16);
/// Most bytes such items take in memory, over all tracks of a span.
const LEADS_BYTES_MAX: Bytes = Bytes::new(64 << 20);

/// Ends the copy once nobody waits for it.
pub(super) fn go_on(gone: &AtomicBool) -> Reply<()> {
    if gone.load(Ordering::Acquire) {
        return Err(Error::unavailable("the call was dropped".to_owned()).into());
    }
    Ok(())
}

/// The clip's run until it joins its tape: dropped before, it is dropped from the store.
pub struct Unjoined(Option<FileRun>);

impl Unjoined {
    /// The run, to join its tape; `None` once it was taken.
    pub fn take(&mut self) -> Option<FileRun> {
        self.0.take()
    }
}

impl Drop for Unjoined {
    fn drop(&mut self) {
        if let Some(run) = self.0.take()
            && let Err(error) = run.abort()
        {
            logweaver_marks::warn!(
                name: "capture.span_left",
                "a clip that was not saved stays in the store: {error}",
                error: str = logweaver_marks::Text::format(format_args!("{error}")).as_str()
            );
        }
    }
}

/// A clip written whole, on no tape yet.
pub struct Copied {
    pub run: Unjoined,
    pub tracks: Vec<TrackId>,
    /// The time it covers, on its own clock: tick 0 is the start of the range.
    pub span: TickSpan,
}

/// What a clip is made of, as it was when the call came.
pub struct Plan {
    /// Where the clip starts.
    start: SessionTime,
    range: Range<Tick>,
    lanes: BTreeMap<TrackId, Vec<Source>>,
    /// About how many bytes go into the store.
    pub bytes: Bytes,
    /// When the tracks were taken.
    now: Tick,
}

/// Takes what `span` asks for from `store`, the session's when the call came, until the call is `gone`.
///
/// # Errors
///
/// A track is unknown or of a kind no clip holds, the range is empty of items or holds too many, or the session changed its
/// project meanwhile.
pub fn plan(session: &impl TrackHost, store: &Arc<Store>, span: &SpanSpecOwned, gone: &AtomicBool) -> Reply<Plan> {
    let range = ticks(span.range);
    let named = !span.tracks.is_empty();
    // taken before anything is written, so what arrives from here on is not in the clip
    let taken = if named {
        take_named(session, &span.tracks)?
    } else {
        take_all(session, gone)?
    };
    let now = Tick(session.clock().now().raw());
    if !Arc::ptr_eq(store, session.tapes().captures().store()) {
        return Err(not_begun(&TapeError::Moved));
    }
    let lanes = lanes(taken, &range, named, gone)?;
    let mut bytes = Bytes::new(0);
    for source in lanes.values().flatten() {
        bytes = bytes.saturating_add(source.bytes(&range, gone)?);
    }
    Ok(Plan { start: span.range.start, range, lanes, bytes, now })
}

/// Writes the clip `plan` says onto the run that `begin` gives for a clip that starts then, until the call is `gone`.
///
/// # Errors
///
/// The run did not begin, or the clip could not be read or written whole.
pub fn copy(begin: impl FnOnce(SessionTime) -> Result<FileRun, TapeError>, plan: &Plan, gone: &AtomicBool) -> Reply<Copied> {
    let Plan { start, range, lanes, now, .. } = plan;
    let begun = begin(*start);
    let mut run = Unjoined(Some(begun.map_err(|error| not_begun(&error))?));
    let mut tracks = Vec::with_capacity(lanes.len());
    let mut latest = *now;
    for (track, sources) in lanes {
        let clip = run.0.as_mut().ok_or_else(|| Error::internal("the clip left before it was written".to_owned()))?;
        latest = latest.max(write(clip.capture(), sources, range, gone)?);
        tracks.push(*track);
    }
    // a range may end in the future: there the clip shows nothing, so it hides nothing recorded later
    let end = on_clip(Tick(latest.0.saturating_add(1)).min(range.end), range.start);
    let span = TickSpan::new(Tick(0), end.max(Tick(1))).ok_or_else(|| Error::internal("the clip has no length".to_owned()))?;
    Ok(Copied { run, tracks, span })
}

/// One track of one run, as it was when the call came.
pub(super) struct Taken {
    pub(super) placed: Placed,
    pub(super) copy: TrackCopy,
}

/// The tracks `named`, each once.
fn take_named(session: &impl TrackHost, named: &[TrackRef]) -> Reply<Vec<Taken>> {
    let mut taken: Vec<Taken> = Vec::with_capacity(named.len());
    for (nth, track) in named.iter().enumerate() {
        if named.iter().take(nth).any(|before| before == track) {
            continue;
        }
        let one = take(session, *track)?;
        if !one.copy.is_copied() {
            return Err(invalid(0, "a track of this kind is not copied, such as a spectrogram"));
        }
        taken.push(one);
    }
    Ok(taken)
}

/// Every track of the session a clip can hold.
fn take_all(session: &impl TrackHost, gone: &AtomicBool) -> Reply<Vec<Taken>> {
    let every = TrackFilterOwned { tape: None, source: None, name: None };
    let limit = u16::try_from(TRACKS_PAGE_MAX).unwrap_or(u16::MAX);
    let mut taken = Vec::new();
    let mut after = None;
    loop {
        let page = tracks(session, &every, after, limit)?;
        for info in page.tracks.iter() {
            go_on(gone)?;
            taken.push(take(session, info.track)?);
        }
        after = page.next;
        if after.is_none() {
            break;
        }
    }
    taken.retain(|one| one.copy.is_copied());
    Ok(taken)
}

/// Takes `track` as it is now.
fn take(session: &impl TrackHost, track: TrackRef) -> Reply<Taken> {
    let placed = find(session, track)?;
    let store = Arc::clone(session.tapes().captures().store());
    let copy = TrackCopy::of(&store, track.run, track.track).map_err(|error| unread(&error))?;
    let copy = copy.ok_or_else(|| Error::internal("the track has no definition".to_owned()))?;
    Ok(Taken { placed, copy })
}

/// What the clip takes of one track of one run.
pub(super) struct Source {
    pub(super) taken: Taken,
    /// The items that start before the range: those that last into it, and the last state.
    leads: Vec<PlacedItem>,
    /// How many of its items lie in the range, whole or in part. A state from before is not one of them.
    within: Count<Item, u64>,
}

impl Source {
    fn of(taken: Taken, range: &Range<Tick>, (room, gone): (&mut Room, &AtomicBool)) -> Reply<Self> {
        let (leads, within) = Self::found(&taken, range, (room, gone))?;
        Ok(Self { taken, leads, within })
    }

    /// The items of `taken` that start before `range`, and how many of its items lie in it.
    fn found(taken: &Taken, range: &Range<Tick>, (room, gone): (&mut Room, &AtomicBool)) -> Reply<(Vec<PlacedItem>, Count<Item, u64>)> {
        let opened = Opened::new(&taken.placed)?;
        let before = Tick(range.start.0.saturating_sub(1));
        let lasts = |item: &PlacedItem| item.end > range.start;
        let last = || opened.reader.last_at(before).map_err(|error| unread(&error));
        let leads: Vec<PlacedItem> = match opened.info.kind {
            // what its signals are as the clip begins
            _ if opened.reader.is_bank() => {
                let held = opened.reader.held_signals(range.start, LEAD_SIGNALS_MAX);
                held.map_err(|error| unread(&error))?
            }
            TrackKind::State => last()?.into_iter().collect(),
            TrackKind::Spans => lasting(&opened, range.start, (room, gone))?,
            TrackKind::Series | TrackKind::Points | TrackKind::Grid | TrackKind::Unknown(_) => last()?.filter(lasts).into_iter().collect(),
        };
        let starting = opened.reader.count(range).map_err(|error| unread(&error))?;
        let lasting = leads.iter().filter(|item| lasts(item)).count();
        Ok((leads, starting.saturating_add(Count::new(lasting as u64))))
    }

    /// Whether it gives the clip anything: an item, or for a track asked for by name the state it had.
    fn gives(&self, named: bool) -> bool {
        self.within > Count::new(0) || (named && !self.leads.is_empty())
    }

    /// About how many bytes its items take in a store.
    fn bytes(&self, range: &Range<Tick>, gone: &AtomicBool) -> Reply<Bytes> {
        let opened = Opened::new(&self.taken.placed)?;
        let head = self.taken.copy.item_head();
        let mut bytes = Bytes::new(0);
        for item in self.items(&opened, range)? {
            go_on(gone)?;
            let payload = item.map_err(|error| unread(&error))?.payload.len();
            bytes = bytes.saturating_add(head).saturating_add(Bytes::new(payload as u64));
        }
        Ok(bytes)
    }

    /// The items it gives the clip, in order of start, read through `opened`, its track.
    pub(super) fn items<'s>(&'s self, opened: &'s Opened<'_>, range: &'s Range<Tick>) -> Reply<Peekable<Items<'s>>> {
        let within = opened.reader.items(range).map_err(|error| unread(&error))?;
        let items: Items<'s> = Box::new(self.leads.iter().cloned().map(Ok).chain(within));
        Ok(items.peekable())
    }
}

/// Items of a track, in order of start.
pub(super) type Items<'s> = Box<dyn Iterator<Item = Result<PlacedItem, StoreError>> + 's>;

/// The spans of the track that start before `at` and end after it.
fn lasting(opened: &Opened<'_>, at: Tick, (room, gone): (&mut Room, &AtomicBool)) -> Reply<Vec<PlacedItem>> {
    let before = ALL_TIME.start..at;
    let mut lasting = Vec::new();
    for item in opened.reader.items(&before).map_err(|error| unread(&error))? {
        go_on(gone)?;
        let item = item.map_err(|error| unread(&error))?;
        if item.end <= at {
            continue;
        }
        if lasting.len() >= LEADS_MAX {
            return Err(CallError::Api(too_many(LEADS_MAX)));
        }
        room.take(&item)?;
        lasting.push(item);
    }
    Ok(lasting)
}

/// The tracks of the clip, each with the runs it is copied from. A track that gives it nothing is left out; `named`
/// ones may give no more than the state they had.
fn lanes(taken: Vec<Taken>, range: &Range<Tick>, named: bool, gone: &AtomicBool) -> Reply<BTreeMap<TrackId, Vec<Source>>> {
    let mut lanes: BTreeMap<TrackId, Vec<Source>> = BTreeMap::new();
    let mut items: Count<Item, u64> = Count::new(0);
    let mut room = Room::new(LEADS_BYTES_MAX);
    for one in taken {
        go_on(gone)?;
        let source = Source::of(one, range, (&mut room, gone))?;
        if !source.gives(named) {
            continue;
        }
        items = items.saturating_add(source.within);
        let lane = lanes.entry(source.taken.copy.id()).or_default();
        if lane.first().is_some_and(|first| !first.taken.copy.is_like(&source.taken.copy)) {
            return Err(invalid(0, "one track holds other items in each run: name one run's track"));
        }
        lane.push(source);
    }
    check_size(items, lanes.len())?;
    Ok(lanes)
}

/// Refuses a clip of no items, or of more `items` or `tracks` than one holds.
fn check_size(items: Count<Item, u64>, tracks: usize) -> Reply<()> {
    if items == Count::new(0) {
        return Err(invalid(0, "no item lies in the range"));
    }
    if items > Count::new(u64::from(SPAN_ITEMS_MAX.get())) {
        let limit = LimitError::TooMany { max: SPAN_ITEMS_MAX.get() };
        return Err(CallError::Api(CaptureError::Limit { limit }));
    }
    if tracks > SPAN_TRACKS_MAX {
        return Err(CallError::Api(too_many(SPAN_TRACKS_MAX)));
    }
    Ok(())
}

/// The clip did not begin because of `error`.
fn not_begun(error: &TapeError) -> CallError<CaptureError> {
    match error {
        TapeError::TooMany { max } | TapeError::Full { max } => CallError::Api(too_many(*max)),
        TapeError::Moved => wrong_state("the session changed its project during the copy"),
        TapeError::Capture(sw_capture::CaptureError::Unplaced(_)) => invalid(0, "the range starts before the years a clock reaches"),
        error => internal(error),
    }
}

/// An internal error that tells what `error` comes from.
pub(super) fn internal(error: &dyn core::error::Error) -> CallError<CaptureError> {
    let cause = error.source().map(|cause| format!(": {cause}")).unwrap_or_default();
    Error::internal(format!("the span was not saved: {error}{cause}")).into()
}

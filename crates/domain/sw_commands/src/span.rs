//! `capture.save_span`: a span of time as a tape of its own (SCR-1).
//!
//! The tracks are taken as they are when the call comes, and what they give the clip is counted: it goes in only where
//! the session has room for it, so a clip never ends a recording, and within what scripts and agents may add when one
//! of them asks. Then they are copied, off the caller's thread, onto
//! a run of its own, which joins the tapes only once it is whole. A track keeps its definition, so the clip shows on
//! the lane it was copied from. A track the session holds in several runs becomes one track of the clip.

use crate::calls::{connection, invalid, wrong_state};
use crate::edits::{Args, Made};
use crate::host::blocking;
use crate::memory::{Room, room_for, spill};
use crate::process::Process;
use crate::read::{Opened, Placed, find, ticks, tracks, unread};
use crate::record::too_many;
use crate::state::Session;
use core::iter::Peekable;
use core::ops::Range;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use sw_api_types::{ActorKind, EntryRef, SessionTime, TapeRun, TrackId, TrackRef};
use sw_capture::eventfull_store::{Store, StoreError};
use sw_capture::{Capture, CopyWriter, Tick, TickSpan, TrackCopy};
use sw_capture_api::{CaptureError, SPAN_TRACKS_MAX, SpanSpecOwned, TRACKS_PAGE_MAX, TrackFilterOwned, TrackKind};
use sw_reader::{ALL_TIME, PlacedItem};
use sw_session::{Clip, FileRun, ItemError, Joins, TapeError};
use sw_session_api::SpillWhy;
use sw_settings::Bytes;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_si::Magnitude;

/// The work of a saved span off the caller's thread.
const WORK: &str = "save a span";
/// Most items one saved span copies.
const SPAN_ITEMS_MAX: usize = 1 << 28;
/// Most items of one track that began before the span and last into it.
const LEADS_MAX: usize = 1 << 16;
/// Most different items that start at one time on a track copied from several runs.
const SAME_MAX: usize = 1 << 20;
/// The spec is the one argument a refusal names.
const ARGS: Args = Args { targets: 0, text: 0, tags: 0 };

/// What these commands answer.
type Reply<T> = Result<T, CallError<CaptureError>>;

impl Made for Clip {
    fn entry(&self) -> EntryRef {
        self.entry
    }
}

/// Copies what lies in `span` onto a tape of its own, as one entry of the caller of `cx`.
pub(crate) async fn save(process: &Arc<Process>, cx: &CallContext, span: &SpanSpecOwned) -> Reply<TapeRun> {
    if span.name.trim().is_empty() {
        return Err(invalid(0, "a tape name is not blank"));
    }
    if span.range.start >= span.range.end {
        return Err(invalid(0, "the range is empty: it ends where it starts, or before"));
    }
    let session = process.session(cx);
    let me = session.actors.me(connection(cx)).map_err(|error| Error::denied(error.to_string()))?;
    // the project the call is about: another may open in the session while the copy runs
    let store = Arc::clone(session.tapes().captures().store());
    let asked = Asked::default();
    let tasks = session.tasks.clone();
    let planned = {
        let (session, store) = (Arc::clone(&session), Arc::clone(&store));
        let (span, stop) = (span.clone(), Arc::clone(&asked.gone));
        move || plan(&session, &store, &span, &stop)
    };
    let plan = blocking(tasks.as_ref(), WORK, planned).await??;
    let counted = match me.kind {
        ActorKind::Person => None,
        _ => Some(Counted::new(&session, plan.bytes)?),
    };
    make_room(&session, plan.bytes).await?;
    let work = {
        let (session, stop) = (Arc::clone(&session), Arc::clone(&asked.gone));
        move || copy(&session, &store, &plan, &stop)
    };
    let mut copied = blocking(tasks.as_ref(), WORK, work).await??;
    let name = span.name.clone();
    let clip = session.edit(
        cx,
        ARGS,
        |tapes, by| {
            let run = copied.run.0.take().ok_or(ItemError::Tape(TapeError::Unknown))?;
            tapes.add_clip(by, run, name, core::mem::take(&mut copied.tracks), copied.span)
        },
        refused,
    )?;
    if let Some(counted) = counted {
        counted.keep();
    }
    Ok(clip.at)
}

/// The answer to a clip the tapes refused for `error`, where the area has one.
fn refused(error: &ItemError) -> Option<CaptureError> {
    match error {
        ItemError::Tape(TapeError::TooMany { max } | TapeError::Full { max }) => Some(too_many(*max)),
        _ => None,
    }
}

/// Makes room for `bytes` in the store of `session`, which spills to disk where its RAM limit leaves too little.
///
/// # Errors
///
/// [CaptureError::NoRoom] when they do not fit and the session has no disk.
async fn make_room(session: &Arc<Session>, bytes: Bytes) -> Reply<()> {
    match room_for(session, bytes) {
        Room::Fits => Ok(()),
        Room::Full(memory_max) => Err(CallError::Api(CaptureError::NoRoom { bytes, memory_max })),
        Room::Spill => {
            let spilled = spill(session, SpillWhy::Copied).await;
            spilled.map(|_| ()).map_err(|error| {
                let refused = |api| Error::unavailable(format!("no room for the span: {api}"));
                error.into_api().map_or_else(|common| common, refused).into()
            })
        }
    }
}

/// The bytes of a clip among what scripts and agents add to the session, given back unless the clip is kept.
struct Counted {
    session: Arc<Session>,
    bytes: Bytes,
}

impl Counted {
    /// Counts `bytes`, before any of them is written.
    ///
    /// # Errors
    ///
    /// Unavailable when they go past what scripts and agents may add ([sw_session::AddedFull]).
    fn new(session: &Arc<Session>, bytes: Bytes) -> Reply<Self> {
        let counted = session.tapes().count_added(bytes);
        counted.map_err(|full| Error::unavailable(full.to_string()))?;
        Ok(Self { session: Arc::clone(session), bytes })
    }

    /// The clip is on its tape: its bytes stay counted.
    fn keep(mut self) {
        self.bytes = Bytes::new(0);
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        self.session.tapes().uncount_added(self.bytes);
    }
}

/// The caller's wait for its clip: dropped, it tells the copy to stop.
#[derive(Default)]
struct Asked {
    gone: Arc<AtomicBool>,
}

impl Drop for Asked {
    fn drop(&mut self) {
        self.gone.store(true, Ordering::Release);
    }
}

/// Ends the copy once nobody waits for it.
fn go_on(gone: &AtomicBool) -> Reply<()> {
    if gone.load(Ordering::Acquire) {
        return Err(Error::unavailable("the call was dropped".to_owned()).into());
    }
    Ok(())
}

/// The clip's run until it joins its tape: dropped before, it is dropped from the store.
struct Unjoined(Option<FileRun>);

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
struct Copied {
    run: Unjoined,
    tracks: Vec<TrackId>,
    /// The time it covers, on its own clock: tick 0 is the start of the range.
    span: TickSpan,
}

/// What a clip is made of, as it was when the call came.
struct Plan {
    /// Where the clip starts.
    start: SessionTime,
    range: Range<Tick>,
    lanes: BTreeMap<TrackId, Vec<Source>>,
    /// About how many bytes go into the store.
    bytes: Bytes,
    /// When the tracks were taken.
    now: Tick,
}

/// Takes what `span` asks for from `store`, the session's when the call came.
fn plan(session: &Session, store: &Arc<Store>, span: &SpanSpecOwned, gone: &AtomicBool) -> Reply<Plan> {
    let range = ticks(span.range);
    let named = !span.tracks.is_empty();
    // taken before anything is written, so what arrives from here on is not in the clip
    let taken = if named {
        take_named(session, &span.tracks)?
    } else {
        take_all(session, gone)?
    };
    let now = Tick(session.clock.now().raw());
    if !Arc::ptr_eq(store, session.tapes().captures().store()) {
        return Err(not_begun(&TapeError::Moved));
    }
    let lanes = lanes(taken, &range, named, gone)?;
    let mut bytes = 0_u64;
    for source in lanes.values().flatten() {
        bytes = bytes.saturating_add(source.bytes(&range, gone)?.get());
    }
    Ok(Plan {
        start: span.range.start,
        range,
        lanes,
        bytes: Bytes::new(bytes),
        now,
    })
}

/// Writes the clip `plan` says into `store`, the session's when the call came.
fn copy(session: &Session, store: &Arc<Store>, plan: &Plan, gone: &AtomicBool) -> Reply<Copied> {
    let Plan { start, range, lanes, now, .. } = plan;
    let begun = session.change_tapes(|tapes| {
        if !Arc::ptr_eq(store, tapes.captures().store()) {
            return Err(TapeError::Moved);
        }
        tapes.begin_file(&Joins::Own(None), None, *start)
    });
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
struct Taken {
    placed: Placed,
    copy: TrackCopy,
}

/// The tracks `named`, each once.
fn take_named(session: &Session, named: &[TrackRef]) -> Reply<Vec<Taken>> {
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
fn take_all(session: &Session, gone: &AtomicBool) -> Reply<Vec<Taken>> {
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
fn take(session: &Session, track: TrackRef) -> Reply<Taken> {
    let placed = find(session, track)?;
    let store = Arc::clone(session.tapes().captures().store());
    let copy = TrackCopy::of(&store, track.run, track.track).map_err(|error| unread(&error))?;
    let copy = copy.ok_or_else(|| Error::internal("the track has no definition".to_owned()))?;
    Ok(Taken { placed, copy })
}

/// What the clip takes of one track of one run.
struct Source {
    taken: Taken,
    /// The items that start before the range: those that last into it, and the last state.
    leads: Vec<PlacedItem>,
    /// How many of its items lie in the range, whole or in part. A state from before is not one of them.
    within: u64,
}

impl Source {
    fn of(taken: Taken, range: &Range<Tick>, gone: &AtomicBool) -> Reply<Self> {
        let (leads, within) = Self::found(&taken, range, gone)?;
        Ok(Self { taken, leads, within })
    }

    /// The items of `taken` that start before `range`, and how many of its items lie in it.
    fn found(taken: &Taken, range: &Range<Tick>, gone: &AtomicBool) -> Reply<(Vec<PlacedItem>, u64)> {
        let opened = Opened::new(&taken.placed)?;
        let before = Tick(range.start.0.saturating_sub(1));
        let lasts = |item: &PlacedItem| item.end > range.start;
        let last = || opened.reader.last_at(before).map_err(|error| unread(&error));
        let leads: Vec<PlacedItem> = match opened.info.kind {
            TrackKind::State => last()?.into_iter().collect(),
            TrackKind::Spans => lasting(&opened, range.start, gone)?,
            TrackKind::Series | TrackKind::Points | TrackKind::Unknown(_) => last()?.filter(lasts).into_iter().collect(),
        };
        let starting = opened.reader.count(range).map_err(|error| unread(&error))?;
        let lasting = leads.iter().filter(|item| lasts(item)).count();
        Ok((leads, starting.get().saturating_add(lasting as u64)))
    }

    /// About how many bytes its items take in a store.
    fn bytes(&self, range: &Range<Tick>, gone: &AtomicBool) -> Reply<Bytes> {
        let opened = Opened::new(&self.taken.placed)?;
        let head = self.taken.copy.item_head().get();
        let mut bytes = 0_u64;
        for item in self.items(&opened, range)? {
            go_on(gone)?;
            let payload = item.map_err(|error| unread(&error))?.payload.len();
            bytes = bytes.saturating_add(head).saturating_add(payload as u64);
        }
        Ok(Bytes::new(bytes))
    }

    /// The items it gives the clip, in order of start, read through `opened`, its track.
    fn items<'s>(&'s self, opened: &'s Opened<'_>, range: &'s Range<Tick>) -> Reply<Peekable<Items<'s>>> {
        let within = opened.reader.items(range).map_err(|error| unread(&error))?;
        let items: Items<'s> = Box::new(self.leads.iter().cloned().map(Ok).chain(within));
        Ok(items.peekable())
    }
}

/// Items of a track, in order of start.
type Items<'s> = Box<dyn Iterator<Item = Result<PlacedItem, StoreError>> + 's>;

/// The spans of the track that start before `at` and end after it.
fn lasting(opened: &Opened<'_>, at: Tick, gone: &AtomicBool) -> Reply<Vec<PlacedItem>> {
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
        lasting.push(item);
    }
    Ok(lasting)
}

/// The tracks of the clip, each with the runs it is copied from. A track that gives it nothing is left out; `named`
/// ones may give no more than the state they had.
fn lanes(taken: Vec<Taken>, range: &Range<Tick>, named: bool, gone: &AtomicBool) -> Reply<BTreeMap<TrackId, Vec<Source>>> {
    let mut lanes: BTreeMap<TrackId, Vec<Source>> = BTreeMap::new();
    let mut items = 0_u64;
    for one in taken {
        go_on(gone)?;
        let source = Source::of(one, range, gone)?;
        if source.within == 0 && (!named || source.leads.is_empty()) {
            continue;
        }
        items = items.saturating_add(source.within);
        let lane = lanes.entry(source.taken.copy.id()).or_default();
        if lane.first().is_some_and(|first| !first.taken.copy.is_like(&source.taken.copy)) {
            return Err(invalid(0, "one track holds other items in each run: name one run's track"));
        }
        lane.push(source);
    }
    if items == 0 {
        return Err(invalid(0, "no item lies in the range"));
    }
    if items > SPAN_ITEMS_MAX as u64 {
        return Err(CallError::Api(too_many(SPAN_ITEMS_MAX)));
    }
    if lanes.len() > SPAN_TRACKS_MAX {
        return Err(CallError::Api(too_many(SPAN_TRACKS_MAX)));
    }
    Ok(lanes)
}

/// Writes one track of the clip from `sources`, in order of start. An item another run holds just as well, as a clip
/// saved before does, is written once. Gives where the latest of its items ends, on the session's clock.
fn write(capture: &mut Capture, sources: &[Source], range: &Range<Tick>, gone: &AtomicBool) -> Reply<Tick> {
    let mut latest = range.start;
    let Some(first) = sources.first() else { return Ok(latest) };
    let mut writer = capture.add_copy(&first.taken.copy).map_err(|error| not_written(&error))?;
    // where one run lost its source another may have recorded, so only a track of one run keeps its gaps
    let mut gaps = if sources.len() == 1 {
        Gaps::of(first, range)
    } else {
        Gaps::default()
    };
    let opened = sources.iter().map(|source| Opened::new(&source.taken.placed)).collect::<Reply<Vec<_>>>()?;
    let heads = sources.iter().zip(&opened).map(|(source, opened)| source.items(opened, range));
    let mut heads = heads.collect::<Reply<Vec<_>>>()?;
    let mut same = Same::default();
    while let Some((run, item)) = earliest(&mut heads) {
        go_on(gone)?;
        let item = item.map_err(|error| unread(&error))?;
        if heads.len() > 1 && same.is_from_another(run, &item)? {
            continue;
        }
        gaps.write(&mut writer, item.start, range.start)?;
        let (start, end) = (on_clip(item.start, range.start), on_clip(item.end, range.start));
        let written = writer.push((start, end), item.flags, &item.payload, item.scale);
        written.map_err(|error| not_written(&error))?;
        latest = latest.max(item.end);
    }
    gaps.write(&mut writer, range.end, range.start)?;
    writer.finish().map_err(|error| not_written(&error))?;
    Ok(latest)
}

/// The item of `heads` that starts first, and which of them it came from. An error comes before any item.
fn earliest(heads: &mut [Peekable<Items<'_>>]) -> Option<(usize, Result<PlacedItem, StoreError>)> {
    let starts = heads.iter_mut().enumerate().filter_map(|(nth, head)| {
        let start = head.peek()?.as_ref().map_or(ALL_TIME.start, |item| item.start);
        Some((start, nth))
    });
    let (_, nth) = starts.min()?;
    Some((nth, heads.get_mut(nth)?.next()?))
}

/// The items written at the start the copy reached, to find one that several runs hold.
#[derive(Default)]
struct Same {
    start: Option<Tick>,
    /// The first run that gave each: by its end, flags, scale and payload.
    first: HashMap<(Tick, u32, Option<Magnitude>, Vec<u8>), usize>,
}

impl Same {
    /// Whether a run other than `run` gave `item` before. What one run holds twice is two items.
    ///
    /// # Errors
    ///
    /// [LimitError::TooMany](sw_api_types::LimitError::TooMany) past [SAME_MAX] items at one start.
    fn is_from_another(&mut self, run: usize, item: &PlacedItem) -> Reply<bool> {
        if self.start != Some(item.start) {
            self.start = Some(item.start);
            self.first.clear();
        }
        let key = (item.end, item.flags, item.scale, item.payload.clone());
        if let Some(first) = self.first.get(&key) {
            return Ok(*first != run);
        }
        if self.first.len() >= SAME_MAX {
            return Err(CallError::Api(too_many(SAME_MAX)));
        }
        self.first.insert(key, run);
        Ok(false)
    }
}

/// The session's tick `at` on the clock of a clip that starts at `start`.
fn on_clip(at: Tick, start: Tick) -> Tick {
    Tick(at.0.saturating_sub(start.0))
}

/// Where the source of a track was lost, on the session's clock, in order. A gap goes in before the first item after
/// it began.
#[derive(Default)]
struct Gaps {
    left: std::vec::IntoIter<(Tick, Option<Tick>)>,
    next: Option<(Tick, Option<Tick>)>,
}

impl Gaps {
    /// Those of `source` that reach into `range`; one without an end lasts until the source comes back.
    fn of(source: &Source, range: &Range<Tick>) -> Self {
        let on_session = |at: Tick| Tick(at.0.saturating_add(source.taken.placed.shift.0));
        let gaps = source.taken.copy.gaps().iter();
        let gaps = gaps.map(|&(from, to)| (on_session(from), to.map(|to| on_session(to).min(range.end))));
        let reaching = gaps.filter(|(from, to)| *from < range.end && to.is_none_or(|to| to > range.start));
        let mut left = reaching.collect::<Vec<_>>().into_iter();
        let next = left.next();
        Self { left, next }
    }

    /// Writes those that begin by `until`, for a clip that starts at `start`.
    fn write(&mut self, writer: &mut CopyWriter, until: Tick, start: Tick) -> Reply<()> {
        while let Some((from, to)) = self.next.filter(|(from, _)| *from <= until) {
            let written = writer.gap(on_clip(from, start), to.map(|to| on_clip(to, start)));
            written.map_err(|error| not_written(&error))?;
            self.next = self.left.next();
        }
        Ok(())
    }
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

/// The clip could not be written because of `error`.
fn not_written(error: &sw_capture::CaptureError) -> CallError<CaptureError> {
    internal(error)
}

/// An internal error that tells what `error` comes from.
fn internal(error: &dyn core::error::Error) -> CallError<CaptureError> {
    let cause = error.source().map(|cause| format!(": {cause}")).unwrap_or_default();
    Error::internal(format!("the span was not saved: {error}{cause}")).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An instant at `start` that holds `payload`.
    fn item(start: i64, payload: &[u8]) -> PlacedItem {
        PlacedItem {
            start: Tick(start),
            end: Tick(start),
            nth: 0,
            lasting: None,
            flags: 0,
            payload: payload.to_vec(),
            scale: None,
        }
    }

    #[test]
    fn an_item_two_runs_hold_is_one_and_an_item_one_run_holds_twice_is_two() {
        let mut same = Same::default();
        // the items of the first run at a start come before those of the second
        let given = [
            (0, item(1, b"a"), false),
            (0, item(1, b"a"), false),
            (1, item(1, b"a"), true),
            (1, item(1, b"b"), false),
            (1, item(2, b"a"), false),
        ];
        for (nth, (run, item, held)) in given.into_iter().enumerate() {
            let found = same.is_from_another(run, &item).expect("few items");
            assert_eq!(found, held, "item {nth}, of run {run}");
        }
    }
}

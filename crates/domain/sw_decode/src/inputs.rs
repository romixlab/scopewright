//! The items a decoder reads: those of its tracks, merged in the order of their starts, with the gaps between them.
//!
//! While the run grows, an item is read once its place is final, or once it is [LATE_MAX] old: the store lets the
//! newest items of a track move for as long as no more follow. One that comes before items read by then is told as lost,
//! since out of its turn it would mislead the decoder. So is one that came late to its track, which the store keeps beside the
//! run; where the pass is not past it yet, it is read in its place. An input that is behind holds the others back no longer
//! than that either, as it may stay silent for good.
//!
//! The output of another decoder is read otherwise: its items come in the order of their starts, but long after them, as a
//! message is written once it ended. Each is settled once it is written, so none waits to be old, and with several inputs
//! each waits for the others until the decoder before ended.

use crate::late::LatePlace;
use crate::pass::{DecodeError, decoded_at};
use crate::tracks::decoded_by;
use core::ops::Range;
use std::collections::VecDeque;
use sw_capture::eventfull_store::{EventItem, EventReads, JoinedReads, JoinedRun, LateRead, RunSnapshot, StoreError};
use sw_capture::{Captures, ClockPlace, RunId, Tick, TickSpan, TrackId};
use sw_link::{BATCH_BYTES_MAX, BATCH_MAX, WorkOwned};
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Count, Nanos};

/// How long an item waits for an earlier one, of its own input or of one that is behind.
const LATE_MAX: Nanos<i64> = Nanos::new(1_000_000_000);

/// Something of an input that waits for its turn.
struct Queued {
    start: Nanos<i64>,
    work: WorkOwned,
}

/// One input.
struct Lane {
    /// Its place in the decoder's list.
    port: u8,
    track: TrackId,
    /// The ordinal of the next item of the run itself to read.
    next: u64,
    /// Where those items ended at the last look.
    end: u64,
    /// Items that were never read, not told yet: a full memory dropped them, or they came too late.
    lost: u64,
    /// Where it is among the items that came late to the track.
    late: LatePlace,
    /// The last item read.
    last: Option<Last>,
    /// The start of the last gap told, as the run counts.
    told: Option<i64>,
    queue: VecDeque<Queued>,
    /// Bytes of the items in `queue`.
    queued: usize,
}

/// The last item of the run itself a lane read. While its place is not final, one that comes late may
/// go in before it, but behind every item with its own start.
#[derive(Clone, Copy)]
struct Last {
    /// Whether its place was final.
    is_final: bool,
    /// Its start, as the run counts.
    start: i64,
    /// How many items with that start are read.
    same: u64,
}

/// Which items of a track may be read now.
#[derive(Clone, Copy)]
struct Ready {
    /// Those of the run itself before this ordinal, whose place is final.
    stable: u64,
    /// And those that start by this session time, too old for an earlier one to come.
    ripe: Nanos<i64>,
}

impl Ready {
    /// Every item, of a run that ended.
    const ALL: Self = Self { stable: u64::MAX, ripe: Nanos::new(i64::MAX) };

    /// Whether the place of the item is final. One comes late only before such items.
    const fn is_final(self, whose: Whose) -> bool {
        match whose {
            Whose::Own(ordinal) => ordinal < self.stable,
            Whose::Late(_) => true,
        }
    }
}

/// Which item of a track one is.
#[derive(Clone, Copy)]
enum Whose {
    /// Of the run itself, by its ordinal.
    Own(u64),
    /// One that came late, by its rank among those.
    Late(u64),
}

impl Whose {
    /// That of the item at `place` of `reads`; `rank` is that of the next late one, and moves past this one.
    fn of(reads: &JoinedReads<'_>, place: u64, rank: &mut u64) -> Result<Option<Self>, StoreError> {
        if !reads.has_late() {
            return Ok(Some(Self::Own(place)));
        }
        Ok(reads.item(place)?.map(|(run, ordinal)| {
            if run == reads.run() {
                return Self::Own(ordinal);
            }
            let late = Self::Late(*rank);
            *rank = rank.saturating_add(1);
            late
        }))
    }

    /// Its rank, of one that came late.
    const fn rank(self) -> Option<u64> {
        match self {
            Self::Own(_) => None,
            Self::Late(rank) => Some(rank),
        }
    }
}

/// A track of a run still in memory.
struct LiveTrack {
    reads: JoinedReads<'static>,
    /// How many of the run's own items have their final place.
    stable: u64,
}

impl Lane {
    /// Queues what `reads` hold and is `ready`, a batch at most, with the `gaps` before each item.
    fn fill(&mut self, reads: &JoinedReads<'_>, ready: Ready, (gaps, place): (&[TickSpan], ClockPlace)) -> Result<(), DecodeError> {
        let own = reads.own();
        let end = own.end_ordinal();
        self.end = end;
        self.lost = self.lost.saturating_add(self.late.look(reads.late().map(AsRef::as_ref)));
        if self.is_full() || self.late.is_away() {
            return Ok(());
        }
        let first = own.first_ordinal().unwrap_or(end).min(end);
        self.find_place(own, first)?;
        self.lost = self.lost.saturating_add(first.saturating_sub(self.next));
        self.next = self.next.max(first);
        self.queue_ready(reads, ready, (gaps, place))
    }

    /// Queues the items of `reads` from where it stands, until one is not `ready` or the queue is full.
    fn queue_ready(&mut self, reads: &JoinedReads<'_>, ready: Ready, (gaps, place): (&[TickSpan], ClockPlace)) -> Result<(), DecodeError> {
        let places = self.ahead(reads)?;
        let mut rank = reads.split(&places)?.1.start;
        for item in reads.iter_items(places)? {
            let item = item?;
            let whose = Whose::of(reads, item.ordinal, &mut rank)?.filter(|whose| !self.has_read(*whose));
            let Some(whose) = whose else { continue };
            let start = Nanos::new(place.to_session(Tick(item.start)).0);
            if !ready.is_final(whose) && start > ready.ripe {
                break;
            }
            self.queue_gaps((item.start, start), gaps);
            self.passed(whose, item.start, ready);
            let work = work_of(self.port, item, place);
            self.queued += bytes_of(&work);
            self.queue.push_back(Queued { start, work });
            if self.is_full() {
                break;
            }
        }
        Ok(())
    }

    /// The places of `reads` from the next item to read on, a batch at most.
    fn ahead(&self, reads: &JoinedReads<'_>) -> Result<Range<u64>, StoreError> {
        let next_late = reads.place_of_late(self.late.next)?.unwrap_or(reads.end());
        let from = reads.own_place(self.next)?.min(next_late);
        Ok(from..reads.end().min(from.saturating_add(BATCH_MAX as u64)))
    }

    /// Whether the item was read before: one of the run that came since may stand before a late one of its start.
    const fn has_read(&self, whose: Whose) -> bool {
        match whose {
            Whose::Own(ordinal) => ordinal < self.next,
            Whose::Late(rank) => rank < self.late.next,
        }
    }

    /// Moves on past an item, which starts at `start` as the run counts.
    fn passed(&mut self, whose: Whose, start: i64, ready: Ready) {
        let Whose::Own(ordinal) = whose else {
            return self.late.passed(start, whose.rank());
        };
        self.late.passed(start, None);
        self.next = ordinal.saturating_add(1);
        self.last = Some(Last {
            is_final: ready.is_final(whose),
            start,
            same: self.last.filter(|last| last.start == start).map_or(1, |last| last.same.saturating_add(1)),
        });
    }

    /// Queues what is lost, and the last of the `gaps`, before an item that starts at `in_run`, as the run counts, and at
    /// `start` on the session's clock.
    fn queue_gaps(&mut self, (in_run, start): (i64, Nanos<i64>), gaps: &[TickSpan]) {
        if self.lost > 0 {
            let work = WorkOwned::Gap {
                port: self.port,
                lost: Some(Count::new(core::mem::take(&mut self.lost))),
            };
            self.queue.push_back(Queued { start, work });
        }
        let silent = gaps.iter().map(|gap| gap.start().0).filter(|at| *at <= in_run && Some(*at) > self.told).max();
        if silent.is_some() {
            self.told = silent;
            self.queue.push_back(Queued { start, work: WorkOwned::Gap { port: self.port, lost: None } });
        }
    }

    /// Whether as much is queued as one batch takes.
    fn is_full(&self) -> bool {
        self.queue.len() >= BATCH_MAX || self.queued >= BATCH_BYTES_MAX
    }

    /// Moves past the items of the run itself that came before the last one read, and counts them as lost; `first` is the first held.
    fn find_place(&mut self, reads: &EventReads<'_>, first: u64) -> Result<(), DecodeError> {
        let Some(last) = self.last.filter(|last| !last.is_final) else {
            return Ok(());
        };
        let at = reads.lower_bound(last.start)?;
        // with the items of that start dropped from memory, what is left of them does not tell the place
        if at > first || first == 0 {
            let next = at.saturating_add(last.same);
            self.lost = self.lost.saturating_add(next.saturating_sub(self.next));
            self.next = self.next.max(next);
        }
        Ok(())
    }

    /// Whether all its track holds is queued.
    fn is_read(&self) -> bool {
        self.next >= self.end && self.late.is_read()
    }
}

/// Bytes of the item in `work`.
pub(crate) fn bytes_of(work: &WorkOwned) -> usize {
    match work {
        WorkOwned::Item { item, .. } => item.len(),
        _ => 0,
    }
}

/// `item` for input `port`; a gap for one longer than an item may be.
fn work_of(port: u8, item: EventItem, place: ClockPlace) -> WorkOwned {
    let start = Nanos::new(place.to_session(Tick(item.start)).0);
    let end = Nanos::new(place.to_session(Tick(item.end)).0);
    MaxLen::new(item.payload).map_or(WorkOwned::Gap { port, lost: Some(Count::new(1)) }, |item| WorkOwned::Item {
        port,
        start,
        end,
        item,
    })
}

/// The inputs of a decoder over one run.
pub(crate) struct Inputs {
    run: RunId,
    /// Where the clock of the run sits on the session's.
    place: ClockPlace,
    lanes: Vec<Lane>,
    /// The start of the last item taken.
    taken: Nanos<i64>,
    /// The run holds what another decoder writes.
    is_decoded: bool,
    /// The run once it closed: it changes no more.
    closed: Option<JoinedRun>,
}

/// How far the inputs are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Progress {
    /// Items read.
    pub(crate) read: Count<Item, u64>,
    /// Items the tracks hold that can be read.
    pub(crate) held: Count<Item, u64>,
}

impl Inputs {
    /// The inputs `tracks` of `run`, in the order of the decoder's ports.
    pub(crate) fn of(captures: &Captures, run: RunId, tracks: &[TrackId]) -> Result<Self, DecodeError> {
        let place = decoded_at(captures, run)?;
        let lane = |(port, track): (u8, &TrackId)| Lane {
            port,
            track: *track,
            next: 0,
            end: 0,
            lost: 0,
            late: LatePlace::default(),
            last: None,
            told: None,
            queue: VecDeque::new(),
            queued: 0,
        };
        let described = captures.store().described(run)?;
        let is_decoded = tracks.iter().any(|track| described.track_by_id(*track).and_then(decoded_by).is_some());
        let lanes = (0..u8::MAX).zip(tracks).map(lane).collect();
        Ok(Self {
            run,
            place,
            lanes,
            taken: Nanos::new(i64::MIN),
            is_decoded,
            closed: None,
        })
    }

    /// The next batch, in the order of the starts: up to all the run holds at `now` while it `grows`, else to its end.
    /// Empty when nothing can be fed yet.
    pub(crate) fn next(&mut self, captures: &Captures, grows: Option<Nanos<i64>>) -> Result<Vec<WorkOwned>, DecodeError> {
        let store = captures.store();
        let live = store.snapshot()?.runs.remove(&self.run);
        if live.is_none() && self.closed.is_none() {
            self.closed = Some(store.read_joined(self.run)?);
        }
        let ripe = grows.map(|now| Nanos::new(now.get().saturating_sub(LATE_MAX.get())));
        let (filled, ripe) = if self.is_decoded {
            (ripe.map(|_| Nanos::new(i64::MAX)), ripe.map(|_| Nanos::new(i64::MIN)))
        } else {
            (ripe, ripe)
        };
        self.fill(captures, live.as_ref(), filled)?;
        let (mut batch, mut bytes) = (Vec::new(), 0);
        while batch.len() < BATCH_MAX
            && bytes < BATCH_BYTES_MAX
            && let Some(work) = self.take(ripe)
        {
            bytes += bytes_of(&work);
            batch.push(work);
        }
        Ok(batch)
    }

    /// Queues what each track holds: of the run in memory, `live`, what is final or `ripe`; of the closed one, all.
    fn fill(&mut self, captures: &Captures, live: Option<&RunSnapshot>, ripe: Option<Nanos<i64>>) -> Result<(), DecodeError> {
        let store = captures.store();
        for lane in &mut self.lanes {
            let gaps = store.gaps(self.run, lane.track);
            if let Some(track) = live.map(|run| live_track(captures, run, lane.track)).transpose()?.flatten() {
                let ready = ripe.map_or(Ready::ALL, |ripe| Ready { stable: track.stable, ripe });
                lane.fill(&track.reads, ready, (&gaps, self.place))?;
            } else if let Some(held) = &self.closed {
                lane.fill(&held.events(lane.track)?, Ready::ALL, (&gaps, self.place))?;
            }
        }
        Ok(())
    }

    /// The first of what is queued; `None` while an input may still have an earlier one: an item is `ripe`, too old
    /// to wait, up to that time.
    fn take(&mut self, ripe: Option<Nanos<i64>>) -> Option<WorkOwned> {
        let starts = self.lanes.iter().enumerate().filter_map(|(at, lane)| Some((lane.queue.front()?.start, at)));
        let (start, at) = starts.min()?;
        let holds = |lane: &Lane| lane.queue.is_empty() && (!lane.is_read() || ripe.is_some_and(|ripe| start > ripe));
        if self.lanes.iter().any(holds) {
            return None;
        }
        let lane = self.lanes.get_mut(at)?;
        let queued = lane.queue.pop_front()?;
        lane.queued -= bytes_of(&queued.work);
        if start < self.taken {
            // it came after a later item of another input was fed: out of its turn it would mislead the decoder
            return Some(WorkOwned::Gap { port: lane.port, lost: Some(Count::new(1)) });
        }
        self.taken = start;
        Some(queued.work)
    }

    /// The start of the last item taken, in session time; `i64::MIN` before the first.
    pub(crate) const fn taken(&self) -> Nanos<i64> {
        self.taken
    }

    /// Whether everything its tracks held at the last look was taken.
    pub(crate) fn is_empty(&self) -> bool {
        self.lanes.iter().all(|lane| lane.queue.is_empty() && lane.is_read())
    }

    /// How far it is read.
    pub(crate) fn progress(&self) -> Progress {
        let sum = |of: fn(&Lane) -> u64| self.lanes.iter().map(of).fold(0_u64, u64::saturating_add);
        Progress {
            read: Count::new(sum(|lane| lane.next.saturating_add(lane.late.next))),
            held: Count::new(sum(|lane| lane.end.saturating_add(lane.late.end))),
        }
    }
}

/// The `track` of the run `run` still in memory; `None` when it has no such track.
fn live_track(captures: &Captures, run: &RunSnapshot, track: TrackId) -> Result<Option<LiveTrack>, DecodeError> {
    let Some(own) = run.tracks.get(&track) else { return Ok(None) };
    let store = captures.store();
    let late = store.late(run.run, track, LateRead::Whole)?;
    Ok(Some(LiveTrack {
        reads: JoinedReads::new(run.run, own.reads(store.cache().clone())?, late),
        stable: own.stable_items(),
    }))
}

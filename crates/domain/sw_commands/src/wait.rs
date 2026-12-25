//! `capture.wait_item`: the next item that passes a filter (SCR-1).
//!
//! A wait looks at its tracks, then sleeps until the store tells that something changed, and looks at what came since.
//! It holds no session while it sleeps, so a project closes under it. An item may be written out of order, at a time
//! the wait has looked at: a look counts the items there and reads them again once there are more.

use core::future::poll_fn;
use core::ops::Range;
use futures_lite::future::or;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Weak};
use sw_api_types::{RunId, SessionTime, TrackRef};
use sw_capture::Tick;
use sw_capture::eventfull_store::{Store, StoreError, Subscription};
use sw_capture_api::{
    CaptureError, Detail, FieldOp, ItemFilterOwned, ItemViewOwned, SCAN_MAX, TrackKind, WAIT_MAX, WAITS_MAX, WaitSpecOwned, WaitedOwned,
};
use sw_reader::PlacedItem;
use sw_session_host::Clock;
use sw_session_host::calls::invalid;
use sw_session_host::host::blocking;
use sw_track_reads::{Opened, Reply, TrackHost, find, item_passes, tick, time, too_many, unread};
use wire_weaver::call::{CallError, Error};
use ww_si::units::Item;
use ww_si::{Count, Millis, Nanos};

/// Shortest time between two looks of one wait, however often its tracks grow.
const LOOK_EVERY: Millis<u32> = Millis::new(10);

/// The waits of the app.
static WAITS: Waits = Waits(AtomicUsize::new(0));

/// Waits for the item of `session` that `wait` asks for.
///
/// # Errors
///
/// [CaptureError] for a track the session does not have, or too many waits; a common error for a wait that names no track,
/// is too long or compares as a later version does, and once the session closed.
pub async fn wait_item(session: Arc<impl TrackHost + 'static>, wait: &WaitSpecOwned) -> Reply<WaitedOwned> {
    let clock = Arc::clone(session.clock());
    let asked = clock.now();
    check(wait)?;
    let _place = WAITS.enter()?;
    let mut waiting = Waiting {
        session: Arc::downgrade(&session),
        clock,
        news: None,
        deadline: later(asked, wait.at_most),
    };
    // a project closes under a wait
    drop(session);
    let mut search = Some(Search::new(wait, wait.after.unwrap_or(asked)));
    loop {
        let looked = waiting.clock.now();
        let (after, seen) = waiting.look(search.take()).await?;
        match seen {
            Seen::Item(item) => return Ok(WaitedOwned::Item(*item)),
            Seen::Ended => return Ok(WaitedOwned::Ended),
            Seen::Nothing if looked >= waiting.deadline => return Ok(WaitedOwned::TimedOut { until: after.until() }),
            Seen::Part { until } => return Ok(WaitedOwned::TimedOut { until }),
            Seen::Nothing => {}
        }
        search = Some(after);
        waiting.sleep(looked).await;
    }
}

/// Refuses a wait that names no track, is too long, or compares as a later version does.
fn check(wait: &WaitSpecOwned) -> Reply<()> {
    if wait.tracks.is_empty() {
        return Err(invalid(0, "name a track to wait on"));
    }
    if wait.at_most > WAIT_MAX {
        return Err(invalid(0, "one wait is at most 60 s: ask again after it"));
    }
    if wait.filter.field.as_ref().is_some_and(|test| matches!(test.op, FieldOp::Unknown(_))) {
        return Err(invalid(0, "a comparison of a later version"));
    }
    Ok(())
}

/// The time `by` after `at`.
fn later(at: SessionTime, by: Millis<u32>) -> SessionTime {
    let by = i64::from(by.get()).saturating_mul(1_000_000);
    SessionTime::new(Nanos::new(at.raw().saturating_add(by)))
}

/// How many waits there are at once.
struct Waits(AtomicUsize);

impl Waits {
    /// A place for one more wait, given back as it drops.
    ///
    /// # Errors
    ///
    /// [LimitError::TooMany] when [WAITS_MAX] wait.
    fn enter(&self) -> Reply<Place<'_>> {
        let more = |waits: usize| (waits < WAITS_MAX).then_some(waits + 1);
        match self.0.try_update(Ordering::AcqRel, Ordering::Acquire, more) {
            Ok(_) => Ok(Place(self)),
            Err(_full) => Err(CallError::Api(too_many(WAITS_MAX))),
        }
    }
}

/// The place of one wait among [Waits].
struct Place<'a>(&'a Waits);

impl Drop for Place<'_> {
    fn drop(&mut self) {
        self.0.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// One wait, between its looks.
struct Waiting<S> {
    session: Weak<S>,
    clock: Arc<dyn Clock>,
    /// Tells that the store changed, and which of the session's stores it is of.
    news: Option<(Weak<Store>, Subscription)>,
    deadline: SessionTime,
}

impl<S: TrackHost + 'static> Waiting<S> {
    /// Runs `search` once, off the caller's thread, and gives it back with what it saw.
    async fn look(&mut self, search: Option<Search>) -> Reply<(Search, Seen)> {
        let session = self.session.upgrade().ok_or_else(|| Error::unavailable("the session closed".to_owned()))?;
        let mut search = search.ok_or_else(|| Error::internal("a look without its search".to_owned()))?;
        self.follow(&session);
        let tasks = Arc::clone(session.tasks());
        let (clock, deadline) = (self.clock.clone(), self.deadline);
        let looked = blocking(tasks.as_ref(), "wait for an item", move || {
            let seen = search.look(&*session, &|| clock.now() >= deadline)?;
            Ok::<_, CallError<CaptureError>>((search, seen))
        });
        looked.await?
    }

    /// Follows the store `session` has now, and drops what it told before: from here on a change is news.
    fn follow(&mut self, session: &S) {
        let store = Arc::clone(session.tapes().captures().store());
        let of_now = Arc::downgrade(&store);
        if self.news.as_ref().is_none_or(|(of, _)| !of.ptr_eq(&of_now)) {
            self.news = Some((of_now, store.subscribe()));
        }
        if let Some((_, news)) = &mut self.news {
            news.take();
        }
    }

    /// Sleeps until the store changed, and at least [LOOK_EVERY] after `looked`, but not past the deadline.
    async fn sleep(&mut self, looked: SessionTime) {
        let news = &mut self.news;
        let changed = poll_fn(|cx| match news {
            Some((_, news)) => news.poll_changed(cx).map(|_| ()),
            None => core::task::Poll::Ready(()),
        });
        or(changed, self.clock.sleep_until(self.deadline)).await;
        let next = later(looked, LOOK_EVERY).min(self.deadline);
        if self.clock.now() < next {
            self.clock.sleep_until(next).await;
        }
    }
}

/// What a look saw.
enum Seen {
    Item(Box<ItemViewOwned>),
    /// None passes, and no track is recorded any more.
    Ended,
    Nothing,
    /// The time was over before each item was looked at: only those that start before `until` were, and none passes.
    Part {
        until: SessionTime,
    },
}

/// What a look at the items of one track came to.
enum Looked {
    /// The first item that passes, and when it starts.
    Item(Tick, Box<ItemViewOwned>),
    Nothing,
    /// The time was over: the next wait goes on from this time, later than where this one began.
    Part(Tick),
}

/// The items a wait still has to look at.
struct Search {
    filter: ItemFilterOwned,
    detail: Detail,
    /// Each track once, in the order named.
    tracks: Vec<Named>,
}

/// One track of a wait.
struct Named {
    track: TrackRef,
    /// The items that start before this do not count.
    after: Tick,
    /// Before this only a late item can still come.
    settled: Tick,
    /// Each item that started before this at the last look was looked at.
    from: Tick,
    /// How many late items there were from `after` to `settled`.
    late: Count<Item, u64>,
    /// How many items there were from `settled` to `from`.
    unsettled: Count<Item, u64>,
    /// Where the next wait goes on.
    until: Tick,
    /// It was recorded still at the last look.
    open: bool,
}

impl Named {
    fn new(track: TrackRef, after: Tick) -> Self {
        Self {
            track,
            after,
            settled: after,
            from: after,
            late: Count::new(0),
            unsettled: Count::new(0),
            until: after,
            open: true,
        }
    }

    /// The first item of `opened`, its track, that passes `test`, starts before `end` and was not looked at. Goes on
    /// after the last item when there is none.
    fn look(&mut self, opened: &Opened<'_>, end: Tick, test: Test<'_>) -> Reply<Looked> {
        let part = self.after..self.part_end(opened).map_err(|error| unread(&error))?;
        let found = self.first_new(opened, end, test, &part)?;
        match found {
            Looked::Item(..) => {}
            Looked::Nothing => self.go_on(opened).map_err(|error| unread(&error))?,
            Looked::Part(until) => self.until = until,
        }
        Ok(found)
    }

    /// The latest time a next wait may go on from: before it no item can come any more but a late one.
    fn part_end(&self, opened: &Opened<'_>) -> Result<Tick, StoreError> {
        if opened.info.kind == TrackKind::State {
            return Ok(Tick(i64::MAX));
        }
        Ok(opened.reader.last_final()?.unwrap_or(self.after))
    }

    /// The first item that passes `test`, starts before `end` and was not looked at: the late ones first.
    fn first_new(&self, opened: &Opened<'_>, end: Tick, test: Test<'_>, part: &Range<Tick>) -> Reply<Looked> {
        if opened.reader.count_late(&(self.after..self.settled)) > self.late {
            let late = self.after..self.settled.min(end);
            match first_of(opened, opened.reader.late_items(&late), test, part)? {
                Looked::Nothing => {}
                found => return Ok(found),
            }
        }
        let unsettled = opened.reader.count(&(self.settled..self.from)).map_err(|error| unread(&error))?;
        let from = if unsettled > self.unsettled { self.settled } else { self.from };
        if from >= end {
            return Ok(Looked::Nothing);
        }
        let items = opened.reader.items(&(from..end)).map_err(|error| unread(&error))?;
        first_of(opened, items, test, part)
    }

    /// Goes on after the last item of `opened`.
    fn go_on(&mut self, opened: &Opened<'_>) -> Result<(), StoreError> {
        if let Some(last) = opened.reader.last_at(Tick(i64::MAX))? {
            // the next one may start with the last one, or right after it
            self.from = self.from.max(last.start);
        }
        if let Some(settled) = opened.reader.last_final()? {
            self.settled = self.settled.max(settled).min(self.from);
        }
        self.late = opened.reader.count_late(&(self.after..self.settled));
        self.unsettled = opened.reader.count(&(self.settled..self.from))?;
        // no state is ever final: a next wait that began at the first one would read each again
        self.until = if opened.info.kind == TrackKind::State {
            self.from
        } else {
            self.settled
        };
        Ok(())
    }
}

impl Search {
    fn new(wait: &WaitSpecOwned, from: SessionTime) -> Self {
        let mut tracks: Vec<Named> = Vec::with_capacity(wait.tracks.len());
        for track in wait.tracks.iter() {
            if !tracks.iter().any(|named| named.track == *track) {
                tracks.push(Named::new(*track, tick(from)));
            }
        }
        Self { filter: wait.filter.clone(), detail: wait.detail, tracks }
    }

    /// Where the next wait goes on: before it each item of each track that may still grow was looked at.
    fn until(&self) -> SessionTime {
        let open = self.tracks.iter().filter(|named| named.open).map(|named| time(named.until)).min();
        // a wait whose tracks all ended has ended itself
        open.unwrap_or_else(|| SessionTime::new(Nanos::new(i64::MAX)))
    }

    /// Looks at what each track holds now, until `is_over`. Of two items that start at once, the one of the track named
    /// first counts.
    fn look(&mut self, session: &impl TrackHost, is_over: &dyn Fn() -> bool) -> Reply<Seen> {
        let mut first: Option<(Tick, Box<ItemViewOwned>)> = None;
        // the items of a track from here on are not looked at, so none there is the first for sure
        let mut part: Option<Tick> = None;
        for named in &mut self.tracks {
            // told before its items are read: what comes after them is news
            let ended = has_ended(session, named.track.run);
            let placed = find(session, named.track)?;
            let opened = Opened::new(&placed)?;
            named.open = opened.info.open && !ended;
            let end = first.as_ref().map(|(start, _)| *start).into_iter().chain(part).min().unwrap_or(Tick(i64::MAX));
            let test = Test { filter: &self.filter, detail: self.detail, is_over };
            match named.look(&opened, end, test)? {
                Looked::Item(start, item) => first = Some((start, item)),
                Looked::Nothing => {}
                Looked::Part(at) => part = Some(at),
            }
        }
        Ok(self.seen(first, part))
    }

    /// What a look came to that found the item `first`, and looked at a track only before `part`.
    fn seen(&self, first: Option<(Tick, Box<ItemViewOwned>)>, part: Option<Tick>) -> Seen {
        match (first, part) {
            (Some((start, item)), part) if part.is_none_or(|at| start < at) => Seen::Item(item),
            // a track that is recorded may still get an item before that
            (_, Some(at)) => Seen::Part { until: self.until().min(time(at)) },
            _ if self.tracks.iter().any(|named| named.open) => Seen::Nothing,
            _ => Seen::Ended,
        }
    }
}

/// Whether the recording of `run` ended. Its writer stays open after that until the project is saved, but takes no item.
fn has_ended(session: &impl TrackHost, run: RunId) -> bool {
    session.tapes().run(run).is_some_and(|(_, run)| run.end().is_some())
}

/// Which item a wait takes, and how it answers it.
#[derive(Clone, Copy)]
struct Test<'a> {
    filter: &'a ItemFilterOwned,
    detail: Detail,
    /// Whether the time of the wait is over.
    is_over: &'a dyn Fn() -> bool,
}

/// The first of `items`, of the track `opened`, that passes `test`. When the time is over it ends after [SCAN_MAX] of
/// them, and only where the next wait gets further than this one: `part` is where this one began, and the latest time
/// the next may go on from.
fn first_of(
    opened: &Opened<'_>,
    items: impl Iterator<Item = Result<PlacedItem, StoreError>>,
    test: Test<'_>,
    part: &Range<Tick>,
) -> Reply<Looked> {
    for (nth, item) in items.enumerate() {
        let item = item.map_err(|error| unread(&error))?;
        let until = item.start.min(part.end);
        if nth > 0 && nth % SCAN_MAX == 0 && until > part.start && (test.is_over)() {
            return Ok(Looked::Part(until));
        }
        let value = opened.decoder.decode(&item);
        if item_passes(test.filter, &value) {
            return Ok(Looked::Item(item.start, Box::new(opened.view(&item, &value, test.detail).0)));
        }
    }
    Ok(Looked::Nothing)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_capture::Ticks;
    use sw_track_reads::Placed;
    use sw_track_reads::fixtures::{placed, placed_apart};
    use ww_api::prelude::MaxLen;

    #[test]
    fn a_wait_past_the_most_is_refused_until_one_ends() {
        let waits = Waits(AtomicUsize::new(0));
        let mut places: Vec<_> = (0..WAITS_MAX).map(|_| waits.enter().expect("a place is left")).collect();
        let refused = waits.enter().err();
        assert!(
            matches!(&refused, Some(CallError::Api(error)) if *error == too_many(WAITS_MAX)),
            "one more has no place: {refused:?}"
        );
        places.pop();
        assert!(waits.enter().is_ok(), "a wait that ended gave its place back");
    }

    /// Looks at the items of `placed` from `after` on for one that no item is; also where the next wait goes on.
    fn looked(placed: &Placed, after: Tick, is_over: bool) -> (Looked, Tick) {
        let opened = Opened::new(placed).expect("readable");
        let filter = ItemFilterOwned {
            text: Some(MaxLen::new("no item says this".to_owned()).expect("a short text")),
            types: MaxLen::new(Vec::new()).expect("empty"),
            field: None,
        };
        let test = Test { filter: &filter, detail: Detail::Line, is_over: &|| is_over };
        let mut named = Named::new(opened.info.track, after);
        let found = named.look(&opened, Tick(i64::MAX), test).expect("readable");
        (found, named.until)
    }

    #[test]
    fn a_wait_whose_time_is_over_says_how_far_it_got_and_the_next_one_goes_on() {
        let placed = placed(SCAN_MAX + 1);
        let last = Tick(SCAN_MAX as i64);
        let (found, until) = looked(&placed, Tick(0), true);
        assert!(matches!(found, Looked::Part(at) if at == last), "each before the last was looked at");
        assert_eq!(until, last, "the next wait does not look at them again, also while the track is recorded");
        assert!(matches!(looked(&placed, last, true).0, Looked::Nothing), "it looks at the last one");
        assert!(matches!(looked(&placed, Tick(0), false).0, Looked::Nothing), "a wait with time looks at all");
    }

    #[test]
    fn a_wait_that_would_get_no_further_looks_at_all() {
        let at_once = placed_apart(SCAN_MAX + 1, Ticks(0));
        assert!(
            matches!(looked(&at_once, Tick(0), true).0, Looked::Nothing),
            "a next wait would begin at the same time"
        );
    }
}

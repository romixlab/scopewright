//! `capture.wait_item`: the next item that passes a filter (SCR-1).
//!
//! A wait looks at its tracks, then sleeps until the store tells that something changed, and looks at what came since.
//! It holds no session while it sleeps, so a project closes under it.

use crate::Clock;
use crate::calls::invalid;
use crate::host::blocking;
use crate::process::Process;
use crate::read::{Opened, find, item_passes, tick, time, unread};
use crate::record::too_many;
use crate::state::Session;
use core::future::poll_fn;
use core::ops::Range;
use futures_lite::future::or;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Weak};
use sw_api_types::{RunId, SessionTime, TrackRef};
use sw_capture::Tick;
use sw_capture::eventfull_store::Subscription;
use sw_capture_api::{
    CaptureError, Detail, FieldOp, ItemFilterOwned, ItemViewOwned, SCAN_MAX, WAIT_MAX, WAITS_MAX, WaitSpecOwned, WaitedOwned,
};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_si::{Millis, Nanos};

/// Shortest time between two looks of one wait, however often its tracks grow.
const LOOK_EVERY: Millis<u32> = Millis::new(10);

/// The waits of the app.
static WAITS: Waits = Waits(AtomicUsize::new(0));

/// What these commands answer.
type Reply<T> = Result<T, CallError<CaptureError>>;

/// Waits for the item `wait` asks for.
pub(crate) async fn item(process: &Arc<Process>, cx: &CallContext, wait: &WaitSpecOwned) -> Reply<WaitedOwned> {
    let asked = process.clock.now();
    check(wait)?;
    let _place = WAITS.enter()?;
    let mut waiting = Waiting {
        session: Arc::downgrade(&process.session(cx)),
        clock: process.clock.clone(),
        news: None,
        deadline: later(asked, wait.at_most),
    };
    let mut search = Some(Search::new(wait, wait.after.unwrap_or(asked)));
    loop {
        let looked = waiting.clock.now();
        let (after, seen) = waiting.look(search.take()).await?;
        match seen {
            Seen::Item(item) => return Ok(WaitedOwned::Item(*item)),
            Seen::Ended => return Ok(WaitedOwned::Ended),
            Seen::Nothing if looked >= waiting.deadline => return Ok(WaitedOwned::TimedOut { until: after.until() }),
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
struct Waiting {
    session: Weak<Session>,
    clock: Arc<dyn Clock>,
    /// Tells that the store changed, and which of the session's stores it is of.
    news: Option<(u64, Subscription)>,
    deadline: SessionTime,
}

impl Waiting {
    /// Runs `search` once, off the caller's thread, and gives it back with what it saw.
    async fn look(&mut self, search: Option<Search>) -> Reply<(Search, Seen)> {
        let session = self.session.upgrade().ok_or_else(|| Error::unavailable("the session closed".to_owned()))?;
        let mut search = search.ok_or_else(|| Error::internal("a look without its search".to_owned()))?;
        self.follow(&session);
        let tasks = session.tasks.clone();
        let looked = blocking(tasks.as_ref(), "wait for an item", move || {
            let seen = search.look(&session)?;
            Ok::<_, CallError<CaptureError>>((search, seen))
        });
        looked.await?
    }

    /// Follows the store `session` has now, and drops what it told before: from here on a change is news.
    fn follow(&mut self, session: &Session) {
        let store = session.stores.load(Ordering::Acquire);
        if self.news.as_ref().is_none_or(|(of, _)| *of != store) {
            self.news = Some((store, session.tapes().captures().store().subscribe()));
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
    /// Each of its items that starts before this was looked at.
    from: SessionTime,
    /// It was recorded still at the last look.
    open: bool,
}

impl Search {
    fn new(wait: &WaitSpecOwned, from: SessionTime) -> Self {
        let mut tracks: Vec<Named> = Vec::with_capacity(wait.tracks.len());
        for track in wait.tracks.iter() {
            if !tracks.iter().any(|named| named.track == *track) {
                tracks.push(Named { track: *track, from, open: true });
            }
        }
        Self { filter: wait.filter.clone(), detail: wait.detail, tracks }
    }

    /// The time before which each item of each track that may still grow was looked at.
    fn until(&self) -> SessionTime {
        let open = self.tracks.iter().filter(|named| named.open).map(|named| named.from).min();
        // a wait whose tracks all ended has ended itself
        open.unwrap_or_else(|| SessionTime::new(Nanos::new(i64::MAX)))
    }

    /// Looks at what each track holds now. Of two items that start at once, the one of the track named first counts.
    fn look(&mut self, session: &Session) -> Reply<Seen> {
        let mut first: Option<(Tick, ItemViewOwned)> = None;
        for named in &mut self.tracks {
            // told before its items are read: what comes after them is news
            let ended = has_ended(session, named.track.run);
            let placed = find(session, named.track)?;
            let opened = Opened::new(&placed)?;
            named.open = opened.info.open && !ended;
            let end = first.as_ref().map_or(Tick(i64::MAX), |(start, _)| *start);
            let found = first_in(&opened, &(tick(named.from)..end), &self.filter, self.detail)?;
            if found.is_some() {
                first = found;
                continue;
            }
            if let Some(last) = opened.reader.last_at(Tick(i64::MAX)).map_err(|error| unread(&error))? {
                // the next one may start with the last one, or right after it
                named.from = named.from.max(time(last.start));
            }
        }
        Ok(match first {
            Some((_, item)) => Seen::Item(Box::new(item)),
            None if self.tracks.iter().any(|named| named.open) => Seen::Nothing,
            None => Seen::Ended,
        })
    }
}

/// Whether the recording of `run` ended. Its writer stays open after that until the project is saved, but takes no item.
fn has_ended(session: &Session, run: RunId) -> bool {
    session.tapes().run(run).is_some_and(|(_, run)| run.end().is_some())
}

/// The first item of `opened` in `range` that passes `filter`, and when it starts.
///
/// # Errors
///
/// [LimitError::TooMany] when none of the first [SCAN_MAX] passes and there are more.
fn first_in(opened: &Opened<'_>, range: &Range<Tick>, filter: &ItemFilterOwned, detail: Detail) -> Reply<Option<(Tick, ItemViewOwned)>> {
    if range.is_empty() {
        return Ok(None);
    }
    let items = opened.reader.items(range).map_err(|error| unread(&error))?;
    for (nth, item) in items.enumerate() {
        if nth >= SCAN_MAX {
            return Err(CallError::Api(too_many(SCAN_MAX)));
        }
        let item = item.map_err(|error| unread(&error))?;
        let value = opened.decoder.decode(&item);
        if item_passes(filter, &value) {
            return Ok(Some((item.start, opened.view(&item, &value, detail).0)));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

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
}

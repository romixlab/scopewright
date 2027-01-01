//! The change feed: the streams of `session.history.changes` over the session's log of changes (AI-10).

use crate::Clock;
use crate::calls::invalid_argument;
use crate::latest::{Latest, Watchers};
use crate::lock::locked;
use futures_lite::{Stream, StreamExt, stream};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, ready};
use sw_api_types::{SessionId, SessionTime};
use sw_session::{Changes, Position, Reading};
use sw_session_api::{Change, ChangeKind, Revision};
use wire_weaver::call::{BoxFuture, Error, ItemStream, item_stream};
use wire_weaver::stream::{Cursor, Positioned, Run, Session};
use ww_api::ww_error::{CommonErrorOwned, DetailOwned};

/// Most readers of agents, scripts and tools that follow the changes at once; one more replaces the oldest of them, which
/// resumes from its cursor.
pub const CHANGE_READERS_MAX: usize = 16;

/// Most readers of persons, such as the panels of their windows, that follow the changes at once: as many as a layout has
/// widgets. One more is refused, and a panel then reads its area each second.
pub const PERSON_READERS_MAX: usize = 256;

/// Whose a reader of the changes is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReaderOf {
    /// A person's. No other reader ends it.
    Person,
    /// An agent's, a script's or a tool's.
    Other,
}

/// Who follows the changes: no reader takes the place of a person's.
#[derive(Default)]
struct Readers {
    persons: Watchers<(), PERSON_READERS_MAX>,
    others: Watchers<(), CHANGE_READERS_MAX>,
}

impl Readers {
    /// A new reader of `of`; `None` where the persons have no place left.
    fn watch(&mut self, of: ReaderOf) -> Option<Latest<()>> {
        match of {
            ReaderOf::Person => self.persons.watch_beside(()),
            ReaderOf::Other => Some(self.others.watch(())),
        }
    }

    /// Tells all of them that the log changed.
    fn publish(&mut self) {
        self.persons.publish(&());
        self.others.publish(&());
    }
}

/// What changed in the session, and who follows it.
pub struct Feed {
    log: Arc<Mutex<Changes>>,
    readers: Mutex<Readers>,
    clock: Arc<dyn Clock>,
    /// The session that changes, in each revision.
    session: SessionId,
    /// The number of the positions on the wire: another process numbers its own anew, so it refuses their cursors.
    wire: u32,
}

impl Feed {
    /// The feed of `session`, in the process whose tapes are numbered from `record`.
    pub fn new(session: SessionId, clock: Arc<dyn Clock>, record: [u8; 16]) -> Self {
        let [a, b, c, d, ..] = record;
        Self {
            log: Arc::default(),
            readers: Mutex::default(),
            clock,
            session,
            wire: u32::from_le_bytes([a, b, c, d]),
        }
    }

    /// Notes that `what` changed and tells the readers. Hold no state a reader takes when it is woken.
    pub fn note(&self, what: ChangeKind) {
        let now = self.clock.now();
        locked(&self.log).note(what, now);
        // Also when the change is held: a reader then waits for its time.
        locked(&self.readers).publish();
    }

    /// Wakes the readers without a change, so a reader whose connection left the session follows it.
    pub fn wake(&self) {
        locked(&self.readers).publish();
    }

    /// The changes after `after`, or from now on, for a reader of `of`.
    ///
    /// # Errors
    ///
    /// An invalid argument for a revision of another session, or one this session has not reached. Unavailable when
    /// [PERSON_READERS_MAX] readers of persons follow already.
    pub fn changes(&self, after: Option<Revision>, of: ReaderOf) -> Result<ItemStream<Positioned<Change>>, Error> {
        let next = self.up_to_now().next();
        let start = match after {
            None => next,
            Some(after) if after.session != self.session => return Err(refused("no such session")),
            Some(after) if after.seq.get() >= next.get() => return Err(refused("no such revision")),
            Some(after) => after.seq.next(),
        };
        self.stream(of, Session::new(self.wire, start.get()), (start, start))
    }

    /// The changes from `cursor` on, those before now as backfill, for a reader of `of`.
    ///
    /// # Errors
    ///
    /// The wrong state for a cursor of another process, or one past the last change. Unavailable as for [Self::changes].
    pub fn resume(&self, cursor: Cursor, of: ReaderOf) -> Result<ItemStream<Positioned<Change>>, Error> {
        let (oldest, next) = {
            let log = self.up_to_now();
            (log.oldest(), log.next())
        };
        if cursor.session != self.wire || cursor.pos > next.get() {
            return Err(Error::common(CommonErrorOwned::WrongState { reason: DetailOwned::text("no such session") }));
        }
        let session = Session {
            session: self.wire,
            oldest: oldest.get(),
            live_from: next.get(),
            resume_from: Some(cursor.pos),
            ended: None,
        };
        self.stream(of, session, (Position::new(cursor.pos), next))
    }

    /// The log, with every append whose time is up.
    fn up_to_now(&self) -> std::sync::MutexGuard<'_, Changes> {
        let now = self.clock.now();
        let mut log = locked(&self.log);
        log.end_folds(now);
        log
    }

    /// `session`, then the changes from `start`, live from `live_from` on, for a reader of `of`.
    fn stream(
        &self,
        of: ReaderOf,
        session: Session,
        (start, live_from): (Position, Position),
    ) -> Result<ItemStream<Positioned<Change>>, Error> {
        let news = locked(&self.readers).watch(of);
        let reader = Reader {
            session: self.session,
            log: self.log.clone(),
            clock: self.clock.clone(),
            news: news.ok_or_else(|| Error::unavailable("too many windows and panels follow the changes already"))?,
            at: start,
            live_from,
            run: if start == live_from { Run::Live } else { Run::Backfill },
            fold: None,
        };
        Ok(item_stream(stream::once(Ok(Positioned::Session(session))).chain(reader)))
    }
}

/// The revision a caller gave is refused, for `reason`.
fn refused(reason: &str) -> Error {
    Error::common(invalid_argument(0, reason))
}

/// One caller's place in the log; its stream ends with the [Feed].
struct Reader {
    session: SessionId,
    log: Arc<Mutex<Changes>>,
    clock: Arc<dyn Clock>,
    /// Tells that the log changed.
    news: Latest<()>,
    at: Position,
    live_from: Position,
    run: Run,
    /// The wait for the next held appends to become a change, and its end.
    fold: Option<(SessionTime, BoxFuture<'static, ()>)>,
}

impl Reader {
    /// The item at this place, and on to the next one.
    fn take(&mut self) -> Option<Positioned<Change>> {
        if self.run == Run::Backfill && self.at == self.live_from {
            self.run = Run::Live;
            return Some(Positioned::BackfillDone);
        }
        let at = self.at;
        let (what, to) = match locked(&self.log).read(at)? {
            Reading::Change(what) => (what, at.next()),
            // One item covers all it missed in this run, so the positions have no hole a link would resume for.
            Reading::Missed { to } if self.run == Run::Backfill && self.live_from.is_before(to) => (ChangeKind::Gap, self.live_from),
            Reading::Missed { to } => (ChangeKind::Gap, to),
        };
        self.at = to;
        let rev = Revision { session: self.session, seq: to.wrapping_sub(1) };
        Some(Positioned::Item {
            pos: at.get(),
            units: at.distance(to).get(),
            t: None,
            clock_epoch: None,
            run: self.run,
            value: Change { rev, what },
        })
    }

    /// Ready once held appends became a change; pending without a wake while none are held, as [Self::news] tells then.
    fn poll_fold(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        let Some(until) = locked(&self.log).held_until() else {
            self.fold = None;
            return Poll::Pending;
        };
        let fold = match self.fold.take() {
            Some(fold) if fold.0 == until => fold,
            _ => (until, self.clock.sleep_until(until)),
        };
        let (_, sleep) = self.fold.insert(fold);
        ready!(sleep.as_mut().poll(cx));
        self.fold = None;
        // At its end, not at the clock's now: a sleep that ended early still ends the fold, so nothing spins.
        locked(&self.log).end_folds(until);
        Poll::Ready(())
    }
}

impl Stream for Reader {
    type Item = Result<Positioned<Change>, Error>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        loop {
            if let Some(item) = this.take() {
                return Poll::Ready(Some(Ok(item)));
            }
            if this.poll_fold(cx).is_ready() {
                continue;
            }
            match ready!(Pin::new(&mut this.news).poll_next(cx)) {
                Some(Ok(())) => {}
                Some(Err(error)) => return Poll::Ready(Some(Err(error))),
                None => return Poll::Ready(None),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_lite::future;
    use std::time::Duration;
    use sw_api_types::{RunId, TimeRange, TrackId, TrackRef};
    use sw_session_api::CHANGES_KEPT_MAX;
    use tokio::time::Instant;
    use ww_si::{Count, Nanos};

    /// The session clock on tokio's clock, which the tests pause.
    struct Paused(Instant);

    impl Clock for Paused {
        fn now(&self) -> SessionTime {
            let nanos = i64::try_from(self.0.elapsed().as_nanos()).expect("a short test");
            SessionTime::new(Nanos::new(nanos))
        }

        fn wall_zero(&self) -> sw_capture::Tick {
            sw_capture::Tick(0)
        }

        fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()> {
            let nanos = u64::try_from(at.raw()).expect("after the start");
            Box::pin(tokio::time::sleep_until(self.0 + Duration::from_nanos(nanos)))
        }
    }

    /// The session of [feed].
    const SESSION: SessionId = SessionId(1);
    /// The wire session of [feed].
    const WIRE: u32 = 0x0403_0201;

    fn feed() -> Feed {
        let mut record = [0; 16];
        record[..4].copy_from_slice(&[1, 2, 3, 4]);
        Feed::new(SESSION, Arc::new(Paused(Instant::now())), record)
    }

    fn rev(seq: u64) -> Revision {
        Revision { session: SESSION, seq: Position::new(seq) }
    }

    fn item(pos: u64, run: Run, what: ChangeKind) -> Positioned<Change> {
        missed(pos, 1, run, what)
    }

    /// `units` positions from `pos` on as one item.
    fn missed(pos: u64, units: u64, run: Run, what: ChangeKind) -> Positioned<Change> {
        let value = Change { rev: rev(pos + units - 1), what };
        Positioned::Item { pos, units, t: None, clock_epoch: None, run, value }
    }

    fn appended(added: u32) -> ChangeKind {
        let run = RunId { record: [0; 16], nonce: 0 };
        let zero = SessionTime::new(Nanos::new(0));
        ChangeKind::Items {
            track: TrackRef { run, track: TrackId(1) },
            range: TimeRange { start: zero, end: zero },
            added: Count::new(added),
        }
    }

    /// The items `stream` has now.
    fn ready(stream: &mut ItemStream<Positioned<Change>>) -> Vec<Positioned<Change>> {
        let mut items = Vec::new();
        while let Some(Some(item)) = future::block_on(future::poll_once(stream.next())) {
            items.push(item.expect("an item"));
        }
        items
    }

    #[tokio::test(start_paused = true)]
    async fn a_reader_gets_each_change_from_now_on_or_after_a_revision() {
        let feed = feed();
        feed.note(ChangeKind::Tapes);
        feed.note(ChangeKind::View);
        let mut fresh = feed.changes(None, ReaderOf::Other).expect("opens");
        let mut after = feed.changes(Some(rev(0)), ReaderOf::Other).expect("opens");
        feed.note(ChangeKind::Layout);
        let layout = item(2, Run::Live, ChangeKind::Layout);
        assert_eq!(ready(&mut fresh), [Positioned::Session(Session::new(WIRE, 2)), layout.clone()]);
        let view = item(1, Run::Live, ChangeKind::View);
        assert_eq!(ready(&mut after), [Positioned::Session(Session::new(WIRE, 1)), view, layout]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_resume_replays_the_kept_changes_then_goes_on_live() {
        let feed = feed();
        feed.note(ChangeKind::Tapes);
        feed.note(ChangeKind::View);
        let mut resumed = feed.resume(Cursor { session: WIRE, pos: 1 }, ReaderOf::Other).expect("resumes");
        feed.note(ChangeKind::Layout);
        let session = Session {
            session: WIRE,
            oldest: 0,
            live_from: 2,
            resume_from: Some(1),
            ended: None,
        };
        let expected = [
            Positioned::Session(session),
            item(1, Run::Backfill, ChangeKind::View),
            Positioned::BackfillDone,
            item(2, Run::Live, ChangeKind::Layout),
        ];
        assert_eq!(ready(&mut resumed), expected);
    }

    #[tokio::test(start_paused = true)]
    async fn a_resume_from_before_the_kept_changes_starts_with_a_gap() {
        let feed = feed();
        let kept = CHANGES_KEPT_MAX as u64;
        for _ in 0..kept + 10 {
            feed.note(ChangeKind::View);
        }
        let mut resumed = feed.resume(Cursor { session: WIRE, pos: 3 }, ReaderOf::Other).expect("resumes");
        let items = ready(&mut resumed);
        assert_eq!(items[1], missed(3, 7, Run::Backfill, ChangeKind::Gap));
        assert_eq!(items[2], item(10, Run::Backfill, ChangeKind::View));
        assert_eq!(items.len() as u64, kept + 3, "the session, the gap, every change kept, the end of the backfill");
        assert_eq!(items.last(), Some(&Positioned::BackfillDone));
    }

    #[tokio::test(start_paused = true)]
    async fn a_reader_left_behind_gets_a_gap_in_each_run() {
        let feed = feed();
        let kept = CHANGES_KEPT_MAX as u64;
        feed.note(ChangeKind::Tapes);
        feed.note(ChangeKind::Tapes);
        let mut resumed = feed.resume(Cursor { session: WIRE, pos: 0 }, ReaderOf::Other).expect("resumes");
        for _ in 0..kept + 3 {
            feed.note(ChangeKind::View);
        }
        let items = ready(&mut resumed);
        let expected = [
            missed(0, 2, Run::Backfill, ChangeKind::Gap),
            Positioned::BackfillDone,
            missed(2, 3, Run::Live, ChangeKind::Gap),
            item(5, Run::Live, ChangeKind::View),
        ];
        assert_eq!(items[1..5], expected);
    }

    #[tokio::test(start_paused = true)]
    async fn a_place_the_session_does_not_have_is_refused() {
        let feed = feed();
        feed.note(ChangeKind::View);
        assert!(feed.changes(Some(rev(1)), ReaderOf::Other).is_err(), "not reached yet");
        assert!(feed.changes(Some(rev(u64::MAX)), ReaderOf::Other).is_err());
        let other = Revision { session: SessionId(2), seq: Position::new(0) };
        assert!(feed.changes(Some(other), ReaderOf::Other).is_err(), "another session");
        assert!(feed.resume(Cursor { session: WIRE + 1, pos: 0 }, ReaderOf::Other).is_err(), "another process");
        assert!(feed.resume(Cursor { session: WIRE, pos: 2 }, ReaderOf::Other).is_err(), "past the last change");
        assert!(feed.resume(Cursor { session: WIRE, pos: 1 }, ReaderOf::Other).is_ok(), "at the end");
    }

    #[tokio::test(start_paused = true)]
    async fn held_appends_reach_a_waiting_reader_once_their_time_is_up() {
        let feed = feed();
        let mut reader = feed.changes(None, ReaderOf::Other).expect("opens");
        feed.note(appended(1));
        feed.note(appended(2));
        feed.note(appended(3));
        assert_eq!(ready(&mut reader)[1..], [item(0, Run::Live, appended(1))]);
        let start = Instant::now();
        let folded = reader.next().await.expect("an item").expect("a change");
        assert_eq!(folded, item(1, Run::Live, appended(5)));
        let waited = start.elapsed();
        assert!((Duration::from_millis(250)..Duration::from_millis(252)).contains(&waited), "{waited:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn the_stream_ends_with_the_session() {
        let feed = feed();
        let reader = feed.changes(None, ReaderOf::Other).expect("opens");
        feed.note(ChangeKind::View);
        drop(feed);
        assert_eq!(reader.count().await, 2, "the session and the change, then the end");
    }

    /// Whether `reader` still follows the changes, after what it has now.
    fn follows(reader: &mut ItemStream<Positioned<Change>>) -> bool {
        loop {
            match future::block_on(future::poll_once(reader.next())) {
                None => return true,
                Some(None) => return false,
                Some(Some(_)) => {}
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_readers_of_others_never_end_one_of_a_person() {
        let feed = feed();
        let mut person = feed.changes(None, ReaderOf::Person).expect("opens");
        let mut first = feed.changes(None, ReaderOf::Other).expect("opens");
        let others: Vec<_> = (0..CHANGE_READERS_MAX).map(|_| feed.changes(None, ReaderOf::Other).expect("opens")).collect();
        let resumed = feed.resume(Cursor { session: WIRE, pos: 0 }, ReaderOf::Other).expect("resumes");
        assert!(follows(&mut person));
        assert!(!follows(&mut first), "the newer ones took its place");
        drop((others, resumed));
    }

    #[tokio::test(start_paused = true)]
    async fn a_reader_of_a_person_past_the_limit_is_refused() {
        let feed = feed();
        let mut readers: Vec<_> = (0..PERSON_READERS_MAX).map(|_| feed.changes(None, ReaderOf::Person).expect("opens")).collect();
        assert!(feed.changes(None, ReaderOf::Person).is_err());
        assert!(readers.iter_mut().all(follows), "those that are open go on");
        assert!(feed.changes(None, ReaderOf::Other).is_ok(), "the others have places of their own");
        readers.pop();
        assert!(feed.changes(None, ReaderOf::Person).is_ok(), "one that closed leaves its place");
    }
}

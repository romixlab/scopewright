//! The tapes of a session: those recorded, and the bench tape the first act opens when nothing records (Q5). Each
//! tape is a run of the session's eventfull store.

use crate::who::{Doer, WhoError, WhoTrack};
use logweaver_marks::Text;
use sw_api_types::{ActViewOwned, ActorId, SessionTime, TapeId, TimeRange, TrackId};
use sw_capture::{ActorDefOwned, Capture, CaptureError, Captures};

/// Most tapes a session holds at once: as many as `session.tapes` lists.
pub const TAPES_MAX: usize = sw_session_api::TAPES_MAX;

/// How a tape began.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TapeKind {
    /// A recording started it.
    Recording,
    /// An act on hardware while nothing recorded: the tape holds the Who track, and a recording continues on it.
    Bench,
}

/// One tape of the session: a run being written.
pub struct Tape {
    kind: TapeKind,
    name: String,
    start: SessionTime,
    /// Set when its recording stops.
    end: Option<SessionTime>,
    capture: Capture,
    /// Appears with the tape's first act.
    who: Option<WhoTrack>,
}

impl core::fmt::Debug for Tape {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Tape")
            .field("id", &self.id())
            .field("kind", &self.kind)
            .field("name", &self.name)
            .field("start", &self.start)
            .field("end", &self.end)
            .field("who", &self.who)
            .finish()
    }
}

impl Tape {
    /// The tape's id: its run's.
    pub fn id(&self) -> TapeId {
        self.capture.id()
    }

    /// How it began.
    pub fn kind(&self) -> TapeKind {
        self.kind
    }

    /// Its name: "tape-2", or the one [Tapes::rename] gave.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// When it began: its recording's start, or its first act's.
    pub fn start(&self) -> SessionTime {
        self.start
    }

    /// When its recording stopped; `None` while it is written.
    pub fn end(&self) -> Option<SessionTime> {
        self.end
    }

    /// Its Who track, once it has an act.
    pub fn who(&self) -> Option<&WhoTrack> {
        self.who.as_ref()
    }
}

/// A tape could not be opened, or an act not written on it.
#[derive(Debug)]
pub enum TapeError {
    /// No such tape in the session.
    Unknown,
    /// The session holds [TAPES_MAX] tapes.
    TooMany {
        /// The most tapes allowed.
        max: usize,
    },
    /// The store refused the tape's run.
    Capture(CaptureError),
    /// The act could not be written on the Who track.
    Who(WhoError),
}

impl core::fmt::Display for TapeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            TapeError::Unknown => f.write_str("no such tape in the session"),
            TapeError::TooMany { max } => write!(f, "the session holds {max} tapes, the most it may"),
            TapeError::Capture(_) => f.write_str("the store refused the tape"),
            TapeError::Who(_) => f.write_str("the act could not be written on the Who track"),
        }
    }
}

impl core::error::Error for TapeError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            TapeError::Unknown | TapeError::TooMany { .. } => None,
            TapeError::Capture(e) => Some(e),
            TapeError::Who(e) => Some(e),
        }
    }
}

/// Where an act went: the tape, and the track of its actor's lane on that tape's Who track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActRef {
    /// The tape whose Who track holds the act.
    pub tape: TapeId,
    /// The actor's track on it.
    pub track: TrackId,
}

/// What changed of the tapes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TapesMoved {
    /// A tape came or went, or its name or end changed.
    pub tapes: bool,
    /// The recording started or stopped.
    pub recording: bool,
}

/// The tapes of one session, and the one being recorded.
pub struct Tapes {
    captures: Captures,
    /// Nonce of the next tape's run: the session's own, so two sessions in one store never meet.
    next_nonce: u64,
    tapes: Vec<Tape>,
    /// Index into `tapes` of the tape a recording or an act goes to.
    current: Option<usize>,
    /// When the running recording started.
    recording: Option<SessionTime>,
    /// Tapes opened so far, for the next one's name.
    opened: u32,
    /// Actors named in the store.
    named: std::collections::BTreeSet<ActorId>,
    moved: TapesMoved,
}

impl core::fmt::Debug for Tapes {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Tapes").field("tapes", &self.tapes).field("current", &self.current).finish()
    }
}

impl Tapes {
    /// No tapes yet; their runs go into `captures`, numbered from the session's `record`.
    pub fn new(captures: Captures, record: [u8; 16]) -> Self {
        let mut first = [0; 8];
        first.copy_from_slice(&record[..8]);
        Tapes {
            captures,
            next_nonce: u64::from_le_bytes(first),
            tapes: Vec::new(),
            current: None,
            recording: None,
            opened: 0,
            named: std::collections::BTreeSet::new(),
            moved: TapesMoved::default(),
        }
    }

    /// The store the tapes are written to.
    pub fn captures(&self) -> &Captures {
        &self.captures
    }

    /// What changed since the last call.
    pub fn take_moved(&mut self) -> TapesMoved {
        std::mem::take(&mut self.moved)
    }

    /// Starts recording at `now`: on the bench tape when acts opened one, else on a new tape. A running recording
    /// goes on.
    ///
    /// # Errors
    ///
    /// [TapeError] when a new tape is needed and the session holds [TAPES_MAX] or the store refuses it.
    pub fn start_recording(&mut self, now: SessionTime) -> Result<TapeId, TapeError> {
        let at = match self.current {
            Some(at) => at,
            None => self.open(TapeKind::Recording, now)?,
        };
        self.moved.recording |= self.recording.is_none();
        self.recording.get_or_insert(now);
        Ok(self.tape_mut(at).id())
    }

    /// Stops the recording at `now` and gives its tape; the next act opens a bench tape. `None` when nothing
    /// records.
    pub fn stop_recording(&mut self, now: SessionTime) -> Option<&Tape> {
        self.recording.take()?;
        let at = self.current.take().expect("a recording has its tape");
        self.moved = TapesMoved { tapes: true, recording: true };
        let tape = self.tape_mut(at);
        tape.end = Some(now);
        Some(tape)
    }

    /// The tape a recording runs on, and when the recording started.
    pub fn recording(&self) -> Option<(TapeId, SessionTime)> {
        let since = self.recording?;
        let at = self.current.expect("a recording has its tape");
        Some((self.tapes.get(at).expect("the current tape is in the list").id(), since))
    }

    /// Names `tape` `name`.
    ///
    /// # Errors
    ///
    /// [TapeError::Unknown] for a tape not in the session.
    pub fn rename(&mut self, tape: TapeId, name: &str) -> Result<(), TapeError> {
        let at = self.position(tape)?;
        let tape = self.tape_mut(at);
        let renamed = tape.name != name;
        name.clone_into(&mut tape.name);
        self.moved.tapes |= renamed;
        Ok(())
    }

    /// Removes `tape` from the session: its run ends and is hidden in the store, and a recording on it stops. Its
    /// bytes stay in the store until the project is compacted.
    ///
    /// # Errors
    ///
    /// [TapeError::Unknown] for a tape not in the session. [TapeError::Capture] when the store cannot end or hide
    /// the run: the tape has left the session all the same.
    pub fn remove(&mut self, tape: TapeId) -> Result<(), TapeError> {
        let at = self.position(tape)?;
        let removed = self.tapes.remove(at);
        self.moved.tapes = true;
        self.current = match self.current {
            Some(current) if current == at => {
                self.moved.recording |= self.recording.take().is_some();
                None
            }
            Some(current) if current > at => Some(current - 1),
            current => current,
        };
        // The store ends a run only once its lanes' writers are gone.
        drop(removed.who);
        removed.capture.abort("the tape was removed").map_err(TapeError::Capture)?;
        self.captures.store().delete_run(tape).map_err(|e| TapeError::Capture(e.into()))
    }

    /// Writes `act` of `doer` on the current tape's Who track, opening a bench tape when there is none.
    ///
    /// # Errors
    ///
    /// [TapeError] when a bench tape cannot be opened or the act cannot be written.
    pub fn record_act(&mut self, act: &ActViewOwned, doer: Doer<'_>) -> Result<ActRef, TapeError> {
        let _write = logweaver_marks::span!(
            "tape.record_act",
            path: str = Text::format(format_args!("{}", act.path.as_str())).as_str()
        );
        let at = match self.current {
            Some(at) => at,
            None => self.open(TapeKind::Bench, act.span.start)?,
        };
        let tape = self.tapes.get_mut(at).expect("the current tape is in the list");
        let added = tape
            .who
            .get_or_insert_with(WhoTrack::default)
            .push(&mut tape.capture, act, doer)
            .map_err(TapeError::Who)?;
        let tape_id = tape.id();
        let track = tape.who.as_ref().and_then(|who| who.lane(act.actor)).expect("the act's lane was added");
        if added && self.named.insert(act.actor) {
            let def = ActorDefOwned { id: act.actor, name: doer.name.into(), kind: doer.kind };
            // An unnamed actor still has its lane; the timeline then shows its id.
            if self.captures.define_actor(def).is_err() {
                self.named.remove(&act.actor);
            }
        }
        Ok(ActRef { tape: tape_id, track })
    }

    /// The acts of every tape that overlap `range`, of `actor` when given, the first `limit` of them by start.
    pub fn acts(&self, range: TimeRange, actor: Option<ActorId>, limit: usize) -> Vec<ActViewOwned> {
        let cache = self.captures.store().cache();
        let mut acts = Vec::new();
        for tape in &self.tapes {
            let Some(who) = &tape.who else { continue };
            acts.extend(who.acts(&tape.capture.snapshot(), cache, range, actor));
            if acts.len() >= limit {
                break;
            }
        }
        acts.truncate(limit);
        acts
    }

    /// The tapes, oldest first.
    pub fn list(&self) -> &[Tape] {
        &self.tapes
    }

    fn tape_mut(&mut self, at: usize) -> &mut Tape {
        self.tapes.get_mut(at).expect("the current tape is in the list")
    }

    fn position(&self, tape: TapeId) -> Result<usize, TapeError> {
        self.tapes.iter().position(|t| t.id() == tape).ok_or(TapeError::Unknown)
    }

    fn open(&mut self, kind: TapeKind, start: SessionTime) -> Result<usize, TapeError> {
        if self.tapes.len() >= TAPES_MAX {
            return Err(TapeError::TooMany { max: TAPES_MAX });
        }
        let capture = self.captures.begin(self.next_nonce).map_err(TapeError::Capture)?;
        self.next_nonce = self.next_nonce.wrapping_add(1);
        self.opened += 1;
        let name = format!("tape-{}", self.opened);
        self.tapes.push(Tape { kind, name, start, end: None, capture, who: None });
        self.moved.tapes = true;
        let at = self.tapes.len() - 1;
        self.current = Some(at);
        Ok(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::{ActorKind, Authority, Effects, OutcomeOwned, SessionTime};
    use ww_api::prelude::MaxLen;
    use ww_si::Nanos;

    fn act(actor: u64, at: i64) -> ActViewOwned {
        let at = SessionTime::new(Nanos::new(at));
        ActViewOwned {
            span: TimeRange { start: at, end: at },
            actor: ActorId(actor),
            approver: None,
            via: Authority::Policy,
            role: None,
            path: MaxLen::new("devices.pw0.plug.vbus_cycle".to_owned()).expect("short"),
            args: MaxLen::new(String::new()).expect("empty"),
            effects: Effects::ACTUATE,
            outcome: OutcomeOwned::Ok,
        }
    }

    fn doer(name: &str) -> Doer<'_> {
        Doer { name, kind: ActorKind::Agent }
    }

    fn all() -> TimeRange {
        TimeRange {
            start: SessionTime::new(Nanos::new(0)),
            end: SessionTime::new(Nanos::new(i64::MAX)),
        }
    }

    fn at(nanos: i64) -> SessionTime {
        SessionTime::new(Nanos::new(nanos))
    }

    fn tapes() -> Tapes {
        Tapes::new(Captures::in_memory().expect("a store in memory"), [7; 16])
    }

    #[test]
    fn the_first_act_opens_a_bench_tape_and_recording_continues_on_it() {
        let mut tapes = tapes();
        let first = tapes.record_act(&act(1, 10), doer("one")).expect("a bench tape opens");
        assert_eq!(tapes.list().len(), 1);
        assert_eq!(tapes.list()[0].kind(), TapeKind::Bench);
        assert_eq!(
            tapes.start_recording(at(15)).expect("recording"),
            first.tape,
            "recording continues on the bench tape"
        );
        let second = tapes.record_act(&act(2, 20), doer("two")).expect("on the same tape");
        assert_eq!(second.tape, first.tape);
        assert_ne!(second.track, first.track, "each actor has a lane of its own");
        assert!(tapes.stop_recording(at(25)).is_some());
        let third = tapes.record_act(&act(1, 30), doer("one")).expect("a new bench tape");
        assert_ne!(third.tape, first.tape);
        assert_eq!(tapes.acts(all(), Some(ActorId(1)), 10).len(), 2);
        assert_eq!(tapes.acts(all(), None, 2).len(), 2, "the limit holds across tapes");
    }

    #[test]
    fn a_recording_tape_has_no_who_track_until_its_first_act() {
        let mut tapes = tapes();
        tapes.start_recording(at(5)).expect("a tape");
        assert!(tapes.list()[0].who().is_none());
        tapes.record_act(&act(1, 10), doer("one")).expect("recorded");
        assert_eq!(tapes.list()[0].who().map(WhoTrack::len), Some(1));
    }

    #[test]
    fn acts_read_back_from_the_store_in_order_of_start_within_the_range() {
        let mut tapes = tapes();
        // answered out of order: the later call's answer came first
        for (actor, at) in [(1, 30), (2, 20), (1, 10), (2, 40)] {
            tapes.record_act(&act(actor, at), doer(if actor == 1 { "one" } else { "two" })).expect("recorded");
        }
        let starts = |acts: Vec<ActViewOwned>| acts.iter().map(|act| act.span.start.raw()).collect::<Vec<_>>();
        assert_eq!(starts(tapes.acts(all(), None, 10)), [10, 20, 30, 40]);
        let middle = TimeRange {
            start: SessionTime::new(Nanos::new(15)),
            end: SessionTime::new(Nanos::new(31)),
        };
        assert_eq!(starts(tapes.acts(middle, None, 10)), [20, 30]);
        assert_eq!(starts(tapes.acts(all(), Some(ActorId(2)), 10)), [20, 40]);
        assert_eq!(tapes.acts(all(), None, 10)[0], act(1, 10), "the act reads back whole");
    }

    #[test]
    fn an_act_is_stored_as_the_items_type_on_its_stable_wire_line_and_reads_back() {
        use sw_api_types::eventfull_core::ItemsOwned;
        use sw_items::act::{ACT_PATH, WHO_LABEL};

        let mut tapes = tapes();
        tapes.record_act(&act(1, 10), doer("one")).expect("recorded");
        let run = tapes.tapes[0].capture.id();
        let described = tapes.captures.store().described(run).expect("the run is described");
        let who = described.tracks.values().find(|def| def.label == WHO_LABEL).expect("the Who track is described");
        let ItemsOwned::ShrinkWrap(ty) = &who.items else {
            panic!("the Who track holds typed items: {:?}", who.items)
        };
        assert_eq!(ty.path, ACT_PATH);
        assert_eq!(ty.krate, sw_items::ITEMS_VERSION.make_owned(), "the crate is named with its own version");
        assert_eq!(ty.wire, Some(sw_items::WIRE), "the track states the items' wire line");
        assert!(!sw_items::WIRE.is_design_line(), "a stored type is on a stable line");
        assert_eq!(tapes.acts(all(), None, 10), [act(1, 10)], "the act reads back whole");
    }

    #[test]
    fn a_tape_is_named_in_order_and_spans_its_recording() {
        let mut tapes = tapes();
        tapes.record_act(&act(1, 10), doer("one")).expect("a bench tape");
        tapes.start_recording(at(20)).expect("recording");
        assert_eq!(tapes.recording().map(|(_, since)| since), Some(at(20)), "the recording starts at its own time");
        let stopped = tapes.stop_recording(at(30)).expect("it recorded");
        assert_eq!((stopped.name(), stopped.start(), stopped.end()), ("tape-1", at(10), Some(at(30))));
        assert!(tapes.stop_recording(at(40)).is_none(), "nothing records any more");
        let second = tapes.start_recording(at(50)).expect("a new tape");
        tapes.rename(second, "plug test").expect("a tape of the session");
        let names: Vec<&str> = tapes.list().iter().map(Tape::name).collect();
        assert_eq!(names, ["tape-1", "plug test"]);
    }

    #[test]
    fn a_removed_tape_leaves_the_session_and_its_acts_go_with_it() {
        let mut tapes = tapes();
        let first = tapes.record_act(&act(1, 10), doer("one")).expect("a bench tape").tape;
        tapes.start_recording(at(20)).expect("recording");
        tapes.remove(first).expect("removed");
        assert!(tapes.list().is_empty());
        assert!(tapes.recording().is_none(), "the recording on it stopped");
        assert!(tapes.acts(all(), None, 10).is_empty());
        assert!(matches!(tapes.remove(first), Err(TapeError::Unknown)));
        let next = tapes.record_act(&act(1, 30), doer("one")).expect("a new bench tape");
        assert_ne!(next.tape, first);
        assert_eq!(tapes.list()[0].name(), "tape-2", "a name is not given twice");
    }

    #[test]
    fn each_actor_is_named_in_the_store_once() {
        let mut tapes = tapes();
        tapes.record_act(&act(1, 10), doer("one")).expect("recorded");
        tapes.record_act(&act(1, 20), doer("one")).expect("recorded");
        let state = tapes.captures().store().project().state();
        let names: Vec<&str> = state.actors.values().map(|actor| actor.name.as_str()).collect();
        assert_eq!(names, ["one"]);
    }
}

//! The tapes of a session: those recorded, and the bench tape the first act opens when nothing records (Q5). Each
//! tape is a run of the session's eventfull store.

use crate::who::{Doer, WhoError, WhoTrack};
use sw_api_types::{ActViewOwned, ActorId, TapeId, TimeRange, TrackId};
use sw_capture::{ActorDefOwned, Capture, CaptureError, Captures};

/// Most tapes a session holds at once.
pub const TAPES_MAX: usize = 256;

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
    capture: Capture,
    /// Appears with the tape's first act.
    who: Option<WhoTrack>,
}

impl core::fmt::Debug for Tape {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Tape")
            .field("id", &self.id())
            .field("kind", &self.kind)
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

    /// Its Who track, once it has an act.
    pub fn who(&self) -> Option<&WhoTrack> {
        self.who.as_ref()
    }
}

/// A tape could not be opened, or an act not written on it.
#[derive(Debug)]
pub enum TapeError {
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
            TapeError::TooMany { max } => write!(f, "the session holds {max} tapes, the most it may"),
            TapeError::Capture(_) => f.write_str("the store refused the tape"),
            TapeError::Who(_) => f.write_str("the act could not be written on the Who track"),
        }
    }
}

impl core::error::Error for TapeError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            TapeError::TooMany { .. } => None,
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

/// The tapes of one session, and the one being recorded.
pub struct Tapes {
    captures: Captures,
    /// Nonce of the next tape's run: the session's own, so two sessions in one store never meet.
    next_nonce: u64,
    tapes: Vec<Tape>,
    /// Index into `tapes` of the tape a recording or an act goes to.
    current: Option<usize>,
    recording: bool,
    /// Actors named in the store.
    named: std::collections::BTreeSet<ActorId>,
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
            recording: false,
            named: std::collections::BTreeSet::new(),
        }
    }

    /// The store the tapes are written to.
    pub fn captures(&self) -> &Captures {
        &self.captures
    }

    /// Starts recording: on the bench tape when acts opened one, else on a new tape.
    ///
    /// # Errors
    ///
    /// [TapeError] when a new tape is needed and the session holds [TAPES_MAX] or the store refuses it.
    pub fn start_recording(&mut self) -> Result<TapeId, TapeError> {
        let at = match self.current {
            Some(at) => at,
            None => self.open(TapeKind::Recording)?,
        };
        self.recording = true;
        Ok(self.tape_mut(at).id())
    }

    /// Stops recording: the next act opens a bench tape.
    pub fn stop_recording(&mut self) {
        self.recording = false;
        self.current = None;
    }

    /// Whether a recording runs.
    pub fn recording(&self) -> bool {
        self.recording
    }

    /// Writes `act` of `doer` on the current tape's Who track, opening a bench tape when there is none.
    ///
    /// # Errors
    ///
    /// [TapeError] when a bench tape cannot be opened or the act cannot be written.
    pub fn record_act(&mut self, act: &ActViewOwned, doer: Doer<'_>) -> Result<ActRef, TapeError> {
        let at = match self.current {
            Some(at) => at,
            None => self.open(TapeKind::Bench)?,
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

    fn open(&mut self, kind: TapeKind) -> Result<usize, TapeError> {
        if self.tapes.len() >= TAPES_MAX {
            return Err(TapeError::TooMany { max: TAPES_MAX });
        }
        let capture = self.captures.begin(self.next_nonce).map_err(TapeError::Capture)?;
        self.next_nonce = self.next_nonce.wrapping_add(1);
        self.tapes.push(Tape { kind, capture, who: None });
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
            path: MaxLen::new("devices.PW-1.plug.vbus_cycle".to_owned()).expect("short"),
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

    fn tapes() -> Tapes {
        Tapes::new(Captures::in_memory().expect("a store in memory"), [7; 16])
    }

    #[test]
    fn the_first_act_opens_a_bench_tape_and_recording_continues_on_it() {
        let mut tapes = tapes();
        let first = tapes.record_act(&act(1, 10), doer("one")).expect("a bench tape opens");
        assert_eq!(tapes.list().len(), 1);
        assert_eq!(tapes.list()[0].kind(), TapeKind::Bench);
        assert_eq!(tapes.start_recording().expect("recording"), first.tape, "recording continues on the bench tape");
        let second = tapes.record_act(&act(2, 20), doer("two")).expect("on the same tape");
        assert_eq!(second.tape, first.tape);
        assert_ne!(second.track, first.track, "each actor has a lane of its own");
        tapes.stop_recording();
        let third = tapes.record_act(&act(1, 30), doer("one")).expect("a new bench tape");
        assert_ne!(third.tape, first.tape);
        assert_eq!(tapes.acts(all(), Some(ActorId(1)), 10).len(), 2);
        assert_eq!(tapes.acts(all(), None, 2).len(), 2, "the limit holds across tapes");
    }

    #[test]
    fn a_recording_tape_has_no_who_track_until_its_first_act() {
        let mut tapes = tapes();
        tapes.start_recording().expect("a tape");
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
    fn each_actor_is_named_in_the_store_once() {
        let mut tapes = tapes();
        tapes.record_act(&act(1, 10), doer("one")).expect("recorded");
        tapes.record_act(&act(1, 20), doer("one")).expect("recorded");
        let state = tapes.captures().store().project().state();
        let names: Vec<&str> = state.actors.values().map(|actor| actor.name.as_str()).collect();
        assert_eq!(names, ["one"]);
    }
}

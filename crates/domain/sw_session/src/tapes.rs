//! The tapes of a session: those recorded, and the bench tape the first act opens when nothing records (Q5).

use crate::who::WhoTrack;
use sw_api_types::{ActViewOwned, ActorId, TapeId, TimeRange};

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

/// One tape of the session.
#[derive(Debug)]
pub struct Tape {
    id: TapeId,
    kind: TapeKind,
    /// Appears with the tape's first act.
    who: Option<WhoTrack>,
}

impl Tape {
    /// The tape's id.
    pub fn id(&self) -> TapeId {
        self.id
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

/// A tape could not be opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TapeError {
    /// The session holds [TAPES_MAX] tapes.
    TooMany {
        /// The most tapes allowed.
        max: usize,
    },
}

impl core::fmt::Display for TapeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            TapeError::TooMany { max } => write!(f, "the session holds {max} tapes, the most it may"),
        }
    }
}

impl core::error::Error for TapeError {}

/// Where an act went: the tape and its index on that tape's Who track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActRef {
    /// The tape whose Who track holds the act.
    pub tape: TapeId,
    /// The act's index on the track.
    // spirit-level: allow(exact-units-plain-number) the item index of an eventfull track, a plain u64 there
    pub index: u64,
}

/// The tapes of one session, and the one being recorded.
#[derive(Debug)]
pub struct Tapes {
    /// The session's record id, the first half of every tape id.
    record: [u8; 16],
    tapes: Vec<Tape>,
    /// Index into `tapes` of the tape a recording or an act goes to.
    current: Option<usize>,
    recording: bool,
    next_nonce: u64,
}

impl Tapes {
    /// No tapes yet; tape ids start from `record`.
    pub fn new(record: [u8; 16]) -> Self {
        Tapes {
            record,
            tapes: Vec::new(),
            current: None,
            recording: false,
            next_nonce: 1,
        }
    }

    /// Starts recording: on the bench tape when acts opened one, else on a new tape.
    ///
    /// # Errors
    ///
    /// [TapeError::TooMany] when a new tape is needed and the session holds [TAPES_MAX].
    pub fn start_recording(&mut self) -> Result<TapeId, TapeError> {
        let at = match self.current {
            Some(at) => at,
            None => self.open(TapeKind::Recording)?,
        };
        self.recording = true;
        Ok(self.tape_mut(at).id)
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

    /// Writes `act` on the current tape's Who track, opening a bench tape when there is none.
    ///
    /// # Errors
    ///
    /// [TapeError::TooMany] when a bench tape is needed and the session holds [TAPES_MAX].
    pub fn record_act(&mut self, act: ActViewOwned) -> Result<ActRef, TapeError> {
        let at = match self.current {
            Some(at) => at,
            None => self.open(TapeKind::Bench)?,
        };
        let tape = self.tape_mut(at);
        let index = tape.who.get_or_insert_with(WhoTrack::default).push(act);
        Ok(ActRef { tape: tape.id, index })
    }

    /// The acts of every tape that overlap `range`, of `actor` when given, the first `limit` of them.
    pub fn acts(&self, range: TimeRange, actor: Option<ActorId>, limit: usize) -> Vec<ActViewOwned> {
        self.tapes
            .iter()
            .filter_map(|tape| tape.who.as_ref())
            .flat_map(|who| who.acts(range, actor, limit))
            .take(limit)
            .cloned()
            .collect()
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
        let id = TapeId { record: self.record, nonce: self.next_nonce };
        self.next_nonce += 1;
        self.tapes.push(Tape { id, kind, who: None });
        let at = self.tapes.len() - 1;
        self.current = Some(at);
        Ok(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::who::ACTS_MAX;
    use sw_api_types::{Authority, Effects, OutcomeOwned, SessionTime};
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

    fn all() -> TimeRange {
        TimeRange {
            start: SessionTime::new(Nanos::new(0)),
            end: SessionTime::new(Nanos::new(i64::MAX)),
        }
    }

    #[test]
    fn the_first_act_opens_a_bench_tape_and_recording_continues_on_it() {
        let mut tapes = Tapes::new([7; 16]);
        let first = tapes.record_act(act(1, 10)).expect("a bench tape opens");
        assert_eq!(tapes.list().len(), 1);
        assert_eq!(tapes.list()[0].kind(), TapeKind::Bench);
        assert_eq!(tapes.start_recording(), Ok(first.tape), "recording continues on the bench tape");
        let second = tapes.record_act(act(2, 20)).expect("on the same tape");
        assert_eq!((second.tape, second.index), (first.tape, 1));
        tapes.stop_recording();
        let third = tapes.record_act(act(1, 30)).expect("a new bench tape");
        assert_ne!(third.tape, first.tape);
        assert_eq!(tapes.acts(all(), Some(ActorId(1)), 10).len(), 2);
        assert_eq!(tapes.acts(all(), None, 2).len(), 2, "the limit holds across tapes");
    }

    #[test]
    fn a_recording_tape_has_no_who_track_until_its_first_act() {
        let mut tapes = Tapes::new([7; 16]);
        tapes.start_recording().expect("a tape");
        assert!(tapes.list()[0].who().is_none());
        tapes.record_act(act(1, 10)).expect("recorded");
        assert_eq!(tapes.list()[0].who().map(WhoTrack::len), Some(1));
    }

    #[test]
    fn a_full_who_track_drops_its_oldest_act() {
        let mut who = WhoTrack::default();
        for at in 0..=ACTS_MAX as i64 {
            who.push(act(1, at));
        }
        assert_eq!((who.len(), who.dropped()), (ACTS_MAX, 1));
        let first = who.acts(all(), None, 1).next().expect("an act");
        assert_eq!(first.span.start, SessionTime::new(Nanos::new(1)));
    }
}

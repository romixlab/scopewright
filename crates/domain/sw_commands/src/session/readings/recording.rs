//! What the recordings of an input hold, for `session.inputs`: read from the tapes and the store, and for a sound card
//! that records from the card itself.

use crate::record_needs::RecordedSession;
use std::sync::Arc;
use sw_api_types::{RunId, SessionId, SessionSpan, SessionTime, SourceRefOwned, TrackId};
use sw_capture::ClockKey;
use sw_capture::eventfull_store::Store;
use sw_devices::SoundInput;
use sw_session_api::InputRecording;
use sw_session_host::recorders::source_ref;
use ww_si::units::Item;
use ww_si::{Count, Nanos};

/// Where the recordings of an input are found.
#[derive(Clone)]
pub(super) enum Kept {
    /// On the tracks of the session's own recordings.
    Tracks,
    /// Takes of a sound card, each a run of its own; the card tells the one that runs, `None` while it is not open.
    Takes(Option<Arc<dyn SoundInput>>),
}

/// Which recording of an input runs, so what was read of one is never told of the next.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Running {
    session: SessionId,
    which: Which,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Which {
    /// The recording that writes this run.
    Run(RunId),
    /// The take of this number of a sound card.
    Take(Count<Item, u32>),
}

/// The recording that runs in `session`; `None` while none does, or a card tells none.
pub(super) fn running_in<S: RecordedSession>(session: &S, kept: &Kept) -> Option<Running> {
    let which = match kept {
        Kept::Tracks => Which::Run(session.tapes().recording()?.0.run),
        Kept::Takes(card) => Which::Take(card.as_ref()?.take()?.number),
    };
    Some(Running { session: session.id(), which })
}

/// The recording of `source` in `session`: the one that `runs`, else its last one. Reads the store.
pub(super) fn recording_of<S: RecordedSession>(session: &S, source: &SourceRefOwned, kept: &Kept, runs: bool) -> Option<InputRecording> {
    match kept {
        Kept::Tracks => on_tracks(session, source, runs),
        Kept::Takes(card) if runs => takes::running(session, source.role.0.as_str(), card.as_deref()),
        Kept::Takes(_) => takes::last(session, source.role.0.as_str()),
    }
}

/// The last recording that holds a track of `source`. One that joined a recording late counts from its start,
/// one stopped before the others ends at its own stop.
fn on_tracks<S: RecordedSession>(session: &S, source: &SourceRefOwned, records: bool) -> Option<InputRecording> {
    let (held, clock, store) = {
        let tapes = session.tapes();
        let runs = tapes.list().iter().flat_map(|tape| tape.runs());
        let held = runs.filter_map(|run| {
            let of_source = |track: &&sw_session::DeviceTrack| source_ref(&track.source.role, &track.source.stream) == *source;
            let track = run.devices().iter().find(of_source)?.id;
            Some((run.start(), run.end(), run.id(), track))
        });
        (held.collect::<Vec<_>>(), tapes.captures().session().key(), Arc::clone(tapes.captures().store()))
    };
    let number = Count::new(u32::try_from(held.len()).unwrap_or(u32::MAX));
    let (since, until, run, track) = held.into_iter().max_by_key(|(since, ..)| since.raw())?;
    let until = until.unwrap_or_else(|| session.clock().now());
    let stopped = if records { None } else { stopped_at(&store, clock, (run, track)) };
    let until = stopped.filter(|at| (since.raw()..until.raw()).contains(&at.raw())).unwrap_or(until);
    let gaps = store.gaps(run, track);
    let lost = gaps.iter().map(|gap| gap.end().0.saturating_sub(gap.start().0)).fold(0, i64::saturating_add);
    // a run of an earlier session keeps its own times, which say nothing on this one's
    let on_session = |at: &i64| (since.raw()..=until.raw()).contains(at);
    let last_gap = gaps.last().map(|gap| gap.start().0).filter(on_session);
    // what cannot be read counts as nothing: the store tells its own errors
    let stored = store.read_run(run).and_then(|run| run.track_bytes(track));
    Some(InputRecording {
        number,
        since,
        length: SessionSpan::new(until.raw().saturating_sub(since.raw())),
        stored: Count::new(stored.map_or(0, |bytes| bytes.disk.unwrap_or_else(|| bytes.ram()))),
        gaps: Count::new(u32::try_from(gaps.len()).unwrap_or(u32::MAX)),
        lost: SessionSpan::new(lost),
        last_gap: last_gap.map(|at| SessionTime::new(Nanos::new(at))),
        is_split: false,
    })
}

/// When `track` last stopped recording on `run`, on the session's `clock`: up to there the stop shows the track. `None`
/// where nothing shows it, or only a run of an earlier session does.
fn stopped_at(store: &Store, clock: ClockKey, (run, track): (RunId, TrackId)) -> Option<SessionTime> {
    let shown = store.layers(track).into_iter().filter(|layer| layer.run == run);
    let ends = shown.filter_map(|layer| layer.range.filter(|range| range.clock == clock).map(|range| range.span.end().0));
    // a stop shows its own tick too
    ends.max().map(|end| SessionTime::new(Nanos::new(end.saturating_sub(1))))
}

/// The web records no sound, so a card has no take there.
#[cfg(target_arch = "wasm32")]
mod takes {
    use crate::record_needs::RecordedSession;
    use sw_devices::SoundInput;
    use sw_session_api::InputRecording;

    pub(super) fn running<S: RecordedSession>(_session: &S, _role: &str, _card: Option<&dyn SoundInput>) -> Option<InputRecording> {
        None
    }

    pub(super) fn last<S: RecordedSession>(_session: &S, _role: &str) -> Option<InputRecording> {
        None
    }
}

/// The takes of a sound card as recordings of its input. Takes that one recording made as its card went and came back
/// (REC-19) are told as one, with the number of the last.
#[cfg(not(target_arch = "wasm32"))]
mod takes {
    use crate::record_needs::RecordedSession;
    use eventfull_audio_in::{EventOwned, Rate, StopCauseOwned, TakeOwned};
    use eventfull_audio_record::Recording;
    use std::collections::BTreeSet;
    use std::sync::Arc;
    use sw_api_types::{RunId, SessionSpan, SessionTime, TapeId};
    use sw_capture::eventfull_store::Store;
    use sw_capture::eventfull_store::describe::track_def_id;
    use sw_devices::SoundInput;
    use sw_session::RunKind;
    use sw_session_api::InputRecording;
    use sw_sound_take::Gaps;
    use ww_si::units::{Frame, Item};
    use ww_si::{Count, Nanos};

    /// How long `frames` take at `rate`.
    fn length(frames: Count<Frame, u64>, rate: Rate) -> SessionSpan {
        let span = u128::from(frames.get()) * 1_000_000_000 / u128::from(rate.get()).max(1);
        SessionSpan::new(i64::try_from(span).unwrap_or(i64::MAX))
    }

    /// `span` after `since`.
    fn after(since: SessionTime, span: SessionSpan) -> SessionTime {
        SessionTime::new(Nanos::new(since.raw().saturating_add(span.get())))
    }

    /// The recording of `card`, under `role`, that runs in `session`: with the take the card tells, or up to the last take
    /// while the card is away, `None`, or the next take has no frame yet.
    pub(super) fn running<S: RecordedSession>(session: &S, role: &str, card: Option<&dyn SoundInput>) -> Option<InputRecording> {
        let takes = Placed::of(session, role);
        let Some((card, take)) = card.and_then(|card| Some((card, card.take()?))) else {
            return takes.of_running();
        };
        // the card tells its last take until the next one begins
        if let Some(ended) = takes.takes.iter().find(|placed| placed.number == take.number) {
            return Some(takes.joined(takes.read(ended)?.recording));
        }
        let gaps = session.takes().gaps(role, take.number);
        let gaps = gaps.unwrap_or_else(|| Gaps::of(take.marks.iter().map(|mark| (mark.at, &mark.event))));
        let mut told = so_far(&take, gaps, (card.format()?.rate, session.clock().now()));
        told.is_split = session.takes().is_apart(role, take.number);
        let before = if take.length.get() == 0 { takes.before(&told) } else { None };
        Some(takes.joined(before.unwrap_or(told)))
    }

    /// `take` with its `gaps`, as it is `now`.
    fn so_far(take: &TakeOwned, gaps: Gaps, (rate, now): (Rate, SessionTime)) -> InputRecording {
        let long = length(take.length, rate);
        let since = SessionTime::new(Nanos::new(now.raw().saturating_sub(long.get())));
        InputRecording {
            number: take.number,
            since,
            length: long,
            stored: take.stored,
            gaps: gaps.count,
            lost: length(gaps.lost, rate),
            last_gap: gaps.last.map(|at| after(since, length(at, rate))),
            is_split: false,
        }
    }

    /// The last recording of the card under `role` on the project's tapes.
    pub(super) fn last<S: RecordedSession>(session: &S, role: &str) -> Option<InputRecording> {
        let takes = Placed::of(session, role);
        let last = takes.takes.iter().max_by_key(|take| take.number.get())?;
        Some(takes.joined(takes.read(last)?.recording))
    }

    /// The recording that begins with `before` and goes on with `next`, the take after the card was away: the time
    /// between them is a gap.
    fn goes_on(before: &InputRecording, next: &InputRecording) -> InputRecording {
        let went = after(before.since, before.length);
        let away = next.since.raw().saturating_sub(went.raw()).max(0);
        let end = after(next.since, next.length);
        InputRecording {
            number: next.number,
            since: before.since,
            length: SessionSpan::new(end.raw().saturating_sub(before.since.raw())),
            stored: Count::new(before.stored.get().saturating_add(next.stored.get())),
            gaps: Count::new(before.gaps.get().saturating_add(next.gaps.get()).saturating_add(1)),
            lost: SessionSpan::new(before.lost.get().saturating_add(next.lost.get()).saturating_add(away)),
            last_gap: next.last_gap.or(Some(went)),
            is_split: before.is_split || next.is_split,
        }
    }

    /// A take on a tape.
    struct Take {
        number: Count<Item, u32>,
        run: RunId,
        tape: TapeId,
        start: SessionTime,
        end: SessionTime,
    }

    /// A take as it was read.
    struct Read {
        recording: InputRecording,
        /// It ended as its card went.
        went: bool,
    }

    /// The takes of a card on the project's tapes, and the recordings they are of.
    struct Placed {
        store: Arc<Store>,
        takes: Vec<Take>,
        /// Each recording's tape, its start, and its end once it stopped.
        recordings: Vec<(TapeId, SessionTime, Option<SessionTime>)>,
    }

    impl Placed {
        /// Those of the card under `role`.
        fn of<S: RecordedSession>(session: &S, role: &str) -> Self {
            let mut files = Vec::new();
            let mut recordings = Vec::new();
            let store = {
                let tapes = session.tapes();
                let runs = tapes.list().iter().flat_map(|tape| tape.runs().iter().map(move |run| (tape.id(), run)));
                for (tape, run) in runs {
                    if run.kind() == RunKind::File {
                        files.push((tape, run.id(), run.start(), run.end().unwrap_or(run.start())));
                    } else {
                        recordings.push((tape, run.start(), run.end()));
                    }
                }
                Arc::clone(tapes.captures().store())
            };
            let takes = files.into_iter().filter_map(|(tape, run, start, end)| {
                let take = session.takes().name(&store, run).filter(|take| take.role == role)?;
                Some(Take { number: take.number, run, tape, start, end })
            });
            let takes = takes.collect();
            Self { store, takes, recordings }
        }

        /// The recording that runs, up to its last take; `None` while it has none.
        fn of_running(&self) -> Option<InputRecording> {
            let last = self.takes.iter().max_by_key(|take| take.number.get())?;
            let holds = |&(tape, start, end): &(TapeId, SessionTime, Option<SessionTime>)| {
                tape == last.tape && end.is_none() && start.raw() <= last.end.raw()
            };
            if !self.recordings.iter().any(holds) {
                return None;
            }
            Some(self.joined(self.read(last)?.recording))
        }

        /// `take` alone; `None` for one that cannot be read, which the tape that holds it tells.
        fn read(&self, take: &Take) -> Option<Read> {
            let recording = Recording::open(&self.store, take.run).ok()?;
            let rate = recording.format().rate;
            let events = recording.events(None).ok()?;
            let gaps = Gaps::of(events.iter().map(|event| (Count::new(event.from), &event.item)));
            let end = recording.segments().last().map_or(0, |last| last.first.saturating_add(last.frames.get()));
            let held = self.store.read_run(take.run).ok()?;
            let bytes = recording.tracks().all().into_iter().filter_map(|track| held.track_bytes(track).ok());
            let stored = bytes.map(|bytes| bytes.disk.unwrap_or_else(|| bytes.ram())).fold(0, u64::saturating_add);
            let went = |event: &EventOwned| matches!(event, EventOwned::Stopped { cause: StopCauseOwned::DeviceGone });
            Some(Read {
                recording: InputRecording {
                    number: take.number,
                    since: take.start,
                    length: length(Count::new(end), rate),
                    stored: Count::new(stored),
                    gaps: gaps.count,
                    lost: length(gaps.lost, rate),
                    last_gap: gaps.last.map(|at| after(take.start, length(at, rate))),
                    is_split: false,
                },
                went: events.iter().any(|event| went(&event.item)),
            })
        }

        /// The take that `next` goes on with (REC-19): the one before it, when that ended as its card went and one
        /// recording ran from there until `next` began.
        fn before(&self, next: &InputRecording) -> Option<InputRecording> {
            let earlier = self.takes.iter().filter(|take| take.number.get() < next.number.get());
            let take = earlier.max_by_key(|take| take.number.get())?;
            let spans = |&(tape, start, end): &(TapeId, SessionTime, Option<SessionTime>)| {
                let runs_on = end.is_none_or(|end| end.raw() >= next.since.raw());
                tape == take.tape && start.raw() <= take.end.raw() && runs_on
            };
            if !self.recordings.iter().any(spans) {
                return None;
            }
            self.read(take).filter(|read| read.went).map(|read| read.recording)
        }

        /// The whole recording that `last` is the last take of.
        fn joined(&self, last: InputRecording) -> InputRecording {
            let number = last.number;
            // the first take goes on with none
            let mut whole = InputRecording { is_split: false, ..last };
            let mut is_split = last.is_split;
            // each take before has a lower number, so this ends
            while let Some(before) = self.before(&whole) {
                is_split |= self.are_apart(before.number, whole.number);
                whole = InputRecording { number: before.number, is_split, ..goes_on(&before, &whole) };
            }
            InputRecording { number, ..whole }
        }

        /// Whether the takes `one` and `other` are on other tracks; `false` for one that is on no tape yet.
        fn are_apart(&self, one: Count<Item, u32>, other: Count<Item, u32>) -> bool {
            let tracks = |number| {
                let take = self.takes.iter().find(|take| take.number == number)?;
                let described = self.store.described(take.run).ok()?;
                Some(described.tracks.values().map(track_def_id).collect::<BTreeSet<_>>())
            };
            tracks(one).zip(tracks(other)).is_some_and(|(one, other)| one != other)
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use eventfull_audio_in::TakeMarkOwned;
        use ww_si::exact_units::Index;

        #[test]
        fn a_take_that_runs_tells_its_gaps_and_when_it_began() {
            let gap = |at, lost| TakeMarkOwned {
                at: Count::new(at),
                event: EventOwned::Discontinuity { at: Index::new(at), lost, flagged: true },
            };
            let mut take = TakeOwned::new(Count::new(3));
            take.length = Count::new(96_000);
            take.marks = vec![gap(24_000, Some(Count::new(4_800))), gap(48_000, None)];

            let gaps = Gaps::of(take.marks.iter().map(|mark| (mark.at, &mark.event)));
            let told = so_far(&take, gaps, (Rate::new(48_000), SessionTime::new(Nanos::new(5_000_000_000))));

            assert_eq!((told.number, told.gaps), (Count::new(3), Count::new(2)));
            assert_eq!((told.since.raw(), told.length), (3_000_000_000, SessionSpan::new(2_000_000_000)));
            assert_eq!(told.lost, SessionSpan::new(100_000_000), "a gap of unknown length counts none");
            assert_eq!(told.last_gap.map(SessionTime::raw), Some(4_000_000_000));
        }

        #[test]
        fn the_time_between_two_takes_is_a_gap() {
            let at = |millis: i64| SessionTime::new(Nanos::new(millis * 1_000_000));
            let span = |millis: i64| SessionSpan::new(millis * 1_000_000);
            let take = |number, since, long| InputRecording {
                number: Count::new(number),
                since: at(since),
                length: span(long),
                stored: Count::new(100),
                gaps: Count::new(0),
                lost: span(0),
                last_gap: None,
                is_split: false,
            };
            let first = InputRecording {
                gaps: Count::new(1),
                lost: span(10),
                last_gap: Some(at(1_500)),
                ..take(1, 1_000, 2_000)
            };

            let whole = goes_on(&first, &take(2, 8_000, 4_000));

            assert_eq!((whole.number, whole.since, whole.length), (Count::new(2), at(1_000), span(11_000)));
            assert_eq!((whole.gaps, whole.lost), (Count::new(2), span(5_010)), "away from 3 s to 8 s");
            assert_eq!(whole.last_gap, Some(at(3_000)));
            assert_eq!(whole.stored, Count::new(200));
            let later = InputRecording {
                gaps: Count::new(1),
                last_gap: Some(at(9_000)),
                ..take(2, 8_000, 4_000)
            };
            let apart = InputRecording { is_split: true, ..later };
            assert!(goes_on(&first, &apart).is_split && goes_on(&apart, &first).is_split, "kept over the takes after it");
            assert_eq!(goes_on(&first, &later).last_gap, Some(at(9_000)), "one after the card was back is later");
        }
    }
}

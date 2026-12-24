//! What the recordings of an input hold, for `session.inputs`: read from the tapes and the store, and for a sound card
//! that records from the card itself.

use crate::sources::source_ref;
use crate::state::Session;
use std::sync::Arc;
use sw_api_types::{RunId, SessionId, SessionSpan, SessionTime, SourceRefOwned, TrackId};
use sw_capture::ClockKey;
use sw_capture::eventfull_store::Store;
use sw_devices::SoundInput;
use sw_session_api::InputRecording;
use ww_si::units::Item;
use ww_si::{Count, Nanos};

/// Where the recordings of an input are found.
#[derive(Clone)]
pub(super) enum Kept {
    /// On the tracks of the session's own recordings.
    Tracks,
    /// Takes of a sound card, each a run of its own; the card tells the one that runs, while it is open.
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
pub(super) fn running_in(session: &Session, kept: &Kept) -> Option<Running> {
    let which = match kept {
        Kept::Tracks => Which::Run(session.tapes().recording()?.0.run),
        Kept::Takes(card) => Which::Take(card.as_ref()?.take()?.number),
    };
    Some(Running { session: session.id, which })
}

/// The recording of `source` in `session`: the one that `runs`, else its last one. Reads the store.
pub(super) fn recording_of(session: &Session, source: &SourceRefOwned, kept: &Kept, runs: bool) -> Option<InputRecording> {
    match kept {
        Kept::Tracks => on_tracks(session, source, runs),
        // a card that is not open tells nothing of a take that runs
        Kept::Takes(card) if runs => takes::running(card.as_deref()?, session.clock.now()),
        Kept::Takes(_) => takes::last(session, source.role.0.as_str()),
    }
}

/// The last recording that holds a track of `source`. One that joined a recording late counts from its start,
/// one stopped before the others ends at its own stop.
fn on_tracks(session: &Session, source: &SourceRefOwned, records: bool) -> Option<InputRecording> {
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
    let until = until.unwrap_or_else(|| session.clock.now());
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
    use crate::state::Session;
    use sw_api_types::SessionTime;
    use sw_devices::SoundInput;
    use sw_session_api::InputRecording;

    pub(super) fn running(_card: &dyn SoundInput, _now: SessionTime) -> Option<InputRecording> {
        None
    }

    pub(super) fn last(_session: &Session, _role: &str) -> Option<InputRecording> {
        None
    }
}

/// The takes of a sound card as recordings of its input.
#[cfg(not(target_arch = "wasm32"))]
mod takes {
    use crate::state::Session;
    use eventfull_audio_in::{EventOwned, Rate, TakeOwned};
    use eventfull_audio_record::Recording;
    use std::sync::Arc;
    use sw_api_types::{SessionSpan, SessionTime};
    use sw_devices::SoundInput;
    use sw_session_api::InputRecording;
    use ww_si::units::{Event, Frame};
    use ww_si::{Count, Nanos};

    /// How long `frames` take at `rate`.
    fn length(frames: Count<Frame, u64>, rate: Rate) -> SessionSpan {
        let nanos = u128::from(frames.get()) * 1_000_000_000 / u128::from(rate.get()).max(1);
        SessionSpan::new(i64::try_from(nanos).unwrap_or(i64::MAX))
    }

    /// `span` after `since`.
    fn after(since: SessionTime, span: SessionSpan) -> SessionTime {
        SessionTime::new(Nanos::new(since.raw().saturating_add(span.get())))
    }

    /// The gaps among `events`, each with the frames before it: where it starts and the frames it lost. A stall, in which
    /// nothing came, is one too: how much it lost is told by the gap at its end, which is the same one.
    fn gaps_of<'e>(events: impl Iterator<Item = (Count<Frame, u64>, &'e EventOwned)>) -> Vec<(Count<Frame, u64>, Count<Frame, u64>)> {
        let mut gaps: Vec<(Count<Frame, u64>, Count<Frame, u64>)> = Vec::new();
        for (at, event) in events {
            let lost = match event {
                EventOwned::Discontinuity { lost, .. } => lost.unwrap_or(Count::new(0)),
                EventOwned::Overrun { frames, .. } => *frames,
                EventOwned::Stalled { .. } => Count::new(0),
                _ => continue,
            };
            match gaps.last_mut() {
                Some((before, so_far)) if *before == at => *so_far = Count::new(so_far.get().saturating_add(lost.get())),
                _ => gaps.push((at, lost)),
            }
        }
        gaps
    }

    /// How many gaps there are.
    fn count(gaps: &[(Count<Frame, u64>, Count<Frame, u64>)]) -> Count<Event, u32> {
        Count::new(u32::try_from(gaps.len()).unwrap_or(u32::MAX))
    }

    /// The frames all `gaps` lost, each where it starts and its frames.
    fn lost(gaps: &[(Count<Frame, u64>, Count<Frame, u64>)]) -> Count<Frame, u64> {
        Count::new(gaps.iter().map(|(_, lost)| lost.get()).fold(0, u64::saturating_add))
    }

    /// The take that runs, as `card` tells it `now`.
    pub(super) fn running(card: &dyn SoundInput, now: SessionTime) -> Option<InputRecording> {
        Some(so_far(&card.take()?, card.format()?.rate, now))
    }

    /// `take` as it is `now`; its gaps are those of the marks the card still keeps.
    fn so_far(take: &TakeOwned, rate: Rate, now: SessionTime) -> InputRecording {
        let gaps = gaps_of(take.marks.iter().map(|mark| (mark.at, &mark.event)));
        let long = length(take.length, rate);
        let since = SessionTime::new(Nanos::new(now.raw().saturating_sub(long.get())));
        InputRecording {
            number: take.number,
            since,
            length: long,
            stored: take.stored,
            gaps: count(&gaps),
            lost: length(lost(&gaps), rate),
            last_gap: gaps.last().map(|(at, _)| after(since, length(*at, rate))),
        }
    }

    /// The last take of the card under `role` on the project's tapes.
    pub(super) fn last(session: &Session, role: &str) -> Option<InputRecording> {
        let store = Arc::clone(session.tapes().captures().store());
        let (number, run) = crate::sound_take::last_take(session, &store, role)?;
        let since = {
            let tapes = session.tapes();
            let mut runs = tapes.list().iter().flat_map(|tape| tape.runs());
            runs.find(|held| held.id() == run)?.start()
        };
        // a take that cannot be read is told by the tape that holds it
        let take = Recording::open(&store, run).ok()?;
        let rate = take.format().rate;
        let events = take.events(None).ok()?;
        let gaps = gaps_of(events.iter().map(|event| (Count::new(event.from), &event.item)));
        let end = take.segments().last().map_or(0, |last| last.first.saturating_add(last.frames.get()));
        let held = store.read_run(run).ok()?;
        let bytes = take.tracks().all().into_iter().filter_map(|track| held.track_bytes(track).ok());
        let stored = bytes.map(|bytes| bytes.disk.unwrap_or_else(|| bytes.ram())).fold(0, u64::saturating_add);
        Some(InputRecording {
            number,
            since,
            length: length(Count::new(end), rate),
            stored: Count::new(stored),
            gaps: count(&gaps),
            lost: length(lost(&gaps), rate),
            last_gap: gaps.last().map(|(at, _)| after(since, length(*at, rate))),
        })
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

            let told = so_far(&take, Rate::new(48_000), SessionTime::new(Nanos::new(5_000_000_000)));

            assert_eq!((told.number, told.gaps), (Count::new(3), Count::new(2)));
            assert_eq!((told.since.raw(), told.length), (3_000_000_000, SessionSpan::new(2_000_000_000)));
            assert_eq!(told.lost, SessionSpan::new(100_000_000), "a gap of unknown length counts none");
            assert_eq!(told.last_gap.map(SessionTime::raw), Some(4_000_000_000));
        }

        #[test]
        fn a_stall_is_a_gap_and_one_with_the_loss_at_its_end() {
            let stall = EventOwned::Stalled { waited: Nanos::new(30_000_000) };
            let gap = EventOwned::Discontinuity { at: Index::new(0), lost: Some(Count::new(480)), flagged: true };
            let started = EventOwned::Started { at: Nanos::new(0) };
            // the first stall lasts for two waits and loses frames, the second loses none
            let events = [(0, &started), (1_000, &stall), (1_000, &stall), (1_000, &gap), (9_000, &stall)];

            let gaps = gaps_of(events.into_iter().map(|(at, event)| (Count::new(at), event)));

            assert_eq!(gaps, [(Count::new(1_000), Count::new(480)), (Count::new(9_000), Count::new(0))]);
        }
    }
}

//! How far a result still written is complete (TL-300): the tick up to which nothing is added any more, given to
//! eventfull as the run's live edge after each step, so its lane shows the share of the input done.
//!
//! A lane draws nothing past its run's edge, so an edge never lies before an item already written.

use eventfull_core::eventfull_time::Clock;
use eventfull_core::{Tick, Ticks, TrackId};
use eventfull_follow::EventsProducer;
use eventfull_rate::Windows;
use eventfull_store::{ChainReader, JoinedReads, PieceSources, StoreError};
use ww_si::Count;
use ww_si::units::Sample;
use ww_tape::ItemNum;

/// A producer over an events track whose result is complete up to a fixed time before the last event it read.
pub trait Behind: EventsProducer {
    /// The ticks of `clock` from the last item complete to the last event read; `None` for settings the clock refuses,
    /// and for a clock that counts no time.
    fn behind(settings: &Self::Settings, clock: &Clock) -> Option<Ticks>;
}

impl Behind for eventfull_filter::Producer {
    /// An event that passes is written as it is read.
    fn behind(_settings: &Self::Settings, _clock: &Clock) -> Option<Ticks> {
        Some(Ticks(0))
    }
}

impl Behind for eventfull_rate::Producer {
    /// A window is written at its start, once an event starts at or after its end.
    fn behind(settings: &Self::Settings, clock: &Clock) -> Option<Ticks> {
        let windows = Windows::new(settings.window, settings.step, clock.ticks_per_second()?).ok()?;
        i64::try_from(windows.window()).ok().map(Ticks)
    }
}

impl Behind for eventfull_histogram::Producer {
    /// A window is written at its middle, once an event starts at or after its end.
    fn behind(settings: &Self::Settings, clock: &Clock) -> Option<Ticks> {
        let window = settings.windows(clock.ticks_per_second()?).ok()?.window();
        i64::try_from(window - window / 2).ok().map(Ticks)
    }
}

/// Where the last of the first `read` events of `reads` starts; `None` with none read. The reads join the events that came
/// late where the producer read them in place, as `read` counts those too.
///
/// # Errors
///
/// The store's when the event does not read.
pub(crate) fn last_event(reads: &JoinedReads<'_>, read: u64) -> Result<Option<Tick>, StoreError> {
    let Some(last) = read.checked_sub(1) else { return Ok(None) };
    let times = reads.iter_times(last..read)?.next().transpose()?;
    Ok(times.map(|times| Tick(times.start)))
}

/// The tick of the sample `behind` samples before the last of the `read` samples of series `track`; `None` where the
/// input holds none there.
///
/// # Errors
///
/// The store's when the series does not read.
pub(crate) fn sample_before<P: PieceSources>(
    chain: &ChainReader<P>,
    track: TrackId,
    (read, behind): (Count<Sample, u64>, Count<Sample, u64>),
) -> Result<Option<Tick>, StoreError> {
    let sample = read.get().checked_sub(1).and_then(|last| last.checked_sub(behind.get()));
    let Some(sample) = sample.map(ItemNum::new) else { return Ok(None) };
    let (timeline, _damage) = chain.series_timeline(track)?;
    let tick = timeline.grid_of(sample).and_then(|grid| grid.tick(timeline.period(), sample));
    Ok(tick.map(Tick))
}

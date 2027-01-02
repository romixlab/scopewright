//! The lane of a logic analyzer as its samples again: a bank holds where the channels change, and the tests compare what
//! each sample was.

use crate::Bench;
use crate::reads::{everything, listed};
use core::ops::Range;
use sw_capture::{ClockPlace, Tick};
use sw_capture_api::TrackInfoOwned;
use sw_reader::{TrackReader, TrackSource};
use ww_si::{Count, Nanos};

/// The lane of the levels: the one that bears the name of the analyzer.
pub(crate) fn lane_of(lanes: &[TrackInfoOwned]) -> Option<&TrackInfoOwned> {
    lanes.iter().find(|info| info.name.as_str().starts_with("logic:"))
}

/// The unbroken stretches on the lane of the levels: when each begins from the first sample, in ns, and the levels of its
/// samples, one each `period`, those of a sample together. None without a lane, and while nothing of it is known.
pub(crate) async fn stretches(bench: &Bench, period: Nanos<i64>) -> Vec<(i64, Vec<bool>)> {
    let lanes = listed(bench, everything()).await;
    let Some(lane) = lane_of(&lanes) else { return Vec::new() };
    let (run, captures) = (lane.track.run, bench.commands.captures());
    let held = captures.store().read_relations(run).expect("the run reads");
    let source = TrackSource::Stored { run, held: Box::new(held) };
    // on the session's own place, the times are those of the run: 0 is its first sample
    let reader = TrackReader::open(&source, lane.track.track, ClockPlace::SESSION, 0)
        .expect("it reads")
        .expect("the lane");
    let (Some(from), Some(to)) = (reader.signals_from(), reader.signals_known_to()) else {
        return Vec::new();
    };
    sampled(&reader, from..to, period)
}

fn sampled(reader: &TrackReader<'_>, range: Range<Tick>, period: Nanos<i64>) -> Vec<(i64, Vec<bool>)> {
    let mut steps = Vec::new();
    for part in 0.. {
        let Some(part) = reader.signal_steps(Count::new(part)).expect("it reads") else {
            break;
        };
        steps.extend(part);
    }
    let mut steps = steps.into_iter().peekable();
    let mut now: Vec<Option<bool>> = Vec::new();
    let mut stretches: Vec<(i64, Vec<bool>)> = Vec::new();
    let mut is_broken = true;
    for at in (range.start.0..range.end.0).step_by(usize::try_from(period.get()).expect("above zero")) {
        while let Some(step) = steps.next_if(|step| step.at.0 <= at) {
            let signal = step.signal.get() as usize;
            now.resize(now.len().max(signal + 1), None);
            now[signal] = step.level().map(|level| level.value[0] == 1);
        }
        let Some(levels) = now.iter().copied().collect::<Option<Vec<bool>>>() else {
            is_broken = true;
            continue;
        };
        if core::mem::take(&mut is_broken) {
            stretches.push((at, Vec::new()));
        }
        stretches.last_mut().expect("one was begun").1.extend(levels);
    }
    stretches
}

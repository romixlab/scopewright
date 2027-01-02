//! A binary file, which has one channel: its runs, and their changes or samples.

use super::binary::{BinaryError, Kind, Run, Runs, TIME_LEN, VOLTS_LEN};
use super::input::{Input, Stretch};
use super::place::{Placed, Placement, place};
use super::times::{Common, Grid, nanos};
use super::{Found, Plan, refused};
use crate::lane::{Changes, Lane, Line, early};
use crate::recording::Channels;
use crate::told::Told;
use eventfull_reader_module::signal::GapCause;
use eventfull_reader_module::{Desk, Recording, Result as ReadResult};
use sw_capture::{Tick, Ticks};
use ww_si::exact_units::{Fixed, MaybeNan, Ratio64, prefix::One};
use ww_si::units::{Sample, Volt};
use ww_si::{Bytes, Count, Index, Nanos};

/// A sample of an analog channel; a file may hold one that is no number.
type Level = Fixed<Volt, One, f32, MaybeNan>;

/// The rates that are taken for one.
const RATES: core::ops::RangeInclusive<f64> = 1e-3..=1e12;

/// Finds the channel of the file `file_name`, which begins with `head`.
pub(super) async fn find(desk: &mut Desk, file_name: &str, head: &[u8]) -> ReadResult<Found> {
    let size = Bytes::new(desk.size());
    let mut told = Told::default();
    let runs = runs(desk, head, size, &mut told).await?;
    let rated = match runs.kind() {
        Kind::Digital => digital_grid(desk, runs.found(), size).await?,
        Kind::Analog => analog_grid(runs.found()),
    };
    let rated = rated.ok_or_else(|| refused(&"it says no samples a second, or none that can be"))?;
    let of_grid = of_grid(&runs, &rated, &mut told);
    let grid = rated.grid;
    let placement = place(runs.kind(), &of_grid, &grid, &mut told);
    if placement.samples().get() == 0 {
        return Err(refused(&"it has no samples"));
    }
    let samples = (placement.samples(), lateness(runs.found()));
    Ok(Found {
        channels: channels(file_name, runs.kind(), &grid, samples),
        told,
        plan: Plan::Binary { placement },
    })
}

/// The runs of a file of `size` bytes that begins with `head`.
async fn runs(desk: &mut Desk, head: &[u8], size: Bytes<u64>, told: &mut Told) -> ReadResult<Runs> {
    let told_of = |error: BinaryError| refused(&error);
    let mut runs = Runs::new(head, size).map_err(told_of)?;
    while let Some((at, len)) = runs.wants() {
        let bytes = desk.bytes(at.get(), len.get()).await?;
        runs.take(&bytes).map_err(told_of)?;
    }
    if runs.is_cut() {
        told.left_out("The file ends before the samples it says it has. All before that is read.");
    }
    Ok(runs)
}

/// Those of `runs` whose samples lie on the grid: all of a digital channel, those of its rate of an analog one.
fn of_grid(runs: &Runs, rated: &Rated, told: &mut Told) -> Vec<Run> {
    let is_of_grid = |run: &&Run| runs.kind() == Kind::Digital || ratio(run.rate) == Some(rated.rate_said());
    let of_grid: Vec<Run> = runs.found().iter().filter(is_of_grid).copied().collect();
    let others = runs.found().len() - of_grid.len();
    if others > 0 {
        told.left_out(format!("Parts of the capture with another rate than its first one: {others}."));
    }
    of_grid
}

/// How long before the time of a change the channel may have changed: the longest sample of the `runs`, 0 where none says its
/// rate.
fn lateness(runs: &[Run]) -> Ticks {
    let periods = runs.iter().filter_map(|run| Grid::of_rate(ratio(run.rate)?));
    periods.map(|grid| early(grid.period)).max().unwrap_or(Ticks(0))
}

/// The channel of the file `file_name`, with its samples on `grid`; a digital one may have changed `early`.
fn channels(file_name: &str, kind: Kind, grid: &Grid, (samples, early): (Count<Sample, u64>, Ticks)) -> Channels {
    let (name, number) = channel(file_name);
    let mut channels = Channels::default();
    match kind {
        Kind::Digital => {
            let lines = vec![Line { number, name }];
            let rate = grid.rate();
            channels.lane = Some(Lane { lines, rate, early, samples });
        }
        Kind::Analog => channels.curve(&name, grid.period, samples),
    }
    channels
}

/// A grid, and the rate of the file it is made from.
struct Rated {
    grid: Grid,
    rate: Option<Ratio64>,
}

impl Rated {
    /// The rate the file says; that of the grid where it says none.
    fn rate_said(&self) -> Ratio64 {
        self.rate.unwrap_or_else(|| self.grid.rate())
    }
}

/// `rate` as a ratio, in thousandths of a hertz where it is no whole number; `None` for no rate that can be.
fn ratio(rate: Option<f64>) -> Option<Ratio64> {
    let rate = rate.filter(|rate| RATES.contains(rate))?;
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "between 1 and 1e15")]
    let thousandths = (rate * 1e3).round() as u64;
    Ratio64::new(thousandths, 1_000)
}

/// The grid of the samples of an analog channel: that of its first run.
fn analog_grid(runs: &[Run]) -> Option<Rated> {
    let rate = ratio(runs.first()?.rate)?;
    Some(Rated { grid: Grid::of_rate(rate)?, rate: Some(rate) })
}

/// The grid of a digital channel: its rate where all runs say the same one, else that on which its changes lie.
async fn digital_grid(desk: &mut Desk, runs: &[Run], size: Bytes<u64>) -> ReadResult<Option<Rated>> {
    let Some(first) = runs.first() else { return Ok(None) };
    if let Some(rate) = ratio(first.rate).filter(|rate| runs.iter().all(|run| ratio(run.rate) == Some(*rate))) {
        return Ok(Grid::of_rate(rate).map(|grid| Rated { grid, rate: Some(rate) }));
    }
    let mut common = Common::default();
    for run in runs {
        if let Some(begin) = nanos(run.begin) {
            common.change(begin);
        }
        let mut times = Stretch::new(run.at, Bytes::new(run.items.get() * TIME_LEN.get()), size);
        while let Some((bytes, _)) = times.next(&mut Input::Found(desk)).await? {
            times_in(&bytes).flatten().for_each(|at| common.change(at));
        }
        if let Some(end) = run.end.and_then(nanos) {
            common.until(end);
        }
    }
    Ok(Some(Rated { grid: common.grid(), rate: None }))
}

/// The times of changes in `bytes`; `None` for one that is no time.
fn times_in(bytes: &[u8]) -> impl Iterator<Item = Option<Nanos<i64>>> + '_ {
    let times = bytes.chunks_exact(8).filter_map(|time| time.first_chunk::<8>());
    times.map(|time| nanos(f64::from_le_bytes(*time)))
}

/// The name of a channel by that of its file, `digital_5.bin`, and its number.
fn channel(file_name: &str) -> (String, Index<ww_si::units::Channel, u8>) {
    let name = file_name.rsplit_once('.').map_or(file_name, |(name, _)| name);
    let digits = name.len() - name.trim_end_matches(|letter: char| letter.is_ascii_digit()).len();
    let number = name.get(name.len() - digits..).and_then(|digits| digits.parse().ok());
    let name = if name.is_empty() { "Channel" } else { name };
    (name.to_owned(), Index::new(number.unwrap_or(0)))
}

/// Writes the changes of a digital channel, whose runs are placed by `placement`.
pub(super) async fn write_digital(
    (out, size): (&mut Recording<'_>, Bytes<u64>),
    lane: &Lane,
    placement: &Placement,
    told: &mut Told,
) -> ReadResult<()> {
    let mut wrong = 0_u64;
    if Lane::is_wanted(out) {
        let mut changes = Changes::new(Count::new(1));
        for run in &placement.runs {
            changes.go(out, run.at).await?;
            changes.levels().fill(Ok(run.run.is_high));
            wrong += write_run((&mut *out, size), run, &mut changes).await?;
            changes.go(out, run.end).await?;
            // a run that begins here says the level at once
            changes.levels().fill(Err(GapCause::NotRecorded));
        }
        changes.end(out, placement.end).await?;
    }
    if wrong > 0 {
        told.doubt(format!("Changes whose time is none, goes back or lies past the end of the capture: {wrong}."));
    }
    lane.mark(out, (placement.start, placement.end)).await
}

/// Writes the changes of `run`, and says how many have no time in their order.
async fn write_run((out, size): (&mut Recording<'_>, Bytes<u64>), run: &Placed, changes: &mut Changes) -> ReadResult<u64> {
    let (mut last, mut wrong) = (run.at, 0);
    let mut times = Stretch::new(run.run.at, Bytes::new(run.run.items.get() * TIME_LEN.get()), size);
    while let Some((bytes, _)) = times.next(&mut Input::Written(out)).await? {
        for at in times_in(&bytes) {
            let after = at.and_then(|at| at.get().checked_sub(run.begin.get()));
            let at = after.and_then(|after| run.at.0.checked_add(after)).map(Tick);
            let at = at.filter(|at| (last..=run.end).contains(at));
            wrong += u64::from(at.is_none());
            last = at.unwrap_or(last);
            changes.go(out, last).await?;
            changes.levels().iter_mut().for_each(|level| *level = level.map(|is_high| !is_high));
        }
    }
    Ok(wrong)
}

/// Writes the samples of the analog channel of `channels`, whose runs are placed by `placement`.
pub(super) async fn write_analog(
    (out, size): (&mut Recording<'_>, Bytes<u64>),
    channels: &Channels,
    placement: &Placement,
) -> ReadResult<()> {
    let curve = channels.curves.first().filter(|curve| out.wants(curve.number));
    let Some(track) = curve.map(|curve| curve.number) else {
        return Ok(());
    };
    for run in &placement.runs {
        if let Some(at) = run.starts {
            out.start_samples(track, at).await?;
        }
        let mut samples = Stretch::new(run.run.at, Bytes::new(run.run.items.get() * VOLTS_LEN.get()), size);
        while let Some((bytes, _)) = samples.next(&mut Input::Written(out)).await? {
            let volts = bytes.chunks_exact(4).filter_map(|volts| volts.first_chunk::<4>());
            let volts = volts.map(|volts| Level::of(f32::from_le_bytes(*volts)));
            // the track has the unit, and takes plain numbers
            let values: Vec<f32> = volts.map(Level::get).collect();
            out.samples(track, &values).await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_is_called_as_its_file() {
        let of = |name: &str| {
            let (name, number) = channel(name);
            (name, number.get())
        };
        assert_eq!(of("digital_5.bin"), ("digital_5".to_owned(), 5));
        assert_eq!(of("reset.bin"), ("reset".to_owned(), 0));
        assert_eq!(of("digital_999.bin"), ("digital_999".to_owned(), 0), "no channel has this number");
        assert_eq!(of(".bin"), ("Channel".to_owned(), 0));
    }
}

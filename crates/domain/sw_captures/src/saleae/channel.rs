//! A binary file, which has one channel: its runs, and their changes or samples.

use super::binary::{BinaryError, Kind, Run, Runs, TIME_LEN, VOLTS_LEN};
use super::fill::Fill;
use super::input::{Input, Stretch};
use super::place::{Placed, Placement, place};
use super::times::{Common, Grid, nanos};
use super::{Found, Plan, refused};
use crate::lane::{Lane, Line};
use crate::recording::Channels;
use crate::told::Told;
use eventfull_reader_module::{Desk, Recording, Result as ReadResult};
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
    grid.tell(&mut told);
    Ok(Found {
        channels: channels(file_name, runs.kind(), &grid, placement.samples()),
        told,
        plan: Plan::Binary { grid, placement },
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

/// The channel of the file `file_name`, with its samples on `grid`.
fn channels(file_name: &str, kind: Kind, grid: &Grid, samples: Count<Sample, u64>) -> Channels {
    let (name, number) = channel(file_name);
    let mut channels = Channels::default();
    match kind {
        Kind::Digital => {
            let lines = vec![Line { number, name }];
            let (rate, period) = (grid.rate(), grid.period);
            channels.lane = Some(Lane { lines, rate, period, samples });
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
    let period = crate::curve::NANOS_A_SECOND.checked_div(rate)?;
    Some(Rated { grid: Grid { period, is_exact: true }, rate: Some(rate) })
}

/// The grid of a digital channel: its rate where all runs say the same one, else one on which its changes lie.
async fn digital_grid(desk: &mut Desk, runs: &[Run], size: Bytes<u64>) -> ReadResult<Option<Rated>> {
    let Some(first) = runs.first() else { return Ok(None) };
    let mut common = Common::default();
    for at in runs.iter().flat_map(|run| [Some(run.begin), run.end]).flatten().filter_map(nanos) {
        common.until(at);
    }
    let one = Count::new(1);
    if let Some(rate) = ratio(first.rate).filter(|rate| runs.iter().all(|run| ratio(run.rate) == Some(*rate))) {
        let grid = Grid::of_rate(rate, common.length(), one);
        return Ok(grid.map(|grid| Rated { grid, rate: Some(rate) }));
    }
    let mut common = Common::default();
    for run in runs {
        if let Some(begin) = nanos(run.begin) {
            common.change(begin);
        }
        let mut times = Stretch::new(run.at, Bytes::new(run.items.get() * TIME_LEN.get()), size);
        while let Some((bytes, _)) = times.next(&mut Input::Found(desk)).await? {
            changes(&bytes).flatten().for_each(|at| common.change(at));
        }
        if let Some(end) = run.end.and_then(nanos) {
            common.until(end);
        }
    }
    Ok(Some(Rated { grid: common.grid(one), rate: None }))
}

/// The times of changes in `bytes`; `None` for one that is no time.
fn changes(bytes: &[u8]) -> impl Iterator<Item = Option<Nanos<i64>>> + '_ {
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
    (lane, grid): (&Lane, &Grid),
    placement: &Placement,
    told: &mut Told,
) -> ReadResult<()> {
    let mut wrong = 0_u64;
    if Lane::is_wanted(out) {
        let mut fill = Fill::new(vec![false]);
        for run in &placement.runs {
            fill.start(out, run.starts).await?;
            fill.set(&[Some(run.run.is_high)]);
            wrong += write_run((&mut *out, size), grid, run, &mut fill).await?;
            fill.hold(out, Index::new(run.samples.get())).await?;
        }
        fill.finish(out).await?;
    }
    if wrong > 0 {
        told.doubt(format!("Changes whose time is none, goes back or lies past the end of the capture: {wrong}."));
    }
    lane.mark(out, (placement.start, placement.end)).await
}

/// Writes the changes of `run`, and says how many have no time in their order.
async fn write_run((out, size): (&mut Recording<'_>, Bytes<u64>), grid: &Grid, run: &Placed, fill: &mut Fill) -> ReadResult<u64> {
    let (mut last, mut wrong) = (0, 0);
    let mut times = Stretch::new(run.run.at, Bytes::new(run.run.items.get() * TIME_LEN.get()), size);
    while let Some((bytes, _)) = times.next(&mut Input::Written(out)).await? {
        for at in changes(&bytes) {
            let after = at.and_then(|at| at.get().checked_sub(run.begin.get())).and_then(|after| u64::try_from(after).ok());
            let sample = after.map(|after| grid.at(Nanos::new(after)).get());
            let sample = sample.filter(|sample| (last..=run.samples.get()).contains(sample));
            wrong += u64::from(sample.is_none());
            last = sample.unwrap_or(last);
            fill.hold(out, Index::new(last)).await?;
            fill.turn();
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

//! What the chart reads and asks of the session (I2C-6): the registers recorded now with the values of the last minute,
//! a timer started or stopped, and the lanes shown on the timeline.

use futures_lite::StreamExt as _;
use sw_api::Caller;
use sw_api::sw_api_types::{SessionTime, SourceRefOwned, TimeRange, TrackRef};
use sw_api::sw_capture_api::{
    BlockTimesOwned, Capture as _, SampleBlockOwned, SamplesSpec, TRACKS_PAGE_MAX, TrackFilterOwned, TrackInfoOwned,
};
use sw_api::sw_session_api::{Inputs as _, Session as _};
use sw_api::sw_view_api::View as _;
use sw_i2c::bench::RegisterTimer;
use sw_panels::bus_source;
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Count, Millis, Nanos};

/// How far back the chart goes.
pub(super) const SHOWN: Nanos<i64> = Nanos::new(60_000_000_000);

/// Most values read of a lane: a minute of one every 10 ms, and as many again for a read that takes long.
const VALUES_MAX: usize = 12_000;

/// How much of the time between two reads a last read may be late and still count as one that came.
const LATE: f64 = 0.1;

/// A value of a register, in the unit of its lane.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Value {
    pub(super) at: Nanos<i64>,
    pub(super) number: f64,
}

/// A register read on a timer now.
#[derive(Debug, Clone)]
pub(super) struct Lane {
    /// The path of its source: "i2c\[0\].0x08.Cell 1 Voltage".
    pub(super) path: String,
    /// The track it records on; `None` until it has one.
    pub(super) track: Option<TrackRef>,
    /// Its values of the last minute, oldest first.
    pub(super) values: Vec<Value>,
    /// The unit of its values: "V"; empty for a plain number.
    pub(super) unit: String,
}

/// The registers of one chip that are read on a timer now.
#[derive(Debug, Clone, Default)]
pub(super) struct Seen {
    pub(super) lanes: Vec<Lane>,
    /// When the bus last did something, as the chart's right edge; `None` before anything was read.
    pub(super) now: Option<Nanos<i64>>,
}

/// The chip whose registers are read: the role and the path of its bus, and its 7-bit address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Chip {
    pub(super) role: String,
    pub(super) bus: String,
    pub(super) address: u8,
}

impl Chip {
    /// How the paths of its registers' sources start.
    pub(super) fn prefix(&self) -> String {
        format!("{}.0x{:02X}.", self.bus, self.address)
    }
}

/// A timer to start or to stop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Change {
    /// Read it from now on, or at another time, its register named by the map of this id.
    Start(RegisterTimer, String),
    /// Read it no more, the source being at this path.
    Stop(RegisterTimer, String),
}

/// The registers of `chip` recorded now, their values of the minute before the bus's last transfer. `before` is when
/// that was at the last read.
///
/// # Errors
///
/// Why the session did not answer.
pub(super) async fn seen(api: &Caller, chip: &Chip, before: Option<Nanos<i64>>) -> Result<Seen, String> {
    let recorded = api.capture().recorded(&api.cx()).await.map_err(|e| e.to_string())?;
    let prefix = chip.prefix();
    let of_chip = |source: &&SourceRefOwned| source.role.0.as_str() == chip.role && source.path.starts_with(prefix.as_str());
    let sources: Vec<_> = recorded.iter().filter(of_chip).cloned().collect();
    if sources.is_empty() {
        return Ok(Seen::default());
    }
    // the bus first: a value that comes meanwhile lies after it, never before
    let mut now = last_transfer(api, chip, before).await?.or(before);
    let from = Nanos::new(now.map_or(i64::MIN, |now| now.get().saturating_sub(SHOWN.get())));
    let mut lanes = Vec::with_capacity(sources.len());
    for source in sources {
        let lane = lane(api, source, from).await?;
        now = now.max(lane.values.last().map(|value| value.at));
        lanes.push(lane);
    }
    lanes.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Seen { lanes, now })
}

/// When the last transfer of the bus of `chip` was; read from `before` on. Each read of a timer is one.
async fn last_transfer(api: &Caller, chip: &Chip, before: Option<Nanos<i64>>) -> Result<Option<Nanos<i64>>, String> {
    let Some(track) = open_track(api, bus_source(&chip.role, &chip.bus)?).await? else {
        return Ok(None);
    };
    let range = before.map(from_on);
    let summary = api.capture().summary(&api.cx(), track.track, range).await.map_err(|e| e.to_string())?;
    Ok(summary.last.map(|last| Nanos::new(last.raw())))
}

/// The track that `source` is written on now.
async fn open_track(api: &Caller, source: SourceRefOwned) -> Result<Option<TrackInfoOwned>, String> {
    let filter = TrackFilterOwned { tape: None, source: Some(source), name: None };
    let limit = u16::try_from(TRACKS_PAGE_MAX).unwrap_or(u16::MAX);
    let mut after = None;
    loop {
        let page = api.capture().tracks(&api.cx(), filter.clone(), after, limit).await.map_err(|e| e.to_string())?;
        let next = page.next;
        if let Some(open) = page.tracks.into_inner().into_iter().rfind(|track| track.open) {
            return Ok(Some(open));
        }
        if next.is_none() || next == after {
            return Ok(None);
        }
        after = next;
    }
}

/// What `source` recorded from `from` on.
async fn lane(api: &Caller, source: SourceRefOwned, from: Nanos<i64>) -> Result<Lane, String> {
    let path = source.path.as_str().to_owned();
    let mut lane = Lane { path, track: None, values: Vec::new(), unit: String::new() };
    let Some(track) = open_track(api, source).await? else {
        return Ok(lane);
    };
    lane.track = Some(track.track);
    let spec = SamplesSpec {
        track: track.track,
        channel: 0,
        range: from_on(from),
        after: None,
    };
    let samples = api.capture().samples(&api.cx(), spec).await.map_err(|e| e.to_string())?;
    let ((), mut blocks) = samples.map_err(|e| e.to_string())?;
    while let Some(block) = blocks.next().await {
        let block = block.map_err(|e| e.to_string())?;
        lane.unit = block.unit.as_str().to_owned();
        lane.values.extend(values(&block));
        if lane.values.len() > VALUES_MAX {
            // the latest are what the chart shows
            lane.values.drain(..lane.values.len() - VALUES_MAX);
        }
    }
    Ok(lane)
}

/// The time from `at` on.
fn from_on(at: Nanos<i64>) -> TimeRange {
    TimeRange {
        start: SessionTime::new(at),
        end: SessionTime::new(Nanos::new(i64::MAX)),
    }
}

/// The values of `block`, each with its time.
fn values(block: &SampleBlockOwned) -> Vec<Value> {
    let numbers = block.values.iter().copied();
    match &block.times {
        BlockTimesOwned::Even { start, step, .. } => {
            let step = i64::try_from(step.get()).unwrap_or(i64::MAX);
            let at = |nth| Nanos::new(start.raw().saturating_add(step.saturating_mul(nth)));
            (0..).zip(numbers).map(|(nth, number)| Value { at: at(nth), number }).collect()
        }
        BlockTimesOwned::Each(times) => {
            let times = times.iter().map(|at| Nanos::new(at.raw()));
            times.zip(numbers).map(|(at, number)| Value { at, number }).collect()
        }
        // without their times the values have no place on the chart
        BlockTimesOwned::Unknown(_) => Vec::new(),
    }
}

/// How long it is from `a` to `b` in times of `every`.
pub(super) fn reads_between(a: Nanos<i64>, b: Nanos<i64>, every: Millis<u32>) -> f64 {
    let between = b.get().saturating_sub(a.get()) as f64;
    let every: Nanos<i64> = every.convert().expect("u32 milliseconds fit in i64 nanoseconds");
    between / every.get().max(1) as f64
}

/// How many reads of `values`, one every `every`, gave no value by `now`: those between two values, and those after the
/// last.
pub(super) fn missed(values: &[Value], every: Millis<u32>, now: Nanos<i64>) -> Count<Item, u64> {
    let between = values.windows(2).map(|pair| match pair {
        [a, b] => (reads_between(a.at, b.at, every).round() - 1.0).max(0.0),
        _ => 0.0,
    });
    let after = values.last().map_or(0.0, |last| (reads_between(last.at, now, every) + LATE).floor().max(0.0));
    // a whole number of a minute's reads, far below what u64 holds
    Count::new((between.sum::<f64>() + after) as u64)
}

/// Starts or stops the timer that `change` tells.
///
/// # Errors
///
/// Why it was refused.
pub(super) async fn set(api: &Caller, (role, bus): (&str, &str), change: &Change) -> Result<(), String> {
    let (session, cx) = (api.session(), api.cx());
    match change {
        Change::Start(timer, map) => {
            let named = |text: &str| MaxLen::new(text.to_owned()).map_err(|error| format!("{text}: {error}"));
            let (map, register) = (named(map)?, named(&timer.register)?);
            let inputs = session.inputs();
            let begun = inputs.watch_register(&cx, bus_source(role, bus)?, timer.address, map, register, timer.every);
            begun.await.map(drop).map_err(|e| e.to_string())
        }
        Change::Stop(_, path) => {
            let stopped = session.inputs().unwatch(&cx, bus_source(role, path)?).await;
            stopped.map_err(|e| e.to_string())
        }
    }
}

/// Shows `tracks` on the timeline over the minute before `now`.
///
/// # Errors
///
/// Why it was refused.
pub(super) async fn show(api: &Caller, tracks: Vec<TrackRef>, now: Nanos<i64>) -> Result<(), String> {
    let start = SessionTime::new(Nanos::new(now.get().saturating_sub(SHOWN.get())));
    let range = TimeRange { start, end: SessionTime::new(now) };
    let tracks = MaxLen::new(tracks).map_err(|error| format!("too many lanes: {error}"))?;
    api.view().show(&api.cx(), range, Some(tracks)).await.map(drop).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVERY: Millis<u32> = Millis::new(100);

    fn at(millis: i64) -> Nanos<i64> {
        Nanos::new(millis * 1_000_000)
    }

    fn came(millis: &[i64]) -> Vec<Value> {
        millis.iter().map(|&millis| Value { at: at(millis), number: 3.7 }).collect()
    }

    #[test]
    fn reads_without_a_value_are_counted() {
        let missed = |times: &[i64], now| missed(&came(times), EVERY, at(now)).get();
        assert_eq!(missed(&[0, 100, 200], 200), 0);
        assert_eq!(missed(&[0, 103, 198], 199), 0, "a little early or late is on time");
        assert_eq!(missed(&[0, 100, 400], 400), 2, "200 and 300 gave none");
        assert_eq!(missed(&[0, 100], 300), 2, "nor did the last two");
        assert_eq!(missed(&[0, 100], 160), 0, "another transfer of the bus is no read of this one");
        assert_eq!(missed(&[], 300), 0, "without a value nothing tells when they began");
    }

    #[test]
    fn the_sources_of_a_chip_start_alike() {
        let chip = Chip { role: "pw0".to_owned(), bus: "i2c[0]".to_owned(), address: 8 };
        assert_eq!(chip.prefix(), "i2c[0].0x08.");
    }
}

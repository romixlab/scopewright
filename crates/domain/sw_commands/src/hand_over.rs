//! A hand-over from the timeline to an agent in a tile (AI-29): a link to what it is about and a line on its prompt.

use crate::Commands;
use crate::links;
use crate::state::Session;
use sw_actors::clipped;
use sw_agent::{Preset, TellError, TileId};
use sw_api_types::{SessionId, SessionTime, TargetOwned, TimeRange, TrackId, TrackRef};
use sw_capture::eventfull_store::Store;
use sw_capture_api::{Measure, TrackInfoOwned, TrackKind};
use sw_items::i2c::I2C_LABEL;
use sw_track_reads as read;
use sw_view_api::{LinkId, MARKER_NAME_MAX, ViewError};
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Count, Nanos};

/// Most lanes a hand-over names; the others are counted.
const NAMED_MAX: usize = 3;

/// Most bytes of a lane's name in a hand-over: three of them leave room for the span and the count.
const LANE_NAME_MAX: usize = 48;

/// Most lanes whose items are counted for one hand-over: the window waits for it.
const COUNTED_MAX: usize = 64;

/// All of a session's time.
const WHOLE: TimeRange = TimeRange {
    start: SessionTime::new(Nanos::new(i64::MIN)),
    end: SessionTime::new(Nanos::new(i64::MAX)),
};

/// An instant, over which a track tells what it is and reads no item.
const INSTANT: TimeRange = TimeRange {
    start: SessionTime::new(Nanos::new(0)),
    end: SessionTime::new(Nanos::new(0)),
};

/// What is handed to an agent.
#[derive(Debug, Clone, PartialEq)]
pub struct HandOver {
    /// What the link leads to.
    pub target: TargetOwned,
    /// The link's name, cut to [MARKER_NAME_MAX] bytes: "I2C1".
    pub name: String,
    /// What it is, in a few words: "I2C1, 12.4 to 13.1 ms, 38 transfers".
    pub what: String,
}

/// Why nothing was handed over.
#[derive(Debug, Clone, PartialEq)]
pub enum HandOverError {
    /// No link could be made.
    Link(ViewError),
    /// The agent takes no line.
    Tell(TellError),
    /// The tile runs a shell, which would take the line as a command.
    Shell,
    /// The agent works on another project than the one shown: the link leads nowhere there.
    Elsewhere,
}

impl core::fmt::Display for HandOverError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Link(why) => write!(f, "no link was made: {why}"),
            Self::Tell(why) => write!(f, "{why}"),
            Self::Shell => f.write_str("a shell is no agent"),
            Self::Elsewhere => f.write_str("the agent works on another project"),
        }
    }
}

impl core::error::Error for HandOverError {}

impl Commands {
    /// The agents a hand-over from the focused session can go to, each with its name. A shell is none.
    pub fn agents_here(&self) -> Vec<(TileId, String)> {
        self.agents_in(self.focused())
    }

    /// The agents that work in the project of `session`, each with its name. A shell is none.
    pub fn agents_in(&self, session: SessionId) -> Vec<(TileId, String)> {
        let seats = self.agents().seats().into_iter();
        seats
            .filter(|seat| seat.session == session && seat.preset != Preset::Shell)
            .map(|seat| (seat.tile, seat.name))
            .collect()
    }

    /// What to hand over of the lanes of `tracks` over `span` or whole: the link's target, and the lanes' names, the
    /// span and how many items start in it as text. `None` when that is nothing: several whole lanes, or a lane without
    /// data. What this process cannot read is not counted, and then no count is told; such a lane is called what
    /// `known` says. However many `tracks` there are, `known` is asked for the first `COUNTED_MAX` at most.
    pub fn handed(&self, tracks: &[TrackId], known: impl Fn(TrackId) -> String, span: Option<TimeRange>) -> Option<HandOver> {
        let session = self.shown();
        let captures = session.tapes().captures().clone();
        let read = tracks.iter().take(COUNTED_MAX);
        let read: Vec<Lane> = read.map(|track| Lane::of(&session, captures.store(), (*track, span), &known)).collect();
        let target = match (read.as_slice(), span) {
            ([Lane { at: Some(track), .. }], Some(range)) => TargetOwned::Stretch { track: *track, range },
            ([Lane { at: Some(track), .. }], None) => TargetOwned::Track(*track),
            (_, Some(range)) => TargetOwned::Range(range),
            (_, None) => return None,
        };
        let called: Vec<&str> = read.iter().map(|lane| lane.name.as_str()).collect();
        let name = names(&called, tracks.len());
        let when = span.map_or_else(|| "whole lane".to_owned(), span_text);
        let count = if tracks.len() > COUNTED_MAX { None } else { count_text(&read) };
        let parts = [Some(name.clone()), Some(when), count];
        let what = parts.into_iter().flatten().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", ");
        Some(HandOver { target, name, what })
    }

    /// Puts `what` with a link to it on the prompt of the agent in `tile`; the person presses Enter.
    ///
    /// # Errors
    ///
    /// [HandOverError] when the session has no room for a link, the agent ended or reads nothing, or `tile` holds a
    /// shell or an agent of another project.
    pub fn hand_over(&self, tile: TileId, what: HandOver) -> Result<(), HandOverError> {
        self.hand_to(self.focused(), tile, what).map(drop)
    }

    /// Puts `what` of the project of `session` with a link to it on the prompt of the agent in `tile`; the link's number.
    ///
    /// # Errors
    ///
    /// When the agent ended, or its project is another one.
    pub fn hand_to(&self, session: SessionId, tile: TileId, what: HandOver) -> Result<LinkId, HandOverError> {
        let seat = self.agents().seats().into_iter().find(|seat| seat.tile == tile);
        let seat = seat.ok_or(HandOverError::Tell(TellError::Ended))?;
        if seat.preset == Preset::Shell {
            return Err(HandOverError::Shell);
        }
        if seat.session != session {
            return Err(HandOverError::Elsewhere);
        }
        let name = MaxLen::new(link_name(&what.name)).expect("clipped to MARKER_NAME_MAX");
        let link = links::made(&self.process, session, (what.target, name)).map_err(HandOverError::Link)?;
        let line = sw_agent::line_of(&links::short(link), &what.what);
        self.agents().tell(tile, &line).map_err(HandOverError::Tell)?;
        Ok(link)
    }
}

/// The name of a link called `name`: no control character, never blank, at most [MARKER_NAME_MAX] bytes.
fn link_name(name: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_control()).collect();
    match name.trim() {
        "" => "timeline".to_owned(),
        name => clipped(name, MARKER_NAME_MAX),
    }
}

/// What one lane adds to a hand-over.
#[derive(Debug, Clone)]
struct Lane {
    name: String,
    /// Its track in the run that holds most of what is handed over; `None` for a lane without data.
    at: Option<TrackRef>,
    /// How many of its items start in the span; `None` when a run of it cannot be read.
    items: Option<Count<Item, u64>>,
    /// What an item of it is called, one and several.
    noun: Noun,
}

/// What an item is called, one and several of them.
type Noun = (&'static str, &'static str);

/// What items of several kinds are called together.
const ITEMS: Noun = ("item", "items");

impl Lane {
    /// The lane of `track` in `store`, the store of `session`, over `span` or whole; called what `known` says when it
    /// cannot be read.
    fn of(session: &Session, store: &Store, (track, span): (TrackId, Option<TimeRange>), known: &impl Fn(TrackId) -> String) -> Self {
        let runs = sw_jobs::runs_over(store, track).into_iter();
        let runs: Vec<_> = runs
            .map(|run| TrackRef { run, track })
            .map(|at| (at, held(session, at, span.unwrap_or(WHOLE))))
            .collect();
        let most = runs.iter().max_by_key(|(_, held)| held.as_ref().map(|(_, items)| items.get()));
        let info = most.and_then(|(_, held)| held.as_ref()).map(|(info, _)| info);
        let items = runs.iter().map(|(_, held)| held.as_ref().map(|(_, items)| *items)).collect::<Option<Vec<_>>>();
        Self {
            name: info.map_or_else(|| known(track), |info| info.name.as_str().to_owned()),
            at: most.map(|(at, _)| *at),
            items: items.filter(|items| !items.is_empty()).map(|items| sum(&items)),
            noun: info.map_or(ITEMS, noun),
        }
    }
}

/// What the track `at` is and how many of its items start in `span`; `None` when it cannot be read, such as in a run
/// removed since. The reads log why; the line then goes without a count.
fn held(session: &Session, at: TrackRef, span: TimeRange) -> Option<(TrackInfoOwned, Count<Item, u64>)> {
    let info = read::summary(session, at, Some(INSTANT)).ok()?.info;
    let counted = read::measure(session, at, span, Measure::Count).ok()?;
    Some((info, Count::new(counted.samples.get())))
}

/// All of `counts` together.
fn sum(counts: &[Count<Item, u64>]) -> Count<Item, u64> {
    Count::new(counts.iter().fold(0, |sum, count| sum.saturating_add(count.get())))
}

/// What the items of the track `info` are called.
fn noun(info: &TrackInfoOwned) -> Noun {
    match info.kind {
        TrackKind::Spans if info.source.is_some() && info.name.starts_with(I2C_LABEL) => ("transfer", "transfers"),
        TrackKind::Points => ("event", "events"),
        TrackKind::Series => ("sample", "samples"),
        TrackKind::Grid => ("time step", "time steps"),
        TrackKind::State => ("value", "values"),
        _ => ITEMS,
    }
}

/// The names of `lanes`, the first [NAMED_MAX] of `all`, and how many others there are.
pub(crate) fn names(lanes: &[&str], all: usize) -> String {
    let named: Vec<String> = lanes.iter().take(NAMED_MAX).map(|lane| clipped(lane, LANE_NAME_MAX)).collect();
    let others = all.saturating_sub(named.len());
    let named = named.join(", ");
    match others {
        0 => named,
        1 => format!("{named} and 1 other lane"),
        others => format!("{named} and {others} other lanes"),
    }
}

/// How many items `lanes` hold together, in words; `None` without a lane or when one of them could not be counted.
fn count_text(lanes: &[Lane]) -> Option<String> {
    let first = lanes.first()?;
    let (one, several) = if lanes.iter().all(|lane| lane.noun == first.noun) {
        first.noun
    } else {
        ITEMS
    };
    let counts = lanes.iter().map(|lane| lane.items).collect::<Option<Vec<_>>>()?;
    let count = sum(&counts).get();
    Some(format!("{count} {}", if count == 1 { one } else { several }))
}

/// `span` with both ends in one unit, that of the later time from zero, as fine as its length needs:
/// "12.4 to 13.1 ms".
pub(crate) fn span_text(span: TimeRange) -> String {
    let (start, end) = (span.start.raw(), span.end.raw());
    let (decimals, unit) = match start.unsigned_abs().max(end.unsigned_abs()) {
        0..1_000 => (0, "ns"),
        1_000..1_000_000 => (3, "µs"),
        1_000_000..1_000_000_000 => (6, "ms"),
        _ => (9, "s"),
    };
    // A hundredth of the length still tells the two ends apart.
    let fine = end.abs_diff(start) / 100;
    let step = 10_u64.pow(fine.checked_ilog10().unwrap_or(0).min(decimals));
    let text = |at: i64| {
        let sign = if at < 0 { "-" } else { "" };
        let size = at.unsigned_abs().saturating_add(step / 2) / step * step;
        format!("{sign}{}", decimal(size, decimals))
    };
    format!("{} to {} {unit}", text(start), text(end))
}

/// `value` divided by ten to the power of `decimals`, without zeros at its end.
fn decimal(value: u64, decimals: u32) -> String {
    let one = 10_u64.pow(decimals);
    let (whole, part) = (value / one, value % one);
    if part == 0 {
        return whole.to_string();
    }
    let part = format!("{part:0width$}", width = decimals as usize);
    format!("{whole}.{}", part.trim_end_matches('0'))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The span from `start` to `end` nanoseconds.
    fn span(start: i64, end: i64) -> String {
        let at = |at| SessionTime::new(Nanos::new(at));
        span_text(TimeRange::new(at(start), at(end)).expect("start before end"))
    }

    fn lane(name: &str, items: Option<u64>, noun: Noun) -> Lane {
        Lane {
            name: name.to_owned(),
            at: None,
            items: items.map(Count::new),
            noun,
        }
    }

    #[test]
    fn a_span_has_both_ends_in_one_unit() {
        assert_eq!(span(12_400_000, 13_100_000), "12.4 to 13.1 ms");
        assert_eq!(span(0, 999), "0 to 999 ns");
        assert_eq!(span(900, 1_500), "0.9 to 1.5 µs");
        assert_eq!(span(-2_000_000, 1_000_000), "-2 to 1 ms");
        assert_eq!(span(500_000_000, 61_000_000_000), "0.5 to 61 s");
    }

    #[test]
    fn a_span_is_as_fine_as_its_length_needs() {
        assert_eq!(span(12_412_345, 13_112_345), "12.412 to 13.112 ms");
        assert_eq!(span(5_000_000_001, 5_000_000_004), "5.000000001 to 5.000000004 s");
        assert_eq!(span(12_345_678_901, 72_345_678_901), "12.3 to 72.3 s");
    }

    #[test]
    fn the_ends_of_time_are_told_too() {
        assert!(span(i64::MIN, i64::MAX).ends_with(" s"));
    }

    #[test]
    fn three_lanes_are_named_and_the_others_counted() {
        let lanes = ["I2C1", "VBUS", "UART", "CC1", "CC2"];
        assert_eq!(names(lanes.get(..1).expect("five lanes"), 1), "I2C1");
        assert_eq!(names(lanes.get(..4).expect("five lanes"), 4), "I2C1, VBUS, UART and 1 other lane");
        assert_eq!(names(&lanes, 90), "I2C1, VBUS, UART and 87 other lanes");
    }

    #[test]
    fn a_count_names_what_it_counts() {
        let transfers = ("transfer", "transfers");
        assert_eq!(count_text(&[lane("I2C1", Some(38), transfers)]).as_deref(), Some("38 transfers"));
        assert_eq!(count_text(&[lane("I2C1", Some(1), transfers)]).as_deref(), Some("1 transfer"));
        let mixed = [lane("I2C1", Some(38), transfers), lane("VBUS", Some(2), ("sample", "samples"))];
        assert_eq!(count_text(&mixed).as_deref(), Some("40 items"));
    }

    #[test]
    fn a_lane_that_cannot_be_read_leaves_the_count_out() {
        let lanes = [lane("I2C1", Some(38), ITEMS), lane("old", None, ITEMS)];
        assert_eq!(count_text(&lanes), None);
        assert_eq!(count_text(&[]), None);
    }

    #[test]
    fn a_link_is_never_called_nothing() {
        assert_eq!(link_name("\r\n "), "timeline");
        assert_eq!(link_name("I2C\x1b1"), "I2C1");
        assert!(link_name(&"µ".repeat(90)).len() <= MARKER_NAME_MAX);
    }
}

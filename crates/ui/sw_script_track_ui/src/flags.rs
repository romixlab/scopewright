//! What a flag of the lane says of its script, and which flags share a place.

use crate::{armed, checks};
use egui::{Color32, Context};
use eventfull_timeline::theme::Theme;
use sw_api_types::{SessionTime, TimeRange};
use sw_script_api::{ChecksOwned, EntriesSwitch, EntryPlace, ScriptEntryInfoOwned, ScriptEntryStateOwned};
use ve_theme::Tokens;
use ve_theme::icons::ph;
use ww_si::units::Item;
use ww_si::{Index, Millis};

/// The least lateness the lane tells: less a person does not see.
const LATE_TOLD: Millis<u32> = Millis::new(50);

/// How much of its colour the result of a check keeps once it is old.
const OLD: f32 = 0.5;

/// Most rows of the lane: what stands at one time past them shares the last.
pub(crate) const ROWS_MAX: usize = 4;

/// How a script stands, as its flag looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Look {
    Quiet,
    Runs,
    /// A recording has it wait for what it looks for.
    Live,
    Went,
    Warns,
    Fails,
    /// A check found all as it should be; one that is old is of data, a script or settings that changed since.
    Passed {
        is_old: bool,
    },
    /// A check found some of it not so.
    Broke {
        is_old: bool,
    },
}

impl Look {
    pub(crate) fn colour(self, theme: &Theme, ctx: &Context) -> Color32 {
        let c = &theme.colors;
        match self {
            Self::Quiet => c.ink3,
            Self::Runs => c.accent,
            Self::Live => Tokens::of(ctx, ctx.theme()).colors.good,
            Self::Went => c.ink2,
            Self::Warns => c.warn,
            Self::Fails | Self::Broke { is_old: false } => c.error,
            Self::Broke { is_old: true } => c.error.gamma_multiply(OLD),
            Self::Passed { is_old } => {
                let good = Tokens::of(ctx, ctx.theme()).colors.good;
                if is_old { good.gamma_multiply(OLD) } else { good }
            }
        }
    }

    pub(crate) const fn icon(self) -> &'static str {
        match self {
            Self::Quiet => ph::CODE,
            Self::Runs => ph::PLAY,
            Self::Live => ph::PULSE,
            Self::Went | Self::Passed { .. } => ph::CHECK,
            Self::Warns => ph::WARNING,
            Self::Fails | Self::Broke { .. } => ph::WARNING_OCTAGON,
        }
    }
}

/// What tells how the entries stand: whether play starts any, what the checks found, and what those wait for that a recording
/// starts.
#[derive(Clone, Copy)]
pub(crate) struct Told<'a> {
    pub(crate) switch: EntriesSwitch,
    pub(crate) checks: Option<&'a ChecksOwned>,
    /// Whether the person agreed to what the scripts do; `None` until it is read.
    pub(crate) is_agreed: Option<bool>,
    /// A recording goes on.
    pub(crate) records: bool,
}

impl Told<'_> {
    /// How `entry` stands, in a word or two.
    pub(crate) fn word(&self, entry: &ScriptEntryInfoOwned) -> (String, Look) {
        let word_of = || word(entry, self.switch);
        checks::word(entry, self.checks).or_else(|| armed::word(entry, *self)).unwrap_or_else(word_of)
    }

    /// Why it does, a sentence for its card; `None` where the word says it all.
    pub(crate) fn why(&self, entry: &ScriptEntryInfoOwned) -> Option<String> {
        checks::why(entry, self.checks).or_else(|| armed::why(entry, *self)).or_else(|| why(entry))
    }

    /// Where a click on it goes; `None` for one that a click only selects.
    pub(crate) fn first(&self, entry: &ScriptEntryInfoOwned) -> Option<SessionTime> {
        checks::first(entry, self.checks)
    }
}

/// The state of `entry` in a word or two, while `switch` says whether play starts any.
fn word(entry: &ScriptEntryInfoOwned, switch: EntriesSwitch) -> (String, Look) {
    let plain = |word: &str, look| (word.to_owned(), look);
    let is_off = !entry.is_on || switch != EntriesSwitch::On;
    match &entry.state {
        ScriptEntryStateOwned::Running(_) => plain("running", Look::Runs),
        ScriptEntryStateOwned::Ending(_) => plain("ending", Look::Runs),
        ScriptEntryStateOwned::Waiting => plain("waiting", Look::Warns),
        ScriptEntryStateOwned::Failed { .. } => plain("failed", Look::Fails),
        ScriptEntryStateOwned::Refused { .. } => plain("did not start", Look::Fails),
        _ if is_off => plain("off", Look::Quiet),
        ScriptEntryStateOwned::Ran(_) => ran(entry),
        ScriptEntryStateOwned::Idle => plain("not started", Look::Quiet),
        state => ended(state),
    }
}

/// The state of an entry whose script did not run to its end.
fn ended(state: &ScriptEntryStateOwned) -> (String, Look) {
    let plain = |word: &str, look| (word.to_owned(), look);
    match state {
        ScriptEntryStateOwned::Stopped(_) => plain("stopped", Look::Went),
        ScriptEntryStateOwned::Skipped(_) => plain("skipped", Look::Warns),
        _ => plain("in a state this version does not know", Look::Quiet),
    }
}

/// That `entry` ran, and how late where a person may care.
fn ran(entry: &ScriptEntryInfoOwned) -> (String, Look) {
    match entry.late.filter(|late| *late >= LATE_TOLD) {
        Some(late) => (format!("ran {late:#} late"), Look::Warns),
        None => ("ran".to_owned(), Look::Went),
    }
}

/// Why `entry` stands as it does, a sentence for its card; `None` where the word says it all.
fn why(entry: &ScriptEntryInfoOwned) -> Option<String> {
    match &entry.state {
        ScriptEntryStateOwned::Failed { error, .. } => Some(match error.at {
            Some(at) => format!("Line {}: {}", at.line, error.message.as_str()),
            None => error.message.to_string(),
        }),
        ScriptEntryStateOwned::Refused { why } => Some(why.to_string()),
        ScriptEntryStateOwned::Skipped(why) => Some(why.to_string()),
        ScriptEntryStateOwned::Waiting => Some("As many scripts run as may at once: it starts when one ends".to_owned()),
        ScriptEntryStateOwned::Ending(_) => Some("Play left it: what the script does at its end still runs".to_owned()),
        _ => None,
    }
}

/// The name of the script of `entry`, or that it is gone.
pub(crate) fn name(entry: &ScriptEntryInfoOwned) -> &str {
    entry.name.as_ref().map_or("a script that is gone", |name| name.as_str())
}

/// Where `entry` starts; `None` off the timeline.
pub(crate) fn start(entry: &ScriptEntryInfoOwned) -> Option<SessionTime> {
    match entry.place? {
        EntryPlace::Moment(at) => Some(at),
        EntryPlace::Stretch(range) | EntryPlace::OnTrack { range, .. } => Some(range.start),
        EntryPlace::Unknown(_) => None,
    }
}

/// The span that `entry` is over; `None` for one at a time.
pub(crate) const fn stretch(entry: &ScriptEntryInfoOwned) -> Option<TimeRange> {
    match entry.place {
        Some(EntryPlace::Stretch(range) | EntryPlace::OnTrack { range, .. }) => Some(range),
        _ => None,
    }
}

/// The row of each of `entries`, which are in order of their start. The flags share the first; the bars stand under it, those
/// at one time in rows of their own. What finds none of [ROWS_MAX] free goes into the last.
pub(crate) fn rows(entries: &[ScriptEntryInfoOwned]) -> Vec<usize> {
    let has_flags = entries.iter().any(|entry| start(entry).is_some() && stretch(entry).is_none());
    let first = usize::from(has_flags);
    // when each row of bars is free again
    let mut free: Vec<SessionTime> = Vec::new();
    let row = |entry: &ScriptEntryInfoOwned| {
        let Some(range) = stretch(entry) else { return 0 };
        if let Some((n, at)) = free.iter_mut().enumerate().find(|(_, at)| **at <= range.start) {
            *at = range.end;
            return first + n;
        }
        if first + free.len() < ROWS_MAX {
            free.push(range.end);
        } else if let Some(at) = free.last_mut().filter(|at| **at < range.end) {
            *at = range.end;
        }
        first + free.len() - 1
    };
    entries.iter().map(row).collect()
}

/// Where an entry stands on the lane, in points along it, cut to what is on screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    /// The entry, by its place in the list.
    pub(crate) n: Index<Item, u32>,
    pub(crate) from: f32,
    /// Its end; its start again for one at a time.
    pub(crate) to: f32,
}

/// A place of the lane for one flag or bar, or for several too close to part.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Spot {
    /// Points along the lane where it starts.
    pub(crate) at: f32,
    /// Where the last of its spans ends; its start again for flags.
    pub(crate) to: f32,
    /// How much room it has.
    pub(crate) room: f32,
    /// The entries, by their place in the list.
    pub(crate) group: Vec<Index<Item, u32>>,
}

/// What `list` holds at the place `n`.
pub(crate) fn nth<T>(list: &[T], n: Index<Item, u32>) -> Option<&T> {
    list.get(usize::try_from(n.get()).ok()?)
}

impl Spot {
    /// Whether it is drawn as a bar over its span: a span shorter than `least`, the least room of a flag, is a flag.
    pub(crate) fn is_bar(&self, least: f32) -> bool {
        self.to - self.at >= least
    }
}

/// The spots of the `places` of one row, in order, on a lane `len` points long: none has less room than `least`, and an
/// entry without room joins the one before.
pub(crate) fn spots(places: impl IntoIterator<Item = Place>, (len, least): (f32, f32)) -> Vec<Spot> {
    let mut out: Vec<Spot> = Vec::new();
    for Place { n, from, to } in places {
        match out.last_mut() {
            Some(last) if from - last.at < least.max(last.to - last.at) => {
                last.group.push(n);
                // a flag has no end: one that joins makes no span
                if to > from {
                    last.to = last.to.max(to);
                }
            }
            last => {
                if let Some(last) = last {
                    last.room = from - last.at;
                }
                let room = (len - from).max(least);
                out.push(Spot { at: from, to, room, group: vec![n] });
            }
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{Place, ROWS_MAX, Spot, rows, spots};
    use sw_api_types::eventfull_core::{ProjectId, ProjectRef};
    use sw_api_types::{EntryRef, SessionTime, TimeRange};
    use sw_script_api::{EntryPasses, EntryPlace, EntryRuns, EntryWays, EntryWhen, ScriptEntryInfoOwned, ScriptEntryStateOwned, ScriptId};
    use ww_api::prelude::MaxLen;
    use ww_si::{Index, Nanos};

    const LANE: (f32, f32) = (1_000.0, 80.0);

    fn place(n: u32, from: f32, to: f32) -> Place {
        Place { n: Index::new(n), from, to }
    }

    fn spot((at, to): (f32, f32), room: f32, group: &[u32]) -> Spot {
        let group = group.iter().copied().map(Index::new).collect();
        Spot { at, to, room, group }
    }

    #[test]
    fn flags_too_close_share_a_place_and_the_others_part() {
        let made = spots([(0, 0.0), (1, 30.0), (2, 100.0), (3, 990.0)].map(|(n, at)| place(n, at, at)), LANE);
        let flag = |at, room, group: &[u32]| spot((at, at), room, group);
        assert_eq!(made, [flag(0.0, 100.0, &[0, 1]), flag(100.0, 890.0, &[2]), flag(990.0, 80.0, &[3])]);
        assert!(spots([], LANE).is_empty());
    }

    #[test]
    fn a_flag_that_joins_a_short_span_makes_it_no_longer() {
        let made = spots([place(0, 0.0, 10.0), place(1, 30.0, 30.0)], LANE);
        assert_eq!(made, [spot((0.0, 10.0), 1_000.0, &[0, 1])]);
    }

    #[test]
    fn bars_that_touch_part_and_bars_that_overlap_join() {
        let made = spots(
            [
                place(0, 0.0, 200.0),
                place(1, 200.0, 400.0),
                place(2, 300.0, 500.0),
                place(3, 600.0, 610.0),
            ],
            LANE,
        );
        let bars = [
            spot((0.0, 200.0), 200.0, &[0]),
            spot((200.0, 500.0), 400.0, &[1, 2]),
            spot((600.0, 610.0), 400.0, &[3]),
        ];
        assert_eq!(made, bars);
        assert_eq!(made.iter().map(|spot| spot.is_bar(LANE.1)).collect::<Vec<_>>(), [true, true, false]);
    }

    pub(crate) fn entry(place: EntryPlace) -> ScriptEntryInfoOwned {
        let id = EntryRef::Project(ProjectRef { project: ProjectId([1; 16]), ordinal: 1 });
        ScriptEntryInfoOwned {
            entry: id,
            version: id,
            place: Some(place),
            script: ScriptId(1),
            name: None,
            when: EntryWhen {
                runs: EntryRuns::InPlay,
                ways: EntryWays::Forwards,
                passes: EntryPasses::Each,
            },
            is_on: true,
            settings: MaxLen::default(),
            state: ScriptEntryStateOwned::Idle,
            late: None,
        }
    }

    pub(crate) fn at(at: i64) -> SessionTime {
        SessionTime::new(Nanos::new(at))
    }

    pub(crate) fn over(start: i64, end: i64) -> ScriptEntryInfoOwned {
        entry(EntryPlace::Stretch(TimeRange { start: at(start), end: at(end) }))
    }

    #[test]
    fn bars_at_one_time_take_rows_under_the_flags() {
        assert_eq!(rows(&[over(0, 10), over(5, 20), over(10, 30)]), [0, 1, 0], "one that touches takes the free row");
        assert_eq!(rows(&[over(0, 10), entry(EntryPlace::Moment(at(5))), over(5, 20)]), [1, 0, 2]);
        let many: Vec<_> = (0..6).map(|n| over(n, 100)).collect();
        assert_eq!(rows(&many), [0, 1, 2, 3, 3, 3]);
        assert_eq!(ROWS_MAX, 4);
    }
}

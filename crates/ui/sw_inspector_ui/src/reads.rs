//! What the list reads, off the frame, through the command API: the tracks, and what they say at the playhead and at the
//! second mark (TL-382). One read of values runs at a time, and only for the rows in sight.

use crate::rows::Row;
use egui::Context;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use sw_api::Caller;
use sw_api::sw_api_types::{SessionTime, TrackRef};
use sw_api::sw_capture_api::{
    TRACKS_PAGE_MAX, TrackFilterOwned, TrackInfoOwned, VALUES_PAGE_MAX, VALUES_TRACKS_MAX, ValueAtOwned, ValuesQueryOwned,
};
use sw_panels::{Api, Failed, Started};
use ve_basics::calls::im_promise::Spec;
use ww_api::prelude::MaxLen;
use ww_si::Millis;

/// Most pages of tracks one read lists.
const TRACK_PAGES_MAX: usize = 200;
/// The shortest time between two reads of values: faster than that no digit is read.
const PACE: Millis<u64> = Millis::new(100);
/// How long until values are read again though nothing moved: a recording may have reached the playhead, or the last read
/// failed.
const AGAIN: Millis<u64> = Millis::new(1_000);

/// The tracks of the project.
#[derive(Debug, Clone, Default)]
pub(crate) struct Tracks {
    pub(crate) list: Vec<TrackInfoOwned>,
    /// There are more than one read lists.
    pub(crate) is_cut: bool,
}

/// Lists the tracks of the project.
pub(crate) async fn tracks(api: Caller) -> Result<Tracks, Failed> {
    let filter = TrackFilterOwned { tape: None, source: None, name: None };
    let limit = u16::try_from(TRACKS_PAGE_MAX).unwrap_or(u16::MAX);
    let (mut list, mut after) = (Vec::new(), None);
    for _page in 0..TRACK_PAGES_MAX {
        let page = api.capture().tracks(&api.cx(), filter.clone(), after, limit).await?;
        list.extend(page.tracks.into_inner());
        after = page.next;
        if after.is_none() {
            break;
        }
    }
    Ok(Tracks { list, is_cut: after.is_some() })
}

/// What tracks say at one time.
pub(crate) type Said = HashMap<TrackRef, ValueAtOwned>;

/// Which values to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Asked {
    /// The playhead, and the tracks read there.
    pub(crate) now: (SessionTime, Vec<TrackRef>),
    /// The second mark, and the tracks read there.
    pub(crate) mark: Option<(SessionTime, Vec<TrackRef>)>,
}

/// The values of one read.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Answer {
    /// The playhead they are of.
    pub(crate) at: SessionTime,
    pub(crate) now: Said,
    /// The second mark and the values there.
    pub(crate) mark: Option<(SessionTime, Said)>,
}

/// Reads the values `asked` for.
pub(crate) async fn read(api: Caller, asked: Asked) -> Result<Answer, Failed> {
    let (at, tracks) = asked.now;
    let now = values(&api, &tracks, at).await?;
    let mark = match asked.mark {
        Some((at, tracks)) => Some((at, values(&api, &tracks, at).await?)),
        None => None,
    };
    Ok(Answer { at, now, mark })
}

/// What `tracks` say at `at`; one that is gone has no value.
async fn values(api: &Caller, tracks: &[TrackRef], at: SessionTime) -> Result<Said, Failed> {
    let limit = u16::try_from(VALUES_PAGE_MAX).unwrap_or(u16::MAX);
    // named twice, a track would make the next call's list differ from its cursor's
    let mut seen = HashSet::new();
    let tracks: Vec<TrackRef> = tracks.iter().copied().filter(|track| seen.insert(*track)).collect();
    let mut said = Said::with_capacity(tracks.len());
    for named in tracks.chunks(VALUES_TRACKS_MAX) {
        let mut query = ValuesQueryOwned {
            tracks: MaxLen::new(named.to_vec()).map_err(|error| Failed::new(error.to_string()))?,
            at,
            after: None,
            limit,
        };
        // each page tells of one track at least
        for _page in named {
            let page = api.capture().values_at(&api.cx(), query.clone()).await?;
            said.extend(page.values.into_inner().into_iter().map(|value| (value.track, value.value)));
            query.after = page.next;
            if query.after.is_none() {
                break;
            }
        }
    }
    Ok(said)
}

/// What the runs of `row` say together: the value that began last, else why none of them has one.
pub(crate) fn of_row<'s>(row: &Row, said: &'s Said) -> Option<(TrackRef, &'s ValueAtOwned)> {
    let values = row.runs.iter().filter_map(|track| Some((*track, said.get(track)?)));
    values.max_by_key(|(_, value)| weight(value))
}

/// How much a value of one run counts beside those of the others of its lane, the least first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Weight {
    Unknown,
    Empty,
    /// The first to come counts most.
    Before(core::cmp::Reverse<SessionTime>),
    Ended(SessionTime),
    Unreadable,
    Gap(SessionTime),
    Held(SessionTime),
}

fn weight(value: &ValueAtOwned) -> Weight {
    match value {
        ValueAtOwned::Held(held) => Weight::Held(held.since),
        ValueAtOwned::Gap { from, .. } => Weight::Gap(*from),
        ValueAtOwned::Unreadable => Weight::Unreadable,
        ValueAtOwned::Ended { at } => Weight::Ended(*at),
        ValueAtOwned::BeforeFirst { first } => Weight::Before(core::cmp::Reverse(*first)),
        ValueAtOwned::Empty => Weight::Empty,
        ValueAtOwned::Unknown(_) => Weight::Unknown,
    }
}

/// The values on screen, and the one read of them that may run.
pub(crate) struct Values {
    calls: Started<Answer>,
    asked: Option<Asked>,
    /// When the last read started, on the window's clock.
    started: Millis<u64>,
    pub(crate) answer: Option<Answer>,
    /// Why the last read failed.
    pub(crate) failed: Option<String>,
}

impl Default for Values {
    fn default() -> Self {
        Self {
            calls: Started::with_max(1),
            asked: None,
            started: Millis::new(0),
            answer: None,
            failed: None,
        }
    }
}

impl Values {
    /// Takes the read that ended.
    pub(crate) fn poll(&mut self) {
        for done in self.calls.poll() {
            match done {
                Ok(answer) => (self.answer, self.failed) = (Some(answer), None),
                Err(failure) => self.failed = Some(failure.to_string()),
            }
        }
    }

    /// Reads what is `asked` for where that is due: it changed, or something is still recorded, `grows`.
    pub(crate) fn ask(&mut self, ctx: &Context, api: &Api, (asked, grows): (Asked, bool)) {
        if !self.calls.is_empty() {
            return;
        }
        let (now, is_new) = (sw_panels::window_time(ctx), self.asked.as_ref() != Some(&asked));
        let Some(wait) = wait((self.asked.is_some(), is_new), grows || self.failed.is_some()) else {
            return;
        };
        let due = self.started.saturating_add(wait);
        if now < due {
            ctx.request_repaint_after(due.saturating_sub(now).into());
            return;
        }
        self.started = now;
        self.asked = Some(asked.clone());
        let call = move |caller: Caller| read(caller, asked.clone());
        if let Err(full) = self.calls.start(|| spawned(api, call)) {
            self.failed = Some(full.to_string());
        }
    }
}

/// How long after the start of the last read the next one is due: `None` for never. Nothing was read before, or what is
/// asked for `is_new`; `again` where the same may read otherwise by then.
fn wait((was_read, is_new): (bool, bool), again: bool) -> Option<Millis<u64>> {
    match (was_read, is_new, again) {
        (false, ..) => Some(Millis::new(0)),
        (true, true, _) => Some(PACE),
        (true, false, true) => Some(AGAIN),
        (true, false, false) => None,
    }
}

/// The read `call` makes, on `api`'s runtime; a transient failure is tried again.
fn spawned<F>(api: &Api, call: impl Fn(Caller) -> F + Send + 'static) -> ve_basics::calls::im_promise::Promise<Answer, Failed>
where
    F: Future<Output = Result<Answer, Failed>> + Send + 'static,
{
    sw_panels::run(api, Spec::read("inspector.values"), call)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::rows::tests::track;
    use sw_api::sw_api_types::TrackId;
    use sw_api::sw_capture_api::{HeldValueOwned, ItemPlace, ValueNumberOwned};
    use ww_si::{Index, Nanos};

    pub(crate) fn at(nanos: i64) -> SessionTime {
        SessionTime::new(Nanos::new(nanos))
    }

    /// A value of `line` since `since`, the next one due at `due`.
    pub(crate) fn held(line: &str, number: Option<(f64, &str)>, (since, due): (i64, Option<i64>)) -> HeldValueOwned {
        HeldValueOwned {
            item: ItemPlace { track: track(1, 1), at: at(since), nth: Index::new(0) },
            lasting: None,
            since: at(since),
            end: None,
            line: MaxLen::new(line.to_owned()).expect("short"),
            number: number.map(|(number, unit)| ValueNumberOwned {
                number,
                unit: MaxLen::new(unit.to_owned()).expect("short"),
                uncertainty: None,
            }),
            due: due.map(at),
        }
    }

    #[test]
    fn the_run_whose_value_began_last_speaks_for_a_lane() {
        let row = Row {
            track: TrackId(1),
            name: "volts".to_owned(),
            first: track(1, 1),
            runs: vec![track(1, 1), track(2, 1), track(3, 1)],
            is_shown: None,
        };
        let mut said = Said::new();
        assert_eq!(of_row(&row, &said), None);
        said.insert(track(1, 1), ValueAtOwned::Ended { at: at(10) });
        said.insert(track(3, 1), ValueAtOwned::BeforeFirst { first: at(50) });
        assert_eq!(of_row(&row, &said).map(|(run, _)| run), Some(track(1, 1)), "between two runs, the one before");
        said.insert(track(2, 1), ValueAtOwned::Held(held("1 V", None, (20, None))));
        assert_eq!(of_row(&row, &said).map(|(run, _)| run), Some(track(2, 1)));
        said.insert(track(1, 1), ValueAtOwned::Held(held("2 V", None, (30, None))));
        assert_eq!(of_row(&row, &said).map(|(run, _)| run), Some(track(1, 1)));
    }

    #[test]
    fn the_same_is_read_again_only_while_it_may_change() {
        assert_eq!(wait((false, true), false), Some(Millis::new(0)));
        assert_eq!(wait((true, true), false), Some(PACE), "the playhead moved");
        assert_eq!(wait((true, false), true), Some(AGAIN));
        assert_eq!(wait((true, false), false), None, "it stands and nothing records");
    }
}

//! The rows of the list: every track of the project once, grouped as the timeline groups its lanes (TL-382).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use sw_api::sw_api_types::{RunId, SessionTime, TrackId, TrackRef};
use sw_api::sw_capture_api::TrackInfoOwned;
use sw_timeline_ui::ListedLane;

/// The group of the tracks the timeline has no lane for.
const NO_LANE: &str = "Not on the timeline";
/// The group of the tracks of no file and no device, while no timeline told its lanes.
const OTHERS: &str = "Other tracks";
/// The group of the lanes outside of all groups.
const NO_GROUP: &str = "Without a group";
/// Most runs of one lane that are read at a time: those that started last before it, as an earlier one ended long ago.
const RUNS_READ_MAX: usize = 8;

/// A row: a track in all its runs, or in the one run its lane shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row {
    /// The track.
    pub(crate) track: TrackId,
    /// Its name, as `capture.tracks` lists it.
    pub(crate) name: String,
    /// The track in the first of its runs, which tells the row apart from the others.
    pub(crate) first: TrackRef,
    /// The track in each run it shows, in the order listed.
    pub(crate) runs: Vec<TrackRef>,
    /// Whether the timeline lists its lane; `None` while no timeline told its lanes.
    pub(crate) is_shown: Option<bool>,
}

/// The rows of one group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Group {
    pub(crate) name: Arc<str>,
    pub(crate) rows: Vec<Row>,
}

/// The groups gathered so far, in the order they first came.
#[derive(Default)]
struct Groups {
    all: Vec<Group>,
    places: HashMap<Arc<str>, usize>,
}

impl Groups {
    fn add(&mut self, name: &Arc<str>, row: Row) {
        let place = *self.places.entry(Arc::clone(name)).or_insert(self.all.len());
        match self.all.get_mut(place) {
            Some(group) => group.rows.push(row),
            None => self.all.push(Group { name: Arc::clone(name), rows: vec![row] }),
        }
    }
}

/// `tracks` in the order and the groups of the timeline's `lanes`, those it has no lane for at the end; without lanes, by the
/// file or the device they come from.
pub(crate) fn grouped(tracks: &[TrackInfoOwned], lanes: Option<&[ListedLane]>) -> Vec<Group> {
    let mut by_track: HashMap<TrackId, Vec<&TrackInfoOwned>> = HashMap::new();
    for info in tracks {
        by_track.entry(info.track.track).or_default().push(info);
    }
    let mut groups = Groups::default();
    let mut listed: HashSet<TrackRef> = HashSet::new();
    let no_group: Arc<str> = NO_GROUP.into();
    for lane in lanes.unwrap_or_default() {
        let infos = by_track.get(&lane.track).into_iter().flatten().copied();
        let infos: Vec<_> = infos.filter(|info| lane.run.is_none_or(|run| run == info.track.run)).collect();
        if let Some(row) = row(&infos, Some(lane.is_shown)) {
            listed.extend(&row.runs);
            groups.add(if lane.group.is_empty() { &no_group } else { &lane.group }, row);
        }
    }
    let is_told = lanes.is_some();
    let mut done: HashSet<TrackId> = HashSet::new();
    for info in tracks {
        if listed.contains(&info.track) || !done.insert(info.track.track) {
            continue;
        }
        let infos = by_track.get(&info.track.track).into_iter().flatten().copied();
        let infos: Vec<_> = infos.filter(|info| !listed.contains(&info.track)).collect();
        if let Some(row) = row(&infos, is_told.then_some(false)) {
            groups.add(&if is_told { NO_LANE.into() } else { origin(info) }, row);
        }
    }
    groups.all
}

/// The row of the runs `infos` of one track, called as the last one is; `None` without a run.
fn row(infos: &[&TrackInfoOwned], is_shown: Option<bool>) -> Option<Row> {
    let (first, last) = (infos.first()?.track, infos.last()?);
    Some(Row {
        track: last.track.track,
        name: sw_panels::shown_name(last.name.as_str()),
        first,
        runs: infos.iter().map(|info| info.track).collect(),
        is_shown,
    })
}

/// What `info` comes from: its file, else its device.
fn origin(info: &TrackInfoOwned) -> Arc<str> {
    let file = info.file.as_ref().map(|file| file.as_str());
    let role = info.source.as_ref().map(|source| source.role.0.as_str());
    file.or(role).map_or_else(|| OTHERS.into(), |name| sw_panels::shown_name(name).into())
}

/// Which rows are listed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Filter {
    /// Words that the name and the group of a row hold together, in any case.
    pub(crate) text: String,
    /// Only the lanes the timeline lists.
    pub(crate) only_shown: bool,
}

impl Filter {
    /// The rows of `groups` that it lets through, without the groups that have none.
    pub(crate) fn of(&self, groups: &[Group]) -> Vec<Group> {
        let words: Vec<String> = self.text.split_whitespace().map(str::to_lowercase).collect();
        let is_in = |group: &Group, row: &Row| {
            let whole = format!("{} {}", group.name, row.name).to_lowercase();
            // without a timeline nothing is known to be out of it
            let is_shown = !self.only_shown || row.is_shown != Some(false);
            is_shown && words.iter().all(|word| whole.contains(word.as_str()))
        };
        let kept = groups.iter().map(|group| Group {
            name: Arc::clone(&group.name),
            rows: group.rows.iter().filter(|row| is_in(group, row)).cloned().collect(),
        });
        kept.filter(|group| !group.rows.is_empty()).collect()
    }
}

/// The runs of `row` that may hold a value at `at`: the last [RUNS_READ_MAX] that started by then and the first one after,
/// where `start` knows when a run starts; one it does not know is always among them.
pub(crate) fn runs_at(row: &Row, at: SessionTime, mut start: impl FnMut(RunId) -> Option<SessionTime>) -> Vec<TrackRef> {
    let mut runs = Vec::new();
    let mut started = Vec::new();
    let mut next: Option<(SessionTime, TrackRef)> = None;
    for track in &row.runs {
        match start(track.run) {
            None => runs.push(*track),
            Some(start) if start <= at => started.push((start, *track)),
            Some(start) if next.is_none_or(|(sooner, _)| start < sooner) => next = Some((start, *track)),
            Some(_) => {}
        }
    }
    // a stable order: of two that started together, the one listed later is read
    started.sort_by_key(|(start, _)| *start);
    let first = started.len().saturating_sub(RUNS_READ_MAX);
    runs.extend(started.into_iter().skip(first).chain(next).map(|(_, track)| track));
    runs
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use sw_api::sw_capture_api::TrackKind;
    use ww_api::prelude::MaxLen;
    use ww_si::Nanos;

    pub(crate) fn track(run: u16, track: u64) -> TrackRef {
        TrackRef {
            run: RunId { record: [1; 16], nonce: run.into() },
            track: TrackId(track),
        }
    }

    fn info(at: TrackRef, name: &str, file: Option<&str>) -> TrackInfoOwned {
        let named = |text: &str| MaxLen::new(text.to_owned()).expect("short");
        TrackInfoOwned {
            track: at,
            source: None,
            name: named(name),
            file: file.map(named),
            computed_from: MaxLen::default(),
            kind: TrackKind::State,
            tape: None,
            open: false,
            on_timeline: true,
        }
    }

    fn told(groups: &[Group]) -> Vec<(&str, Vec<(&str, usize)>)> {
        fn rows(group: &Group) -> Vec<(&str, usize)> {
            group.rows.iter().map(|row| (row.name.as_str(), row.runs.len())).collect()
        }
        groups.iter().map(|group| (&*group.name, rows(group))).collect()
    }

    fn infos() -> Vec<TrackInfoOwned> {
        vec![
            info(track(1, 1), "volts", None),
            info(track(1, 2), "amps", None),
            info(track(2, 1), "volts", None),
            info(track(3, 3), "Sound", Some("hum.wav")),
        ]
    }

    #[test]
    fn a_track_is_one_row_in_the_group_of_its_lane() {
        let lane = |track, group: &str, is_shown| ListedLane { track: TrackId(track), run: None, group: group.into(), is_shown };
        let lanes = [lane(2, "pw0", true), lane(1, "pw0", false), lane(9, "gone", true)];
        let groups = grouped(&infos(), Some(&lanes));
        assert_eq!(told(&groups), [("pw0", vec![("amps", 1), ("volts", 2)]), (NO_LANE, vec![("Sound", 1)])]);

        let shown = Filter { only_shown: true, ..Filter::default() };
        assert_eq!(told(&shown.of(&groups)), [("pw0", vec![("amps", 1)])]);
        let named = Filter { text: "VOL pw".to_owned(), only_shown: false };
        assert_eq!(told(&named.of(&groups)), [("pw0", vec![("volts", 2)])], "words of the group count too");
    }

    #[test]
    fn a_lane_of_one_run_has_that_run_alone() {
        let lanes = [ListedLane {
            track: TrackId(1),
            run: Some(track(2, 1).run),
            group: "".into(),
            is_shown: true,
        }];
        let groups = grouped(&infos(), Some(&lanes));
        assert_eq!(groups[0].rows[0].runs, [track(2, 1)]);
        assert_eq!(&*groups[0].name, NO_GROUP);
        assert_eq!(
            told(&groups)[1],
            (NO_LANE, vec![("volts", 1), ("amps", 1), ("Sound", 1)]),
            "its other run is not lost"
        );
    }

    #[test]
    fn without_a_timeline_tracks_are_grouped_by_what_they_come_from() {
        let groups = grouped(&infos(), None);
        assert_eq!(told(&groups), [(OTHERS, vec![("volts", 2), ("amps", 1)]), ("hum.wav", vec![("Sound", 1)])]);
        let shown = Filter { only_shown: true, ..Filter::default() };
        assert_eq!(shown.of(&groups).len(), 2, "nothing is known to be off the timeline");
    }

    #[test]
    fn of_many_runs_the_last_before_the_time_and_the_next_are_read() {
        let row = Row {
            track: TrackId(1),
            name: "volts".to_owned(),
            first: track(0, 1),
            runs: (0..40).map(|run| track(run, 1)).collect(),
            is_shown: None,
        };
        let second = |at: i64| SessionTime::new(Nanos::new(at));
        // the last one's start is not known
        let start =
            |run: RunId| (run != track(39, 1).run).then(|| second(row.runs.iter().position(|at| at.run == run).map_or(0, |at| at as i64)));
        let read = runs_at(&row, second(20), start);
        let expected: Vec<_> = [39].into_iter().chain(13..=20).chain([21]).map(|run| track(run, 1)).collect();
        assert_eq!(read, expected);
    }
}

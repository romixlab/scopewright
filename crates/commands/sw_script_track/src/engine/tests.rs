//! What play starts and leaves, on made-up entries and times.

use super::*;
use sw_api_types::eventfull_core::{ProjectId, ProjectRef};
use sw_view_api::PlayCourse;

fn time(at: i64) -> SessionTime {
    SessionTime::new(Nanos::new(at))
}

fn id(ordinal: u64) -> EntryRef {
    EntryRef::Project(ProjectRef { project: ProjectId([1; 16]), ordinal })
}

fn moment(number: u64, at: i64) -> Entry {
    let when = EntryWhen {
        runs: EntryRuns::InPlay,
        ways: EntryWays::Forwards,
        passes: EntryPasses::Each,
    };
    Entry {
        entry: id(number),
        script: ScriptId(1),
        place: EntryPlace::Moment(time(at)),
        when,
    }
}

/// Play from `at`, told at the host time `when`.
fn plays((at, when): (i64, i64), speed: i8) -> PlayCourse {
    PlayCourse {
        at: time(at),
        when: time(when),
        speed,
        looped: None,
        until: None,
        asked_by: None,
    }
}

fn started(due: &Due) -> Vec<(EntryRef, i64)> {
    due.starts.iter().map(|met| (met.entry.entry, met.planned.raw())).collect()
}

#[test]
fn play_starts_each_moment_it_crosses() {
    let (mut engine, entries) = (Engine::default(), [moment(1, 100), moment(2, 150), moment(3, 50)]);
    assert_eq!(engine.next_due(&entries), None, "nothing plays");
    engine.told(PlayTold::Playing(plays((100, 1000), 1)));
    assert_eq!(engine.next_due(&entries), Some(time(1000)), "the one it starts on");
    assert_eq!(started(&engine.take_due(&entries, time(1000))), [(id(1), 1000)]);
    assert_eq!(engine.next_due(&entries), Some(time(1050)));
    assert_eq!(started(&engine.take_due(&entries, time(1049))), []);
    assert_eq!(started(&engine.take_due(&entries, time(1300))), [(id(2), 1050)], "late, and when it was to start");
    assert_eq!(engine.next_due(&entries), None);
}

#[test]
fn a_jump_skips_what_lies_between() {
    let (mut engine, entries) = (Engine::default(), [moment(1, 50), moment(2, 150)]);
    engine.told(PlayTold::Playing(plays((0, 1000), 1)));
    engine.told(PlayTold::Playing(plays((100, 1010), 1)));
    assert_eq!(started(&engine.take_due(&entries, time(1100))), [(id(2), 1060)]);
}

#[test]
fn a_correction_skips_nothing_and_starts_nothing_twice() {
    let (mut engine, entries) = (Engine::default(), [moment(1, 50), moment(2, 150)]);
    engine.told(PlayTold::Playing(plays((0, 1000), 1)));
    // the sound was 60 ahead of where the course said 10
    engine.told(PlayTold::Corrected(plays((70, 1010), 1)));
    assert_eq!(started(&engine.take_due(&entries, time(1010))), [(id(1), 990)], "passed on the way");
    // and now behind: it crosses 50 again
    engine.told(PlayTold::Corrected(plays((40, 1020), 1)));
    assert_eq!(started(&engine.take_due(&entries, time(1100))), []);
    assert_eq!(started(&engine.take_due(&entries, time(1130))), [(id(2), 1130)]);
}

#[test]
fn a_pause_starts_nothing_and_old_news_counts_for_nothing() {
    let (mut engine, entries) = (Engine::default(), [moment(1, 50)]);
    engine.told(PlayTold::Playing(plays((0, 1000), 1)));
    engine.told(PlayTold::Playing(plays((49, 900), 1)));
    assert_eq!(engine.next_due(&entries), Some(time(1050)), "the later one was told first");
    engine.told(PlayTold::Paused);
    assert_eq!(engine.take_due(&entries, time(2000)), Due::default());
}

#[test]
fn a_loop_starts_at_each_pass_and_once_per_play_only_once() {
    let mut once = moment(2, 130);
    once.when.passes = EntryPasses::Once;
    let (mut engine, entries) = (Engine::default(), [moment(1, 120), once]);
    let looped = Some(TimeRange { start: time(100), end: time(200) });
    engine.told(PlayTold::Playing(PlayCourse { looped, ..plays((100, 1000), 1) }));
    assert_eq!(started(&engine.take_due(&entries, time(1050))), [(id(1), 1020), (id(2), 1030)]);
    assert_eq!(started(&engine.take_due(&entries, time(1150))), [(id(1), 1120)]);
    assert_eq!(started(&engine.take_due(&entries, time(1450))), [(id(1), 1420)], "passes that went by count once");
    engine.told(PlayTold::Playing(PlayCourse { looped, ..plays((100, 1500), 1) }));
    assert_eq!(started(&engine.take_due(&entries, time(1550))), [(id(1), 1520), (id(2), 1530)], "a new play");
}

#[test]
fn backwards_meets_only_what_runs_both_ways() {
    let mut both = moment(2, 40);
    both.when.ways = EntryWays::Both;
    let (mut engine, entries) = (Engine::default(), [moment(1, 50), both]);
    engine.told(PlayTold::Playing(plays((100, 1000), -2)));
    let due = engine.take_due(&entries, time(1100));
    assert_eq!(started(&due), [(id(2), 1030)]);
    assert_eq!(due.starts[0].speed, -2);
}

#[test]
fn what_comes_within_a_time_is_known_ahead() {
    let (mut engine, entries) = (Engine::default(), [moment(1, 150), moment(2, 120), moment(3, 400), moment(4, 90)]);
    let coming = |engine: &Engine, now, ahead| -> Vec<_> {
        let met = engine.coming(&entries, time(now), Nanos::new(ahead)).into_iter();
        met.map(|met| (met.entry.entry, met.planned.raw())).collect()
    };
    assert_eq!(coming(&engine, 1000, 500), [], "nothing plays");
    engine.told(PlayTold::Playing(plays((100, 1000), 1)));
    assert_eq!(coming(&engine, 1000, 100), [(id(2), 1020), (id(1), 1050)], "the next first, none behind it");
    assert_eq!(coming(&engine, 1030, 270), [(id(1), 1050), (id(3), 1300)]);
    assert_eq!(coming(&engine, 1030, 269), [(id(1), 1050)]);
}

/// An entry over the span from `start` to `end`.
fn stretch(number: u64, start: i64, end: i64) -> Entry {
    Entry {
        place: EntryPlace::Stretch(TimeRange { start: time(start), end: time(end) }),
        ..moment(number, 0)
    }
}

/// The stretches of `due` that play left, and the starts.
type Turned = (Vec<(EntryRef, LeftWhy)>, Vec<(EntryRef, i64)>);

fn turned(due: &Due) -> Turned {
    (due.left.iter().map(|left| (left.entry, left.why)).collect(), started(due))
}

/// Nothing left and nothing started.
const STAYS: Turned = (Vec::new(), Vec::new());

#[test]
fn a_stretch_starts_as_play_enters_and_is_left_at_its_end() {
    let (mut engine, entries) = (Engine::default(), [stretch(1, 120, 150)]);
    engine.told(PlayTold::Playing(plays((100, 1000), 1)));
    assert_eq!(engine.take_due(&entries, time(1000)), Due::default());
    assert_eq!(engine.next_due(&entries), Some(time(1020)));
    assert_eq!(turned(&engine.take_due(&entries, time(1025))), (vec![], vec![(id(1), 1020)]));
    assert!(engine.is_in(id(1)));
    assert_eq!(engine.next_due(&entries), Some(time(1050)), "its end is looked for");
    assert_eq!(turned(&engine.take_due(&entries, time(1049))), STAYS);
    assert_eq!(turned(&engine.take_due(&entries, time(1050))), (vec![(id(1), LeftWhy::Passed)], vec![]));
    assert!(engine.is_out());
    assert_eq!(engine.next_due(&entries), None);
}

#[test]
fn play_that_begins_inside_enters_on_its_time_but_not_at_the_end() {
    let entries = [stretch(1, 120, 150)];
    for (at, starts) in [(119, vec![]), (120, vec![(id(1), 1000)]), (149, vec![(id(1), 1000)]), (150, vec![])] {
        let mut engine = Engine::default();
        engine.told(PlayTold::Playing(plays((at, 1000), 1)));
        assert_eq!(turned(&engine.take_due(&entries, time(1000))), (vec![], starts), "from {at}");
    }
}

#[test]
fn a_stretch_that_went_by_between_two_looks_starts_nothing() {
    let (mut engine, entries) = (Engine::default(), [stretch(1, 120, 150)]);
    engine.told(PlayTold::Playing(plays((100, 1000), 1)));
    assert_eq!(turned(&engine.take_due(&entries, time(1060))), STAYS);
    assert!(engine.is_out());
}

#[test]
fn a_jump_out_leaves_and_a_jump_within_does_not() {
    let (mut engine, entries) = (Engine::default(), [stretch(1, 100, 200), stretch(2, 300, 400)]);
    engine.told(PlayTold::Playing(plays((110, 1000), 1)));
    assert_eq!(started(&engine.take_due(&entries, time(1000))), [(id(1), 1000)]);
    for at in [150, 100, 199] {
        engine.told(PlayTold::Playing(plays((at, 1010), 1)));
        assert_eq!(turned(&engine.take_due(&entries, time(1010))), STAYS, "to {at}");
    }
    engine.told(PlayTold::Playing(plays((350, 1020), 1)));
    let due = engine.take_due(&entries, time(1020));
    assert_eq!(turned(&due), (vec![(id(1), LeftWhy::Jumped)], vec![(id(2), 1020)]), "out of one, into another");
    engine.told(PlayTold::Playing(plays((90, 1030), 1)));
    let due = engine.take_due(&entries, time(1045));
    assert_eq!(turned(&due), (vec![(id(2), LeftWhy::Jumped)], vec![(id(1), 1040)]));
}

#[test]
fn a_loop_enters_at_each_pass_and_one_inside_the_stretch_once() {
    let mut once = stretch(2, 120, 130);
    once.when.passes = EntryPasses::Once;
    let entries = [stretch(1, 150, 250), once, stretch(3, 50, 300), stretch(4, 50, 110)];
    let mut engine = Engine::default();
    let looped = Some(TimeRange { start: time(100), end: time(200) });
    engine.told(PlayTold::Playing(PlayCourse { looped, ..plays((115, 1000), 1) }));
    assert_eq!(turned(&engine.take_due(&entries, time(1000))), (vec![], vec![(id(3), 1000)]));
    assert_eq!(turned(&engine.take_due(&entries, time(1005))), (vec![], vec![(id(2), 1005)]));
    assert_eq!(
        turned(&engine.take_due(&entries, time(1040))),
        (vec![(id(2), LeftWhy::Passed)], vec![(id(1), 1035)])
    );
    assert_eq!(engine.next_due(&entries), Some(time(1085)), "where the loop turns");
    assert_eq!(
        turned(&engine.take_due(&entries, time(1085))),
        (vec![(id(1), LeftWhy::Passed)], vec![(id(4), 1085)])
    );
    // a whole pass and more went by: the last counts, and the one that holds the loop goes on
    let due = engine.take_due(&entries, time(1240));
    let left = vec![(id(4), LeftWhy::Passed)];
    assert_eq!(turned(&due), (left, vec![(id(1), 1235)]));
    assert!(engine.is_in(id(3)));
}

#[test]
fn a_stretch_met_again_after_a_pass_is_left_first() {
    let (mut engine, entries) = (Engine::default(), [stretch(1, 150, 180)]);
    let looped = Some(TimeRange { start: time(100), end: time(200) });
    engine.told(PlayTold::Playing(PlayCourse { looped, ..plays((150, 1000), 1) }));
    assert_eq!(started(&engine.take_due(&entries, time(1000))), [(id(1), 1000)]);
    let due = engine.take_due(&entries, time(1110));
    assert_eq!(turned(&due), (vec![(id(1), LeftWhy::Passed)], vec![(id(1), 1100)]));
}

#[test]
fn backwards_enters_at_the_end_only_what_runs_both_ways() {
    let mut both = stretch(2, 40, 60);
    both.when.ways = EntryWays::Both;
    let (mut engine, entries) = (Engine::default(), [stretch(1, 40, 60), both]);
    engine.told(PlayTold::Playing(plays((100, 1000), -1)));
    assert_eq!(turned(&engine.take_due(&entries, time(1045))), (vec![], vec![(id(2), 1040)]));
    assert_eq!(turned(&engine.take_due(&entries, time(1060))), (vec![(id(2), LeftWhy::Passed)], vec![]));
    // turned around inside: the one stays, the other runs forwards only
    engine.told(PlayTold::Playing(plays((50, 1100), 1)));
    assert_eq!(started(&engine.take_due(&entries, time(1100))), [(id(1), 1100), (id(2), 1100)]);
    engine.told(PlayTold::Playing(plays((55, 1105), -1)));
    assert_eq!(turned(&engine.take_due(&entries, time(1105))), (vec![(id(1), LeftWhy::Jumped)], vec![]));
}

#[test]
fn a_pause_leaves_no_stretch_and_play_that_goes_on_starts_none_twice() {
    let (mut engine, entries) = (Engine::default(), [stretch(1, 100, 200)]);
    engine.told(PlayTold::Playing(plays((110, 1000), 1)));
    assert_eq!(started(&engine.take_due(&entries, time(1000))), [(id(1), 1000)]);
    engine.told(PlayTold::Paused);
    assert_eq!(engine.take_due(&entries, time(1500)), Due::default());
    assert!(!engine.is_out());
    engine.told(PlayTold::Playing(plays((120, 2000), 1)));
    assert_eq!(turned(&engine.take_due(&entries, time(2010))), STAYS);
    // the cursor was put elsewhere while it paused
    engine.told(PlayTold::Paused);
    engine.told(PlayTold::Playing(plays((300, 3000), 1)));
    assert_eq!(turned(&engine.take_due(&entries, time(3000))), (vec![(id(1), LeftWhy::Jumped)], vec![]));
}

#[test]
fn a_correction_at_an_edge_neither_leaves_nor_enters_twice() {
    let (mut engine, entries) = (Engine::default(), [stretch(1, 50, 100)]);
    engine.told(PlayTold::Playing(plays((0, 1000), 1)));
    assert_eq!(started(&engine.take_due(&entries, time(1052))), [(id(1), 1050)]);
    // back before the start, and over it again
    engine.told(PlayTold::Corrected(plays((45, 1053), 1)));
    assert_eq!(turned(&engine.take_due(&entries, time(1054))), STAYS);
    assert_eq!(turned(&engine.take_due(&entries, time(1070))), STAYS);
    // on past the end, and back before it
    engine.told(PlayTold::Corrected(plays((101, 1071), 1)));
    assert_eq!(turned(&engine.take_due(&entries, time(1071))), (vec![(id(1), LeftWhy::Passed)], vec![]));
    engine.told(PlayTold::Corrected(plays((95, 1072), 1)));
    assert_eq!(turned(&engine.take_due(&entries, time(1090))), STAYS);
    assert!(engine.is_out());
}

#[test]
fn of_two_that_touch_the_first_is_left_as_the_second_starts() {
    let (mut engine, entries) = (Engine::default(), [stretch(2, 10, 20), stretch(1, 20, 30)]);
    engine.told(PlayTold::Playing(plays((10, 1000), 1)));
    assert_eq!(started(&engine.take_due(&entries, time(1000))), [(id(2), 1000)]);
    assert_eq!(engine.next_due(&entries), Some(time(1010)));
    let due = engine.take_due(&entries, time(1010));
    assert_eq!(turned(&due), (vec![(id(2), LeftWhy::Passed)], vec![(id(1), 1010)]));
}

#[test]
fn a_stretch_taken_away_or_stopped_is_over_and_starts_at_the_next_play() {
    let (mut engine, entries) = (Engine::default(), [stretch(1, 100, 200), stretch(2, 100, 200)]);
    engine.told(PlayTold::Playing(plays((110, 1000), 1)));
    assert_eq!(engine.take_due(&entries, time(1000)).starts.len(), 2);
    engine.told(PlayTold::Paused);
    let due = engine.take_due(&entries[1..], time(1010));
    assert_eq!(turned(&due), (vec![(id(1), LeftWhy::Over)], vec![]), "also while it pauses");
    engine.leave_all();
    assert!(!engine.is_out(), "it is still to be told");
    assert_eq!(turned(&engine.take_due(&entries, time(1020))), (vec![(id(2), LeftWhy::Over)], vec![]));
    engine.told(PlayTold::Playing(plays((120, 1030), 1)));
    assert_eq!(engine.take_due(&entries, time(1030)).starts.len(), 2);
    engine.leave(id(1));
    assert_eq!(
        turned(&engine.take_due(&entries, time(1040))),
        (vec![(id(1), LeftWhy::Over)], vec![]),
        "it plays on without"
    );
}

#[test]
fn a_stretch_that_was_forgotten_is_not_told_as_left() {
    let (mut engine, entries) = (Engine::default(), [stretch(1, 100, 200)]);
    engine.told(PlayTold::Playing(plays((110, 1000), 1)));
    assert_eq!(started(&engine.take_due(&entries, time(1000))), [(id(1), 1000)]);
    engine.forget();
    assert!(engine.is_out());
    engine.told(PlayTold::Playing(plays((120, 1010), 1)));
    assert_eq!(turned(&engine.take_due(&entries, time(1010))), (vec![], vec![(id(1), 1010)]));
}

#[test]
fn a_stretch_is_known_ahead_as_a_moment_is() {
    let (mut engine, entries) = (Engine::default(), [stretch(1, 150, 180), stretch(2, 90, 300), moment(3, 140)]);
    engine.told(PlayTold::Playing(plays((100, 1000), 1)));
    engine.take_due(&entries, time(1000));
    let coming = engine.coming(&entries, time(1000), Nanos::new(100)).into_iter();
    let coming: Vec<_> = coming.map(|met| (met.entry.entry, met.planned.raw())).collect();
    assert_eq!(coming, [(id(3), 1040), (id(1), 1050)], "not the one it is in");
}

#[test]
fn an_entry_that_jumps_back_before_itself_is_a_circle() {
    let (mut engine, entries) = (Engine::default(), [moment(1, 10)]);
    for round in 0..8 {
        engine.told(PlayTold::Playing(plays((0, round * 100), 1)));
        let due = engine.take_due(&entries, time(round * 100 + 50));
        assert_eq!((due.starts.len(), due.circling), (1, None), "round {round}");
    }
    engine.told(PlayTold::Playing(plays((0, 800), 1)));
    let due = engine.take_due(&entries, time(850));
    assert_eq!((due.starts.len(), due.circling), (0, Some(id(1))));
    engine.start_over();
    engine.told(PlayTold::Playing(plays((0, 900), 1)));
    assert_eq!(engine.take_due(&entries, time(950)).starts.len(), 1);
}

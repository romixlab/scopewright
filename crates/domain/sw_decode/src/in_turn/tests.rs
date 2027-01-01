use super::*;
use eventfull_signal::{Alphabet, Levels, MemorySignal, column_bounds};
use sw_capture::{ClockKey, Ticks};
use ww_si::Count;

/// A take of one wire from `start` up to `end` that begins with `level` and turns over at each of `turns`.
fn take((start, end): (i64, i64), level: u64, turns: &[i64]) -> Arc<dyn SignalRead> {
    let info = SignalInfo {
        width: Count::new(1),
        alphabet: Alphabet::Two,
        clock: ClockKey(7),
        early: Ticks(0),
    };
    let mut signal = MemorySignal::new(info).expect("one wire");
    signal.start(Tick(start), Levels::of_bits(&[level])).expect("it starts");
    for (at, level) in turns.iter().zip((level + 1)..) {
        signal.change(Tick(*at), Levels::of_bits(&[level % 2])).expect("in order");
    }
    signal.end(Tick(end)).expect("in order");
    Arc::new(signal)
}

fn joined(takes: &[Arc<dyn SignalRead>]) -> Arc<dyn SignalRead> {
    in_turn(takes).expect("they read").expect("something is known")
}

/// The steps of `signal` over `start` up to `end`, as texts.
fn steps(signal: &dyn SignalRead, (start, end): (i64, i64)) -> Vec<String> {
    let range = TickSpan::new(Tick(start), Tick(end)).expect("in order");
    let mut cursor = signal.changes(range, Repeats::Last).expect("it reads");
    let word = |levels: Levels<'_>| levels.value.first().copied().unwrap_or_default();
    let mut told = Vec::new();
    loop {
        match cursor.next().expect("it reads") {
            Step::Start { level, .. } => told.push(format!("start {:?}", level.map(word))),
            Step::Changes(changes) => told.extend(changes.iter().map(|(tick, levels)| format!("{tick} to {}", word(levels)))),
            Step::Gap { span, then, .. } => told.push(format!("gap {}-{} then {:?}", span.start().0, span.end().0, then.map(word))),
            Step::Held(at) => {
                told.push(format!("held {}", at.0));
                return told;
            }
            Step::End(at) => {
                told.push(format!("end {}", at.0));
                return told;
            }
        }
    }
}

#[test]
fn takes_follow_each_other_with_a_gap_between_them() {
    let signal = joined(&[take((100, 150), 1, &[110]), take((0, 50), 0, &[10, 20])]);
    let all = [
        "start None",
        "gap -5-0 then Some(0)",
        "10 to 1",
        "20 to 0",
        "gap 50-100 then Some(1)",
        "110 to 0",
        "end 150",
    ];
    assert_eq!(steps(&*signal, (-5, 200)), all);
    assert_eq!(steps(&*signal, (15, 60)), ["start Some(1)", "20 to 0", "gap 50-60 then None", "end 60"]);
    assert_eq!(steps(&*signal, (60, 120)), ["start None", "gap 60-100 then Some(1)", "110 to 0", "end 120"]);
    assert_eq!(steps(&*signal, (110, 130)), ["start Some(1)", "110 to 0", "end 130"]);
}

#[test]
fn the_levels_a_take_begins_with_are_no_change() {
    let signal = joined(&[take((0, 100), 0, &[10]), take((100, 150), 0, &[])]);
    let told = steps(&*signal, (0, 200));
    assert_eq!(
        told,
        [
            "start None",
            "gap 0-0 then Some(0)",
            "10 to 1",
            "gap 99-100 then Some(0)",
            "end 150"
        ]
    );
    let over = joined(&[take((0, 100), 0, &[10, 90]), take((50, 150), 1, &[])]);
    assert_eq!(
        steps(&*over, (20, 200)),
        ["start Some(1)", "gap 49-50 then Some(1)", "end 150"],
        "the later take is over the other"
    );
}

#[test]
fn columns_are_those_that_the_changes_make() {
    let signal = joined(&[take((0, 50), 0, &[10, 20]), take((100, 150), 1, &[110, 111])]);
    for (start, end, count) in [(-20, 180, 7), (-20, 180, 40), (0, 150, 15), (12, 45, 3), (60, 90, 2), (100, 150, 5)] {
        let bounds = column_bounds(TickSpan::new(Tick(start), Tick(end)).expect("in order"), count);
        let (mut fast, mut sure) = (ColumnsBuf::default(), ColumnsBuf::default());
        signal.columns(&bounds, &mut fast).expect("it reads");
        columns_by_changes(&*signal, &bounds, &mut sure).expect("it reads");
        assert_eq!(fast.columns(), sure.columns(), "{count} columns over {start}-{end}");
    }
}

#[test]
fn nothing_known_is_no_signal() {
    assert!(in_turn(&[]).expect("nothing to read").is_none());
}

//! A run read with the items that came late to it.

use eventfull_core::ItemRef;
use sw_capture::{RunId, RunWithLate, TrackId, home_of};
use sw_late_testkit::{LateTrack, late_of};

/// The texts of `track` and the ticks they start at, in the order of their places.
fn texts(run: &RunWithLate<'_>, track: TrackId) -> Vec<(i64, String)> {
    let reads = run.events(track).expect("the track reads").expect("the run has it");
    let items = reads.iter_items(0..reads.end()).expect("the items read").map(|item| item.expect("it reads"));
    items.map(|item| (item.start, String::from_utf8(item.payload).expect("text"))).collect()
}

/// What [LateTrack::of_texts] writes, in the order of time.
fn in_order() -> Vec<(i64, String)> {
    [(10, "a"), (20, "b"), (30, "c"), (40, "d")].map(|(at, text)| (at, text.to_owned())).to_vec()
}

#[test]
fn a_run_reads_with_its_late_items_while_written_and_after() {
    let mut made = LateTrack::of_texts();
    made.push(50, b"e");
    let all = [in_order(), vec![(50, "e".to_owned())]].concat();
    let store = made.captures.store();
    let open = RunWithLate::open(store, made.run).expect("the run reads");
    assert_eq!(texts(&open, made.track), all, "the newest is in no file yet");
    let reads = open.events(made.track).expect("the track reads").expect("the run has it");
    assert_eq!(open.settled_end(made.track, &reads).expect("it reads"), 4, "the newest may still move");
    drop(reads);
    drop(open);

    let made = made.close();
    let kept = RunWithLate::open(made.captures.store(), made.run).expect("the run reads");
    assert_eq!(texts(&kept, made.track), all);
    let reads = kept.events(made.track).expect("the track reads").expect("the run has it");
    assert_eq!(kept.settled_end(made.track, &reads).expect("it reads"), 5);
    assert!(kept.events(TrackId(0)).expect("no failure").is_none(), "a track the run does not have");
}

#[test]
fn an_item_has_its_times_by_the_run_that_holds_it() {
    let made = LateTrack::of_texts();
    let [(holder, ordinal)] = late_of(&made.captures, (made.run, made.track))[..] else {
        panic!("one item came late")
    };
    let store = made.captures.store();
    assert_ne!(holder, made.run, "it is beside the run");
    assert_eq!([home_of(store, holder), home_of(store, made.run)], [made.run; 2]);
    let unknown = RunId { record: [9; 16], nonce: 9 };
    assert_eq!(home_of(store, unknown), unknown);
    let run = RunWithLate::written(store, made.snapshot());
    let start = |run_id, ordinal| {
        let item = ItemRef { run: run_id, track: made.track, ordinal };
        run.times_of(item).expect("the track reads").map(|times| times.start)
    };
    assert_eq!([start(holder, ordinal), start(made.run, 1), start(holder, ordinal + 1)], [Some(20), Some(30), None]);
}

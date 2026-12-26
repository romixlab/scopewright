//! The line of the recordings on no tape (REC-24): a project a kill left shows it, its button puts the recording on a tape
//! and the line goes.

use crate::{panel, until};
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use sw_record_testkit::Bench;
use sw_record_ui::ADOPT;

/// The line, folded.
const LINE: &str = "1 recording on no tape";

/// The names of the session's tapes.
fn tapes(bench: &Bench) -> Vec<String> {
    let session = bench.api.session();
    let tapes = block_on(session.tapes().list(&bench.api.cx())).expect("the tapes are listed");
    tapes.iter().map(|tape| tape.name.as_str().to_owned()).collect()
}

#[test]
fn a_recording_a_kill_left_is_put_on_a_tape_by_its_button() {
    let bench = Bench::new();
    bench.open_left_by_a_kill();
    let before = tapes(&bench);
    let mut h = panel(&bench);
    until(&mut h, "the line", |h| h.query_by_label(LINE).is_some());
    assert!(h.query_by_label(ADOPT).is_none(), "folded at first");
    h.get_by_label(LINE).click_accesskit();
    until(&mut h, "its row", |h| h.query_by_label(ADOPT).is_some());
    h.get_by_label(ADOPT).click_accesskit();
    until(&mut h, "the line goes", |h| h.query_by_label(LINE).is_none());
    let now = tapes(&bench);
    assert_eq!(now.len(), before.len() + 1, "one tape more: {now:?}");
    assert!(now.iter().any(|name| name == "UMC202HD 192k"), "named after the card: {now:?}");
}

#[test]
fn a_project_whose_recordings_are_on_tapes_shows_no_line() {
    let bench = Bench::new();
    bench.record(vec![crate::power()]);
    bench.stop();
    let mut h = panel(&bench);
    h.run_steps(3);
    assert!(h.query_by_label_contains("on no tape").is_none());
}

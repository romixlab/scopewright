//! The table of frames: sorted and filtered rows, the bytes that changed, folds with signals, and the frames as they came,
//! which follow the end until the person scrolls up.

use crate::{Bench, STEPS_MAX};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use ww_can_bus::CanId;
use ww_si::{Count, Second};

/// A file that names the identifier 0x123 and two signals of it.
const FILE: &[u8] = b"BO_ 291 Engine: 8 Ecu\n SG_ Speed : 0|16@1+ (0.25,0) [0|2000] \"rpm\" Dash\n SG_ State : 16|8@1+ (1,0) [0|3] \"\" Dash\n\nVAL_ 291 State 2 \"Running\" ;\n";
/// Frames of the window in which a tooltip opens and a scroll comes to rest.
const REST: usize = 90;

impl Bench {
    /// The bus receives a frame of the 11-bit identifier `id` at `at` milliseconds.
    fn receive(&self, at: u16, id: u16, data: &[u8]) {
        let id = CanId::standard(id).expect("11 bits");
        let frame = sw_can::data_frame(id, data).expect("a frame");
        self.device.buses()[0].receive(Second::milli(at), frame);
    }

    /// Runs frames until the table holds `count` entries.
    fn until_holds(&mut self, count: usize) {
        for _ in 0..STEPS_MAX {
            if self.h.state().table().recent().len() >= count {
                self.h.run_steps(2);
                return;
            }
            self.h.step();
        }
        panic!("the table does not hold {count} entries within {STEPS_MAX} frames");
    }

    /// The identifiers whose rows are drawn, from the top.
    fn drawn(&self) -> Vec<&'static str> {
        let tops = ["0x010", "0x020", "0x123"].into_iter().filter_map(|id| {
            let label = format!("Fold of {id}");
            let row = self.h.query_by_label(&label)?;
            Some((row.rect().top(), id))
        });
        let mut tops: Vec<_> = tops.collect();
        tops.sort_by(|a, b| a.0.total_cmp(&b.0));
        tops.into_iter().map(|(_, id)| id).collect()
    }

    fn says(&self, text: &str) -> bool {
        self.h.query_all_by_label_contains(text).next().is_some()
    }
}

#[test]
fn a_click_on_a_head_sorts_and_the_filter_leaves_rows_out() {
    let mut bench = Bench::new();
    bench.receive(1, 0x10, &[1]);
    bench.receive(2, 0x20, &[1]);
    bench.receive(3, 0x20, &[1]);
    bench.receive(4, 0x123, &[1]);
    bench.receive(5, 0x123, &[2]);
    bench.receive(15, 0x123, &[3]);
    bench.until_holds(6);
    assert_eq!(bench.drawn(), ["0x010", "0x020", "0x123"]);
    bench.click("Sort by count");
    assert_eq!(bench.drawn(), ["0x123", "0x020", "0x010"]);
    bench.click("Sort by period");
    assert_eq!(bench.drawn(), ["0x020", "0x123", "0x010"], "the one without a period is last");
    bench.click("Sort by last change");
    assert_eq!(bench.drawn(), ["0x123", "0x020", "0x010"]);

    bench.h.state_mut().name_by(Some(sw_dbc::parse(FILE)));
    bench.type_in("Filter by text", "engi");
    assert_eq!(bench.drawn(), ["0x123"], "a message is found by its name");
    bench.type_in("Filter by text", "x");
    assert!(bench.drawn().is_empty());
    assert!(bench.says("No identifier passes the filter"));
}

#[test]
fn a_range_leaves_rows_out_and_a_wrong_end_says_so() {
    let mut bench = Bench::new();
    for id in [0x10, 0x20, 0x123] {
        bench.receive(1, id, &[1]);
    }
    bench.until_holds(3);
    bench.type_in("First identifier", "11");
    assert_eq!(bench.drawn(), ["0x020", "0x123"]);
    bench.type_in("Last identifier", "0x20");
    assert_eq!(bench.drawn(), ["0x020"]);
    bench.type_in("Last identifier", "z");
    assert!(bench.says("Last identifier: no hex number"));
    assert_eq!(bench.drawn(), ["0x020", "0x123"], "a wrong end is no limit");
}

#[test]
fn the_tooltip_of_the_data_says_what_a_byte_was_before() {
    let mut bench = Bench::new();
    bench.receive(1, 0x123, &[1, 3]);
    bench.receive(2, 0x123, &[1, 4, 5]);
    bench.until_holds(2);
    bench.h.get_by_label("01 04 05").hover();
    bench.h.run_steps(REST);
    assert!(bench.says("Byte 1 was 03 before."));
    assert!(bench.says("Byte 2 was not there before."));
    assert!(!bench.says("Byte 0"), "a byte that stayed is not told");
}

#[test]
fn a_fold_opens_the_signals_of_a_row() {
    let mut bench = Bench::new();
    bench.receive(1, 0x20, &[1]);
    bench.receive(2, 0x123, &[0x10, 0x27, 2]);
    bench.until_holds(2);
    let is_off = |bench: &Bench, fold: &str| bench.h.get_by_label(fold).accesskit_node().is_disabled();
    assert!(is_off(&bench, "Fold of 0x123"), "no file describes it yet");
    bench.h.state_mut().name_by(Some(sw_dbc::parse(FILE)));
    bench.h.run_steps(2);
    assert!(is_off(&bench, "Fold of 0x020") && !is_off(&bench, "Fold of 0x123"));
    assert!(!bench.says("Speed"));
    bench.click("Fold of 0x123");
    assert!(bench.says("Speed 2500 rpm, outside"));
    assert!(bench.says("State 2, Running"));
    bench.click("Fold of 0x123");
    assert!(!bench.says("Speed"));
}

#[test]
fn a_long_frame_shows_its_other_bytes_in_its_fold() {
    let mut bench = Bench::new();
    bench.receive(1, 0x123, &[0, 1, 2, 3, 4, 5, 6, 7, 0xA8, 0xA9, 0xAA, 0xAB]);
    bench.until_holds(1);
    bench.click("Fold of 0x123");
    assert!(bench.says("bytes 8 to 11: A8 A9 AA AB"));
}

#[test]
fn a_loss_has_a_row_of_its_own() {
    let mut bench = Bench::new();
    bench.receive(1, 0x123, &[1]);
    bench.device.buses()[0].lose(Count::new(1));
    bench.receive(3, 0x123, &[2]);
    bench.until_holds(3);
    bench.click("As they came");
    let top = |label: &str| bench.h.get_by_label(label).rect().top();
    let lost = bench.h.query_all_by_label("1 frame lost here").next().expect("a row").rect().top();
    assert!(top("Fold of 0x123 at 0.001000") < lost);
    assert!(lost < top("Fold of 0x123 at 0.003000"));
}

#[test]
fn the_frames_follow_the_end_until_the_person_scrolls_up() {
    let mut bench = Bench::new();
    let fold = |at: u16| format!("Fold of 0x123 at 0.{at:03}000");
    for at in 0..100 {
        bench.receive(at, 0x123, &[1]);
    }
    bench.until_holds(100);
    bench.click("As they came");
    assert!(bench.says(&fold(99)), "the last frame is in sight");
    assert!(!bench.says(&fold(50)), "only the rows in sight are laid out");
    assert!(bench.says("Follows the last frame"));
    assert!(bench.h.get_by_label("Back to the end").accesskit_node().is_disabled());

    bench.h.get_by_label(&fold(99)).scroll_up();
    bench.h.run_steps(REST);
    assert!(bench.says("Stopped here"));
    let seen = (0..100).rev().find(|at| bench.says(&fold(*at))).expect("a row is in sight");
    assert!(seen < 99, "it scrolled up");
    let top = bench.h.get_by_label(&fold(seen)).rect().top();
    for at in 100..150 {
        bench.receive(at, 0x123, &[1]);
    }
    bench.until_holds(150);
    let now = bench.h.get_by_label(&fold(seen)).rect().top();
    assert!((now - top).abs() < 1.0, "the row stays at {top}, now {now}");
    assert!(!bench.says(&fold(149)));

    bench.click("Back to the end");
    assert!(bench.says(&fold(149)));
    bench.receive(200, 0x123, &[1]);
    bench.until_holds(151);
    assert!(bench.says(&fold(200)), "it follows again");
}

#[test]
fn a_frame_that_is_opened_holds_the_table() {
    let mut bench = Bench::new();
    bench.h.state_mut().name_by(Some(sw_dbc::parse(FILE)));
    for at in 0..50 {
        bench.receive(at, 0x123, &[4, 0, 2]);
    }
    bench.until_holds(50);
    bench.click("As they came");
    bench.click("Fold of 0x123 at 0.048000");
    assert!(bench.says("Speed 1 rpm"));
    for at in 50..100 {
        bench.receive(at, 0x123, &[8, 0, 2]);
    }
    bench.until_holds(100);
    assert!(bench.says("Speed 1 rpm"), "its signals stay in sight");
    assert!(bench.says("Stopped here"));
}

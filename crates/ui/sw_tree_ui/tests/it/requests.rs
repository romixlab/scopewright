//! Calls, reads, writes and watches, each sent to the fake device through the session's gate.

use crate::{Bench, METER, NUMBERS, click, disabled, type_in};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::sync::Arc;
use sw_fake_device::{FakePortwright, Hashed, Mode, Supply, TICKS, sample_time};

#[test]
fn a_call_sends_its_arguments_and_shows_the_answer() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    click(&mut h, "mode of set_mode");
    click(&mut h, "Power");
    click(&mut h, "Call set_mode");
    assert_eq!(bench.device.mode(), Mode::Power);
    h.get_by_label("Ok(Mode::Power)");
}

#[test]
fn a_struct_is_written_as_rust() {
    let bench = Bench::new(true);
    let h = bench.view();
    for part in ["CanConfig { ", "termination: ", "listen_only: ", " }"] {
        assert!(h.query_all_by_label(part).next().is_some(), "a literal has {part:?}");
    }
    assert!(h.query_all_by_label("Listen only:").next().is_none(), "words are for a form");
}

#[test]
fn an_error_of_the_api_is_shown_apart_from_a_failure() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    click(&mut h, "limit of set_mode: Some or None");
    type_in(&mut h, "limit of set_mode", "0");
    click(&mut h, "Call set_mode");
    h.get_by_label("Err(FakeError::ZeroLimit)");
    assert_eq!(bench.device.mode(), Mode::Off, "refused");
}

#[test]
fn a_property_is_written_then_read_back() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    type_in(&mut h, "Value of bank[0].threshold", "700");
    click(&mut h, "Write bank[0].threshold");
    assert_eq!(bench.device.bank_threshold(0), Some(700));
    h.get_by_label("written");
    click(&mut h, "Read bank[0].threshold");
    h.get_by_label("700");
}

/// The bytes typed are the ones on the line, without their length behind them.
#[test]
fn bytes_for_a_sink_are_sent_as_they_are() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    type_in(&mut h, "Value of uart[0].tx", r#"b"hello\n""#);
    click(&mut h, "Send uart[0].tx");
    assert_eq!(bench.device.uarts()[0].sent(), b"hello\n");
}

#[test]
fn a_value_that_does_not_parse_keeps_its_text_and_is_refused() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    type_in(&mut h, "Value of bank[0].threshold", "-1");
    click(&mut h, "Write bank[0].threshold");
    assert_eq!(bench.device.bank_threshold(0), Some(0), "nothing written");
    assert!(h.query_by_label("written").is_none());
}

#[test]
fn a_value_goes_back_to_the_default_of_its_type() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    let reset = "Reset Value of bank[0].threshold";
    assert!(disabled(&h, reset), "a new value is the default");
    type_in(&mut h, "Value of bank[0].threshold", "700");
    assert!(!disabled(&h, reset), "it was changed");
    click(&mut h, reset);
    click(&mut h, "Write bank[0].threshold");
    h.get_by_label("written");
    assert_eq!(bench.device.bank_threshold(0), Some(0));
}

/// How many items of the stream `named` the view counts.
fn items(h: &egui_kittest::Harness<'_, crate::View>, named: &str) -> String {
    h.get_by_label(&format!("Items of {named}")).accesskit_node().value().unwrap_or_default()
}

#[test]
fn a_watched_stream_shows_its_items_until_it_ends() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    click(&mut h, "Watch ticks");
    assert_eq!(items(&h, "ticks"), format!("{TICKS} items"));
    h.get_by_label("ended");
    h.get_by_label(&TICKS.to_string());
}

#[test]
fn a_watched_batched_stream_shows_each_entry_with_its_time() {
    let bench = Bench::new(true);
    bench.connect_to(NUMBERS);
    let mut h = bench.view_of(NUMBERS);
    click(&mut h, "Watch burst");
    assert_eq!(items(&h, "burst"), format!("{TICKS} items"));
    h.get_by_label("ended");
    let last = u64::from(TICKS) - 1;
    h.get_by_label(&format!("Timed {{ t: {}, value: {TICKS} }}", sample_time(last.into()).raw()));
}

#[test]
fn a_watched_stream_clears_its_items_and_counts() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    click(&mut h, "Watch ticks");
    assert_eq!(items(&h, "ticks"), format!("{TICKS} items"));
    click(&mut h, "Clear ticks");
    assert_eq!(items(&h, "ticks"), "0 items");
    assert!(h.query_by_label(&TICKS.to_string()).is_none(), "the items went");
}

#[test]
fn a_paused_stream_holds_what_it_shows_and_counts_on() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    click(&mut h, "Watch console[0].received");
    bench.device.consoles()[0].receive("boot");
    h.run_steps(20);
    assert_eq!(items(&h, "console[0].received"), "1 items");
    let readies = |h: &egui_kittest::Harness<'_, crate::View>| h.query_all_by_label_contains("ready").count();
    let before = readies(&h);
    click(&mut h, "Pause console[0].received");
    bench.device.consoles()[0].receive("ready");
    h.run_steps(20);
    assert_eq!(items(&h, "console[0].received"), "2 items");
    assert_eq!(readies(&h), before, "held at the pause");
    click(&mut h, "Pause console[0].received");
    assert_eq!(readies(&h), before + 1);
}

#[test]
fn a_watched_property_shows_its_value_and_each_change() {
    let bench = Bench::new(true);
    bench.connect_to(METER);
    let mut h = bench.view_of(METER);
    assert!(h.query_by_label("Watch number").is_none(), "a property the device does not send cannot be watched");
    click(&mut h, "Watch supply");
    assert_eq!(items(&h, "supply"), "1 items");
    bench.meter.set_supply(Supply::Jack);
    h.run_steps(20);
    assert_eq!(items(&h, "supply"), "2 items");
    click(&mut h, "Stop supply");
    h.get_by_label("stopped");
    bench.meter.set_supply(Supply::Host);
    h.run_steps(20);
    assert_eq!(items(&h, "supply"), "2 items");
}

#[test]
fn a_refused_write_shows_the_error_of_the_api() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    type_in(&mut h, "Value of bank[0].threshold", "5000");
    click(&mut h, "Write bank[0].threshold");
    h.get_by_label("Err(FakeError::OverThreshold)");
    assert!(h.query_by_label("written").is_none());
    assert_eq!(bench.device.bank_threshold(0), Some(0), "nothing written");
}

#[test]
fn a_count_that_gains_a_digit_moves_nothing_beside_it() {
    let bench = Bench::new(true);
    let mut h = bench.view();
    click(&mut h, "Watch console[0].received");
    bench.device.consoles()[0].receive("boot");
    h.run_steps(20);
    assert_eq!(items(&h, "console[0].received"), "1 items");
    let clear = |h: &egui_kittest::Harness<'_, crate::View>| h.get_by_label("Clear console[0].received").rect();
    let before = clear(&h);
    for _ in 0..11 {
        bench.device.consoles()[0].receive("ready");
    }
    h.run_steps(20);
    assert_eq!(items(&h, "console[0].received"), "12 items");
    assert_eq!(clear(&h), before);
}

#[test]
fn a_write_to_other_firmware_is_not_done_and_the_api_is_read_anew() {
    let bench = Bench::new(true);
    let inner = Arc::new(FakePortwright::new());
    let device = Arc::new(Hashed::new(inner.clone(), 1));
    bench.hub.plug("swapped", "0D4E", device.clone());
    bench.connect_to("swapped0");
    let mut h = bench.view_of("swapped0");
    type_in(&mut h, "Value of bank[0].threshold", "700");
    device.becomes(2);
    click(&mut h, "Write bank[0].threshold");
    h.run_steps(20);
    let told = "The device or its firmware changed since this was read, so the last request was not done. It is read anew.";
    h.get_by_label(told);
    assert_eq!(inner.bank_threshold(0), Some(0), "refused, and not sent again");

    type_in(&mut h, "Value of bank[0].threshold", "700");
    click(&mut h, "Write bank[0].threshold");
    assert_eq!(inner.bank_threshold(0), Some(700), "built for the firmware there now");
    assert!(h.query_by_label(told).is_none(), "the person went on");
}

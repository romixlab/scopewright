//! A request that may lose something waits for the person's answer in the terminal itself (DEV-27): Cancel sends nothing, a yes
//! sends it once, and a request that the device declares harmless goes at once.

use crate::{Bench, click, says, until};
use egui_kittest::kittest::Queryable as _;
use std::sync::Arc;
use sw_api::sw_api_types::Effects;
use sw_fake_device::FakePortwright;

/// The bench of a dongle whose break restarts what it is connected to, as its firmware declares.
fn bench() -> Bench {
    let root = Arc::new(tempfile::tempdir().expect("a scratch folder"));
    let effects = Effects::OUTBOUND.union(Effects::RESET);
    Bench::over((root, FakePortwright::declaring(("Uart", "send_break"), effects)), true)
}

#[test]
fn a_break_that_resets_asks_in_the_terminal_and_is_sent_once_after_the_yes() {
    let bench = bench();
    let mut h = bench.terminal();
    click(&mut h, "Break");
    until(&mut h, "the question", |h| h.query_by_label("Send it").is_some());
    assert!(says(&h, "The device restarts or drops its link."));
    assert!(bench.device.uarts()[0].breaks().is_empty(), "it waits");

    click(&mut h, "Cancel");
    until(&mut h, "the question goes", |h| h.query_by_label("Send it").is_none());
    assert!(bench.device.uarts()[0].breaks().is_empty(), "nothing was sent");

    click(&mut h, "Break");
    until(&mut h, "the next one asks again", |h| h.query_by_label("Send it").is_some());
    click(&mut h, "Send it");
    until(&mut h, "the break", |_| bench.device.uarts()[0].breaks().len() == 1);
    h.run_steps(6);
    assert!(h.query_by_label("Send it").is_none(), "one click asks once");
}

#[test]
fn a_break_that_only_sends_goes_at_once() {
    let bench = Bench::new(true);
    let mut h = bench.terminal();
    click(&mut h, "Break");
    until(&mut h, "the break", |_| bench.device.uarts()[0].breaks().len() == 1);
    assert!(h.query_by_label("Send it").is_none());
}

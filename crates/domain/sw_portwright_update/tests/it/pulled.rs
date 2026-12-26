//! The cable pulled in each step: what is left, and the next try that finishes it.

use super::*;
use portwright_core::mock::blank::Fault;
use sw_dfu::Flash;

/// How many requests of the bootloader an update takes.
fn requests() -> usize {
    let bench = Bench::new("pulled/count", MockReleases::new(NEW));
    let chip = bench.sim.chip(0).expect("one board");
    let before = chip.requests();
    bench.update().0.expect("an update");
    chip.requests() - before
}

/// Pulls the cable at request `at` of an update, plugs it in again and tries again. What was left after the first try.
fn pulled_at(at: usize) -> Failure {
    let bench = Bench::new(&format!("pulled/{at}"), MockReleases::new(NEW));
    let chip = bench.sim.chip(0).expect("one board");
    chip.fail_at(at, Fault::PowerCut);
    let failure = bench.update().0.expect_err("the cable was pulled");
    assert_eq!(bench.updater.waiting(&bench.serial()), Some(failure.flash()), "at {at}: {failure}");
    assert!(!failure.next().is_empty(), "at {at}");
    chip.power_cycle();
    let told = bench.update().0.unwrap_or_else(|again| panic!("at {at}: the second try: {again}"));
    assert_eq!(told, VersionOwned::new(0, 28, 0));
    assert_eq!(
        bench.runs().map(|(version, _)| version),
        Some(NEW),
        "at {at}: the second try ends in the new firmware"
    );
    assert_eq!(bench.updater.waiting(&bench.serial()), None, "at {at}");
    failure
}

#[test]
fn a_cable_pulled_on_the_way_into_the_bootloader_leaves_the_old_firmware() {
    let failure = pulled_at(0);
    assert_eq!((failure.step, failure.flash()), (Step::Restart, Flash::Untouched), "{failure}");
}

#[test]
fn a_cable_pulled_in_the_write_leaves_the_dongle_in_its_bootloader() {
    let failure = pulled_at(requests() / 2);
    assert_eq!((failure.step, failure.flash()), (Step::Write, Flash::Partial), "{failure}");
    assert!(
        failure.to_string().starts_with("The image is not whole. The device waits in its bootloader."),
        "{failure}"
    );
}

#[test]
fn a_cable_pulled_at_the_end_leaves_the_new_firmware_or_the_bootloader() {
    let failure = pulled_at(requests() - 1);
    assert_eq!((failure.step, failure.flash()), (Step::Back, Flash::Written), "{failure}");
}

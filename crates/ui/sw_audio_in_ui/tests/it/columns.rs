//! The live numbers of the recording fold keep their places: a value that gains a digit, a sign or another unit moves
//! nothing beside it. And the card of a control that is off says why.

use super::states::{card_of, gone, ppm, readings, up};
use super::{TALL, db, until};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_audio_in::FakeEndpoint;
use exact_units::{Count, Fixed, Nanos};
use sw_audio_in::Readings;
use sw_audio_in_ui::{Form, View, draw};

/// Every live number of the fold.
const NUMBERS: [&str; 12] = [
    "peak of channel 1",
    "rms of channel 1",
    "held of channel 1",
    "peak of channel 2",
    "Frames recorded",
    "Size of the take",
    "Clock error",
    "Estimate's error",
    "Fitted rate",
    "Residual",
    "Queue of the buffer",
    "Position",
];

/// `view` drawn as the panel draws it, high enough for every fold.
fn drawn(view: View) -> Harness<'static, (View, Form)> {
    let form = view.card().or(view.seen.as_ref()).map(Form::of).unwrap_or_default();
    let mut h = Harness::builder().with_size(TALL).build_ui_state(
        |ui, (view, form): &mut (View, Form)| {
            draw(ui, view, form);
        },
        (view, form),
    );
    ve_theme::setup(&h.ctx);
    h.run_steps(4);
    h
}

/// What the number `name` says.
fn said(h: &Harness<'_, (View, Form)>, name: &str) -> String {
    h.get_by_label(name).accesskit_node().value().unwrap_or_default()
}

/// The readings of the same take a moment later: every number longer or shorter, another sign or unit.
fn later() -> Readings {
    let mut later = readings(28_800_000, None);
    let [first, second] = later.levels.as_mut().expect("levels").channels.as_mut_slice() else {
        panic!("two channels");
    };
    (first.peak, first.rms, first.held) = (db(-10.2), db(-101.5), db(0.0));
    second.peak = db(-9.9);
    let fit = later.clock.as_mut().and_then(|clock| clock.estimate.as_mut()).expect("fitted");
    (fit.ppm, fit.ppm_error) = (ppm(3.1), ppm(12.4));
    fit.rate = Fixed::try_new(96_000.3).expect("finite");
    fit.residual = Nanos::new(12_050_000);
    later.counters.as_mut().expect("counters").queued = Some(Count::new(90));
    later.take.as_mut().expect("a take").stored = Count::new(1_234_000_000);
    later
}

#[test]
fn a_live_number_that_changes_moves_nothing() {
    let first = View {
        readings: Some(readings(28_800_000, None)),
        ..up(card_of(FakeEndpoint::umc202hd()))
    };
    let mut h = drawn(first);
    let places = |h: &Harness<'_, (View, Form)>| NUMBERS.map(|name| (name, h.get_by_label(name).rect()));
    let before = places(&h);
    assert_eq!(said(&h, "peak of channel 1"), "\u{2212}8.4");
    assert_eq!(said(&h, "Queue of the buffer"), "37 %");
    assert_eq!(said(&h, "Size of the take"), "133.9 MB");

    h.state_mut().0.readings = Some(later());
    until(&mut h, "the levels follow", |h| said(h, "peak of channel 1") == "\u{2212}10.2");
    assert_eq!(said(&h, "Queue of the buffer"), "5 %");
    assert_eq!(said(&h, "Clock error"), "3.1 ppm");
    assert_eq!(places(&h), before);
}

#[test]
fn a_control_that_is_off_says_why_in_its_card() {
    let mut h = drawn(gone(card_of(FakeEndpoint::umc202hd())));
    h.get_by_label("Default period").hover();
    let why = "Off: Kept for the device: settings change once it is connected";
    until(&mut h, "the reason", |h| h.query_all_by_label(why).next().is_some());
    assert_eq!(h.query_all_by_label(why).count(), 1, "one card");
}

//! The USB PD panel: it shows how far the source got with the device, and sends the offer the person picked.

use egui::{Key, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use portwright_api::{Ampere, PdSource, Second};
use sw_mock_portwright::{MockPortwright, Scene};
use sw_panel_testkit::{Bench, Opened, shows, snapshot_options, until};
use ww_si::{Count, Millis};

/// Longer than the dongle waits between two changes it sends.
const SETTLED: Millis<u32> = Millis::new(60);
/// Longer than a phone takes to agree on a contract.
const AGREED: Millis<u32> = Millis::new(500);
/// The same with a source that runs already: it leaves VBUS off for 1 s first.
const AGREED_ANEW: Millis<u32> = Millis::new(2_000);

/// The width of the panel in the tests, in points.
const WIDTH: f32 = 420.0;

fn open(bench: &Bench) -> Harness<'static, Opened> {
    let mut h = bench.open("portwright-pd", "plug.pd", vec2(WIDTH, 560.0));
    until(&mut h, "the offer", |h| shows(h, "Offered current: 0.50 A"));
    h
}

/// A phone is on the plug.
fn phone() -> Bench {
    Bench::on(MockPortwright::start_scene(Scene::Phone))
}

/// Clicks Start and waits until the dongle took it.
fn start(bench: &Bench, h: &mut Harness<'static, Opened>) {
    h.get_by_label("Start").click();
    until(h, "the dongle to take it", |_| source(bench) != PdSource::Off);
    // the dongle sends the change once its clock has moved on
    bench.mock.advance(SETTLED);
    until(h, "the source to run", |h| shows(h, "Stop"));
}

/// As [start], until the phone has its contract.
fn agree(bench: &Bench, h: &mut Harness<'static, Opened>) {
    start(bench, h);
    bench.mock.advance(AGREED);
    until(h, "the contract", |h| shows(h, "taken: 0.50 A"));
}

/// Moves the mark of the control `name` by one arrow key.
fn nudge(h: &mut Harness<'static, Opened>, name: &str) {
    h.get_by_label(name).focus();
    h.run_steps(3);
    h.key_press(Key::ArrowRight);
}

#[test]
fn it_keeps_the_margin_of_the_other_panels() {
    let bench = phone();
    let pd = open(&bench);
    let power = bench.open("portwright-power", "plug", vec2(WIDTH, 640.0));
    assert_eq!(pd.get_by_label("Offer").rect().left(), power.get_by_label("Guard").rect().left());
}

/// What the dongle's source is set to.
fn source(bench: &Bench) -> PdSource {
    bench.mock.look(|state| state.pd_source.clone())
}

#[test]
fn it_opens_on_a_source_that_is_off() {
    let h = open(&Bench::start());
    assert!(shows(&h, "portwright0: live"));
    assert!(shows(&h, "Negotiation: source, 0 of 4 done"));
    assert!(shows(&h, "The source is off."));
    assert!(shows(&h, "taken: \u{2013} A"));
    assert!(shows(&h, "guard cuts at: 0.62 A"), "the guard of the offer shows before it runs");
}

#[test]
fn start_offers_and_the_phone_takes_it() {
    let bench = phone();
    let mut h = open(&bench);
    agree(&bench, &mut h);
    until(&mut h, "all steps", |h| shows(h, "Negotiation: done"));
    for word in ["on CC1", "0.50 A"] {
        assert!(h.query_by_label(word).is_some(), "{word}");
    }
    until(&mut h, "what it could use", |h| shows(h, "could use: 3.00 A"));
    assert!(shows(&h, "Takes less than it could use: 0.50 A of 3.00 A."));
    h.snapshot_options("pd", &snapshot_options());
}

#[test]
fn it_lists_the_messages_as_they_were_on_the_wire() {
    let bench = phone();
    let mut h = open(&bench);
    agree(&bench, &mut h);
    until(&mut h, "the phone's request", |h| shows(h, "from the device  Request  82 10"));
    assert!(shows(&h, "device found on CC1"));
    assert!(shows(&h, "VBUS on"));
    assert!(shows(&h, "to the device  Source Capabilities  A1 11"));
}

#[test]
fn a_pick_is_sent_only_with_start() {
    let bench = phone();
    let mut h = open(&bench);
    nudge(&mut h, "Offered current");
    until(&mut h, "the pick", |h| shows(h, "Offered current: 0.55 A"));
    assert_eq!(source(&bench), PdSource::Off);
    start(&bench, &mut h);
    assert_eq!(source(&bench), PdSource::Source { max_current: Ampere::milli(550_u32), sender_response: None });
}

#[test]
fn a_panel_opened_late_does_not_claim_the_whole_log() {
    let bench = phone();
    let mut early = open(&bench);
    agree(&bench, &mut early);
    until(&mut early, "the device's arrival", |h| shows(h, "since the device came"));
    let mut late = open(&bench);
    until(&mut late, "the contract", |h| shows(h, "taken: 0.50 A"));
    assert!(!shows(&late, "since the device came"));
}

#[test]
fn a_new_offer_goes_to_a_running_source_at_once() {
    let bench = phone();
    let mut h = open(&bench);
    agree(&bench, &mut h);
    nudge(&mut h, "Offered current");
    let wanted = PdSource::Source { max_current: Ampere::milli(550_u32), sender_response: None };
    until(&mut h, "the dongle to take it", |_| source(&bench) == wanted);
    until(&mut h, "the answer", |h| shows(h, "The source starts over with the new offer."));
    bench.mock.advance(AGREED_ANEW);
    until(&mut h, "the new offer", |h| shows(h, "Offered current: 0.55 A"));
    until(&mut h, "the new contract", |h| shows(h, "taken: 0.55 A"));
}

#[test]
fn a_longer_wait_for_an_answer_is_marked_and_sent() {
    let bench = Bench::start();
    let mut h = open(&bench);
    assert!(shows(&h, "Waits for an answer: 30.0 ms"));
    nudge(&mut h, "Waits for an answer");
    until(&mut h, "the pick", |h| shows(h, "Waits for an answer: 32.0 ms"));
    start(&bench, &mut h);
    let wanted = PdSource::Source {
        max_current: Ampere::milli(500_u32),
        sender_response: Some(Second::milli(32_u32)),
    };
    assert_eq!(source(&bench), wanted);
}

#[test]
fn a_source_without_a_device_waits() {
    let bench = Bench::start();
    let mut h = open(&bench);
    start(&bench, &mut h);
    bench.mock.advance(AGREED);
    until(&mut h, "the wait", |h| shows(h, "Waits for a device on the plug."));
    assert!(shows(&h, "Negotiation: device, 1 of 4 done"));
}

#[test]
fn stop_ends_the_contract() {
    let bench = phone();
    let mut h = open(&bench);
    agree(&bench, &mut h);
    h.get_by_label("Stop").click();
    until(&mut h, "the answer", |h| shows(h, "The source is stopped."));
    bench.mock.advance(AGREED);
    until(&mut h, "no contract", |h| shows(h, "Negotiation: source, 0 of 4 done"));
    assert_eq!(source(&bench), PdSource::Off);
}

#[test]
fn a_refused_start_says_why() {
    let bench = phone();
    bench.mock.with(|state| state.set_plug_supply(9_000));
    bench.mock.advance(AGREED);
    let mut h = open(&bench);
    h.get_by_label("Start").click();
    until(&mut h, "the reason", |h| shows(h, "The device's VBUS is above the computer's"));
    assert!(shows(&h, "Start"));
    assert!(shows(&h, "Negotiation: source, 0 of 4 done"));
    h.snapshot_options("pd_refused", &snapshot_options());
}

#[test]
fn everything_lies_inside_the_panel() {
    let h = open(&Bench::start());
    for name in ["answer within", "Not here: 9 to 20 V"] {
        let right = h.get_by_label(name).rect().right();
        assert!(right <= WIDTH, "{name} ends at {right}");
    }
}

#[test]
fn a_refused_vbus_says_why() {
    let bench = phone();
    let mut h = open(&bench);
    agree(&bench, &mut h);
    bench.mock.with(|state| state.set_plug_supply(9_000));
    bench.mock.advance(AGREED);
    until(&mut h, "the refusal", |h| shows(h, "Failed: VBUS refused, the switch cut out."));
    assert!(shows(&h, "Negotiation: VBUS, 2 of 4 done"));
    assert!(h.query_by_label("refused").is_some());
    until(&mut h, "the last message", |h| shows(h, "VBUS off"));
    h.snapshot_options("pd_cut", &snapshot_options());
}

#[test]
fn lost_messages_are_said_in_the_list() {
    let bench = phone();
    let mut h = open(&bench);
    agree(&bench, &mut h);
    bench.unplug();
    until(&mut h, "the dongle to be gone", |h| shows(h, "Not connected."));
    bench.mock.lose("pd_log", Count::new(3));
    bench.plug();
    until(&mut h, "the gap", |h| shows(h, "lost on the way from the dongle: 3"));
}

#[test]
fn it_keeps_the_last_values_of_a_dongle_that_left() {
    let bench = phone();
    let mut h = open(&bench);
    agree(&bench, &mut h);
    bench.unplug();
    until(&mut h, "the dongle to be gone", |h| shows(h, "Not connected."));
    assert!(shows(&h, "taken: 0.50 A"));
    assert!(h.get_by_label("Stop").accesskit_node().is_disabled());
}

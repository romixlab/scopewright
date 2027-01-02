//! What a device does without the app, on its card (DEV-38): the mark, the last action, who has a level armed, and the
//! ping times a person sets.

use crate::{click, disabled, plug, session_on, type_in, value};
use egui::{Key, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::sync::Arc;
use sw_device_panels::PanelApi;
use sw_devices::FakeHub;
use sw_devices_ui::DevicesPanel;
use sw_fake_device::{FakeBench, action};
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use wire_weaver::by_path::ByPath as _;
use wire_weaver::shrink_wrap::UNib32;
use ww_lifecycle::{Event, HoldTime, Outcome, PathId, StoreState, WithoutHost};

/// The panel over a hub that `plugs`, its first device connected, on callers that ask the person.
pub(crate) fn connected(plugs: impl FnOnce(&FakeHub)) -> Harness<'static, DevicesPanel> {
    let hub = Arc::new(FakeHub::new());
    plugs(&hub);
    let commands = session_on(hub);
    let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
    let panel = DevicesPanel::new(PanelApi::asking_all_on(&commands, runtime.clone()));
    let ui = move |panel: &mut DevicesPanel, ui: &mut egui::Ui| {
        panel.protect(&|| Some(PanelApi::on(&commands, runtime.clone())));
        panel.ui(ui);
    };
    let mut h = sw_ui_testkit::settled(vec2(760.0, 700.0), manual, ui, panel);
    h.run_steps(4);
    click(&mut h, "Connect");
    // the card finds the device, then follows it
    h.run_steps(6);
    h
}

/// The panel with `bench` connected.
fn on_card(bench: &Arc<FakeBench>) -> Harness<'static, DevicesPanel> {
    let bench = bench.clone();
    connected(move |hub| drop(hub.plug("bench", "0B01", bench)))
}

/// The paths of `supply[1]` and `motor`.
fn levels(bench: &FakeBench) -> [Vec<PathId>; 2] {
    FakeBench::levels(&bench.api().expect("the fake has a model"))
}

fn ms(time: u32) -> HoldTime {
    HoldTime::new(UNib32(time))
}

/// Clicks the first control labelled `label`: that of `supply[1]`.
fn click_first(h: &mut Harness<'_, DevicesPanel>, label: &str) {
    h.get_all_by_label(label).next().expect("a control with this label").click();
    h.run_steps(6);
}

#[test]
fn the_card_tells_declared_from_nothing_declared_from_too_old() {
    let declared = on_card(&Arc::new(FakeBench::new()));
    declared.get_by_label("can protect itself");

    let nothing = connected(|hub| drop(plug(hub, "0A1B")));
    nothing.get_by_label("no protection declared");

    let old = FakeBench::with_model(|model| model.ww_self_version.minor = UNib32(17));
    let old = on_card(&Arc::new(old));
    old.get_by_label("protection unknown");
}

#[test]
fn the_card_says_what_the_device_did_last() {
    let bench = Arc::new(FakeBench::new());
    let mut h = on_card(&bench);
    h.get_by_label("It did nothing by itself since it started.");
    let [supply, _] = levels(&bench);
    bench.acts(action((Event::Lost, &supply), "Scopewright", Outcome::Done));
    h.run_steps(6);
    h.get_by_label("supply[1] went to its safe state 3 min ago: Scopewright was lost.");
    assert!(h.query_by_label("look at it").is_none(), "it went as declared");

    bench.acts(action((Event::Lost, &supply), "Scopewright", Outcome::StepFailed));
    h.run_steps(6);
    h.get_by_label("look at it");
}

#[test]
fn older_firmware_tells_who_has_a_level_but_not_since_when() {
    let bench = Arc::new(FakeBench::new());
    let mut h = on_card(&bench);
    h.get_by_label("No program has an output armed.");
    let [_, motor] = levels(&bench);
    bench.is_held(&motor, "ramp test");
    h.run_steps(6);
    h.get_by_label("motor is armed by ramp test, time 2 s");
}

#[test]
fn the_time_since_a_level_is_armed_counts_on() {
    let bench = Arc::new(FakeBench::new());
    let mut h = on_card(&bench);
    let [_, motor] = levels(&bench);
    bench.is_armed(&motor, "ramp test", ms(180_000));
    h.run_steps(6);
    h.get_by_label("motor is armed by ramp test, taken 3 min ago, time 2 s");
    // one frame, ten minutes later
    let later = h.ctx.input(|input| input.time) + 600.0;
    h.input_mut().time = Some(later);
    h.step();
    h.get_by_label("motor is armed by ramp test, taken 13 min ago, time 2 s");
    // the next program took it just now
    bench.is_armed(&motor, "ramp test", ms(0));
    h.run_steps(6);
    h.get_by_label("motor is armed by ramp test, taken just now, time 2 s");
}

#[test]
fn a_typed_ping_time_is_set_and_the_own_one_comes_back() {
    let bench = Arc::new(FakeBench::new());
    let mut h = on_card(&bench);
    assert_eq!(value(&h, "Ping time of supply[1]"), "2 s", "the device's own");
    assert!(disabled(&h, "Own time 2 s"), "it has it already");

    type_in(&mut h, "Ping time of supply[1]", "1.5 s", Key::Enter);
    h.run_steps(4);
    assert_eq!(bench.chosen()[0], (Some(ms(1_500)), WithoutHost::Stop));
    assert_eq!(value(&h, "Ping time of supply[1]"), "1.5 s");
    h.get_by_label("The ping time is 1.5 s from the next arming on.");

    click_first(&mut h, "Own time 2 s");
    assert_eq!(bench.chosen()[0], (None, WithoutHost::Stop));
}

#[test]
fn a_refusal_shows_the_devices_reason() {
    let bench = Arc::new(FakeBench::new());
    let mut h = on_card(&bench);
    type_in(&mut h, "Ping time of motor", "3 s", Key::Enter);
    h.run_steps(4);
    let why = ww_lifecycle::ChoiceError::TimeOutOfRange { min: ms(50), max: ms(1_000) }.to_string();
    assert!(h.query_all_by_label_contains(&why).next().is_some(), "the card says: {why}");
    assert_eq!(bench.chosen()[1], (None, WithoutHost::Stop), "nothing changed");
}

/// What the control labelled `label` says of its state: the reason of a refusal, nothing while it is plain.
fn said_at(h: &Harness<'_, DevicesPanel>, label: &str) -> Option<String> {
    h.get_by_label(label).accesskit_node().description()
}

#[test]
fn a_refusal_marks_only_the_control_it_was_for() {
    let bench = Arc::new(FakeBench::new());
    let mut h = on_card(&bench);
    type_in(&mut h, "Ping time of motor", "700 ms", Key::Enter);
    h.run_steps(4);
    let plain = said_at(&h, "Without a program, motor");
    assert!(!disabled(&h, "Own time 500 ms"), "a time is chosen");
    let own = said_at(&h, "Own time 500 ms");

    type_in(&mut h, "Ping time of motor", "3 s", Key::Enter);
    h.run_steps(4);
    let why = ww_lifecycle::ChoiceError::TimeOutOfRange { min: ms(50), max: ms(1_000) }.to_string();
    let field = said_at(&h, "Ping time of motor").unwrap_or_default();
    assert!(field.contains(&why), "the field says why: {field}");
    assert_eq!(said_at(&h, "Without a program, motor"), plain, "nobody asked for this");
    assert_eq!(said_at(&h, "Own time 500 ms"), own, "nor for the device's own time");
}

#[test]
fn the_age_of_the_last_action_follows_the_clock_not_the_frames() {
    let bench = Arc::new(FakeBench::new());
    let mut h = on_card(&bench);
    let [supply, _] = levels(&bench);
    bench.acts(action((Event::Lost, &supply), "Scopewright", Outcome::Done));
    h.run_steps(6);
    h.get_by_label("supply[1] went to its safe state 3 min ago: Scopewright was lost.");
    // one frame, ten minutes later
    let later = h.ctx.input(|input| input.time) + 600.0;
    h.input_mut().time = Some(later);
    h.step();
    h.get_by_label("supply[1] went to its safe state 13 min ago: Scopewright was lost.");
}

#[test]
fn a_time_without_a_unit_is_not_sent() {
    let bench = Arc::new(FakeBench::new());
    let mut h = on_card(&bench);
    type_in(&mut h, "Ping time of supply[1]", "3", Key::Enter);
    let why = "\"3\" has no unit: type 500 ms or 2 s";
    assert!(h.query_all_by_label_contains(why).next().is_some(), "the card says why");
    assert_eq!(bench.chosen()[0].0, None);
}

#[test]
fn keep_going_asks_first_and_is_off_where_the_firmware_forbids_it() {
    let bench = Arc::new(FakeBench::new());
    let mut h = on_card(&bench);
    click_first(&mut h, "keep going");
    assert_eq!(bench.chosen()[0].1, WithoutHost::Stop, "it waits for the answer");
    h.get_by_label("The device protects itself less: an output may stay on with no program in charge.");
    click_first(&mut h, "Send it");
    assert_eq!(bench.chosen()[0].1, WithoutHost::KeepGoing);

    h.get_all_by_label("keep going").nth(1).expect("the motor's").click();
    h.run_steps(6);
    assert_eq!(bench.chosen()[1].1, WithoutHost::Stop, "its author does not allow it");
    assert!(h.query_by_label("Send it").is_none(), "so nothing is asked");
}

#[test]
fn a_device_that_takes_both_parts_at_once_keeps_the_other_one() {
    let bench = Arc::new(FakeBench::choosing_at_once());
    let mut h = on_card(&bench);
    type_in(&mut h, "Ping time of supply[1]", "1.5 s", Key::Enter);
    h.run_steps(4);
    assert_eq!(bench.chosen()[0], (Some(ms(1_500)), WithoutHost::Stop));

    click_first(&mut h, "keep going");
    assert_eq!(bench.chosen()[0].1, WithoutHost::Stop, "it waits for the answer");
    click_first(&mut h, "Send it");
    assert_eq!(bench.chosen()[0], (Some(ms(1_500)), WithoutHost::KeepGoing), "the time stays");
}

#[test]
fn choices_that_cannot_be_read_are_reset_first() {
    let bench = Arc::new(FakeBench::new());
    bench.set_store(StoreState::Unreadable);
    let mut h = on_card(&bench);
    assert!(disabled(&h, "Ping time of supply[1]"));
    assert!(!disabled(&h, "Reset the levels"), "the way out");
    bench.set_store(StoreState::Loaded);
    h.run_steps(6);
    assert!(!disabled(&h, "Ping time of supply[1]"));
    assert!(disabled(&h, "Reset the levels"), "nothing is chosen");
}

#[test]
fn firmware_without_the_groups_shows_its_last_action_and_nothing_broken() {
    let bench = Arc::new(FakeBench::without_groups());
    let h = on_card(&bench);
    h.get_by_label("can protect itself");
    h.get_by_label("It did nothing by itself since it started.");
    h.get_by_label("Its ping times are fixed.");
    assert!(h.query_by_label("No program has an output armed.").is_none(), "nobody knows");
    assert!(h.query_by_label("Reset the levels").is_none());
}

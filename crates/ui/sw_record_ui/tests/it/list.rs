//! The list, its header and its rows: ticks from the second input on, folds that keep what matters, a button for each.

use crate::{panel, power, until};
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_audio_in::FakeEndpoint;
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard};
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_capture_api::CaptureState;
use sw_api::sw_session_api::SourceKind;
use sw_record_testkit::{BUS, Bench, POWER, SOUND, source};
use sw_record_ui::{RECORD, RecordPanel, STOP, Ticks};
use sw_ui_testkit::Calls;
use ve_basics::calls::im_promise::{Runtime, Settings, Wake};

/// The sound card's input.
fn sound() -> SourceRefOwned {
    source(SOUND, "samples")
}

/// The name of `input` in the session's list.
fn name(bench: &Bench, input: &SourceRefOwned) -> String {
    let listed = bench.sources().into_iter().find(|listed| listed.source == *input);
    listed.expect("the session lists it").name.as_str().to_owned()
}

/// How many ticks the input called `name` has.
fn ticks(h: &Harness<'_, RecordPanel>, name: &str) -> usize {
    h.query_all_by_role(Role::CheckBox)
        .filter(|tick| tick.accesskit_node().label().as_deref() == Some(name))
        .count()
}

/// Ticks the input called `name`, or takes its tick off.
fn tick(h: &mut Harness<'_, RecordPanel>, name: &str) {
    h.get_by_role_and_label(Role::CheckBox, name).scroll_to_me();
    h.run_steps(2);
    h.get_by_role_and_label(Role::CheckBox, name).click_accesskit();
    h.run_steps(2);
}

/// Clicks what is called `label`, wherever the list has it.
fn click(h: &mut Harness<'_, RecordPanel>, label: &str) {
    h.get_by_label(label).scroll_to_me();
    h.run_steps(2);
    h.get_by_label(label).click_accesskit();
    h.run_steps(2);
}

fn is_off(h: &Harness<'_, RecordPanel>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

#[test]
fn a_single_input_has_one_record_button_and_no_tick() {
    let bench = Bench::new();
    bench.commands.unmount(POWER);
    bench.commands.unmount(BUS);
    let h = panel(&bench);
    let card = name(&bench, &sound());

    assert!(h.query_by_label(&card).is_some(), "the card's input has a row");
    assert_eq!(ticks(&h, &card), 0, "a single input needs no tick");
    assert!(h.query_by_label(&format!("Record {card}")).is_none(), "the header's button is the only one");
    assert!(h.query_by_label(SOUND).is_none(), "a single input has no device heading");
    assert!(!is_off(&h, RECORD), "Record starts the only input without a tick");
}

#[test]
fn several_inputs_have_a_tick_each_and_record_together() {
    let bench = Bench::new();
    let mut h = panel(&bench);
    for input in bench.sources().iter().filter(|input| input.kind != SourceKind::Property) {
        assert_eq!(ticks(&h, input.name.as_str()), 1, "{} has a tick", input.name.as_str());
    }

    let uart = source(BUS, "uart[0].rx");
    tick(&mut h, &name(&bench, &power()));
    tick(&mut h, &name(&bench, &uart));
    click(&mut h, "Record 2 ticked");
    until(&mut h, "both record", |h| h.query_by_label("Stop all").is_some());
    assert!(matches!(bench.state(), CaptureState::Recording { .. }), "the session records");
    assert!(is_off(&h, RECORD), "everything ticked is recording");

    click(&mut h, "Stop all");
    until(&mut h, "both stopped", |h| h.query_by_label("Record 2 ticked").is_some());
    assert_eq!(bench.state(), CaptureState::Idle, "Stop ends every recording");
}

#[test]
fn record_and_stop_say_why_they_are_off() {
    let bench = Bench::new();
    let mut h = panel(&bench);
    assert!(is_off(&h, RECORD), "nothing is ticked");
    assert!(is_off(&h, STOP), "nothing records");
    assert!(
        h.query_by_label("Cannot record: no input is ticked.").is_some(),
        "the reason stands under the button"
    );

    tick(&mut h, &name(&bench, &power()));
    assert!(!is_off(&h, RECORD), "a ticked input can record");
    assert!(h.query_by_label_contains("Cannot record").is_none(), "no reason is left");
}

#[test]
fn a_folded_device_keeps_its_ticked_input_in_view() {
    let bench = Bench::new();
    let mut h = panel(&bench);
    let ticked = name(&bench, &power());
    let of_power = |input: &&sw_api::sw_session_api::SourceInfoOwned| {
        input.source.role.0.as_str() == POWER && input.kind != SourceKind::Property && input.source != power()
    };
    let other = bench
        .sources()
        .iter()
        .find(of_power)
        .expect("the device has another input")
        .name
        .as_str()
        .to_owned();
    tick(&mut h, &ticked);

    click(&mut h, POWER);
    assert_eq!(ticks(&h, &ticked), 1, "the ticked input stays under the folded device");
    assert_eq!(ticks(&h, &other), 0, "the others are folded away");

    click(&mut h, POWER);
    assert_eq!(ticks(&h, &other), 1, "the device unfolds");
}

#[test]
fn the_round_button_starts_and_stops_one_input() {
    let bench = Bench::new();
    let mut h = panel(&bench);
    let (current, card) = (name(&bench, &power()), name(&bench, &sound()));
    let (start, stop) = (format!("Record {current}"), format!("Stop {current}"));

    click(&mut h, &start);
    until(&mut h, "it records", |h| h.query_by_label(&stop).is_some());
    assert!(matches!(bench.state(), CaptureState::Recording { .. }), "the session records");
    assert!(h.query_by_label(&format!("Record {card}")).is_some(), "the other inputs are not touched");

    click(&mut h, &stop);
    until(&mut h, "it stopped", |h| h.query_by_label(&start).is_some());
    assert_eq!(bench.state(), CaptureState::Idle, "nothing else recorded");
}

/// The session whose only input is a card that Reaper uses; `is_held` when Reaper does not give it up.
fn used_by_reaper(is_held: bool) -> Bench {
    let mut endpoint = FakeEndpoint::umc202hd().exclusive_only().used_by(4_711, "Reaper");
    endpoint.held = is_held;
    let bench = Bench::with_card(endpoint);
    bench.commands.unmount(POWER);
    bench.commands.unmount(BUS);
    bench
}

/// Runs frames until `done` holds, with time between them for the card's own threads.
fn until_heard(bench: &Bench, h: &mut Harness<'_, RecordPanel>, what: &str, done: impl Fn(&Harness<'_, RecordPanel>) -> bool) {
    bench.until(what, |_| {
        h.step();
        done(h)
    });
}

#[test]
fn record_takes_over_an_input_another_program_uses() {
    let bench = used_by_reaper(false);
    let mut h = panel(&bench);
    until_heard(&bench, &mut h, "the program is named", |h| {
        h.query_by_label_contains("Reaper uses this input").is_some()
    });
    assert!(h.query_by_label("not listening").is_some(), "its level is left alone");
    assert!(h.query_by_label("held").is_none(), "nobody asked for it yet, so nobody refused it");
    assert!(!is_off(&h, RECORD), "a recording takes the input over");

    click(&mut h, RECORD);
    until_heard(&bench, &mut h, "it records", |_| matches!(bench.state(), CaptureState::Recording { .. }));
}

#[test]
fn record_is_off_for_an_input_a_program_does_not_give_up() {
    let bench = used_by_reaper(true);
    let mut h = panel(&bench);
    until_heard(&bench, &mut h, "the program is named", |h| h.query_by_label(&crate::preview_of(&bench)).is_some());
    click(&mut h, &crate::preview_of(&bench));
    until_heard(&bench, &mut h, "it is held", |h| h.query_by_label("held").is_some());
    h.run_steps(2);
    assert!(is_off(&h, RECORD), "the program was asked and did not give it up");
    assert!(
        h.query_by_label_contains("does not share it: close the input there").is_some(),
        "the reason says what to do"
    );
}

#[test]
fn a_ticked_input_that_cannot_start_says_why_while_another_records() {
    let mut endpoint = FakeEndpoint::umc202hd().exclusive_only().used_by(4_711, "Reaper");
    endpoint.held = true;
    let bench = Bench::with_card(endpoint);
    let mut h = panel(&bench);
    let (current, card) = (name(&bench, &power()), name(&bench, &sound()));
    tick(&mut h, &card);
    until_heard(&bench, &mut h, "the program is named", |h| h.query_by_label(&crate::preview_of(&bench)).is_some());
    click(&mut h, &crate::preview_of(&bench));
    until_heard(&bench, &mut h, "it is held", |h| h.query_by_label("held").is_some());

    click(&mut h, &format!("Record {current}"));
    until(&mut h, "it records", |h| h.query_by_label(&format!("Stop {current}")).is_some());
    assert!(is_off(&h, RECORD), "nothing ticked can start");
    assert!(
        h.query_by_label_contains("Cannot record: Another program holds").is_some(),
        "the reason stands beside it"
    );
}

/// A refusal is news to the person, whatever else goes on: its line stays until they put it away.
#[test]
fn a_command_that_failed_stays_told_until_it_is_put_away() {
    let mut endpoint = FakeEndpoint::umc202hd().exclusive_only().used_by(4_711, "Reaper");
    endpoint.held = true;
    let bench = Bench::with_card(endpoint);
    let mut h = panel(&bench);
    let (current, card) = (name(&bench, &power()), name(&bench, &sound()));
    until_heard(&bench, &mut h, "the program is named", |h| h.query_by_label(&crate::preview_of(&bench)).is_some());

    click(&mut h, &format!("Record {card}"));
    until_heard(&bench, &mut h, "the card's recording failed", |h| h.query_by_label_contains(" failed: ").is_some());
    click(&mut h, &format!("Record {current}"));
    until(&mut h, "the other records", |h| h.query_by_label(&format!("Stop {current}")).is_some());
    assert!(h.query_by_label_contains(" failed: ").is_some(), "what succeeded says nothing on the card");

    click(&mut h, "Dismiss");
    assert!(h.query_by_label_contains(" failed: ").is_none(), "put away");
}

/// Record itself finds out that the program keeps the input, without Preview before.
#[test]
fn a_refused_recording_shows_the_input_as_held() {
    let bench = used_by_reaper(true);
    let mut h = panel(&bench);
    until_heard(&bench, &mut h, "the program is named", |h| h.query_by_label(&crate::preview_of(&bench)).is_some());
    assert!(!is_off(&h, RECORD), "nobody asked the program yet");

    click(&mut h, RECORD);

    until_heard(&bench, &mut h, "it is held", |h| h.query_by_label("held").is_some());
    h.run_steps(2);
    assert!(is_off(&h, RECORD), "the program did not give it up");
}

/// The panel on `bench`, whose calls are answered only while the flag it gives is set.
fn panel_answered(bench: &Bench) -> (Harness<'static, RecordPanel>, Rc<Cell<bool>>) {
    let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
    let panel = RecordPanel::new(bench.api.clone().promises(runtime), Vec::new());
    let (mut calls, tasks) = (Calls::new(manual), bench.tasks.clone());
    let answers = Rc::new(Cell::new(true));
    let answered = Rc::clone(&answers);
    let frame = move |ui: &mut egui::Ui, panel: &mut RecordPanel| {
        if answered.get() {
            calls.frame(ui.ctx());
        }
        panel.ui(ui);
        if answered.get() {
            calls.settle_with(&tasks);
        }
    };
    let mut h = Harness::builder()
        .with_context_setup(ve_theme::setup)
        .with_size(crate::TALL)
        .build_ui_state(frame, panel);
    h.run_steps(2);
    until(&mut h, "the inputs are read", |h| h.query_by_label(RECORD).is_some());
    (h, answers)
}

#[test]
fn stop_is_on_while_another_recording_starts() {
    let bench = Bench::new();
    let (mut h, answers) = panel_answered(&bench);
    click(&mut h, &format!("Record {}", name(&bench, &power())));
    until(&mut h, "Stop is on", |h| !is_off(h, STOP));

    answers.set(false);
    click(&mut h, &format!("Record {}", name(&bench, &sound())));
    assert!(!is_off(&h, STOP), "a start on its way holds no stop up");
    click(&mut h, STOP);
    assert!(is_off(&h, STOP), "it is asked for once");

    answers.set(true);
    until(&mut h, "everything stopped", |_| bench.state() == CaptureState::Idle);
}

/// The ticks of each device as an app's store keeps them.
#[derive(Clone, Default)]
struct Store(Arc<Mutex<BTreeMap<String, BTreeSet<String>>>>);

impl Store {
    fn held(&self) -> MutexGuard<'_, BTreeMap<String, BTreeSet<String>>> {
        self.0.lock().expect("no test panics with it")
    }
}

impl Ticks for Store {
    fn of(&self, device: &str) -> BTreeSet<String> {
        self.held().get(device).cloned().unwrap_or_default()
    }

    fn keep(&self, device: &str, paths: &BTreeSet<String>) {
        self.held().insert(device.to_owned(), paths.clone());
    }
}

/// The panel on `bench` as an app started with `store` shows it, its first read answered.
fn panel_over(bench: &Bench, store: &Store) -> Harness<'static, RecordPanel> {
    let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
    let panel = RecordPanel::new(bench.api.clone().promises(runtime), Vec::new()).with_ticks(Box::new(store.clone()));
    let mut h = sw_ui_testkit::settled_with(crate::TALL, (manual, bench.tasks.clone()), RecordPanel::ui, panel);
    h.run_steps(2);
    until(&mut h, "the inputs are read", |h| h.query_by_label(RECORD).is_some());
    h
}

/// REC-22: the ticks belong to the device, so a start of the app finds them.
#[test]
fn a_tick_stays_with_its_device_over_a_start() {
    let (bench, store) = (Bench::new(), Store::default());
    let card = name(&bench, &sound());
    let mut before = panel_over(&bench, &store);
    tick(&mut before, &card);
    let kept: Vec<_> = store.held().values().cloned().collect();
    assert_eq!(kept, [BTreeSet::from(["samples".to_owned()])], "the store has the card's input alone");

    let mut after = panel_over(&bench, &store);
    until(&mut after, "Record is on for the tick kept", |h| {
        h.query_by_label(RECORD).is_some_and(|record| !record.accesskit_node().is_disabled())
    });
    tick(&mut after, &card);
    assert!(store.held().values().all(BTreeSet::is_empty), "a tick taken off is forgotten");
}

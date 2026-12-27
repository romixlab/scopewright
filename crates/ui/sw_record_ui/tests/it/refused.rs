//! Inputs that do not open: the others record, the notice names each one, and one its device lacks cannot be ticked.

use crate::{panel, power, until};
use egui::accesskit::{Role, Toggled};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_audio_in::FakeEndpoint;
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_api::sw_capture_api::{CaptureState, RecordOntoOwned, RecordSpecOwned};
use sw_fake_device::FakePortwright;
use sw_record_testkit::{BUS, Bench, POWER, SOUND, source};
use sw_record_ui::{RECORD, RecordPanel};
use wire_weaver::call::ErrorKind;
use ww_api::prelude::MaxLen;

/// Two inputs of the bus, as their rows call them.
const CONSOLES: [&str; 2] = ["console[0].received", "console[1].received"];
/// The size of the picture: a narrow panel with the notice and the rows down to the input left out.
const PICTURE: egui::Vec2 = egui::vec2(344.0, 480.0);
/// The rate of a counted input once the panel heard it: nothing comes.
const SILENT: &str = "0 /s";
/// The state of an input its device does not have.
const LACKING: &str = "not on this device";

/// The name of the tick of the bus's input at `path`.
fn tick_of(path: &str) -> String {
    format!("{BUS} {path}")
}

fn tick(h: &mut Harness<'_, RecordPanel>, name: &str) {
    h.get_by_role_and_label(Role::CheckBox, name).scroll_to_me();
    h.run_steps(2);
    h.get_by_role_and_label(Role::CheckBox, name).click_accesskit();
    h.run_steps(2);
}

/// Whether the tick called `name` can be put on, and whether it is on.
fn stands(h: &Harness<'_, RecordPanel>, name: &str) -> (bool, bool) {
    let tick = h.get_by_role_and_label(Role::CheckBox, name);
    let node = tick.accesskit_node();
    (!node.is_disabled(), node.toggled() == Some(Toggled::True))
}

/// Clicks Record for what is ticked, `count` inputs.
fn record(h: &mut Harness<'_, RecordPanel>, count: usize) {
    let label = if count == 1 {
        RECORD.to_owned()
    } else {
        format!("{RECORD} {count} ticked")
    };
    h.get_by_label(&label).click_accesskit();
    h.run_steps(2);
}

fn says(h: &Harness<'_, RecordPanel>, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

#[test]
fn the_inputs_that_open_record_and_the_notice_names_the_others() {
    let bench = Bench::new();
    let mut h = panel(&bench);
    for path in CONSOLES {
        tick(&mut h, &tick_of(path));
    }
    tick(&mut h, &format!("{} {}", POWER, power().path.as_str()));
    bench.bus.consoles()[0].refuse(Some(ErrorKind::Unimplemented));
    bench.bus.consoles()[1].refuse(Some(ErrorKind::Overloaded));
    record(&mut h, 3);

    until(&mut h, "the notice", |h| says(h, "Recording 1 of 3 inputs."));
    assert!(says(&h, &format!("{BUS} does not have: {}.", CONSOLES[0])), "the device lacks it");
    assert!(says(&h, &format!("Not opened: {}: the device is busy.", CONSOLES[1])), "it says why");
    assert!(!says(&h, "item site"), "the words of the wire stay in the log");
    until(&mut h, "the row says it", |h| says(h, LACKING));
    assert_eq!(stands(&h, &tick_of(CONSOLES[0])), (false, false), "it cannot be ticked");
    assert_eq!(stands(&h, &tick_of(CONSOLES[1])), (true, true), "a busy one keeps its tick");
}

/// The notice and the row of an input that is not on its device, as they look.
#[test]
fn an_input_left_out_as_a_picture() {
    let bench = Bench::new();
    bench.commands.unmount(POWER);
    bench.disconnect(SOUND);
    // its `ticks` end after a few and are opened again each second, so their row says another thing for a moment
    let bus = Arc::new(FakePortwright::with_model(|model| model.root.items.retain(|item| item.ident != "ticks")));
    bench.commands.unmount(BUS);
    bench.commands.mount(BUS, bus.clone()).expect("the role is free");
    let mut h = panel(&bench);
    for path in CONSOLES {
        tick(&mut h, &tick_of(path));
    }
    bus.consoles()[0].refuse(Some(ErrorKind::Unimplemented));
    record(&mut h, 2);
    until(&mut h, "the notice", |h| says(h, "Recording 1 of 2 inputs. This device does not have:"));
    until(&mut h, "the row says it", |h| says(h, LACKING));
    h.set_size(PICTURE);
    // the first reading comes a time after the panel listens, on the session's clock, not after a count of frames
    bench.until("the rate of the counted input in the picture", |_| {
        h.step();
        h.query_all_by_label(SILENT).any(|rate| rate.rect().bottom() <= PICTURE.y)
    });
    h.run_steps(4);
    h.snapshot_options("state_left_out", &sw_ui_testkit::snapshot_options());
}

#[test]
fn a_recording_without_any_input_says_so_and_names_them() {
    let bench = Bench::new();
    bench.commands.unmount(POWER);
    bench.commands.unmount(SOUND);
    let mut h = panel(&bench);
    for path in CONSOLES {
        tick(&mut h, &tick_of(path));
    }
    for console in bench.bus.consoles().iter().take(CONSOLES.len()) {
        console.refuse(Some(ErrorKind::Unimplemented));
    }
    record(&mut h, 2);
    until(&mut h, "the notice", |h| says(h, "Record 2 inputs failed: no input opened."));
    assert!(says(&h, &format!("does not have: {}, {}.", CONSOLES[0], CONSOLES[1])), "both are named");
}

/// A card that another program holds is left out as any other input is: what opened beside it records.
#[test]
fn a_sound_card_that_does_not_open_does_not_stop_the_others() {
    let mut endpoint = FakeEndpoint::umc202hd().exclusive_only().used_by(4_711, "Reaper");
    endpoint.held = true;
    let bench = Bench::with_card(endpoint);
    let sources = MaxLen::new(vec![source(SOUND, "samples"), power()]).expect("two sources");
    let spec = RecordSpecOwned { sources: Some(sources), onto: RecordOntoOwned::Gathering };
    let started = block_on(bench.api.capture().record(&bench.api.cx(), spec)).expect("the meter records");
    let refused: Vec<_> = started.refused.iter().map(|one| one.source.role.0.as_str()).collect();
    assert_eq!(refused, [SOUND]);
    assert!(matches!(bench.state(), CaptureState::Recording { .. }));
    let recorded = block_on(bench.api.capture().recorded(&bench.api.cx())).expect("readable");
    assert_eq!(recorded.into_inner(), [power()], "nothing of the card stays with the recording");
}

/// The panel listens to a dongle's inputs by itself, so it learns what is not there before anybody records.
#[test]
fn an_input_the_device_lacks_can_be_ticked_once_it_is_connected_again() {
    let bench = Bench::new();
    bench.bus.consoles()[0].refuse(Some(ErrorKind::Unimplemented));
    let mut h = panel(&bench);
    until(&mut h, "the row says it", |h| says(h, LACKING));
    assert_eq!(stands(&h, &tick_of(CONSOLES[0])), (false, false));

    bench.commands.unmount(BUS);
    bench.commands.mount(BUS, Arc::new(FakePortwright::new())).expect("the bus is a role");
    until(&mut h, "the other connection has it", |h| !says(h, LACKING));
    assert_eq!(stands(&h, &tick_of(CONSOLES[0])), (true, false));
}

//! Arrows, one quantity as colour and the path of a point (FILE-37) in the Robot view: what stands at the robot, what the legend and
//! the list say, and how a person makes them. Lengths and directions are checked by number in `sw_commands_tests`.

use crate::arm::{MILLISECOND, Viewed, name, put, record};
use crate::picking::{ROBOT, STEP, written, written_in};
use egui::{DragAndDrop, Event, Modifiers, PointerButton, Pos2, pos2};
use futures_lite::future::block_on;
use sw_api::Scopewright as _;
use sw_api::sw_poses_api::{ArrowPlaceOwned, ArrowShows, Poses as _};
use sw_api::sw_session_api::{History as _, Session as _};
use sw_capture::Tick;
use sw_fields_ui::DraggedField;
use sw_panel_testkit::{Bench, shows, texts, until};
use sw_poses::fixtures::{ARM, BRACKET_FILE, SHOWN_ARM_FILE};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

const JOINTS: &str = r#"    joint shoulder track="arm/angle" unit=deg
    joint lift track="arm/height" unit=mm
    joint elbow track="arm/elbow" unit=deg
"#;
/// Nothing is shown beside the pose.
const JOINTS_ALONE: &str = "";
const SHOWN: &str = r#"    arrow force part=hand unit=N {
        x track="arm/fx"
        z track="arm/fz" sign=-1
    }
    arrow torque joint=elbow unit=Nm {
        axis track="arm/torque"
    }
    arrow force part=foot unit=N {
        x track="arm/nothing"
    }
    colour temperature low=20 high=80 unit="°C" {
        part upper track="arm/warm"
        part hand track="arm/cold"
        part foot track="arm/nothing"
    }
    trace part=hand
"#;

/// The view on an arm told once a second from 10 s on: 3 N ahead of its hand and 4 N below it, -2 Nm about its elbow. Its upper
/// part gets warmer.
fn arm(lines: &str) -> Viewed {
    let bench = Bench::start();
    let captures = bench.commands.captures();
    let clock = captures.file_clock(1);
    let steady = |value: f64| vec![value; 5];
    let tracks = [
        ("angle", vec![0.0, 10.0, 20.0, 30.0, 40.0]),
        ("height", steady(100.0)),
        ("elbow", steady(90.0)),
        ("fx", steady(3.0)),
        ("fz", steady(4.0)),
        ("torque", steady(-2.0)),
        ("warm", vec![40.0, 45.0, 48.25, 55.0, 60.0]),
        ("cold", steady(-5.5)),
    ];
    record(&bench, (1, clock), ("arm", 1), &tracks);
    captures.place_file(clock, Tick(10_000 * MILLISECOND)).expect("placed");
    put(&bench, ARM, SHOWN_ARM_FILE);
    put(&bench, "files/models/crane/parts/bracket.stl", BRACKET_FILE);
    let text = format!("pose-set model=\"{ARM}\" {{\n{JOINTS}{lines}}}\n");
    let text = MaxLen::new(text).expect("short");
    block_on(bench.commands.clone().served().poses().write(&CallContext::local(), name(), text)).expect("a pose set");
    Viewed::on(bench)
}

fn undo(view: &Viewed) {
    let served = view.bench.commands.clone().served();
    block_on(served.session().history().undo(&CallContext::local())).expect("one step");
}

#[test]
fn the_values_stand_at_the_arrows_and_a_missing_one_is_named() {
    let mut view = arm(SHOWN);
    view.put(12_300);
    view.says(&["No arrow: force at foot (the project has no such track)"]);
    until(&mut view.h, "the scale", |h| shows(h, "force: ") && shows(h, "torque: "));
    assert_eq!(written(&view, "5 N"), 1, "3 and 4 at a right angle");
    assert_eq!(written(&view, "-2 Nm"), 1);
    assert_eq!(written(&view, "0 N"), 0, "a missing force is not 0");
    // the recording ended a second and a half before
    view.put(16_500);
    until(&mut view.h, "the force is named as missing", |h| shows(h, "No arrow: force at hand ("));
    view.h.run_steps(2);
    assert_eq!(written(&view, "5 N"), 0, "no arrow of a force that nobody knows any more");
}

#[test]
fn the_colour_of_a_part_is_told_as_the_number_of_its_lane() {
    let mut view = arm(SHOWN);
    view.put(12_300);
    view.says(&[
        "temperature 48.25 °C",
        "temperature -5.5 °C, below the scale",
        "20 °C",
        "80 °C",
        "No temperature, drawn grey: foot",
        "no temperature: the project has no such track",
    ]);
    view.put(13_000);
    view.says(&["temperature 55 °C"]);
}

#[test]
fn the_path_is_named_with_its_span_and_goes_with_an_undo() {
    let mut view = arm(JOINTS_ALONE);
    view.put(14_000);
    view.says(&["40.0°"]);
    assert!(!shows(&view.h, "path of"));
    let text = format!("pose-set model=\"{ARM}\" {{\n{JOINTS}{SHOWN}}}\n");
    let text = MaxLen::new(text).expect("short");
    let served = view.bench.commands.clone().served();
    block_on(served.poses().write(&CallContext::local(), name(), text)).expect("a pose set");
    view.says(&["path of hand: 5 s before the playhead"]);
    view.h.run_steps(2);
    assert_eq!(written(&view, "path of hand"), 1, "its name stands at its end");
    undo(&view);
    until(&mut view.h, "no path", |h| !shows(h, "path of"));
}

/// Holds `field` over the robot until the window says `wanted`, and lets go of it there.
fn drop_on_robot(view: &mut Viewed, field: &DraggedField, wanted: &str) {
    let mut at = ROBOT.min;
    while at.y < ROBOT.max.y {
        view.h.hover_at(at);
        DragAndDrop::set_payload(&view.h.ctx, field.clone());
        view.h.run_steps(2);
        if texts(&view.h).iter().any(|text| text == wanted) {
            return let_go(view, at);
        }
        at.x += STEP;
        if at.x >= ROBOT.max.x {
            at = pos2(ROBOT.min.x, at.y + STEP);
        }
    }
    panic!("nowhere on the robot: {wanted}");
}

fn let_go(view: &mut Viewed, at: Pos2) {
    let modifiers = Modifiers::NONE;
    view.h.event(Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed: false,
        modifiers,
    });
    view.h.run_steps(2);
}

#[test]
fn a_number_dropped_on_a_part_asks_what_it_is_where_its_track_tells_no_unit() {
    let mut view = arm(JOINTS_ALONE);
    view.put(12_300);
    view.says(&["20.0°"]);
    let track = |path: &str| view.bench.commands.recorded_from("arm", path).expect("it was recorded").0;
    let (warm, force) = (
        DraggedField::of_samples(track("warm"), "warm", None),
        DraggedField::of_samples(track("fx"), "fx", None),
    );
    drop_on_robot(&mut view, &warm, "Takes it at upper, and asks what it is");
    view.says(&["warm tells no unit. What is it at upper?"]);
    assert!(view.set().colour.is_none(), "nothing changes before the answer");
    view.click("Its colour");
    view.says(&["quantity 48.25"]);
    assert!(!shows(&view.h, "tells no unit"), "it is answered");

    drop_on_robot(&mut view, &force, "Takes it at upper, and asks what it is");
    view.click("A force on it");
    until(&mut view.h, "the scale", |h| shows(h, "force: "));
    // the scale is of the pose set, the arrow of the moment that is read after it
    until(&mut view.h, "the arrow", |h| written_in(&h.output().shapes, "3 N") == 1);
    let set = view.set();
    let arrow = set.arrows.first().expect("one");
    assert_eq!(arrow.place, ArrowPlaceOwned::Part(MaxLen::new("upper".to_owned()).expect("short")));
    assert_eq!(arrow.shows, ArrowShows::Force);
    undo(&view);
    until(&mut view.h, "no arrow", |h| !shows(h, "force: "));
}

#[test]
fn the_forms_take_away_what_is_shown_and_an_undo_brings_it_back() {
    let mut view = arm(SHOWN);
    view.put(12_300);
    view.says(&["temperature 48.25 °C"]);
    view.click("Arrows, colours and path");
    view.click("Remove colours");
    until(&mut view.h, "no colours", |h| !shows(h, "temperature 48.25 °C"));
    assert!(view.set().colour.is_none());
    undo(&view);
    view.says(&["temperature -5.5 °C, below the scale"]);
    view.click("Remove path");
    until(&mut view.h, "no path", |h| !shows(h, "before the playhead"));
    assert!(view.set().trace.is_none());
    assert_eq!(view.set().arrows.len(), 3);
}

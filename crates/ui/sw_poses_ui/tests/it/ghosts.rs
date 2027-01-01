//! The second robot (FILE-35): the setpoints and another recording beside the measured one, told in the legend, and the buttons to
//! the largest error. The errors are made up, so each is known by number.

use crate::arm::{Viewed, name, put, record};
use crate::picking::written;
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use sw_api::Scopewright as _;
use sw_api::sw_poses_api::Poses as _;
use sw_api::sw_session_api::{History as _, Session as _};
use sw_api::sw_view_api::View as _;
use sw_api_types::{SelectionOwned, SessionTime, TimeRange};
use sw_capture::Tick;
use sw_panel_testkit::{Bench, shows, until};
use sw_poses::fixtures::{ARM, BRACKET_FILE, SHOWN_ARM_FILE};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

const MILLISECOND: i64 = 1_000_000;
/// The elbow has no setpoint; that of the shoulder is told in turns.
const JOINTS: &str = r#"    joint shoulder track="arm/angle" unit=deg
    joint lift track="arm/height" unit=mm
    joint elbow track="arm/elbow" unit=deg
"#;
const SETPOINTS: &str = r#"    ghost setpoint {
        joint shoulder track="arm/angle_told" unit=rev
        joint lift track="arm/height_told"
    }
"#;

fn at(milliseconds: i64) -> SessionTime {
    SessionTime::new(Nanos::new(milliseconds * MILLISECOND))
}

/// The view on an arm that was recorded once a second, twice.
///
/// From 10 s on the shoulder is 2, 1, -7, 3 and 0 degrees from its setpoint, the lift 0, 10, 20, 5 and -30 mm. From 60 s on the
/// shoulder is 1, 1, 1, 9 and 1 degrees further than in the first recording, the elbow 0, 0, 0, 0 and 10, and nothing tells the lift.
fn arm(setpoints: &str) -> Viewed {
    let bench = Bench::start();
    let captures = bench.commands.captures();
    let (first, second) = (captures.file_clock(1), captures.file_clock(2));
    let told = [0.0, 10.0, 20.0, 30.0, 40.0].map(|degrees| degrees / 360.0);
    let tracks = [
        ("angle", vec![2.0, 11.0, 13.0, 33.0, 40.0]),
        ("angle_told", told.to_vec()),
        ("height", vec![100.0, 110.0, 120.0, 105.0, 70.0]),
        ("height_told", vec![100.0; 5]),
        ("elbow", vec![0.0, 10.0, 20.0, 30.0, 40.0]),
    ];
    captures.place_file(first, Tick(10_000 * MILLISECOND)).expect("placed");
    record(&bench, (1, first), ("arm", 1), &tracks);
    let tracks = [
        ("angle", vec![3.0, 12.0, 14.0, 42.0, 41.0]),
        ("elbow", vec![0.0, 10.0, 20.0, 30.0, 50.0]),
    ];
    captures.place_file(second, Tick(60_000 * MILLISECOND)).expect("placed");
    record(&bench, (2, second), ("arm", 1), &tracks);
    put(&bench, ARM, SHOWN_ARM_FILE);
    put(&bench, "files/models/crane/parts/bracket.stl", BRACKET_FILE);
    let text = format!("pose-set model=\"{ARM}\" {{\n{JOINTS}{setpoints}}}\n");
    let text = MaxLen::new(text).expect("short");
    block_on(bench.commands.clone().served().poses().write(&CallContext::local(), name(), text)).expect("a pose set");
    Viewed::on(bench)
}

/// Clicks `button` and waits until the playhead is at `milliseconds`.
#[track_caller]
fn jumps(view: &mut Viewed, button: &str, milliseconds: i64) {
    until(&mut view.h, button, |h| {
        h.query_by_label(button).is_some_and(|button| !button.accesskit_node().is_disabled())
    });
    view.click(button);
    let commands = view.bench.commands.clone();
    until(&mut view.h, "the playhead at the largest error", |_| commands.playhead() == Some(at(milliseconds)));
}

#[test]
fn the_setpoints_show_as_a_second_robot_that_the_legend_names() {
    let mut view = arm(SETPOINTS);
    view.put(12_300);
    view.says(&["13.0°"]);
    assert!(!shows(&view.h, "see-through:"), "nothing is compared before the person asks for it");
    view.click("setpoint");
    view.says(&[
        "solid: measured",
        "see-through: setpoint",
        "Worst joint: shoulder -7.0° off, lift 20.0 mm off",
        "No setpoint: elbow",
    ]);
    view.h.run_steps(2);
    assert_eq!(written(&view, "setpoint of shoulder"), 1, "a word stands at the second robot");
    view.put(14_000);
    view.says(&["Worst joint: shoulder 0.0° off, lift -30.0 mm off"]);
    view.click("nothing");
    view.h.run_steps(4);
    assert!(!shows(&view.h, "see-through:"));
}

#[test]
fn the_buttons_put_the_playhead_to_the_largest_error() {
    let mut view = arm(SETPOINTS);
    view.put(10_500);
    // the foot grows, and its buttons move, until all of it is read
    view.says(&["2.0°", "shoulder 500 ms old", "Not drawn as in its files: 1"]);
    view.click("setpoint");
    jumps(&mut view, "Largest length error", 14_000);
    view.says(&["Worst joint: shoulder 0.0° off, lift -30.0 mm off"]);
    jumps(&mut view, "Largest angle error", 12_000);
    view.says(&["Worst joint: shoulder -7.0° off, lift 20.0 mm off"]);
}

#[test]
fn a_marked_range_is_searched_alone() {
    let mut view = arm(SETPOINTS);
    view.put(10_500);
    // the foot grows, and its buttons move, until all of it is read
    view.says(&["2.0°", "shoulder 500 ms old", "Not drawn as in its files: 1"]);
    view.click("setpoint");
    let range = Some(TimeRange { start: at(13_000), end: at(14_000) });
    let selection = SelectionOwned { items: MaxLen::default(), range, tracks: MaxLen::default() };
    let served = view.bench.commands.clone().served();
    block_on(served.view().select(&CallContext::local(), selection)).expect("the person marks it");
    view.h.run_steps(20);
    jumps(&mut view, "Largest angle error", 13_000);
    view.says(&["Worst joint: shoulder 3.0° off, lift 5.0 mm off"]);
}

#[test]
fn another_recording_shows_as_a_second_robot_as_long_after_its_start() {
    let mut view = arm(SETPOINTS);
    view.put(13_200);
    view.says(&["33.0°"]);
    until(&mut view.h, "the menu", |h| {
        h.query_by_label("another recording").is_some_and(|menu| !menu.accesskit_node().is_disabled())
    });
    view.click("another recording");
    until(&mut view.h, "the second recording", |h| {
        h.query_by_label_contains("1 min after the start").is_some()
    });
    let own = view.h.get_by_label_contains("10 s after the start");
    assert!(own.accesskit_node().is_disabled(), "the playhead is in it");
    view.h.get_by_label_contains("1 min after the start").click();
    view.says(&["solid: measured", "Worst joint: shoulder -9.0° off"]);
    assert!(shows(&view.h, "see-through:") && shows(&view.h, "No value to compare with: lift"));
    jumps(&mut view, "Largest angle error", 14_000);
    view.says(&["Worst joint: elbow -10.0° off"]);
    view.put(62_000);
    view.says(&["The playhead is in this recording itself: put it into another one."]);
}

#[test]
fn a_setpoint_is_chosen_in_the_form_and_an_undo_takes_it_away() {
    let mut view = arm("");
    view.put(12_300);
    view.says(&["13.0°", "Compare with"]);
    assert!(view.h.get_by_label("setpoint").accesskit_node().is_disabled(), "no joint has one");
    view.click("lift");
    view.click("Choose a setpoint");
    // the list shows four of the five tracks at a time
    until(&mut view.h, "the search", |h| h.query_by_role(Role::TextInput).is_some());
    view.h.get_by_role(Role::TextInput).focus();
    view.h.get_by_role(Role::TextInput).type_text("told");
    view.click("arm/height_told");
    view.says(&["Setpoint: arm/height_told"]);
    assert_eq!(view.set().setpoints.len(), 1);
    view.click("setpoint");
    view.says(&["Worst joint: lift 20.0 mm off", "No setpoint: shoulder, elbow"]);
    let served = view.bench.commands.clone().served();
    block_on(served.session().history().undo(&CallContext::local())).expect("one step");
    view.says(&["Setpoint: none"]);
    assert!(view.set().setpoints.is_empty());
}

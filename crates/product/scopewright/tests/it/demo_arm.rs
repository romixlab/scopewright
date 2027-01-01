//! The robot demo in the app (PLAT-87): its button on the empty timeline opens the arm on the lost step, the Robot view beside the
//! timeline with the setpoints shown, and the playhead taken back to the start brings the two robots together.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use sw_timeline_ui::DEMO_NAME;

use crate::desks::shown;
use crate::keep::until;
use crate::settled::TestSession;
use crate::tabs::focused;
use crate::ui::{Settled, app_on};

/// The button on the empty timeline.
const BUTTON: &str = "Try the robot demo";

/// Whether something on screen says `text`.
fn says(h: &Harness<'static, Settled>, text: &str) -> bool {
    h.query_all_by_label_contains(text).next().is_some()
}

#[test]
fn the_robot_demo_opens_on_the_lost_step_with_the_robot_beside_the_lanes() {
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    h.get_by_label(BUTTON).click();
    until(&mut h, "the demo in front", |h| focused(h, DEMO_NAME));
    until(&mut h, "how far the elbow is off its setpoint", |h| says(h, "Worst joint: elbow -15.0° off"));
    let tiles = shown(&h, session.commands().focused());
    assert_eq!(tiles["dir"], "Horizontal", "side by side: {tiles}");
    assert_eq!(tiles["parts"][1][1], "RobotWidget", "the robot beside the timeline: {tiles}");
    for lane in ["turn", "shoulder", "elbow", "imu"] {
        assert!(says(&h, &format!("info on {lane}")), "the lane of {lane} is in view");
    }

    h.get_by_label("Back to a recording's start or end").click();
    until(&mut h, "the robots together before the lost step", |h| says(h, " 0.0° off"));
}

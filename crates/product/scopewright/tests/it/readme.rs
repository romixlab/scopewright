//! The picture of the README: the demo project as the app opens it. A test compares it, so it shows the app as it is.

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{JobStateOwned, Jobs as _, Session as _};
use sw_timeline_ui::DEMO_NAME;
use wire_weaver::CallContext;

use crate::keep::{step_on, until};
use crate::settled::TestSession;
use crate::tabs::focused;
use crate::ui::{Settled, app_drawn};

/// The height of the bottom bar, in pixels: it counts bytes that a dependency allocates, so the picture ends above it.
const BOTTOM_BAR: u32 = 28;

/// The title of the XY view's tab (sw_timeline_ui's xy::TITLE).
const XY_TITLE: &str = "XY view";

#[test]
fn the_picture_of_the_readme_shows_the_demo_project() {
    let session = TestSession::on_clock("roman", [1; 16], Arc::new(crate::agents::StillClock));
    let mut h = app_drawn(session.clone());
    h.set_size(vec2(1280.0, 748.0));
    let local = CallContext::local();
    block_on(session.served().session().demo(&local, None)).expect("the demo opens");
    until(&mut h, "the demo in front", |h| focused(h, DEMO_NAME));
    until(&mut h, "its XY view", |h| h.query_all_by_label(XY_TITLE).next().is_some());
    let is_computing = || {
        let jobs = block_on(session.served().session().jobs().list(&local)).expect("the jobs");
        jobs.iter().any(|job| job.state == JobStateOwned::Running)
    };
    let mut frames = 0;
    while is_computing() {
        step_on(&mut h, &mut frames);
    }
    h.get_by_label("Fit").click_accesskit();
    h.run_steps(8);
    above_the_bar(&mut h, "readme_demo");
}

/// Compares what `h` shows above the bottom bar with the snapshot `name`.
fn above_the_bar(h: &mut Harness<'static, Settled>, name: &str) {
    let whole = h.render().expect("rendered");
    let (width, height) = whole.dimensions();
    let shown = image::imageops::crop_imm(&whole, 0, 0, width, height - BOTTOM_BAR).to_image();
    egui_kittest::image_snapshot_options(&shown, name, &sw_ui_testkit::snapshot_options());
}

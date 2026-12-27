//! What the commands know of a lane, and the look they want of it.

use crate::stand::{CURRENT_LANE, Gpu, STEP, Stand, TILE, Wanted, opened, settle, window};
use futures_lite::future::block_on;
use sw_api::Scopewright as _;
use sw_api::sw_layouts_api::{Layouts as _, PanelLaneLook, PanelLaneScale};
use sw_live_testkit::{CURRENT, ROLE};
use sw_panels::LaneLooks;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Millis;

#[test]
fn the_commands_list_what_a_lane_shows_until_its_panel_closes() {
    let mut stand = Stand::new();
    stand.measure_eight();
    let mut h = window(&stand);
    let listed = stand.listed();
    let [lane] = listed.as_slice() else {
        panic!("one lane: {listed:?}")
    };
    assert_eq!((lane.tile, lane.name.as_str(), lane.state.as_str()), (TILE, CURRENT_LANE, "live"));
    assert_eq!((lane.source.role.0.as_str(), lane.source.path.as_str()), (ROLE, CURRENT));
    assert_eq!(lane.newest.map(|newest| newest.at.raw()), Some(8 * STEP));
    assert!(lane.extremes.is_some_and(|extremes| extremes.lowest < extremes.highest));
    assert!(lane.unit.as_ref().is_some_and(|unit| unit.as_str().ends_with('A')), "{:?}", lane.unit);

    stand.measure(0);
    settle(&mut h);
    let newest = stand.listed().first().and_then(|lane| lane.newest);
    assert_eq!(newest.map(|newest| newest.at.raw()), Some(9 * STEP), "a new value is told");

    drop(h);
    assert_eq!(stand.listed(), [], "the panel closed");
}

#[test]
fn a_lane_that_shows_nothing_says_why_to_the_commands() {
    let why = "This firmware does not have it";
    let stand = Stand::new();
    let lane = Wanted { refused: Some(why), ..Wanted::current() };
    let mut h = opened(&stand, lane, LaneLooks::default(), Gpu::Wgpu);
    settle(&mut h);
    let listed = stand.listed();
    assert_eq!(listed.iter().map(|lane| lane.state.as_str()).collect::<Vec<_>>(), [why]);
}

#[test]
fn a_look_a_command_wants_wakes_the_panel_and_is_kept() {
    let mut stand = Stand::new();
    stand.measure_eight();
    let mut h = window(&stand);
    let wanted = PanelLaneLook { span: Millis::new(30_000), scale: PanelLaneScale::Fitted };
    let name = MaxLen::new(CURRENT_LANE.to_owned()).expect("a short name");
    let served = stand.commands.clone().served();
    block_on(served.layouts().set_panel_lane(&CallContext::local(), TILE, name, wanted)).expect("the lane is there");
    assert!(h.ctx.has_requested_repaint(), "a quiet panel is drawn again");
    settle(&mut h);
    assert_eq!(h.state().host().looks().get(CURRENT_LANE), wanted);
    assert_eq!(stand.listed().first().map(|lane| lane.look), Some(wanted));
}

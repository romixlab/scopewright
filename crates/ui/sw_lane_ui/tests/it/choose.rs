//! What the person chooses on a lane, and what a click shows.

use crate::stand::{CURRENT_LANE, Gpu, Panels, STEP, Stand, Wanted, opened, rect, settle, window};
use egui::{CursorIcon, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::ViewStateOwned;
use sw_api::sw_layouts_api::{PanelLaneLook, PanelLaneScale};
use sw_api::sw_view_api::View as _;
use sw_panels::LaneLooks;
use wire_weaver::CallContext;
use ww_si::Millis;

fn look(h: &Harness<'static, Panels>) -> PanelLaneLook {
    h.state().host().looks().get(CURRENT_LANE)
}

/// Opens the lane's menu by a right click.
fn open_menu(h: &mut Harness<'static, Panels>) {
    h.get_by_label(CURRENT_LANE).click_secondary();
    settle(h);
}

/// Puts the pointer over the last quarter of the lane, off its buttons.
fn point(h: &mut Harness<'static, Panels>) -> egui::Pos2 {
    let lane = rect(h);
    let at = pos2(lane.left() + lane.width() * 0.75, lane.center().y);
    h.hover_at(at);
    settle(h);
    at
}

fn click(h: &mut Harness<'static, Panels>) {
    let at = point(h);
    h.drag_at(at);
    h.drop_at(at);
    settle(h);
}

fn view(stand: &Stand) -> ViewStateOwned {
    block_on(stand.commands.clone().served().view().get(&CallContext::local())).expect("readable")
}

#[test]
fn a_span_and_a_scale_of_the_menu_are_kept_with_the_layout() {
    let mut stand = Stand::new();
    stand.measure_eight();
    let mut h = window(&stand);
    open_menu(&mut h);
    h.get_by_label("Last 30 s").click();
    settle(&mut h);
    open_menu(&mut h);
    h.get_by_label("Fitted to the values").click();
    settle(&mut h);
    let chosen = PanelLaneLook { span: Millis::new(30_000), scale: PanelLaneScale::Fitted };
    assert_eq!(look(&h), chosen);

    let saved = serde_json::to_string(h.state().host().looks()).expect("looks are JSON");
    let looks: LaneLooks = serde_json::from_str(&saved).expect("what was saved reads");
    let mut again = opened(&stand, Wanted::current(), looks, Gpu::Wgpu);
    settle(&mut again);
    assert_eq!(look(&again), chosen);
    let shown: Vec<_> = stand.listed().into_iter().map(|lane| lane.look).collect();
    assert_eq!(shown, [chosen, chosen], "both windows show it");
}

#[test]
fn a_click_shows_a_recorded_moment_on_the_timeline() {
    let mut stand = Stand::new();
    let recorded = stand.record_eight();
    let mut h = window(&stand);
    point(&mut h);
    assert_eq!(h.output().platform_output.cursor_icon, CursorIcon::PointingHand);
    click(&mut h);

    let view = view(&stand);
    let tracks: Vec<_> = view.selection.tracks.iter().map(|track| track.track).collect();
    assert_eq!(tracks, [recorded.track().track]);
    let playhead = view.cursors.playhead.expect("it went to the moment").raw();
    // the window is the last 8 s, and the pointer three quarters along
    assert!((5 * STEP..7 * STEP).contains(&playhead), "{playhead}");
}

#[test]
fn a_click_without_a_recording_moves_nothing_and_the_menu_says_why() {
    let mut stand = Stand::new();
    stand.measure_eight();
    let mut h = window(&stand);
    let before = view(&stand);
    point(&mut h);
    assert_eq!(h.output().platform_output.cursor_icon, CursorIcon::Default);
    click(&mut h);
    assert_eq!(view(&stand), before);

    open_menu(&mut h);
    assert!(h.get_by_label("Show on the timeline").accesskit_node().is_disabled());
}

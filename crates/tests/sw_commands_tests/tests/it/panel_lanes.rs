//! The small lanes of the open panels through the gate (TL-379): listed, changed, and a target shown.

use crate::Bench;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{RoleOwned, SessionTime, SourceRefOwned, TargetOwned, TileNumber};
use sw_commands::PanelLaneLink;
use sw_layouts_api::{LayoutError, Layouts as _, PANEL_LANE_SPAN_MAX, PanelLaneLook, PanelLaneOwned, PanelLaneScale};
use sw_view_api::{View as _, ViewError};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::{Millis, Nanos};

fn text<const N: usize>(text: &str) -> MaxLen<String, N> {
    MaxLen::new(text.to_owned()).expect("short")
}

fn look(span: Millis<u32>) -> PanelLaneLook {
    PanelLaneLook { span, scale: PanelLaneScale::Fitted }
}

fn moment() -> TargetOwned {
    TargetOwned::Time(SessionTime::new(Nanos::new(5)))
}

/// The lane "Current" of the panel in tile 3, drawn once.
fn drawn(bench: &Bench) -> Arc<PanelLaneLink> {
    let link = bench.commands.panel_lane();
    link.tell(PanelLaneOwned {
        tile: TileNumber(3),
        name: text("Current"),
        source: SourceRefOwned { role: RoleOwned(text("pw0")), path: text("meter.reading") },
        field: Some(text("current")),
        unit: None,
        look: look(Millis::new(8_000)),
        state: text("live"),
        newest: None,
        extremes: None,
    });
    link
}

#[tokio::test(start_paused = true)]
async fn a_lane_is_listed_from_its_first_frame_until_its_panel_closes() {
    let bench = Bench::new();
    let layouts = bench.served.layouts();
    let cx = Bench::agent();
    let not_drawn = bench.commands.panel_lane();
    let link = drawn(&bench);
    let listed = layouts.panel_lanes(&cx).await.expect("readable").into_inner();
    let [lane] = listed.as_slice() else {
        panic!("one drawn lane: {listed:?}")
    };
    assert_eq!((lane.tile, lane.name.as_str()), (TileNumber(3), "Current"));

    drop((link, not_drawn));
    assert!(layouts.panel_lanes(&cx).await.expect("readable").is_empty(), "the panel closed");
}

#[tokio::test(start_paused = true)]
async fn a_wanted_look_reaches_the_panel_once() {
    let bench = Bench::new();
    let link = drawn(&bench);
    let wanted = look(Millis::new(30_000));
    let (layouts, cx) = (bench.served.layouts(), Bench::person());
    layouts
        .set_panel_lane(&cx, TileNumber(3), text("Current"), wanted)
        .await
        .expect("the lane is there");
    assert_eq!(link.take(), Some(wanted));
    assert_eq!(link.take(), None, "taken");
}

#[tokio::test(start_paused = true)]
async fn a_look_that_cannot_be_is_refused() {
    let bench = Bench::new();
    let layouts = bench.served.layouts();
    let cx = Bench::person();
    let link = drawn(&bench);
    let good = look(PANEL_LANE_SPAN_MAX);

    let other_tile = layouts.set_panel_lane(&cx, TileNumber(4), text("Current"), good).await;
    assert!(matches!(other_tile, Err(CallError::Api(LayoutError::UnknownPanelLane))), "{other_tile:?}");
    let other_name = layouts.set_panel_lane(&cx, TileNumber(3), text("VBUS"), good).await;
    assert!(matches!(other_name, Err(CallError::Api(LayoutError::UnknownPanelLane))), "{other_name:?}");
    let long = look(Millis::new(PANEL_LANE_SPAN_MAX.get() + 1));
    let too_long = layouts.set_panel_lane(&cx, TileNumber(3), text("Current"), long).await;
    assert!(matches!(too_long, Err(CallError::Api(LayoutError::PanelLaneSpan))), "{too_long:?}");
    let nothing = layouts.set_panel_lane(&cx, TileNumber(3), text("Current"), look(Millis::new(0))).await;
    assert!(matches!(&nothing, Err(refused) if !matches!(refused, CallError::Api(_))), "{nothing:?}");
    assert_eq!(link.take(), None, "nothing was wanted");
}

#[tokio::test(start_paused = true)]
async fn a_target_is_shown_for_the_person_and_for_an_agent_they_follow() {
    let bench = Bench::new();
    let (view, agent) = (bench.served.view(), Bench::agent());
    view.show_target(&Bench::person(), moment()).await.expect("shown");
    let refused = view.show_target(&agent, moment()).await;
    assert!(matches!(refused, Err(CallError::Api(ViewError::NotFollowed))), "{refused:?}");
    view.follow(&Bench::person(), Bench::agent_id(), true).await.expect("the agent is there");
    view.show_target(&agent, moment()).await.expect("followed");
}

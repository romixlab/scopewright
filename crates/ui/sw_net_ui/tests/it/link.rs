//! The packet selected in the panel is the item selected on the timeline, and the other way round (NET-6).

use crate::panel::panel;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use eventfull_view::{Selection, ViewContext};
use sw_api::Scopewright as _;
use sw_api::sw_analyses_api::{Analyses as _, AnalysesByKind, PacketsSettingsOwned};
use sw_api::sw_session_api::Session as _;
use sw_api_types::{ItemRef, TrackRef};
use sw_panel_testkit::{Bench, Opened, shows, until, until_some};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// What the views of the window share.
fn shared(h: &Harness<'_, Opened>, bench: &Bench) -> ViewContext {
    sw_timeline_ui::view_context(&h.ctx, bench.commands.captures().clock().key())
}

/// The one item selected.
fn selected(h: &Harness<'_, Opened>, bench: &Bench) -> Option<ItemRef> {
    shared(h, bench).get().1.selection.items().first().copied()
}

fn select(h: &Harness<'_, Opened>, bench: &Bench, item: ItemRef) {
    let selection = Selection::item(item);
    shared(h, bench).update(|shared| shared.selection = selection).expect("no window moves");
}

#[test]
fn a_packet_picked_is_selected_on_the_timeline_and_an_item_there_in_the_panel() {
    let bench = Bench::start();
    let mut h = panel(&bench, [53, 80].into_iter());
    h.get_by_label("2").click();
    let picked = until_some(&mut h, "the item selected", |h| selected(h, &bench));
    assert_eq!(picked.ordinal, 1);
    until(&mut h, "its fields", |h| shows(h, "Destination port: 80"));

    select(&h, &bench, ItemRef { ordinal: 0, ..picked });
    until(&mut h, "the fields of the other", |h| shows(h, "Destination port: 53"));
    assert_eq!(selected(&h, &bench).map(|item| item.ordinal), Some(0), "the panel does not take it back");
}

#[test]
fn a_packet_clicked_in_a_lane_of_the_capture_is_selected_in_the_panel() {
    let bench = Bench::start();
    let mut h = panel(&bench, [53, 80, 53, 80].into_iter());
    h.get_by_label("1").click();
    let first = until_some(&mut h, "the item selected", |h| selected(h, &bench));
    let served = bench.commands.clone().served();
    let session = served.session();
    let settings = PacketsSettingsOwned {
        filter: MaxLen::new("udp.port == 80".to_owned()).expect("short"),
        label: None,
    };
    let capture = TrackRef { run: first.run, track: first.track };
    let (analyses, cx) = (session.analyses(), CallContext::local());
    futures_lite::future::block_on(analyses.start(&cx, capture, None, settings.into())).expect("begun");
    let lane = until_some(&mut h, "the lane", |_| {
        let list = futures_lite::future::block_on(session.analyses().list(&CallContext::local())).expect("listed");
        AnalysesByKind::of(list.into_inner()).packets.pop().filter(|lane| lane.packets.get() == 2)
    });

    let second = ItemRef { run: lane.output.run, track: lane.output.track, ordinal: 1 };
    select(&h, &bench, second);
    until(&mut h, "the fourth packet of the capture", |h| shows(h, "Number: 4"));
    assert_eq!(selected(&h, &bench), Some(second), "the lane keeps its selection");
}

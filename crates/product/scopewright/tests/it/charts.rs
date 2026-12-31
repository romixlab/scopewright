//! Charts of the lanes of the demo (TL-375), opened by the command an agent uses.

use futures_lite::future::block_on;
use serde_json::Value;
use sw_api::Scopewright as _;
use sw_api::sw_capture_api::JsonTextOwned;
use sw_api::sw_charts_api::Charts as _;
use sw_api::sw_session_api::Session as _;
use sw_chart_tracks::{ChartKind, Spec, lanes_of, offers_of};
use sw_timeline_ui::DEMO_NAME;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

use crate::keep::until;
use crate::settled::TestSession;
use crate::tabs::focused;
use crate::ui::{app_started, defaults};

#[test]
fn every_chart_the_lanes_of_the_demo_offer_is_drawn() {
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_started(session.clone(), defaults());
    let cx = CallContext::local();
    block_on(session.served().session().demo(&cx, None)).expect("the demo opens");
    until(&mut h, "the demo in front", |h| focused(h, DEMO_NAME));
    let store = std::sync::Arc::clone(session.commands().captures().store());
    let charts: Vec<Spec> = lanes_of(&store)
        .into_iter()
        .flat_map(|lane| {
            let had = offers_of(&store, lane).into_iter().filter(|offer| offer.off.is_none());
            had.map(move |offer| Spec::new(offer.kind, lane)).collect::<Vec<_>>()
        })
        .collect();
    let had = [
        ChartKind::MessageLadder,
        ChartKind::BusLoad,
        ChartKind::EdgeTiming,
        ChartKind::Eye,
        ChartKind::SpectralMask,
        ChartKind::Waterfall,
    ];
    for kind in had {
        assert!(charts.iter().any(|chart| chart.kind == kind), "the demo has a lane for {kind:?}");
    }
    let served = session.served();
    for chart in charts {
        let json = MaxLen::new(chart.json().to_string()).expect("short");
        let number = block_on(served.charts().open(&cx, JsonTextOwned { json }, None)).expect("it opens").number;
        let told = || -> Value {
            let told = block_on(served.charts().tiles(&cx, Some(number)));
            told.map_or(Value::Null, |told| serde_json::from_str(&told.json).expect("JSON"))["tiles"][0].clone()
        };
        until(&mut h, "the chart is read", |_| !told()["read"].is_null() || !told()["problem"].is_null());
        // a lane may hold no clock, no data and no symbols: a chart of them then says why
        let may_lack = chart.kind.is_of_timing() || chart.kind == ChartKind::Constellation;
        let is_drawn = told()["problem"].is_null() || may_lack;
        assert!(is_drawn, "{chart:?}: {}", told()["problem"]);
    }
}

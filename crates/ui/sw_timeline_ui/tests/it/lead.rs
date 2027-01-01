//! The timeline while the person follows an agent (AI-5): it goes where the agent puts the playhead, says whose lead it
//! follows, and a hand of the person pauses that.

use crate::record::Bench;
use crate::runs::{click_at, first};
use crate::{State, harness, settle};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use sw_actors::{Connection, Joining, actor_id};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::ww_si::{Fixed, Nanos};
use sw_api::sw_api_types::{ActorKind, CursorId, Face, SessionTime, TrackId};
use sw_api::sw_capture_api::Capture as _;
use sw_api::sw_view_api::{View as _, ViewError};
use sw_timeline_ui::{Puck, give_puck};
use wire_weaver::call::CallError;
use wire_weaver::{CallContext, ConnectionId};

/// Steps in which the calls of both ways are answered.
const REST_STEPS: usize = 30;
const AGENT: Connection = Connection(40);
const NAME: &str = "claude-code#1";
const FOLLOWS: &str = "The timeline follows claude-code#1, which moves the playhead and the view";
const PAUSED: &str = "You moved the timeline by hand: it does not follow claude-code#1 now";

/// A timeline at rest over one recorded track, following the agent.
fn following() -> (Bench, Harness<'static, State>, TrackId) {
    let bench = Bench::new();
    let mut h = harness(bench.commands.clone());
    settle(&mut h);
    let run = bench.record(&["plug.current"]);
    bench.send(run, 1_000_000_000, |pw0| pw0.plug().measure(Fixed::new(250)));
    let served = bench.commands.clone().served();
    bench.run(served.capture().stop(&CallContext::local(), None)).expect("stopped");
    let joining = Joining {
        name: "claude-code",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    bench.commands.actors().join(AGENT, &joining, bench.commands.now()).expect("the agent joins");
    settle(&mut h);
    h.run_steps(REST_STEPS);
    assert!(h.query_by_label(FOLLOWS).is_none(), "off at first");
    bench
        .run(served.view().follow(&CallContext::local(), actor_id(NAME), true))
        .expect("the agent is there");
    h.run_steps(REST_STEPS);
    let track = *bench.tracks(run).0.first().expect("a lane per stream");
    (bench, h, track)
}

/// The agent puts the playhead at `ns` of the session.
fn puts(bench: &Bench, ns: i64) -> Result<(), CallError<ViewError>> {
    let agent = CallContext::local().with_connection(ConnectionId(AGENT.0));
    let at = Some(SessionTime::new(Nanos::new(ns)));
    bench.run(bench.commands.clone().served().view().set_cursor(&agent, CursorId::Playhead, at))
}

/// The playhead of the shared view, which the timeline tells once it rests.
fn playhead(bench: &Bench) -> Option<i64> {
    let view = bench.run(bench.commands.clone().served().view().get(&CallContext::local())).expect("readable");
    view.cursors.playhead.map(SessionTime::raw)
}

#[test]
fn the_timeline_goes_where_the_agent_leads_and_says_so() {
    let (bench, mut h, _) = following();
    h.get_by_label(FOLLOWS);
    puts(&bench, 400_000_000).expect("the person follows it");
    h.run_steps(REST_STEPS);
    assert_eq!(playhead(&bench), Some(400_000_000), "the timeline does not put it back");
    assert!(h.query_by_label(PAUSED).is_none(), "the agent's move is no hand");
    h.snapshot_options("follows_agent", &sw_ui_testkit::snapshot_options());

    h.get_by_label("Stop following").click();
    h.run_steps(REST_STEPS);
    assert!(h.query_by_label(FOLLOWS).is_none(), "the click ended it");
    puts(&bench, 500_000_000).expect_err("it leads no more");
}

#[test]
fn a_click_on_a_lane_pauses_it_until_the_person_goes_on() {
    let (bench, mut h, track) = following();
    let lane = h.state().panel.lane_rect(track).expect("the lane is on screen");
    click_at(&mut h, (first, track), lane.center().x);
    h.run_steps(REST_STEPS);
    h.get_by_label(PAUSED);
    let own = playhead(&bench);
    puts(&bench, 400_000_000).expect_err("the person has the view");
    assert_eq!(playhead(&bench), own);

    h.get_by_label("Go on").click();
    h.run_steps(REST_STEPS);
    h.get_by_label(FOLLOWS);
    puts(&bench, 400_000_000).expect("it leads again");
    h.run_steps(REST_STEPS);
    assert_eq!(playhead(&bench), Some(400_000_000));
}

#[test]
fn the_puck_pauses_it_and_the_agent_leaving_ends_it() {
    let (bench, mut h, _) = following();
    give_puck(&h.ctx, Puck { pan_px_per_s: egui::vec2(-600.0, 0.0), zoom_per_s: 0.0 });
    h.run_steps(REST_STEPS);
    h.get_by_label(PAUSED);
    bench.commands.actors().leave(AGENT);
    h.run_steps(REST_STEPS);
    assert!(h.query_by_label(PAUSED).is_none() && h.query_by_label(FOLLOWS).is_none(), "nobody is followed");
}

/// A panel, such as the Robot view at the largest error, puts the playhead by the same command, in the person's name.
#[test]
fn the_timeline_goes_where_a_panel_of_the_person_puts_the_playhead() {
    let (bench, mut h, track) = following();
    h.get_by_label("Stop following").click();
    h.run_steps(REST_STEPS);
    let puts = |at: Option<i64>| {
        let at = at.map(|ns| SessionTime::new(Nanos::new(ns)));
        let served = bench.commands.clone().served();
        bench
            .run(served.view().set_cursor(&CallContext::local(), CursorId::Playhead, at))
            .expect("the person moves it");
    };
    for ns in [400_000_000, 700_000_000] {
        puts(Some(ns));
        h.run_steps(REST_STEPS);
        assert_eq!(crate::transport::playhead(&h), ns, "the timeline is there");
        assert_eq!(playhead(&bench), Some(ns), "and does not put it back");
    }
    let lane = h.state().panel.lane_rect(track).expect("the lane is on screen");
    click_at(&mut h, (first, track), lane.center().x);
    h.run_steps(REST_STEPS);
    let own = crate::transport::playhead(&h);
    assert_ne!(own, 700_000_000, "a click of the person counts after it");
    assert_eq!(playhead(&bench), Some(own));
}

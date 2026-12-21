//! The timeline's cursor in the session's shared view (AI-5).

use crate::record::Bench;
use crate::{harness, settle};

/// A click on a lane puts the timeline's cursor, and the session's shared view holds it as its playhead, where a
/// panel or an agent reads it (AI-5).
#[test]
fn the_cursor_a_click_puts_is_the_shared_views_playhead() {
    use crate::runs::{click_at, first};
    use sw_api::Scopewright as _;
    use sw_api::sw_capture_api::Capture as _;
    use sw_api::sw_view_api::View as _;
    use sw_api_types::SessionTime;
    use sw_api_types::ww_si::Fixed;
    use sw_api_types::ww_si::Nanos;
    let bench = Bench::new();
    let mut h = harness(bench.commands.clone());
    settle(&mut h);
    let run = bench.record(&["plug.current"]);
    bench.send(run, 1_000_000_000, |pw0| pw0.plug().measure(Fixed::new(250)));
    let served = bench.commands.clone().served();
    bench.run(served.capture().stop(&wire_weaver::CallContext::local(), None)).expect("stopped");
    settle(&mut h);
    let (tracks, _) = bench.tracks(run);
    let track = *tracks.first().expect("a lane per stream");
    let lane = h.state().panel.lane_rect(track).expect("the lane is on screen");
    #[expect(clippy::cast_possible_truncation, reason = "a time of seconds")]
    let at = click_at(&mut h, (first, track), lane.center().x) as i64;
    h.run_steps(4);
    let view = futures_lite::future::block_on(served.view().get(&wire_weaver::CallContext::local())).expect("readable");
    assert_eq!(
        view.cursors.playhead,
        Some(SessionTime::new(Nanos::new(at))),
        "the view holds the timeline's cursor"
    );
}

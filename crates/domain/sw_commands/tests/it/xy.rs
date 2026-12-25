//! `layouts.set_xy_tube`, `set_xy_grid`, `set_xy_screen` and `set_xy_selection` (TL-262): every open XY view of the pair gets what a command wants
//! of it, a view the window opens later too, and a pair without a view is refused.

use crate::Bench;
use crate::changes::Follower;
use sw_api::Scopewright as _;
use sw_api_types::{RunId, SeriesChannel, TrackId, TrackPair, WidgetSourceOwned};
use sw_commands::XyWanted;
use sw_jobs::xy::XY_VIEW;
use sw_layouts_api::{LayoutError, Layouts as _, XyGrid, XyModulation, XyScreen, XyTube};
use sw_session_api::ChangeKind;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Percent;

/// Two channels of track `track`.
fn pair(track: u64) -> TrackPair {
    let side = |channel| SeriesChannel {
        run: RunId { record: [5; 16], nonce: 9 },
        track: TrackId(track),
        channel,
    };
    TrackPair { x: side(0), y: side(1) }
}

#[tokio::test(start_paused = true)]
async fn a_tube_and_a_grid_reach_every_open_view_of_the_pair() {
    let bench = Bench::new();
    let layouts = bench.served.layouts();
    let cx = Bench::person();
    let views = [bench.commands.xy_view(pair(1)), bench.commands.xy_view(pair(1))];
    let other = bench.commands.xy_view(pair(2));
    let mut follower = Follower::new(&bench).await;

    layouts.set_xy_tube(&cx, pair(1), XyTube::P1).await.expect("open");
    assert_eq!(follower.seen(), [ChangeKind::Layout], "the window draws a frame");
    layouts.set_xy_tube(&cx, pair(1), XyTube::P7).await.expect("open");
    let grid = XyGrid::Constellation { modulation: XyModulation::Qam16 };
    layouts.set_xy_grid(&cx, pair(1), grid, Percent::new(100)).await.expect("open");
    layouts.set_xy_screen(&cx, pair(1), XyScreen::AmberFilter, Percent::new(30)).await.expect("open");
    layouts.set_xy_selection(&cx, pair(1), false).await.expect("open");
    let wanted = XyWanted {
        tube: Some(XyTube::P7),
        grid: Some((grid, Percent::new(100))),
        screen: Some((XyScreen::AmberFilter, Percent::new(30))),
        selection: Some(false),
    };
    for view in &views {
        assert_eq!(view.take(), wanted, "the last tube, the grid, the screen and the switch");
        assert_eq!(view.take(), XyWanted::default(), "once");
    }
    assert_eq!(other.take(), XyWanted::default(), "a view of another pair stays");
}

#[tokio::test(start_paused = true)]
async fn a_pair_without_an_open_view_is_refused() {
    let bench = Bench::new();
    let layouts = bench.served.layouts();
    let cx = Bench::person();
    let view = bench.commands.xy_view(pair(1));
    let refused = layouts.set_xy_tube(&cx, pair(2), XyTube::P1).await;
    assert!(matches!(refused, Err(CallError::Api(LayoutError::UnknownWidget))), "another pair: {refused:?}");
    drop(view);
    let refused = layouts.set_xy_tube(&cx, pair(1), XyTube::P1).await;
    assert!(matches!(refused, Err(CallError::Api(LayoutError::UnknownWidget))), "closed: {refused:?}");
}

#[tokio::test(start_paused = true)]
async fn a_grid_or_glass_stronger_than_whole_is_refused_and_changes_nothing() {
    let bench = Bench::new();
    let view = bench.commands.xy_view(pair(1));
    let layouts = bench.served.layouts();
    let cx = Bench::person();
    let grid = layouts.set_xy_grid(&cx, pair(1), XyGrid::Polar, Percent::new(101)).await;
    let screen = layouts.set_xy_screen(&cx, pair(1), XyScreen::Black, Percent::new(101)).await;
    for refused in [grid, screen] {
        assert!(matches!(refused, Err(CallError::Common(_))), "an invalid argument: {refused:?}");
    }
    assert_eq!(view.take(), XyWanted::default());
}

#[tokio::test(start_paused = true)]
async fn a_view_the_window_has_not_opened_yet_gets_it_as_it_opens() {
    let bench = Bench::new();
    bench.commands.set_widget_kinds([XY_VIEW.to_owned()]);
    let [x, y] = crate::made::samples::tones(&bench).await;
    let pair = TrackPair {
        x: SeriesChannel { run: x.run, track: x.track, channel: 0 },
        y: SeriesChannel { run: y.run, track: y.track, channel: 0 },
    };
    let layouts = bench.served.layouts();
    let cx = Bench::person();
    let kind = MaxLen::new(XY_VIEW.to_owned()).expect("short");
    let widget = layouts
        .open_widget(&cx, kind, Some(WidgetSourceOwned::Pair(pair)), None, None, None)
        .await
        .expect("a known kind");
    layouts.set_xy_tube(&cx, pair, XyTube::P31).await.expect("in the layout");
    layouts.set_xy_grid(&cx, pair, XyGrid::Scope, Percent::new(50)).await.expect("in the layout");
    let wanted = XyWanted {
        tube: Some(XyTube::P31),
        grid: Some((XyGrid::Scope, Percent::new(50))),
        ..XyWanted::default()
    };
    let view = bench.commands.xy_view(pair);
    assert_eq!(view.take(), wanted);
    assert_eq!(bench.commands.xy_view(pair).take(), XyWanted::default(), "the first view took it");

    drop(view);
    layouts.close_widget(&cx, widget.widget).await.expect("open");
    let refused = layouts.set_xy_tube(&cx, pair, XyTube::P1).await;
    assert!(matches!(refused, Err(CallError::Api(LayoutError::UnknownWidget))), "closed: {refused:?}");
}

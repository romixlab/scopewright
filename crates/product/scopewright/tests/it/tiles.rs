//! An agent reads and arranges the tiles of the real app (PLAT-9, AI-28), and the person takes it back.

use egui::{Event, Modifiers, PointerButton, Rect};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use sw_actors::{Connection, Joining};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{ActorKind, Face, RoleOwned, SourceRefOwned, TileNumber, WidgetRefOwned, WidgetSourceOwned};
use sw_api::sw_layouts_api::{
    LayoutError, Layouts as _, OpenedWidgetOwned, TileNodeIsOwned, TilePlaceOwned, TileShare, TileStepOwned, Tiles as _, TilesError,
    WidgetPlace,
};
use sw_api::sw_picture_api::Pictures as _;
use sw_api::sw_session_api::Session as _;
use wire_weaver::call::CallError;
use wire_weaver::prelude::MaxLen;
use wire_weaver::{CallContext, ConnectionId};
use ww_si::Percent;

use crate::keep::{until, while_drawn};
use crate::settled::TestSession;
use crate::ui::{Settled, app_on};

type App = Harness<'static, Settled>;

/// Most frames until the layout forgot a widget that was removed.
const FORGOTTEN_MAX: usize = 200;

pub(crate) fn agent() -> CallContext {
    CallContext::local().with_connection(ConnectionId(1))
}

/// An agent joins `session`.
pub(crate) fn join(session: &TestSession) {
    let commands = session.commands();
    let joining = Joining {
        name: "claude-code",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    commands.actors().join(Connection(1), &joining, commands.now()).expect("the agent joins");
}

/// The app, and an agent on its project.
fn app() -> (TestSession, App) {
    let session = TestSession::new("roman", [1; 16]);
    join(&session);
    let h = app_on(session.clone());
    (session, h)
}

/// What the view of the device `role` says while none is connected.
fn body(role: &str) -> String {
    format!("No device connected as {role}, waiting")
}

/// The side of a tile, and the percent of its room.
type At = (WidgetPlace, TileNumber, u8);

type Opened = Result<OpenedWidgetOwned, CallError<LayoutError>>;

/// The caller of `cx` opens the view of the device `role` at a side of a tile, over a share of its room.
fn call_open(h: &mut App, session: &TestSession, cx: &CallContext, (role, at): (&str, Option<At>)) -> Opened {
    let source = SourceRefOwned {
        role: RoleOwned(MaxLen::new(role.to_owned()).expect("short")),
        path: MaxLen::new(String::new()).expect("empty"),
    };
    let kind = MaxLen::new(sw_panels::DEVICE_API.to_owned()).expect("short");
    let (place, tile, share) = at.map_or((None, None, None), |(place, tile, share)| (Some(place), Some(tile), Some(Percent::new(share))));
    let source = Some(WidgetSourceOwned::Device(source));
    while_drawn(h, session.served().layouts().open_widget(cx, kind, source, place, tile, share))
}

/// The agent opens it.
fn open(h: &mut App, session: &TestSession, role: &str, at: Option<At>) -> (TileNumber, WidgetRefOwned) {
    let OpenedWidgetOwned { widget, tile } = call_open(h, session, &agent(), (role, at)).expect("a known kind");
    until(h, "the tile has its text", |h| is_drawn(h, role));
    (tile.expect("the app drew it"), widget)
}

/// The tiles as the agent reads them.
fn tiles(h: &mut App, session: &TestSession) -> Vec<TilePlaceOwned> {
    let cx = agent();
    let area = session.served().layouts();
    let nodes = while_drawn(h, area.tiles().get(&cx)).expect("the app told them");
    let tiles = nodes.into_inner().into_iter().filter_map(|node| match node.is {
        TileNodeIsOwned::Tile(tile) => Some(tile),
        _ => None,
    });
    tiles.collect()
}

fn width(tiles: &[TilePlaceOwned], tile: TileNumber) -> f32 {
    let of = tiles.iter().find(|place| place.tile == tile).expect("it is open");
    of.size.expect("it was drawn").width.into()
}

fn timeline(tiles: &[TilePlaceOwned]) -> TileNumber {
    tiles.iter().find(|place| place.title.as_str() == "Timeline").expect("every project has one").tile
}

fn arrange(h: &mut App, session: &TestSession, steps: Vec<TileStepOwned>) -> Result<(), CallError<TilesError>> {
    let cx = agent();
    let area = session.served().layouts();
    while_drawn(h, area.tiles().arrange(&cx, MaxLen::new(steps).expect("a few")))
}

fn share(tile: TileNumber, percent: u8) -> TileStepOwned {
    let shares = vec![TileShare { tile, share: Percent::new(percent) }];
    TileStepOwned::Shares { shares: MaxLen::new(shares).expect("one") }
}

fn rect(h: &App, role: &str) -> Rect {
    h.get_by_label(&body(role)).rect()
}

/// One tile of `role` or more is drawn: two may show the same device.
fn is_drawn(h: &App, role: &str) -> bool {
    h.query_all_by_label(&body(role)).next().is_some()
}

#[test]
fn a_widget_opens_at_the_tile_named_over_its_share() {
    let (session, mut h) = app();
    let before = tiles(&mut h, &session);
    let lanes = timeline(&before);
    let room = width(&before, lanes);
    let (first, widget) = open(&mut h, &session, "pw0", Some((WidgetPlace::Beside, lanes, 25)));
    let (second, _) = open(&mut h, &session, "pw1", Some((WidgetPlace::Above, first, 50)));

    let now = tiles(&mut h, &session);
    let quarter = width(&now, first) / room;
    assert!((quarter - 0.25).abs() < 0.02, "a quarter of the timeline's room: {quarter}");
    assert_eq!(width(&now, second), width(&now, first), "one over the other");
    assert!(rect(&h, "pw1").bottom() < rect(&h, "pw0").top());
    let shown = now.iter().find(|place| place.tile == first).expect("open");
    assert_eq!(shown.widget.as_ref(), Some(&widget), "the list says which widget a tile shows");

    let nowhere = call_open(&mut h, &session, &agent(), ("pw2", Some((WidgetPlace::Beside, TileNumber(999), 25))));
    assert!(matches!(nowhere, Err(CallError::Api(LayoutError::UnknownTile))), "{nowhere:?}");
    assert!(!is_drawn(&h, "pw2"));
}

/// Whether `now` is as wide as `before`, give or take a point of rounding.
fn is_about(now: f32, before: f32) -> bool {
    (now - before).abs() <= 1.5
}

#[test]
fn an_agent_widens_a_tile_and_the_person_takes_it_back() {
    let (session, mut h) = app();
    let lanes = timeline(&tiles(&mut h, &session));
    let (narrow, _) = open(&mut h, &session, "pw0", Some((WidgetPlace::Beside, lanes, 20)));
    let (other, _) = open(&mut h, &session, "pw1", Some((WidgetPlace::Below, lanes, 30)));
    let before = tiles(&mut h, &session);

    let below = TileStepOwned::Move { tile: other, place: WidgetPlace::Below, at: narrow, share: None };
    arrange(&mut h, &session, vec![below, share(narrow, 60)]).expect("both fit");
    // a second change close behind is one with the first
    arrange(&mut h, &session, vec![share(lanes, 50)]).expect("it fits");
    let after = tiles(&mut h, &session);
    assert!(width(&after, narrow) > 2.0 * width(&before, narrow), "{after:?}");
    assert!(is_about(width(&after, other), width(&after, narrow)), "one over the other: {after:?}");
    assert!(rect(&h, "pw0").bottom() < rect(&h, "pw1").top());

    assert!(h.query_all_by_label_contains("claude-code").any(|_| true), "the notice names the agent");
    h.get_by_label_contains("Messages: ").click();
    until(&mut h, "the list of messages", |h| h.query_by_label("Undo").is_some());
    // the list grows to its place in its first frames
    h.run_steps(10);
    assert_eq!(h.query_all_by_label("Undo").count(), 1, "one notice for both changes");
    h.get_by_label("Undo").click();
    until(&mut h, "the other one is below the timeline again", |h| {
        rect(h, "pw1").left() < rect(h, "pw0").left()
    });
    let back = tiles(&mut h, &session);
    for tile in [lanes, narrow, other] {
        assert!(is_about(width(&back, tile), width(&before, tile)), "{tile:?}: {back:?}");
    }
}

#[test]
fn a_tile_in_the_persons_hand_stays() {
    let (session, mut h) = app();
    let lanes = timeline(&tiles(&mut h, &session));
    let (tile, _) = open(&mut h, &session, "pw0", Some((WidgetPlace::Beside, lanes, 30)));
    let before = tiles(&mut h, &session);
    let edge = before.iter().find(|place| place.tile == tile).and_then(|place| place.size).expect("drawn");
    let grip = egui::pos2(h.ctx.content_rect().right() - f32::from(edge.width), rect(&h, "pw0").center().y);
    let button = |pressed| Event::PointerButton {
        pos: grip,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    h.event(Event::PointerMoved(grip));
    h.run_steps(2);
    h.event(button(true));
    h.run_steps(2);

    let refused = arrange(&mut h, &session, vec![share(tile, 60)]);
    assert!(matches!(refused, Err(CallError::Api(TilesError::Dragging))), "{refused:?}");
    h.event(button(false));
    h.run_steps(2);
    arrange(&mut h, &session, vec![share(tile, 60)]).expect("they let go");
}

#[test]
fn a_project_in_its_own_window_is_arranged_there() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h, bench) = crate::windows::bench_in_its_window(root.path());
    join(&session);
    let cx = agent();
    while_drawn(&mut h, session.served().session().attach(&cx, bench)).expect("open");
    let area = session.served().layouts();
    let nodes = while_drawn(&mut h, area.tiles().get(&cx)).expect("both windows told them").into_inner();
    let windows = nodes.iter().filter_map(|node| match &node.is {
        TileNodeIsOwned::Window(window) => Some(window.project),
        _ => None,
    });
    let projects: Vec<_> = windows.collect();
    assert_eq!(projects.len(), 2, "one per window: {projects:?}");
    // a window's nodes follow it
    let at = nodes
        .iter()
        .position(|node| matches!(&node.is, TileNodeIsOwned::Window(window) if window.project == bench));
    let lanes = nodes[at.expect("its window is listed")..].iter().find_map(|node| match &node.is {
        TileNodeIsOwned::Tile(tile) => Some(tile.tile),
        _ => None,
    });
    let shown = h.state().app().shell().widgets().count();
    let (tile, _) = open(&mut h, &session, "pw0", Some((WidgetPlace::Beside, lanes.expect("its timeline"), 30)));
    assert_eq!(h.state().app().shell().widgets().count(), shown, "not in the main window");
    let before = width(&tiles(&mut h, &session), tile);
    arrange(&mut h, &session, vec![share(tile, 60)]).expect("it fits");
    assert!(width(&tiles(&mut h, &session), tile) > 1.5 * before);
}

#[test]
fn a_tile_closed_by_a_command_is_gone_as_it_answers() {
    let (session, mut h) = app();
    let lanes = timeline(&tiles(&mut h, &session));
    let (tile, widget) = open(&mut h, &session, "pw0", Some((WidgetPlace::Beside, lanes, 30)));
    let (twin, _) = open(&mut h, &session, "pw0", Some((WidgetPlace::Beside, lanes, 30)));
    assert_ne!(tile, twin);

    let cx = agent();
    while_drawn(&mut h, session.served().layouts().close_widget(&cx, widget)).expect("open");
    let listed = while_drawn(&mut h, session.served().picture().tiles(&cx)).expect("readable");
    let numbers: Vec<TileNumber> = listed.iter().map(|info| info.tile).collect();
    assert!(!numbers.contains(&tile) && numbers.contains(&twin), "{numbers:?}");
    assert!(is_drawn(&h, "pw0"), "the other one stays");
}

#[test]
fn of_two_tiles_alike_the_one_that_asks_closes_and_the_layout_forgets_that_one() {
    for asks in [0, 1] {
        let (session, mut h) = app();
        let lanes = timeline(&tiles(&mut h, &session));
        let two = [30, 30].map(|share| open(&mut h, &session, "pw0", Some((WidgetPlace::Beside, lanes, share))));
        let [(asking, _), (staying, kept)] = if asks == 0 {
            two
        } else {
            let [first, second] = two;
            [second, first]
        };
        {
            let ctx = h.ctx.clone();
            let (key, _) = sw_scene_ui::scene::tile(&ctx, asking).expect("it is open");
            let settled = h.state();
            let app = settled.app();
            let shell = app.shell();
            let tile = shell.open_widgets().find(|open| open.tile == key).expect("in the main window");
            // a widget knows its kind and source, not which of the two it is
            let named = WidgetRefOwned { instance: 0, ..kept.clone() };
            sw_panels::ask_to_close(&ctx, tile.widget, named);
        }
        until(&mut h, "one tile left", |h| h.query_all_by_label(&body("pw0")).count() == 1);
        let layouts = session.served().layouts();
        let cx = agent();
        let mut listed = Vec::new();
        for _ in 0..FORGOTTEN_MAX {
            listed = while_drawn(&mut h, layouts.widgets(&cx)).expect("readable").into_inner();
            listed.retain(|widget| widget.kind == kept.kind && widget.source == kept.source);
            if listed.len() < 2 {
                break;
            }
            h.step();
        }
        assert_eq!(listed, [kept.clone()], "the layout keeps the other one");
        // a second close by the layout's command would take it now
        h.run_steps(10);
        let left = tiles(&mut h, &session);
        let shown = left.iter().find(|place| place.tile == staying).expect("the other one stays");
        assert_eq!(shown.widget.as_ref(), Some(&kept));
        assert!(left.iter().all(|place| place.tile != asking), "{left:?}");
    }
}

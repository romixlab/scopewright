//! `layouts.tiles` through the gate (PLAT-9, AI-28): what an agent reads of the tiles, how it arranges them, what asks
//! the person, what waits for their hands, and what undoes it.

use crate::Bench;
use crate::pictures::{OTHER, OWN, seated};
use crate::session::refused;
use std::sync::Arc;
use sw_actors_api::{Actors as _, ApprovalFilter};
use sw_agent::{Shown, TileId};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{MarkerKind, SessionId, SessionTime, TargetOwned, TileNumber, WidgetRefOwned};
use sw_commands::{Anchor, Desk, DeskKey, FakeTiler, HandsOn, Placement, Terminal, TileHere, TileSeen, TilesTold};
use sw_layouts::tiles::{Axis, Goes, Node, Part, TileWindow, Tiles, WindowNumber};
use sw_layouts_api::{
    LayoutError, Layouts as _, OpenedWidgetOwned, TileNodeIsOwned, TileNodeOwned, TileShare, TileSize, TileStepOwned, Tiles as _,
    TilesError, WidgetPlace,
};
use sw_session_api::Session as _;
use sw_view_api::View as _;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::{Nanos, Percent};

const TIMELINE: TileNumber = TileNumber(1);
const EVENTS: TileNumber = TileNumber(2);
/// The terminals of the bench's agent and of another.
const MINE: TileNumber = TileNumber(3);
const THEIRS: TileNumber = TileNumber(4);
/// The timeline of another project.
const FOREIGN: TileNumber = TileNumber(5);

const SIZE: TileSize = TileSize { width: 640, height: 480 };

fn split(axis: Axis, parts: Vec<(f32, Node)>) -> Node {
    let parts = parts.into_iter().map(|(weight, node)| Part { weight, node });
    Node::Split { axis, parts: parts.collect() }
}

fn window(root: Node) -> Tiles {
    Tiles {
        windows: vec![TileWindow { root: Some(root), ..TileWindow::empty(WindowNumber::MAIN) }],
    }
}

/// The timeline over the events, and the terminals beside them, each on its own.
fn desk() -> Tiles {
    let left = split(Axis::Column, vec![(3.0, Node::one(TIMELINE)), (1.0, Node::one(EVENTS))]);
    let right = split(Axis::Column, vec![(1.0, Node::one(MINE)), (1.0, Node::one(THEIRS))]);
    window(split(Axis::Row, vec![(3.0, left), (1.0, right)]))
}

fn here(tile: TileNumber, project: SessionId, title: &str, terminal: Option<TileId>) -> TileHere {
    let seen = TileSeen {
        tile,
        project: Some(project),
        title: title.to_owned(),
        terminal: terminal.map(Terminal::Of),
        is_shown: true,
    };
    TileHere { seen, widget: None, size: Some(SIZE) }
}

fn told(session: SessionId) -> TilesTold {
    let other = SessionId(session.0 + 1);
    let desk_of = |session, tiles, is_shown| Desk {
        key: DeskKey { session, page: "timeline".to_owned() },
        is_shown,
        tiles,
        hands: HandsOn::default(),
    };
    TilesTold {
        tiles: vec![
            here(TIMELINE, session, "Timeline", None),
            here(EVENTS, session, "Events", None),
            here(MINE, session, "Claude 5", Some(OWN)),
            here(THEIRS, session, "Claude 6", Some(OTHER)),
            here(FOREIGN, other, "Timeline", None),
        ],
        desks: vec![desk_of(session, desk(), true), desk_of(other, window(Node::one(FOREIGN)), false)],
    }
}

/// The bench with its agent in [OWN], and the app it shows.
fn shown(bench: &Bench) -> (Shown, Arc<FakeTiler>) {
    let seat = seated(bench, OWN, Arc::default());
    (seat, bench.commands.use_fake_tiler(told(bench.commands.focused())))
}

async fn arrange(bench: &Bench, cx: &CallContext, steps: &[TileStepOwned]) -> Result<(), Option<TilesError>> {
    let steps = MaxLen::new(steps.to_vec()).expect("a few");
    let area = bench.served.layouts();
    let done = area.tiles().arrange(cx, steps).await;
    if done.is_ok() { Ok(()) } else { Err(refused(done)) }
}

async fn undo(bench: &Bench, cx: &CallContext) -> Result<(), Option<TilesError>> {
    let area = bench.served.layouts();
    let done = area.tiles().undo(cx).await;
    if done.is_ok() { Ok(()) } else { Err(refused(done)) }
}

fn moved(tile: TileNumber, place: WidgetPlace, at: TileNumber) -> TileStepOwned {
    TileStepOwned::Move { tile, place, at, share: None }
}

fn half(tile: TileNumber) -> TileStepOwned {
    sized(tile, 50)
}

fn sized(tile: TileNumber, percent: u8) -> TileStepOwned {
    let share = TileShare { tile, share: Percent::new(percent) };
    TileStepOwned::Shares { shares: MaxLen::new(vec![share]).expect("one") }
}

/// The desk of the agent's project as the app shows it now.
fn now(app: &FakeTiler) -> Tiles {
    let mut tiles = Tiles::default();
    app.change(|told| tiles = told.desks[0].tiles.clone());
    tiles
}

async fn asked(bench: &Bench) -> usize {
    let asked = ApprovalFilter { actor: None, pending: true };
    bench.served.actors().approvals(&Bench::person(), asked).await.expect("readable").len()
}

/// Whether `steps` of the bench's agent run only once the person approves them.
async fn asks(bench: &Bench, steps: Vec<TileStepOwned>) -> bool {
    let served = bench.served.clone();
    let call = tokio::spawn(async move {
        let steps = MaxLen::new(steps).expect("a few");
        served.layouts().tiles().arrange(&Bench::agent(), steps).await.expect("let through")
    });
    for _ in 0..100 {
        tokio::task::yield_now().await;
    }
    let asks = !call.is_finished();
    if asks {
        bench.approve_next().await;
    }
    call.await.expect("no panic");
    asks
}

#[tokio::test(start_paused = true)]
async fn the_tiles_are_listed_with_their_place_and_size() {
    let bench = Bench::new();
    let (_seat, _app) = shown(&bench);
    let area = bench.served.layouts();
    let nodes = area.tiles().get(&Bench::agent()).await.expect("the app told");
    let line = |node: &TileNodeOwned| {
        let within = node.within.map(|at| at.get());
        let is = match &node.is {
            TileNodeIsOwned::Window(window) => format!("window {} {}", window.page.as_str(), window.is_shown),
            TileNodeIsOwned::Tile(tile) => format!("tile {} {}", tile.tile.0, tile.is_private),
            other => format!("{other:?}"),
        };
        (within, node.share.get(), is)
    };
    let of = |within, share, is: &str| (within, share, is.to_owned());
    let mine: Vec<_> = nodes.iter().map(line).collect();
    assert_eq!(
        mine,
        [
            of(None, 100, "window timeline true"),
            of(Some(0), 100, "Row"),
            of(Some(1), 75, "Column"),
            of(Some(2), 75, "Tabs"),
            of(Some(3), 100, "tile 1 false"),
            of(Some(2), 25, "Tabs"),
            of(Some(5), 100, "tile 2 false"),
            of(Some(1), 25, "Column"),
            of(Some(7), 50, "Tabs"),
            of(Some(8), 100, "tile 3 false"),
            of(Some(7), 50, "Tabs"),
            of(Some(10), 100, "tile 4 true"),
            of(None, 100, "window timeline false"),
            of(Some(12), 100, "Tabs"),
            of(Some(13), 100, "tile 5 false"),
        ]
    );
    let sizes = nodes.iter().filter_map(|node| match &node.is {
        TileNodeIsOwned::Tile(tile) => Some((tile.size, tile.is_front)),
        _ => None,
    });
    assert!(sizes.into_iter().all(|tile| tile == (Some(SIZE), true)));
}

#[tokio::test(start_paused = true)]
async fn an_agent_arranges_its_project_in_one_change() {
    let bench = Bench::new();
    let (_seat, app) = shown(&bench);
    let steps = [moved(EVENTS, WidgetPlace::Beside, TIMELINE), half(EVENTS), half(MINE)];
    arrange(&bench, &Bench::agent(), &steps).await.expect("its own project");
    let mut wanted = desk();
    wanted.arrange(&steps, &mut None).expect("the same steps");
    assert_eq!(now(&app), wanted);
    let orders = app.orders();
    assert_eq!(orders.len(), 1, "the screen changes once");
    assert_eq!(orders[0].notice.as_deref(), Some("claude-code#1"));
    assert_eq!(asked(&bench).await, 0);
}

#[tokio::test(start_paused = true)]
async fn an_arrangement_that_cannot_be_done_changes_nothing() {
    let bench = Bench::new();
    let (_seat, app) = shown(&bench);
    let cx = Bench::agent();
    let good = moved(EVENTS, WidgetPlace::Beside, TIMELINE);
    for (step, why) in [
        (TileStepOwned::Front(TileNumber(9)), TilesError::UnknownTile),
        (moved(EVENTS, WidgetPlace::Tab, EVENTS), TilesError::TakesNoOther),
        (TileStepOwned::Front(FOREIGN), TilesError::Apart),
        (TileStepOwned::PutBack, TilesError::Nothing),
    ] {
        assert_eq!(arrange(&bench, &cx, &[good.clone(), step]).await, Err(Some(why)));
    }
    assert_eq!(app.orders(), []);
}

#[tokio::test(start_paused = true)]
async fn what_takes_a_tile_from_another_asks_the_person() {
    for (steps, wanted) in [
        (vec![sized(MINE, 90)], true),
        (vec![TileStepOwned::PopOut(THEIRS)], true),
        (vec![moved(EVENTS, WidgetPlace::Tab, THEIRS)], true),
        (vec![TileStepOwned::Front(FOREIGN), moved(FOREIGN, WidgetPlace::Tab, TileNumber(6))], true),
        (vec![moved(THEIRS, WidgetPlace::Below, TIMELINE)], false),
        (vec![TileStepOwned::PopOut(EVENTS)], false),
        (vec![TileStepOwned::Enlarge(TIMELINE)], false),
        (vec![moved(EVENTS, WidgetPlace::Tab, MINE)], false),
    ] {
        let bench = Bench::new();
        let (_seat, app) = shown(&bench);
        app.change(|told| {
            let foreign = told.desks[1].key.session;
            told.tiles.push(here(TileNumber(6), foreign, "Events", None));
            let goes = Goes { place: WidgetPlace::Beside, at: FOREIGN, share: None };
            told.desks[1].tiles.move_to(TileNumber(6), &goes).expect("a tile");
        });
        assert_eq!(asks(&bench, steps.clone()).await, wanted, "{steps:?}");
        assert_eq!(app.orders().len(), 1, "{steps:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn an_arrangement_waits_for_the_person_s_hands() {
    let bench = Bench::new();
    let (_seat, app) = shown(&bench);
    let cx = Bench::agent();
    let dragging = HandsOn { is_dragging: true, typing: None };
    app.hold(dragging);
    assert_eq!(arrange(&bench, &cx, &[half(TIMELINE)]).await, Err(Some(TilesError::Dragging)));
    let lets_go = async {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        app.hold(HandsOn::default());
    };
    let steps = [half(TIMELINE)];
    let (done, ()) = tokio::join!(arrange(&bench, &cx, &steps), lets_go);
    assert_eq!(done, Ok(()), "once they let go");

    app.hold(HandsOn { is_dragging: false, typing: Some(EVENTS) });
    let steps = [moved(EVENTS, WidgetPlace::Beside, TIMELINE)];
    assert_eq!(arrange(&bench, &cx, &steps).await, Err(Some(TilesError::Typing)));
    let pop_out = [TileStepOwned::PopOut(TIMELINE)];
    assert_eq!(arrange(&bench, &cx, &pop_out).await, Err(Some(TilesError::Typing)), "a new window takes the keys");
    assert_eq!(arrange(&bench, &cx, &[sized(MINE, 40)]).await, Ok(()), "the tile they type in stays");
}

#[tokio::test(start_paused = true)]
async fn an_enlarged_tile_is_put_back_unless_the_person_changed_the_tiles() {
    let bench = Bench::new();
    let (_seat, app) = shown(&bench);
    let cx = Bench::agent();
    let large = [TileStepOwned::Enlarge(EVENTS)];
    app.change(|told| told.tiles.iter_mut().for_each(|here| here.seen.terminal = None));
    arrange(&bench, &cx, &large).await.expect("all tiles are the agent's to see");
    assert_ne!(now(&app), desk());
    arrange(&bench, &cx, &[TileStepOwned::PutBack]).await.expect("it was enlarged");
    assert_eq!(now(&app), desk());

    arrange(&bench, &cx, &large).await.expect("as before");
    app.change(|told| told.desks[0].tiles = desk());
    assert_eq!(arrange(&bench, &cx, &[TileStepOwned::PutBack]).await, Err(Some(TilesError::Nothing)));
}

#[tokio::test(start_paused = true)]
async fn changes_in_a_row_are_undone_together() {
    let bench = Bench::new();
    let (_seat, app) = shown(&bench);
    let cx = Bench::agent();
    arrange(&bench, &cx, &[half(TIMELINE)]).await.expect("its own project");
    arrange(&bench, &cx, &[sized(MINE, 30)]).await.expect("its own project");
    let notices: Vec<bool> = app.orders().iter().map(|order| order.notice.is_some()).collect();
    assert_eq!(notices, [true, false], "one notice for both");
    undo(&bench, &Bench::person()).await.expect("the person takes it back");
    assert_eq!(now(&app), desk());
    assert_eq!(undo(&bench, &Bench::person()).await, Err(Some(TilesError::Nothing)));

    arrange(&bench, &cx, &[half(TIMELINE)]).await.expect("its own project");
    let first = now(&app);
    // longer than RUN_PAUSE_MAX
    tokio::time::sleep(std::time::Duration::from_secs(11)).await;
    arrange(&bench, &cx, &[sized(MINE, 30)]).await.expect("its own project");
    undo(&bench, &cx).await.expect("its own change");
    assert_eq!(now(&app), first, "only the later one");
}

#[tokio::test(start_paused = true)]
async fn the_person_undoes_also_after_the_tiles_changed() {
    let bench = Bench::new();
    let (_seat, app) = shown(&bench);
    arrange(&bench, &Bench::agent(), &[half(TIMELINE)]).await.expect("its own project");
    app.change(|told| {
        let goes = Goes { place: WidgetPlace::Beside, at: TIMELINE, share: None };
        told.desks[0].tiles.move_to(EVENTS, &goes).expect("a tile");
    });
    assert_eq!(undo(&bench, &Bench::agent()).await, Err(Some(TilesError::Nothing)), "not over the person's change");
    undo(&bench, &Bench::person()).await.expect("the person may");
    assert_eq!(now(&app), desk());
}

async fn open(bench: &Bench, at: Option<TileNumber>, place: Option<WidgetPlace>) -> Result<OpenedWidgetOwned, Option<LayoutError>> {
    let kind = MaxLen::new("terminal".to_owned()).expect("short");
    let opened = bench
        .served
        .layouts()
        .open_widget(&Bench::agent(), kind, None, place, at, Some(Percent::new(30)))
        .await;
    match opened {
        Ok(opened) => Ok(opened),
        refusal => Err(refused(refusal)),
    }
}

/// The app draws `widget` in tile 7 after a while.
async fn drawn(bench: &Bench, app: &FakeTiler, widget: WidgetRefOwned) {
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    let session = bench.commands.focused();
    app.change(|told| {
        told.tiles.push(TileHere {
            widget: Some(widget),
            ..here(TileNumber(7), session, "UART", None)
        })
    });
}

#[tokio::test(start_paused = true)]
async fn an_opened_widget_tells_its_tile_and_opens_at_the_one_named() {
    let bench = Bench::new();
    let (_seat, app) = shown(&bench);
    let kind = MaxLen::new("terminal".to_owned()).expect("short");
    let widget = WidgetRefOwned { kind, source: None, instance: 0 };
    let (opened, ()) = tokio::join!(open(&bench, Some(TIMELINE), Some(WidgetPlace::Above)), drawn(&bench, &app, widget.clone()));
    assert_eq!(opened, Ok(OpenedWidgetOwned { widget: widget.clone(), tile: Some(TileNumber(7)) }));
    let at = Some(Anchor::Tile(TIMELINE));
    let wanted = Placement {
        session: bench.commands.focused(),
        place: WidgetPlace::Above,
        at,
        share: Some(Percent::new(30)),
    };
    assert_eq!(bench.commands.take_placement(&widget), Some(wanted));
    assert_eq!(open(&bench, Some(TileNumber(9)), None).await, Err(Some(LayoutError::UnknownTile)));
    let foreign = open(&bench, Some(FOREIGN), None).await;
    assert_eq!(foreign, Err(Some(LayoutError::UnknownTile)), "a call opens in its own project");
    assert_eq!(open(&bench, None, None).await.expect("a known kind").tile, None, "the app does not draw it");
}

#[tokio::test(start_paused = true)]
async fn a_closed_widget_s_tile_is_gone_once_the_call_answers() {
    let bench = Bench::new();
    let (_seat, app) = shown(&bench);
    let widget = open(&bench, None, None).await.expect("a known kind").widget;
    drawn(&bench, &app, widget.clone()).await;
    let app_closes = async {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        assert_eq!(bench.commands.take_closed(), std::slice::from_ref(&widget));
        app.change(|told| told.tiles.retain(|here| here.widget.is_none()));
    };
    let area = bench.served.layouts();
    let cx = Bench::agent();
    let (closed, ()) = tokio::join!(area.close_widget(&cx, widget.clone()), app_closes);
    closed.expect("its own");
    let nodes = area.tiles().get(&cx).await.expect("the app told");
    let shows = |node: &TileNodeOwned| matches!(&node.is, TileNodeIsOwned::Tile(tile) if tile.widget.is_some());
    assert!(!nodes.iter().any(shows));
}

/// The widget that the caller of `cx` opens.
async fn opened_by(bench: &Bench, cx: &CallContext) -> WidgetRefOwned {
    let kind = MaxLen::new("terminal".to_owned()).expect("short");
    let opened = bench.served.layouts().open_widget(cx, kind, None, None, None, None).await;
    opened.expect("a known kind").widget
}

/// The widgets open now.
async fn open_now(bench: &Bench) -> Vec<WidgetRefOwned> {
    bench.served.layouts().widgets(&Bench::person()).await.expect("readable").into_inner()
}

#[tokio::test(start_paused = true)]
async fn an_agent_closes_no_widget_that_another_project_shows() {
    let bench = Bench::new();
    let (_seat, app) = shown(&bench);
    let widget = opened_by(&bench, &Bench::person()).await;
    // as a terminal of another program there, which an agent does not see
    for terminal in [None, Some(Terminal::Of(OTHER))] {
        app.change(|told| {
            told.tiles[4].widget = Some(widget.clone());
            told.tiles[4].seen.terminal = terminal;
        });
        let closed = bench.served.layouts().close_widget(&Bench::agent(), widget.clone()).await;
        assert!(closed.is_err(), "{terminal:?}");
        assert_eq!(asked(&bench).await, 0, "the person is not asked: {terminal:?}");
        assert_eq!(open_now(&bench).await, std::slice::from_ref(&widget), "{terminal:?}");
    }
    assert!(bench.commands.take_closed().is_empty(), "the app closes no tile");

    app.change(|told| {
        told.tiles[0].widget = Some(widget.clone());
        told.tiles[4].seen.terminal = None;
    });
    let area = bench.served.layouts();
    let app_closes = async {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        app.change(|told| told.tiles.iter_mut().for_each(|here| here.widget = None));
    };
    let cx = Bench::agent();
    let (closed, ()) = tokio::join!(area.close_widget(&cx, widget.clone()), app_closes);
    closed.expect("its own project shows it too");
    assert!(open_now(&bench).await.is_empty());
}

#[tokio::test(start_paused = true)]
async fn without_a_tile_a_widget_is_of_the_project_it_was_opened_for() {
    let bench = Bench::new();
    let person = Bench::person();
    let first = opened_by(&bench, &person).await;
    // the first holds something, so it stays open
    let (name, moment) = (MaxLen::new("in A".to_owned()).expect("short"), TargetOwned::Time(SessionTime::new(Nanos::new(5))));
    bench.served.view().mark(&person, moment, name, MarkerKind::Note).await.expect("put");
    let name = MaxLen::new("bench B".to_owned()).expect("short");
    bench.served.session().new(&person, name).await.expect("room for one more");
    let second = opened_by(&bench, &person).await;
    let area = bench.served.layouts();
    assert!(area.close_widget(&Bench::agent(), second.clone()).await.is_err(), "it is of the other project");
    area.close_widget(&Bench::agent(), first.clone()).await.expect("of the agent's project");
    assert_eq!(open_now(&bench).await, std::slice::from_ref(&second));
    area.close_widget(&person, second).await.expect("a person closes any");
}

#[tokio::test(start_paused = true)]
async fn a_session_without_a_window_has_no_tiles() {
    let bench = Bench::new();
    let area = bench.served.layouts();
    assert!(area.tiles().get(&Bench::agent()).await.is_err());
    assert_eq!(arrange(&bench, &Bench::agent(), &[half(TIMELINE)]).await, Err(None), "unavailable");
    let opened = open(&bench, None, None).await.expect("a known kind");
    assert_eq!(opened.tile, None, "answered at once");
}

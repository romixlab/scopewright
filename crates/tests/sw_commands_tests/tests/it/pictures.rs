//! `picture` through the gate (AI-33, AI-34): who sees what, what asks the person, the files, and the kept lassos.

use crate::session::refused;
use crate::spectrogram::{sound, sound_named};
use crate::{AGENT, Bench};
use std::sync::{Arc, Mutex};
use sw_actors_api::{Actors as _, ApprovalFilter};
use sw_agent::{Preset, Program, Seat, Shown, TellError, TileId, Token};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{
    AreaId, AreaOwned, AreaTool, Holds, LookupError, PictureAboutOwned, PictureRect, SeriesChannel, SessionId, SessionTime, TargetOwned,
    TileNumber, TimeRange, TimelineSeenOwned, TrackId, TrackPair, TrackRef, TrackSeenOwned, WidgetContextOwned, cut_list, cut_text,
};
use sw_areas_api::{AREAS_MAX, Areas as _, AreasError};
use sw_commands::{
    AREA_BYTES_MAX, AreaHold, AreaNoRoom, AreaPictures, FakePhotographer, ForAgents, Framed, ReportPngs, Terminal, TileSeen, Viewer,
};
use sw_picture_api::{
    LanePicture, PICTURE_BYTES_MAX, PICTURE_SIDE_MAX, PictureError, PictureOwned, PictureSize, PictureTheme, Pictures as _, SubjectOwned,
    TimelinePictureOwned, XyPicture,
};
use sw_session_api::Session as _;
use sw_view_api::{LinkId, View as _};
use wire_weaver::ConnectionId;
use wire_weaver::call::ErrorKind;
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Count, Nanos, Percent};

/// The agent's own tile, and another agent's.
pub(crate) const OWN: TileId = TileId(5);
pub(crate) const OTHER: TileId = TileId(6);

/// Where a thing of the test's pictures is.
const RECT: PictureRect = PictureRect { x: 0, y: 0, width: 2, height: 1 };

pub(crate) const FULL: Percent<u8> = Percent::new(100);

/// A program that keeps the lines it is told.
#[derive(Default)]
pub(crate) struct Told(Mutex<Vec<String>>);

impl Program for Told {
    fn end(&self) {}

    fn paste(&self, line: &str) -> Result<(), TellError> {
        self.0.lock().expect("no test panicked").push(line.to_owned());
        Ok(())
    }
}

/// Seats an agent in `tile`; the bench's own agent takes the place in [OWN].
pub(crate) fn seated(bench: &Bench, tile: TileId, program: Arc<Told>) -> Shown {
    let seat = Seat {
        tile,
        session: bench.commands.focused(),
        name: format!("Claude {}", tile.0),
        preset: Preset::Claude,
        host: None,
    };
    let token = u8::try_from(tile.0).expect("a small number");
    let shown = bench.commands.agents().sit(seat.clone(), Token::new([token; 16])).expect("room");
    bench.commands.agents().started(tile, program);
    if tile == OWN {
        bench.commands.take_seat(ConnectionId(AGENT.0), &seat).expect("its project is open");
    }
    shown
}

/// A picture whose file has `length` bytes.
fn picture(title: &str, length: usize) -> PictureOwned {
    PictureOwned {
        size: PictureSize {
            width: 2,
            height: 1,
            scale: FULL,
            length: Bytes::new(u32::try_from(length).expect("small")),
        },
        about: PictureAboutOwned {
            title: MaxLen::new(title.to_owned()).expect("short"),
            widgets: MaxLen::new(Vec::new()).expect("empty"),
            widgets_left_out: Count::new(0),
            timelines: MaxLen::new(Vec::new()).expect("empty"),
            blanked: MaxLen::new(Vec::new()).expect("empty"),
        },
        png: MaxLen::new(vec![7; length]).expect("under the limit"),
    }
}

/// The tiles of an app with two projects and two agents, by number from 1.
fn tiles(mine: SessionId) -> Vec<TileSeen> {
    let other = SessionId(mine.0 + 1);
    let of = |number, project, title: &str, terminal| TileSeen {
        tile: TileNumber(number),
        project,
        title: title.to_owned(),
        terminal,
        is_shown: true,
    };
    vec![
        of(1, Some(mine), "Timeline", None),
        of(2, Some(other), "Timeline", None),
        of(3, Some(mine), "Claude 5", Some(Terminal::Of(OWN))),
        of(4, Some(mine), "Claude 6", Some(Terminal::Of(OTHER))),
        of(5, None, "Settings", None),
        of(6, Some(mine), "Agent", Some(Terminal::Unused)),
        TileSeen { is_shown: false, ..of(7, Some(mine), "Events", None) },
    ]
}

/// The bench with its agent in [OWN], and the app it shows.
pub(crate) fn shown(bench: &Bench) -> (Shown, Arc<FakePhotographer>) {
    let seat = seated(bench, OWN, Arc::default());
    let app = FakePhotographer::new(tiles(bench.commands.focused()), picture("Timeline", 4));
    bench.commands.use_photographer(app.clone());
    (seat, app)
}

pub(crate) fn tile(number: u32) -> SubjectOwned {
    SubjectOwned::Tile(TileNumber(number))
}

fn area(id: AreaId) -> SubjectOwned {
    SubjectOwned::Area(id)
}

#[tokio::test(start_paused = true)]
async fn an_agent_sees_the_tiles_of_every_open_project_and_its_own_terminal() {
    let bench = Bench::new();
    let (_seat, _app) = shown(&bench);
    let area = bench.served.picture();
    let cx = Bench::agent();
    let listed = area.tiles(&cx).await.expect("the app answers");
    let private: Vec<u32> = listed.iter().filter(|tile| tile.is_private).map(|tile| tile.tile.0).collect();
    assert_eq!(private, [4, 5, 6]);
    for number in [1, 2, 3] {
        assert!(area.take(&cx, tile(number), FULL).await.is_ok(), "tile {number}");
    }
    for number in private {
        assert_eq!(refused(area.take(&cx, tile(number), FULL).await), Some(PictureError::Private), "tile {number}");
    }
    assert_eq!(refused(area.take(&cx, tile(7), FULL).await), Some(PictureError::Hidden));
    assert_eq!(refused(area.take(&cx, tile(8), FULL).await), Some(PictureError::UnknownTile));
    let asked = ApprovalFilter { actor: None, pending: true };
    let asked = bench.served.actors().approvals(&Bench::person(), asked).await.expect("readable");
    assert!(asked.is_empty(), "nothing asks the person");
    assert!(area.take(&Bench::person(), tile(2), FULL).await.is_ok(), "the person sees all");
}

#[tokio::test(start_paused = true)]
async fn an_agent_of_another_pc_hears_of_the_tiles_of_every_open_project() {
    let bench = Bench::new();
    let (_seat, _app) = shown(&bench);
    bench.commands.actors().leave(sw_actors::Connection(Bench::agent().connection.0));
    let joining = sw_actors::Joining {
        name: "Claude@build",
        kind: sw_api::sw_api_types::ActorKind::Agent,
        face: sw_api::sw_api_types::Face::Mcp,
        client: None,
    };
    let own = (&joining, sw_actors::Tile::far(OWN.0, "build"));
    let connection = sw_actors::Connection(Bench::agent().connection.0);
    bench.commands.actors().join_named(connection, own, bench.commands.now()).expect("it joins");
    let listed = bench.served.picture().tiles(&Bench::agent()).await.expect("the app answers");
    assert_eq!(listed.iter().map(|tile| tile.tile.0).collect::<Vec<_>>(), [1, 2, 3, 4, 5, 6, 7]);
}

#[tokio::test(start_paused = true)]
async fn the_window_asks_the_person_each_time() {
    let bench = Bench::new();
    let (_seat, app) = shown(&bench);
    for taken in 1..=2 {
        let served = bench.served.clone();
        let call = tokio::spawn(async move { served.picture().window(&Bench::agent(), FULL).await });
        tokio::task::yield_now().await;
        assert_eq!(app.wanted().len(), taken - 1, "nothing is taken before the answer");
        bench.approve_next().await;
        assert!(call.await.expect("the call runs").is_ok());
        let wanted = app.wanted().pop().expect("the picture");
        assert_eq!((wanted.view, wanted.viewer), (Framed::Window, Viewer::Allowed));
    }
}

#[tokio::test(start_paused = true)]
async fn a_private_tile_is_the_one_the_person_allowed() {
    let bench = Bench::new();
    let (_seat, _app) = shown(&bench);
    for (title, answer) in [("Claude 6", None), ("Timeline", Some(PictureError::WrongTitle))] {
        let served = bench.served.clone();
        let title = MaxLen::new(title.to_owned()).expect("short");
        let call = tokio::spawn(async move {
            let cx = Bench::agent();
            served.picture().private_tile(&cx, title, TileNumber(4), FULL).await
        });
        bench.approve_next().await;
        let got = call.await.expect("the call runs");
        assert_eq!(got.is_ok(), answer.is_none());
        assert_eq!(refused(got), answer);
    }
}

#[tokio::test(start_paused = true)]
async fn a_session_without_a_window_and_a_scale_of_none_are_told() {
    let bench = Bench::new();
    let area = bench.served.picture();
    let none = area.take(&Bench::person(), tile(1), FULL).await.expect_err("no app");
    assert_eq!(none.kind(), Some(ErrorKind::Unavailable), "{none:?}");
    let (_seat, app) = shown(&bench);
    for scale in [0, 101] {
        assert!(area.take(&Bench::person(), tile(1), Percent::new(scale)).await.is_err(), "{scale} %");
    }
    assert!(app.wanted().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_picture_is_saved_inside_the_projects_folder_alone() {
    let bench = Bench::on_files();
    bench.commands.answer_disk_left(Count::new(u64::MAX));
    let (_seat, _app) = shown(&bench);
    let save = |path: String| {
        let served = bench.served.clone();
        tokio::spawn(async move {
            let path = MaxLen::new(path).expect("short");
            served.picture().save(&Bench::agent(), tile(1), FULL, path).await
        })
    };
    let first = save("shots/peak.png".to_owned());
    first.await.expect("the call runs").expect("written");
    let again = save("shots/peak.png".to_owned());
    assert_eq!(refused(again.await.expect("the call runs")), Some(PictureError::NotWritten), "it is there already");
    let outside = save(bench.root.path().join("../peak.png").display().to_string());
    assert_eq!(refused(outside.await.expect("the call runs")), Some(PictureError::PathRefused));
    let hidden = save(".kept/peak.png".to_owned());
    let hidden = hidden.await.expect("the call runs");
    assert!(
        matches!(hidden, Err(wire_weaver::call::CallError::Common(_))),
        "no part begins with a dot: {hidden:?}"
    );
}

/// Keeps an area whose picture has `length` bytes, as long as the answer lives.
pub(crate) fn kept(bench: &Bench, length: usize) -> AreaHold {
    let (area, picture) = drawn(bench, length);
    bench.commands.keep_area(area, Arc::new(picture)).expect("room for it")
}

/// An area as the app gives it, with its picture of `length` bytes.
fn drawn(bench: &Bench, length: usize) -> (AreaOwned, PictureOwned) {
    let session = bench.commands.focused();
    let mut picture = picture("Timeline", length);
    let track = |name: &str| TrackSeenOwned {
        track: MaxLen::new(Vec::new()).expect("empty"),
        name: MaxLen::new(name.to_owned()).expect("short"),
        rect: RECT,
        scale: None,
        items: MaxLen::new(Vec::new()).expect("empty"),
        items_left_out: Count::new(0),
        values: MaxLen::new(Vec::new()).expect("empty"),
    };
    let at = |ms: i64| SessionTime::new(Nanos::new(ms * 1_000_000));
    let timeline = TimelineSeenOwned {
        project: session,
        rect: RECT,
        range: TimeRange::new(at(12), at(13)).ok(),
        cursor: None,
        tracks: MaxLen::new(vec![track("ch 1"), track("ch 2")]).expect("two"),
        tracks_left_out: Count::new(3),
    };
    picture.about.timelines = MaxLen::new(vec![timeline]).expect("one");
    let area = AreaOwned {
        id: AreaId(0),
        project: Some(session),
        tool: AreaTool::Lasso,
        outline: MaxLen::new(Vec::new()).expect("empty"),
        about: picture.about.clone(),
        widgets: MaxLen::new(Vec::new()).expect("empty"),
        widgets_left_out: Count::new(0),
        time: None,
    };
    (area, picture)
}

/// Gives the agent in `to` an area whose picture has `length` bytes; only the link holds it then.
fn given(bench: &Bench, to: TileId, length: usize) -> (AreaId, LinkId) {
    let area = kept(bench, length);
    (area.id(), bench.commands.give_area(area.id(), to).expect("the agent runs"))
}

#[tokio::test(start_paused = true)]
async fn an_area_goes_to_one_agent_with_a_line_on_its_prompt() {
    let bench = Bench::new();
    let told = Arc::new(Told::default());
    let _own = seated(&bench, OWN, told.clone());
    let _other = seated(&bench, OTHER, Arc::default());
    let (id, link) = given(&bench, OWN, 4);
    assert_eq!(
        *told.0.lock().expect("no test panicked"),
        ["[sw:1 area on Timeline: ch 1, ch 2 and 3 other lanes, 12 to 13 ms]"],
        "no Enter"
    );
    let cx = Bench::agent();
    let pictures = bench.served.picture();
    assert_eq!(pictures.take(&cx, area(id), FULL).await.expect("its own").png.len(), 4);
    let linked = bench.served.view().linked(&cx, link).await.expect("made");
    assert_eq!(linked.target, TargetOwned::Area { area: id, at: None });
    assert_eq!(linked.area.expect("what lay under it").about.title.as_str(), "Timeline");

    let (others, link) = given(&bench, OTHER, 4);
    assert_eq!(refused(pictures.take(&cx, area(others), FULL).await), Some(PictureError::NotYourArea));
    let linked = bench.served.view().linked(&cx, link).await.expect("made");
    assert_eq!(linked.area, None, "what lay under another agent's area is not told either");
    assert!(pictures.take(&Bench::person(), area(others), FULL).await.is_ok());
}

#[tokio::test(start_paused = true)]
async fn an_agent_gets_an_area_of_a_project_that_is_not_its_default() {
    let bench = Bench::new();
    let told = Arc::new(Told::default());
    let _own = seated(&bench, OWN, told.clone());
    let b = crate::moved::second_session(&bench).await;
    let (id, link) = given(&bench, OWN, 4);
    let line = told.0.lock().expect("no test panicked")[0].clone();
    let named = format!("in project {}", b.0);
    assert!(line.contains(&named), "its calls are to name that one: {line:?}");
    let (cx, areas) = (Bench::agent(), bench.served.areas());
    assert_eq!(areas.look(&cx, id).await.expect("its own").project, Some(b));
    assert_eq!(areas.list(&cx).await.expect("readable")[0].links.to_vec(), [link]);
    let taken = bench.served.picture().take(&cx, area(id), FULL).await;
    assert_eq!(taken.expect("its own").png.len(), 4, "a call of its default project shows it too");
}

/// An area over the terminal of [OTHER]: that agent gets all of it, the others get it without the terminal.
#[tokio::test(start_paused = true)]
async fn an_agent_gets_an_area_without_the_tiles_closed_to_it() {
    let bench = Bench::new();
    let told = Arc::new(Told::default());
    let _own = seated(&bench, OWN, told.clone());
    let _other = seated(&bench, OTHER, Arc::default());
    let session = bench.commands.focused();
    let under = |number: u32, line: &str| WidgetContextOwned {
        tile: Some(TileNumber(number)),
        kind: cut_text("a tile"),
        title: cut_text(""),
        source: None,
        holds: Holds::Terminal,
        line: cut_text(line),
        fields: cut_list([]),
        cells: None,
    };
    let (mut area_of, mut shown) = drawn(&bench, 4);
    shown.about.title = cut_text("Claude 6");
    area_of.about = shown.about.clone();
    area_of.widgets = cut_list([under(4, "the other's text"), under(1, "the timeline")]);
    let closed: Vec<TileSeen> = tiles(session).into_iter().filter(|tile| tile.tile == TileNumber(4)).collect();
    let for_agents = Some(ForAgents {
        closed,
        picture: Arc::new(picture("Timeline", 3)),
        no_cameras: None,
    });
    let held = bench.commands.keep_area(area_of, AreaPictures { for_agents, ..Arc::new(shown).into() });
    let id = held.as_ref().expect("room for it").id();
    let link = bench.commands.give_area(id, OWN).expect("the agent runs");
    bench.commands.give_area(id, OTHER).expect("it runs too");

    assert_eq!(
        *told.0.lock().expect("no test panicked"),
        ["[sw:1 area on Timeline]"],
        "the line names no other agent"
    );
    let (cx, areas, pictures) = (Bench::agent(), bench.served.areas(), bench.served.picture());
    assert_eq!(pictures.take(&cx, area(id), FULL).await.expect("its own").png.len(), 3, "the picture without it");
    let looked = areas.look(&cx, id).await.expect("its own");
    let lines = |area: &AreaOwned| area.widgets.iter().map(|widget| widget.line.as_str().to_owned()).collect::<Vec<_>>();
    assert_eq!((looked.about.title.as_str(), lines(&looked)), ("Timeline", vec!["the timeline".to_owned()]));
    let linked = bench.served.view().linked(&cx, link).await.expect("made").area.expect("its own");
    assert_eq!(lines(&linked), ["the timeline"]);
    assert_eq!(areas.list(&cx).await.expect("readable")[0].title.as_str(), "Timeline");

    let person = areas.look(&Bench::person(), id).await.expect("the person's own");
    assert_eq!(lines(&person).len(), 2, "the person sees all of it");
    let all = held.expect("held").kept().picture.png.len();
    assert_eq!(all, 4);
}

#[tokio::test(start_paused = true)]
async fn an_agent_lists_looks_at_and_drops_its_own_areas_alone() {
    let bench = Bench::new();
    let _own = seated(&bench, OWN, Arc::default());
    let _other = seated(&bench, OTHER, Arc::default());
    let ((mine, link), (others, _)) = (given(&bench, OWN, 4), given(&bench, OTHER, 4));
    let (cx, areas) = (Bench::agent(), bench.served.areas());
    let listed = areas.list(&cx).await.expect("readable");
    assert_eq!(listed.iter().map(|info| (info.area, info.links.to_vec())).collect::<Vec<_>>(), [(mine, vec![link])]);
    let all = areas.list(&Bench::person()).await.expect("readable");
    assert_eq!(all.iter().map(|info| info.area).collect::<Vec<_>>(), [others, mine], "the newest first");
    assert_eq!(areas.look(&cx, mine).await.expect("its own").id, mine);
    assert_eq!(refused(areas.look(&cx, others).await), Some(AreasError::UnknownArea));
    assert_eq!(refused(areas.drop(&cx, others).await), Some(AreasError::UnknownArea));
    areas.drop(&cx, mine).await.expect("its own link");
    assert_eq!(
        refused(areas.look(&Bench::person(), mine).await),
        Some(AreasError::UnknownArea),
        "nothing held it more"
    );
    assert!(areas.look(&Bench::person(), others).await.is_ok(), "the other agent still has its own");
}

#[tokio::test(start_paused = true)]
async fn a_person_alone_gives_an_area() {
    let bench = Bench::new();
    let (_seat, _app) = shown(&bench);
    let held = kept(&bench, 4);
    let areas = bench.served.areas();
    let refused_call = areas.give(&Bench::agent(), held.id(), TileNumber(3)).await.expect_err("an agent gives none");
    assert_eq!(refused_call.kind(), Some(ErrorKind::Denied), "{refused_call:?}");
    assert!(
        areas.list(&Bench::agent()).await.expect("readable").is_empty(),
        "nor does it see one it did not get"
    );
    let link = areas.give(&Bench::person(), held.id(), TileNumber(3)).await.expect("the agent's tile");
    assert!(bench.commands.keeps_area(bench.commands.focused(), link));
    let to_none = areas.give(&Bench::person(), held.id(), TileNumber(1)).await;
    assert_eq!(refused(to_none), Some(AreasError::NoAgent), "a timeline takes no area");
}

#[tokio::test(start_paused = true)]
async fn an_area_goes_with_its_last_hold() {
    let bench = Bench::new();
    let _own = seated(&bench, OWN, Arc::default());
    let session = bench.commands.focused();
    let first = kept(&bench, 4);
    let (id, second) = (first.id(), first.clone());
    drop(first);
    assert!(bench.commands.hold_area(id).is_some(), "the copy holds it");
    let link = bench.commands.give_area(id, OWN).expect("the agent runs");
    drop(second);
    assert!(bench.commands.keeps_area(session, link), "the link holds it");
    bench.commands.drop_area(session, link);
    assert!(bench.commands.hold_area(id).is_none(), "nothing holds it");
    let gone = bench.served.picture().take(&Bench::person(), area(id), FULL).await;
    assert_eq!(refused(gone), Some(PictureError::Gone));
}

#[tokio::test(start_paused = true)]
async fn the_oldest_areas_go_and_none_that_is_held() {
    let bench = Bench::new();
    let _own = seated(&bench, OWN, Arc::default());
    let session = bench.commands.focused();
    let selected = kept(&bench, 4);
    let links: Vec<LinkId> = (0..AREAS_MAX).map(|_| given(&bench, OWN, 4).1).collect();
    let still = |links: &[LinkId]| links.iter().filter(|link| bench.commands.keeps_area(session, **link)).count();
    assert_eq!((still(&links), still(&links[..1])), (AREAS_MAX - 1, 0));
    assert!(bench.commands.hold_area(selected.id()).is_some(), "the older one is held");
    drop(selected);

    let fit = AREA_BYTES_MAX / PICTURE_BYTES_MAX;
    let big: Vec<LinkId> = (0..=fit).map(|_| given(&bench, OWN, PICTURE_BYTES_MAX).1).collect();
    assert_eq!(still(&big), fit);
}

#[tokio::test(start_paused = true)]
async fn a_held_area_is_never_dropped_for_a_new_one() {
    let bench = Bench::new();
    let _own = seated(&bench, OWN, Arc::default());
    let session = bench.commands.focused();
    let mut held: Vec<AreaHold> = (1..AREAS_MAX).map(|_| kept(&bench, 4)).collect();
    let (_, link) = given(&bench, OWN, 4);
    held.push(kept(&bench, 4));
    assert!(!bench.commands.keeps_area(session, link), "one an agent alone has makes room");
    let (area, picture) = drawn(&bench, 4);
    assert_eq!(bench.commands.keep_area(area, Arc::new(picture)).err(), Some(AreaNoRoom));
    assert!(held.iter().all(|area| bench.commands.hold_area(area.id()).is_some()), "each is still there");
    held.pop();
    kept(&bench, 4);
}

#[tokio::test(start_paused = true)]
async fn a_refused_area_costs_no_agent_its_own() {
    let bench = Bench::new();
    let _own = seated(&bench, OWN, Arc::default());
    let fit = AREA_BYTES_MAX / PICTURE_BYTES_MAX;
    let (_, link) = given(&bench, OWN, 4);
    let _held: Vec<AreaHold> = (1..fit).map(|_| kept(&bench, PICTURE_BYTES_MAX)).collect();
    let (area, shown) = drawn(&bench, 4);
    let png = || vec![1; PICTURE_BYTES_MAX];
    let for_report = ReportPngs { recorded: png(), neither: png(), terminals: png(), both: png() };
    let pictures = AreaPictures { for_report: Some(Arc::new(for_report)), ..Arc::new(shown).into() };
    assert_eq!(bench.commands.keep_area(area, pictures).err(), Some(AreaNoRoom));
    assert!(bench.commands.keeps_area(bench.commands.focused(), link));
}

#[tokio::test(start_paused = true)]
async fn the_next_program_in_a_tile_sees_nothing_of_the_one_before() {
    let bench = Bench::new();
    let session = bench.commands.focused();
    let _first = seated(&bench, OWN, Arc::default());
    let (cx, areas) = (Bench::agent(), bench.served.areas());
    let held = kept(&bench, 4);
    bench.commands.give_area(held.id(), OWN).expect("the agent runs");
    let (alone, link) = given(&bench, OWN, 4);
    assert_eq!(areas.list(&cx).await.expect("readable").len(), 2);

    let _second = seated(&bench, OWN, Arc::default());
    assert!(areas.list(&cx).await.expect("readable").is_empty(), "both went to the first");
    assert_eq!(refused(areas.look(&cx, held.id()).await), Some(AreasError::UnknownArea));
    let taken = bench.served.picture().take(&cx, area(held.id()), FULL).await;
    assert_eq!(refused(taken), Some(PictureError::NotYourArea));
    assert!(!bench.commands.keeps_area(session, link), "the ended agent holds nothing");
    assert!(bench.commands.hold_area(alone).is_none());
    let all = areas.list(&Bench::person()).await.expect("readable");
    let told: Vec<_> = all.iter().map(|info| (info.area, info.links.len())).collect();
    assert_eq!(told, [(held.id(), 0)], "the app still holds one, and no agent has it");

    let link = bench.commands.give_area(held.id(), OWN).expect("the next one runs");
    assert_eq!(areas.list(&cx).await.expect("readable")[0].links.to_vec(), [link]);
}

/// The pictures for a report take room as the one for an agent does, and no command answers with them.
#[tokio::test(start_paused = true)]
async fn the_pictures_for_a_report_count_and_stay_in_the_app() {
    let bench = Bench::new();
    let _own = seated(&bench, OWN, Arc::default());
    let with_report = |each: usize| {
        let (area, shown) = drawn(&bench, 4);
        let png = |of: u8| vec![of; each];
        let for_report = ReportPngs {
            recorded: png(1),
            neither: png(2),
            terminals: png(3),
            both: png(4),
        };
        let pictures = AreaPictures { for_report: Some(Arc::new(for_report)), ..Arc::new(shown).into() };
        bench.commands.keep_area(area, pictures)
    };
    let small = with_report(8).expect("room for it");
    let pngs = small.kept().for_report.clone().expect("the report window has them");
    assert_eq!((pngs.recorded[0], pngs.neither[0], pngs.terminals[0], pngs.both[0]), (1, 2, 3, 4));
    bench.commands.give_area(small.id(), OWN).expect("the agent runs");
    let taken = bench.served.picture().take(&Bench::agent(), area(small.id()), FULL).await.expect("its own");
    assert_eq!(taken.png.len(), 4, "the agent gets the shown picture alone");

    let mut large: Vec<_> = (0..5).map(|_| with_report(AREA_BYTES_MAX / 16)).collect();
    let refused = large.split_off(3);
    assert!(large.iter().all(Result::is_ok), "each takes a quarter and a few bytes");
    assert!(refused.iter().all(|area| matches!(area, Err(AreaNoRoom))), "{refused:?}");
}

/// The lane of `track` over `span`, a small one.
fn lane(track: TrackId, span: Option<TimeRange>) -> LanePicture {
    LanePicture { track, span, width: 800, height: 240, theme: None }
}

/// The lanes of `tracks` over `span`, dark.
fn timeline(tracks: &[TrackId], span: Option<TimeRange>) -> TimelinePictureOwned {
    let tracks = MaxLen::new(tracks.to_vec()).expect("few");
    TimelinePictureOwned {
        tracks,
        span,
        width: 800,
        height: 600,
        theme: Some(PictureTheme::Dark),
    }
}

/// A time of the session, in seconds.
fn at(seconds: i64) -> SessionTime {
    SessionTime::new(Nanos::new(seconds * 1_000_000_000))
}

#[tokio::test(start_paused = true)]
async fn an_agent_has_a_lane_of_its_project_drawn_over_a_span_without_asking() {
    let bench = Bench::on_files();
    let (_seat, app) = shown(&bench);
    let TrackRef { track, run } = sound(&bench).await;
    let span = Some(TimeRange { start: at(0), end: at(1) });
    let area = bench.served.picture();
    area.take(&Bench::agent(), SubjectOwned::Lane(lane(track, span)), FULL).await.expect("drawn");
    let wanted = app.wanted().pop().expect("the picture");
    assert_eq!(wanted.view, Framed::Lane(lane(track, span)));
    assert_eq!(
        (wanted.session, wanted.connection.0),
        (bench.commands.focused(), AGENT.0),
        "read as the agent reads it"
    );

    let every = timeline(&[], span);
    area.take(&Bench::agent(), SubjectOwned::Timeline(every.clone()), FULL).await.expect("drawn");
    assert_eq!(
        app.wanted().pop().expect("the picture").view,
        Framed::Timeline(every),
        "every lane over the same span"
    );

    let channel = SeriesChannel { run, track, channel: 0 };
    let pair = TrackPair { x: channel, y: channel };
    let xy = XyPicture { pair, at: Some(at(1)), width: 400, height: 400, theme: None };
    area.take(&Bench::agent(), SubjectOwned::Xy(xy), FULL).await.expect("drawn");
    assert_eq!(app.wanted().pop().expect("the picture").view, Framed::Xy(xy), "with the playhead at the time asked");
}

#[tokio::test(start_paused = true)]
async fn a_lane_the_agents_project_does_not_hold_and_a_picture_of_nothing_are_refused() {
    let bench = Bench::on_files();
    let (_seat, app) = shown(&bench);
    let TrackRef { track, run } = sound(&bench).await;
    let area = bench.served.picture();
    let cx = Bench::agent();
    let unknown = TrackId(0xdead);
    let refusal = Some(PictureError::Lookup { lookup: LookupError::UnknownTrack });
    assert_eq!(refused(area.take(&cx, SubjectOwned::Lane(lane(unknown, None)), FULL).await), refusal);
    let lanes = SubjectOwned::Timeline(timeline(&[track, unknown], None));
    assert_eq!(refused(area.take(&cx, lanes, FULL).await), refusal, "one of them is enough");
    let channel = |track| SeriesChannel { run, track, channel: 0 };
    let pair = TrackPair { x: channel(track), y: channel(unknown) };
    let xy = XyPicture { pair, at: None, width: 400, height: 400, theme: None };
    assert_eq!(refused(area.take(&cx, SubjectOwned::Xy(xy), FULL).await), refusal);

    let empty = Some(TimeRange { start: at(1), end: at(1) });
    let nothing = [
        lane(track, empty),
        LanePicture { width: 99, ..lane(track, None) },
        LanePicture { height: PICTURE_SIDE_MAX + 1, ..lane(track, None) },
    ];
    let nothing = nothing.into_iter().map(SubjectOwned::Lane);
    for lane in nothing.chain([SubjectOwned::Timeline(timeline(&[track], empty))]) {
        let refused = area.take(&cx, lane.clone(), FULL).await.expect_err("nothing to draw");
        assert_eq!(refused.kind(), Some(ErrorKind::Common), "{lane:?}: {refused:?}");
    }
    assert!(app.wanted().is_empty(), "the app was asked for none of them");
}

#[tokio::test(start_paused = true)]
async fn an_agent_gets_no_lane_of_another_project() {
    let bench = Bench::on_files();
    let (_seat, app) = shown(&bench);
    let TrackRef { track, .. } = sound_named(&bench, "mine.wav").await;
    let person = Bench::person();
    let mine = bench.commands.focused();
    let other = bench.served.session().demo(&person, None).await.expect("another project");
    assert_ne!(mine, other);
    let area = bench.served.picture();
    assert!(
        area.take(&Bench::agent(), SubjectOwned::Lane(lane(track, None)), FULL).await.is_ok(),
        "its own, behind the other"
    );
    assert_eq!(app.wanted().pop().expect("the picture").session, mine);
    let refusal = Some(PictureError::Lookup { lookup: LookupError::UnknownTrack });
    assert_eq!(
        refused(area.take(&person, SubjectOwned::Lane(lane(track, None)), FULL).await),
        refusal,
        "the person is in the other"
    );
}

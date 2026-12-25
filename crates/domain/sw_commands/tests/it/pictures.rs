//! `picture` through the gate (AI-33, AI-34): who sees what, what asks the person, the files, and the kept lassos.

use crate::session::refused;
use crate::spectrogram::{sound, sound_named};
use crate::{AGENT, Bench};
use std::sync::{Arc, Mutex};
use sw_actors_api::{Actors as _, ApprovalFilter};
use sw_agent::{Preset, Program, Seat, Shown, TellError, TileId, Token};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{
    LookupError, PictureAboutOwned, PictureRect, SeriesChannel, SessionId, SessionTime, TargetOwned, TileNumber, TimeRange,
    TimelineSeenOwned, TrackId, TrackPair, TrackRef, TrackSeenOwned,
};
use sw_commands::{FakePhotographer, Framed, LASSO_BYTES_MAX, LASSOS_MAX, Terminal, TileSeen, Viewer};
use sw_picture_api::{
    LanePicture, PICTURE_BYTES_MAX, PICTURE_SIDE_MAX, PictureError, PictureOwned, PictureSize, Pictures as _, Subject, XyPicture,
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

const FULL: Percent<u8> = Percent::new(100);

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
fn shown(bench: &Bench) -> (Shown, Arc<FakePhotographer>) {
    let seat = seated(bench, OWN, Arc::default());
    let app = FakePhotographer::new(tiles(bench.commands.focused()), picture("Timeline", 4));
    bench.commands.use_photographer(app.clone());
    (seat, app)
}

fn tile(number: u32) -> Subject {
    Subject::Tile(TileNumber(number))
}

fn lasso(link: LinkId) -> Subject {
    Subject::Lasso(link)
}

#[tokio::test(start_paused = true)]
async fn an_agent_sees_the_tiles_of_its_project_and_its_own_terminal() {
    let bench = Bench::new();
    let (_seat, _app) = shown(&bench);
    let area = bench.served.picture();
    let cx = Bench::agent();
    let listed = area.tiles(&cx).await.expect("the app answers");
    let private: Vec<u32> = listed.iter().filter(|tile| tile.is_private).map(|tile| tile.tile.0).collect();
    assert_eq!(private, [2, 4, 5, 6]);
    for number in [1, 3] {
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
async fn an_agent_of_another_pc_hears_of_its_projects_tiles_alone() {
    let bench = Bench::new();
    let (_seat, _app) = shown(&bench);
    bench.commands.actors().leave(sw_actors::Connection(Bench::agent().connection.0));
    let joining = sw_actors::Joining {
        name: "Claude@build",
        kind: sw_api::sw_api_types::ActorKind::Agent,
        face: sw_api::sw_api_types::Face::Mcp,
        client: None,
    };
    let own = (&joining, sw_actors::Tile::far(OWN.0));
    let connection = sw_actors::Connection(Bench::agent().connection.0);
    bench.commands.actors().join_named(connection, own, bench.commands.now()).expect("it joins");
    let listed = bench.served.picture().tiles(&Bench::agent()).await.expect("the app answers");
    assert_eq!(listed.iter().map(|tile| tile.tile.0).collect::<Vec<_>>(), [1, 3, 4, 6, 7]);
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
    let (_seat, _app) = shown(&bench);
    let save = |path: String| {
        let served = bench.served.clone();
        tokio::spawn(async move {
            let path = MaxLen::new(path).expect("short");
            served.picture().save(&Bench::agent(), tile(1), FULL, path).await
        })
    };
    let first = save("shots/peak.png".to_owned());
    bench.approve_next().await;
    first.await.expect("the call runs").expect("written");
    let again = save("shots/peak.png".to_owned());
    bench.approve_next().await;
    assert_eq!(refused(again.await.expect("the call runs")), Some(PictureError::NotWritten), "it is there already");
    let outside = save(bench.root.path().join("../peak.png").display().to_string());
    bench.approve_next().await;
    assert_eq!(refused(outside.await.expect("the call runs")), Some(PictureError::PathRefused));
    let hidden = save(".kept/peak.png".to_owned());
    bench.approve_next().await;
    let hidden = hidden.await.expect("the call runs");
    assert!(
        matches!(hidden, Err(wire_weaver::call::CallError::Common(_))),
        "no part begins with a dot: {hidden:?}"
    );
}

/// Gives the agent in `to` a lasso whose picture has `length` bytes.
fn given(bench: &Bench, to: TileId, length: usize) -> LinkId {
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
    bench.commands.give_lasso((session, to), Arc::new(picture)).expect("the agent runs")
}

#[tokio::test(start_paused = true)]
async fn a_lasso_goes_to_one_agent_with_a_line_on_its_prompt() {
    let bench = Bench::new();
    let told = Arc::new(Told::default());
    let _own = seated(&bench, OWN, told.clone());
    let _other = seated(&bench, OTHER, Arc::default());
    let link = given(&bench, OWN, 4);
    assert_eq!(
        *told.0.lock().expect("no test panicked"),
        ["[sw:1 lasso on Timeline: ch 1, ch 2 and 3 other lanes, 12 to 13 ms]"],
        "no Enter"
    );
    let cx = Bench::agent();
    let area = bench.served.picture();
    assert_eq!(area.take(&cx, lasso(link), FULL).await.expect("its own").png.len(), 4);
    let linked = bench.served.view().linked(&cx, link).await.expect("made");
    assert!(matches!(linked.target, TargetOwned::Lasso(_)));
    assert_eq!(linked.lasso.expect("what lay under it").title.as_str(), "Timeline");

    let others = given(&bench, OTHER, 4);
    assert_eq!(refused(area.take(&cx, lasso(others), FULL).await), Some(PictureError::NotYourLasso));
    let linked = bench.served.view().linked(&cx, others).await.expect("made");
    assert_eq!(linked.lasso, None, "what lay under another agent's lasso is not told either");
    assert!(area.take(&Bench::person(), lasso(others), FULL).await.is_ok());
}

#[tokio::test(start_paused = true)]
async fn the_oldest_lassos_go() {
    let bench = Bench::new();
    let _own = seated(&bench, OWN, Arc::default());
    let session = bench.commands.focused();
    let links: Vec<LinkId> = (0..=LASSOS_MAX).map(|_| given(&bench, OWN, 4)).collect();
    let kept = |links: &[LinkId]| links.iter().filter(|link| bench.commands.keeps_lasso(session, **link)).count();
    assert_eq!((kept(&links), kept(&links[..1])), (LASSOS_MAX, 0));
    let gone = bench.served.picture().take(&Bench::agent(), lasso(links[0]), FULL).await;
    assert_eq!(refused(gone), Some(PictureError::Gone));

    let big: Vec<LinkId> = (0..=LASSO_BYTES_MAX / PICTURE_BYTES_MAX).map(|_| given(&bench, OWN, PICTURE_BYTES_MAX)).collect();
    assert_eq!(kept(&big), LASSO_BYTES_MAX / PICTURE_BYTES_MAX);
    bench.commands.drop_lasso(session, big[big.len() - 1]);
    assert!(!bench.commands.keeps_lasso(session, big[big.len() - 1]));
}

/// The lane of `track` over `span`, a small one.
fn lane(track: TrackId, span: Option<TimeRange>) -> LanePicture {
    LanePicture { track, span, width: 800, height: 240 }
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
    area.take(&Bench::agent(), Subject::Lane(lane(track, span)), FULL).await.expect("drawn");
    let wanted = app.wanted().pop().expect("the picture");
    assert_eq!(wanted.view, Framed::Lane(lane(track, span)));
    assert_eq!(
        (wanted.session, wanted.connection.0),
        (bench.commands.focused(), AGENT.0),
        "read as the agent reads it"
    );

    let channel = SeriesChannel { run, track, channel: 0 };
    let pair = TrackPair { x: channel, y: channel };
    let xy = XyPicture { pair, at: Some(at(1)), width: 400, height: 400 };
    area.take(&Bench::agent(), Subject::Xy(xy), FULL).await.expect("drawn");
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
    assert_eq!(refused(area.take(&cx, Subject::Lane(lane(unknown, None)), FULL).await), refusal);
    let channel = |track| SeriesChannel { run, track, channel: 0 };
    let pair = TrackPair { x: channel(track), y: channel(unknown) };
    let xy = XyPicture { pair, at: None, width: 400, height: 400 };
    assert_eq!(refused(area.take(&cx, Subject::Xy(xy), FULL).await), refusal);

    let empty = Some(TimeRange { start: at(1), end: at(1) });
    let nothing = [
        lane(track, empty),
        LanePicture { width: 99, ..lane(track, None) },
        LanePicture { height: PICTURE_SIDE_MAX + 1, ..lane(track, None) },
    ];
    for lane in nothing {
        let refused = area.take(&cx, Subject::Lane(lane), FULL).await.expect_err("nothing to draw");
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
    let other = bench.served.session().demo(&person).await.expect("another project");
    assert_ne!(mine, other);
    let area = bench.served.picture();
    assert!(
        area.take(&Bench::agent(), Subject::Lane(lane(track, None)), FULL).await.is_ok(),
        "its own, behind the other"
    );
    assert_eq!(app.wanted().pop().expect("the picture").session, mine);
    let refusal = Some(PictureError::Lookup { lookup: LookupError::UnknownTrack });
    assert_eq!(
        refused(area.take(&person, Subject::Lane(lane(track, None)), FULL).await),
        refusal,
        "the person is in the other"
    );
}

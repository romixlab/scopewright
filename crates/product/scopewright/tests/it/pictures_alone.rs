//! Pictures drawn for a picture alone (AI-33) in the real app: a lane of each kind of the demo project over a span, and
//! an XY view with the playhead at a time, for an agent, while the person's views stay where they are.

use egui_kittest::Harness;
use futures_lite::future::block_on;
use sw_actors::{Connection, Joining};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{ActorKind, Face, RunId, SeriesChannel, SessionTime, TimeRange, TrackId, TrackPair};
use sw_api::sw_picture_api::{LanePicture, PictureOwned, PictureTheme, Pictures as _, SubjectOwned, TimelinePictureOwned, XyPicture};
use sw_api::sw_session_api::{JobStateOwned, Jobs as _, Session as _};
use wire_weaver::{CallContext, ConnectionId};
use ww_api::prelude::MaxLen;
use ww_si::{Nanos, Percent};

use crate::keep::{until, while_drawn};
use crate::settled::TestSession;
use crate::tabs::focused;
use crate::ui::{Settled, app_drawn};

type App = Harness<'static, Settled>;

/// The size asked for.
const SIZE: (u16, u16) = (800, 240);
/// What a PNG file starts with.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
/// A lane of each scene of the demo project (`sw_demo`): bits, a sound, a digital and an analog pin, a CAN bus.
const LANES: [&str; 5] = ["GPIO port", "Sound", "PWM X", "X out", "CAN"];
/// The connection of the agent.
const AGENT: u32 = 1;

/// The app on the demo project with its results computed, and an agent that works on it.
fn demo() -> (App, TestSession) {
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_drawn(session.clone());
    let local = CallContext::local();
    block_on(session.served().session().demo(&local, None)).expect("the demo opens");
    until(&mut h, "the demo in front", |h| focused(h, sw_timeline_ui::DEMO_NAME));
    until(&mut h, "its results computed", |_| {
        let jobs = block_on(session.served().session().jobs().list(&local)).expect("the jobs");
        jobs.iter().all(|job| job.state != JobStateOwned::Running)
    });
    let commands = session.commands();
    let joining = Joining {
        name: "claude-code",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    commands.actors().join(Connection(AGENT), &joining, commands.now()).expect("the agent joins");
    (h, session)
}

/// The agent's picture of `what`, the app drawing meanwhile.
fn taken(h: &mut App, session: &TestSession, what: SubjectOwned) -> PictureOwned {
    let cx = CallContext::local().with_connection(ConnectionId(AGENT));
    while_drawn(h, session.served().picture().take(&cx, what.clone(), Percent::new(100))).unwrap_or_else(|why| panic!("{what:?}: {why:?}"))
}

/// The lanes of the project in front that hold something: each track with a run on it and its name.
fn lanes(session: &TestSession) -> Vec<(TrackId, RunId, String)> {
    let captures = session.commands().captures();
    let store = captures.store();
    let lanes = store.all_layers().into_iter().filter_map(|(track, layers)| {
        let run = layers.first()?.run;
        let described = store.described(run).ok()?;
        let id = sw_capture::eventfull_store::describe::track_def_id;
        let label = described.tracks.values().find(|def| id(def) == track)?.label.clone();
        Some((track, run, label))
    });
    lanes.collect()
}

fn lane(track: TrackId, span: Option<TimeRange>) -> SubjectOwned {
    SubjectOwned::Lane(LanePicture { track, span, width: SIZE.0, height: SIZE.1, theme: None })
}

#[test]
fn an_agent_gets_every_lane_of_the_demo_project() {
    let (mut h, session) = demo();
    let lanes = lanes(&session);
    let names: Vec<_> = lanes.iter().map(|(_, _, name)| name.as_str()).collect();
    for name in LANES {
        assert!(names.contains(&name), "{name} is a lane of the demo: {names:?}");
    }
    for (track, _, name) in lanes {
        let picture = taken(&mut h, &session, lane(track, None));
        assert!(picture.png.starts_with(PNG), "{name}: a PNG");
        assert_eq!((picture.size.width, picture.size.height), (u32::from(SIZE.0), u32::from(SIZE.1)), "{name}");
        let [timeline] = &picture.about.timelines[..] else {
            panic!("{name}: one timeline")
        };
        let shown: Vec<_> = timeline.tracks.iter().flat_map(|seen| seen.track.iter()).map(|seen| seen.track).collect();
        assert_eq!(shown, [track], "{name}: its lane alone");
    }
}

#[test]
fn an_agent_gets_the_lanes_it_names_on_one_axis_in_the_colours_asked() {
    let (mut h, session) = demo();
    let named: Vec<TrackId> = lanes(&session)
        .into_iter()
        .filter(|(_, _, name)| ["X out", "Y out"].contains(&name.as_str()))
        .map(|(track, ..)| track)
        .collect();
    let timeline = |tracks: &[TrackId], theme| {
        let tracks = MaxLen::new(tracks.to_vec()).expect("few");
        SubjectOwned::Timeline(TimelinePictureOwned { tracks, span: None, width: 900, height: 600, theme })
    };
    let shown = |picture: &PictureOwned| -> std::collections::BTreeSet<TrackId> {
        let tracks = picture.about.timelines[0].tracks.iter();
        tracks.flat_map(|seen| seen.track.iter().map(|at| at.track)).collect()
    };
    let dark = taken(&mut h, &session, timeline(&named, Some(PictureTheme::Dark)));
    assert_eq!(shown(&dark), named.iter().copied().collect(), "these two and no other");
    let light = taken(&mut h, &session, timeline(&named, Some(PictureTheme::Light)));
    assert_eq!(shown(&light), shown(&dark));
    assert_ne!(light.png, dark.png, "each in its colours");
    let every = taken(&mut h, &session, timeline(&[], None));
    assert!(shown(&every).len() > named.len(), "every lane the height has room for: {:?}", shown(&every));
}

#[test]
fn an_agent_gets_a_lane_of_its_project_while_the_person_shows_another() {
    let (mut h, session) = demo();
    let (track, ..) = lanes(&session).into_iter().find(|(_, _, name)| name == "X out").expect("a filtered output");
    let name = MaxLen::new("another".to_owned()).expect("short");
    block_on(session.served().session().new(&CallContext::local(), name)).expect("room for one more");
    until(&mut h, "the other project in front", |h| focused(h, "another"));
    let picture = taken(&mut h, &session, lane(track, None));
    let shown: Vec<_> = picture.about.timelines[0]
        .tracks
        .iter()
        .flat_map(|seen| seen.track.iter())
        .map(|seen| seen.track)
        .collect();
    assert_eq!(shown, [track], "of the project its calls go to");
}

#[test]
fn a_picture_of_another_time_leaves_the_person_s_views_where_they_are() {
    let (mut h, session) = demo();
    let (track, run, _) = lanes(&session).into_iter().find(|(_, _, name)| name == "X out").expect("a filtered output");
    let span = |picture: &PictureOwned| picture.about.timelines[0].range.expect("a span");
    let whole = span(&taken(&mut h, &session, lane(track, None)));
    let middle = whole.start.raw() + (whole.end.raw() - whole.start.raw()) / 2;
    let at = |ns| SessionTime::new(Nanos::new(ns));
    let asked = TimeRange { start: at(middle), end: at(middle + 100_000_000) };
    let is_drawn = |h: &Harness<'static, Settled>| !crate::keep::texts(h).contains("Drawing the path");
    until(&mut h, "the demo's curve drawn", is_drawn);
    let before = crate::keep::texts(&h);
    let part = taken(&mut h, &session, lane(track, Some(asked)));
    assert_eq!(span(&part), asked, "the span asked");
    h.run_steps(2);
    until(&mut h, "the curve drawn again, where it was", is_drawn);
    assert_eq!(crate::keep::texts(&h), before, "the window shows what it did");

    let (other, ..) = lanes(&session).into_iter().find(|(_, _, name)| name == "Y out").expect("the other output");
    let channel = |track| SeriesChannel { run, track, channel: 0 };
    let pair = TrackPair { x: channel(track), y: channel(other) };
    let xy = |at| SubjectOwned::Xy(XyPicture { pair, at, width: 400, height: 400, theme: None });
    let [none, early, late] = [None, Some(at(middle)), Some(at(middle + 300_000_000))].map(|at| taken(&mut h, &session, xy(at)));
    assert!(none.png.starts_with(PNG));
    assert_ne!(none.png, early.png, "the playhead is on the path");
    assert_ne!(early.png, late.png, "and moves with the time asked");
}

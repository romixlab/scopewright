//! A recorded camera in the app: its lane's menu opens the Camera view (CAM-2), and no picture, film or area an agent gets has a
//! pixel of it before the person let that agent see frames (CAM-3). The camera and its decoder are made up: its pictures are
//! one colour that nothing else in the app has.

use egui::Color32;
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::{block_on, yield_now, zip};
use std::sync::Arc;
use sw_actors::{Connection, Joining};
use sw_api::Scopewright as _;
use sw_api::sw_actors_api::{Actors as _, ApprovalFilter};
use sw_api::sw_api_types::{ActorKind, AnswerOwned, BlankedWhy, CursorId, Face, SessionTime, TileNumber, TrackRef, WidgetSourceOwned};
use sw_api::sw_camera_api::{Camera as _, CameraFrame};
use sw_api::sw_picture_api::{LanePicture, PictureOwned, Pictures as _, SubjectOwned};
use sw_api::sw_view_api::View as _;
use sw_camera::fixtures::{Camera, FRAME};
use sw_camera::{FramePicture, Pictures};
use wire_weaver::{CallContext, ConnectionId};
use ww_si::{Nanos, Percent};

use crate::keep::{until, while_drawn};
use crate::lasso::{app, give};
use crate::project_layout::on_files;
use crate::settled::TestSession;
use crate::ui::app_on;
use crate::video_live::{App, HOW, film_as, go_on, open, part, part_of, pictures, stop};
use crate::ways_in::open_lane_menu;

/// What the camera sees: a colour of its own.
pub(crate) const PINK: Color32 = Color32::from_rgb(230, 20, 200);
/// The least of a picture that it fills where it shows.
const SEEN: f64 = 0.05;
/// The entry of the menu of a camera's lane.
const ENTRY: &str = "Camera view\u{2026}";
/// What the view calls the picture of the frame that [viewed] goes to.
const PICTURE: &str = "Picture of frame 4";
/// The connection of the agent.
pub(crate) const AGENT: u32 = 1;

/// A decoder whose every picture is [PINK].
struct Pink;

impl Pictures for Pink {
    fn picture(&self, _track: TrackRef, _frame: &CameraFrame) -> Option<FramePicture> {
        FramePicture::new([320, 240], PINK.to_array().repeat(320 * 240).into())
    }
}

/// A camera in the project in front of `session`, its pictures decoded.
pub(crate) fn recorded(session: &TestSession) -> TrackRef {
    session.commands().camera_pictures().set(Arc::new(Pink));
    Camera::of_frames(30).record(&session.commands().captures(), 1)
}

/// The Camera view of the camera `track`, open with its fourth frame at the playhead; its tile.
fn viewed(h: &mut App, session: &TestSession, track: TrackRef) -> TileNumber {
    let kind = sw_panels::widget_kind(sw_camera_ui::CAMERA_VIEW).expect("the app links it");
    let tile = open(h, session, (kind.spawn)(Some(&WidgetSourceOwned::Track(track))));
    let (person, served) = (CallContext::local(), session.served());
    let at = SessionTime::new(Nanos::new(3 * FRAME.0 + 5));
    block_on(served.view().set_cursor(&person, CursorId::Playhead, Some(at))).expect("the person moves it");
    block_on(served.camera().jump(&person, track)).expect("a frame is there");
    until(h, "the picture of the frame", |h| h.query_by_label(PICTURE).is_some());
    h.run_steps(4);
    tile
}

/// An agent joins `session`; its calls.
pub(crate) fn agent(session: &TestSession) -> CallContext {
    let commands = session.commands();
    let joining = Joining {
        name: "claude-code",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    commands.actors().join(Connection(AGENT), &joining, commands.now()).expect("the agent joins");
    CallContext::local().with_connection(ConnectionId(AGENT))
}

/// The agent `cx` asks to see frames, and the person says yes.
pub(crate) fn allowed(session: &TestSession, cx: &CallContext) {
    let served = session.served();
    let answers = async {
        loop {
            let filter = ApprovalFilter { actor: None, pending: true };
            let pending = served.actors().approvals(&CallContext::local(), filter).await.expect("readable");
            if let Some(asked) = pending.first() {
                assert_eq!(asked.path.as_str(), "camera.see_frames");
                return served.actors().answer(&CallContext::local(), asked.id, AnswerOwned::Once).await;
            }
            yield_now().await;
        }
    };
    let (seen, answered) = block_on(zip(served.camera().see_frames(cx), answers));
    answered.expect("the person answers");
    seen.expect("the agent sees frames now");
}

/// The picture of `what` for the caller of `cx`, and the part of it that shows the camera.
pub(crate) fn taken(h: &mut App, session: &TestSession, (cx, what): (&CallContext, SubjectOwned)) -> (PictureOwned, f64) {
    let served = session.served();
    let picture =
        while_drawn(h, served.picture().take(cx, what.clone(), Percent::new(100))).unwrap_or_else(|why| panic!("{what:?}: {why:?}"));
    let image = eframe::icon_data::from_png_bytes(&picture.png).expect("a PNG file");
    let pink = part_of(&image.rgba, PINK);
    (picture, pink)
}

/// Whether `picture` says that a camera is blank on it.
pub(crate) fn is_blanked(picture: &PictureOwned) -> bool {
    picture.about.blanked.iter().any(|blanked| blanked.why == BlankedWhy::Camera)
}

#[test]
fn the_menu_of_a_camera_s_lane_opens_its_view() {
    let session = TestSession::new("roman", [1; 16]);
    recorded(&session);
    let mut h = app_on(session);
    open_lane_menu(&mut h, ENTRY);
    h.get_by_label(ENTRY).click();
    until(&mut h, "the Camera view", |h| h.query_by_label("Frame forward").is_some());
}

#[test]
fn a_picture_of_an_agent_has_no_pixel_of_a_camera_until_it_is_allowed() {
    let session = TestSession::new("roman", [1; 16]);
    let track = recorded(&session);
    let mut h = app_on(session.clone());
    let tile = viewed(&mut h, &session, track);
    let (person, agent) = (CallContext::local(), agent(&session));
    let what = SubjectOwned::Tile(tile);
    let (_, pink) = taken(&mut h, &session, (&person, what.clone()));
    assert!(pink > SEEN, "the person sees the camera: {pink}");

    let (picture, pink) = taken(&mut h, &session, (&agent, what.clone()));
    assert_eq!(pink, 0.0, "no pixel of it");
    assert!(is_blanked(&picture), "and the agent is told why: {:?}", picture.about.blanked);

    allowed(&session, &agent);
    let (picture, pink) = taken(&mut h, &session, (&agent, what));
    assert!(pink > SEEN, "the agent sees it once allowed: {pink}");
    assert!(!is_blanked(&picture), "{:?}", picture.about.blanked);
}

#[test]
fn the_lane_of_a_camera_is_blank_for_an_agent_too() {
    let session = TestSession::new("roman", [1; 16]);
    let track = recorded(&session);
    let mut h = crate::ui::app_drawn(session.clone());
    let agent = agent(&session);
    let lane = SubjectOwned::Lane(LanePicture {
        track: track.track,
        span: None,
        width: 800,
        height: 240,
        theme: None,
    });
    let (picture, _) = taken(&mut h, &session, (&agent, lane.clone()));
    assert!(is_blanked(&picture), "{:?}", picture.about.blanked);
    allowed(&session, &agent);
    let (picture, _) = taken(&mut h, &session, (&agent, lane));
    assert!(!is_blanked(&picture), "{:?}", picture.about.blanked);
}

#[test]
fn a_film_of_an_agent_has_no_picture_of_a_camera_until_it_is_allowed() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let session = on_files(folder.path());
    let track = recorded(&session);
    let mut h = app_on(session.clone());
    let tile = viewed(&mut h, &session, track);
    let agent = agent(&session);
    let mut most = || {
        let clip = film_as(&mut h, &session, &agent, (SubjectOwned::Tile(tile), HOW));
        go_on(&mut h, &session, clip, 3);
        stop(&mut h, &session, clip);
        let frames = pictures(&session, clip);
        assert!(!frames.is_empty(), "it has pictures");
        frames.iter().map(|frame| part(frame, PINK)).fold(0.0, f64::max)
    };
    assert_eq!(most(), 0.0, "not on one picture, the first one included");
    allowed(&session, &agent);
    assert!(most() > SEEN, "the agent films it once allowed");
}

#[test]
fn an_area_over_a_camera_is_given_to_an_agent_without_it() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (session, mut h) = app(folder.path(), 1);
    let track = recorded(&session);
    viewed(&mut h, &session, track);
    let over = h.get_by_label(PICTURE).rect().shrink(10.0);
    let (area, pixels) = give(&mut h, &session, (over, 0));
    assert_eq!(part_of(&pixels, PINK), 0.0, "no pixel of it: {area:?}");
    assert!(
        area.about.blanked.iter().any(|blanked| blanked.why == BlankedWhy::Camera),
        "{:?}",
        area.about.blanked
    );
}

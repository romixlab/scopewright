//! A robot drawn for an agent in the real app (FILE-36): a picture of it at a time, and a film whose frames are those pictures.

use egui_kittest::Harness;
use eventfull_export_video::Movie;
use futures_lite::future::block_on;
use std::fs::File;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{DataPathOwned, SessionTime, TimeRange};
use sw_api::sw_data_api::{Data as _, NewPartOwned, PartContentOwned};
use sw_api::sw_picture_api::video::{ClipEnd, ClipStateOwned, Rendering, SceneOwned, SceneSound, Speed, Videos as _};
use sw_api::sw_picture_api::{PictureOwned, Pictures as _, RobotPictureOwned, SubjectOwned};
use sw_api::sw_poses_api::Poses as _;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Count, Millis, Nanos, Percent};

use crate::camera::agent;
use crate::keep::while_drawn;
use crate::project_layout::on_files;
use crate::robot::turning;
use crate::settled::TestSession;
use crate::ui::{Settled, app_drawn};
use crate::video_render::{loss, within};

type App = Harness<'static, Settled>;

/// A foot with an arm on it that turns.
const ARM: &str = r#"<robot name="turner">
  <link name="foot"><visual><geometry><box size="0.1 0.1 0.05"/></geometry></visual></link>
  <link name="top"><visual><origin xyz="0.2 0 0.1"/><geometry><box size="0.4 0.1 0.1"/></geometry></visual></link>
  <joint name="turn" type="continuous"><parent link="foot"/><child link="top"/><axis xyz="0 0 1"/></joint>
</robot>
"#;
const FILE: &str = "files/models/turner/turner.urdf";
const SET: &str = r#"pose-set model="files/models/turner/turner.urdf" {
    joint turn track="base/angle" unit=deg
}
"#;
/// 10 frames a second, silent.
const HOW: Rendering = Rendering {
    rate: Count::new(10),
    speed: Speed::RECORDED,
    scale: Percent::new(100),
    sound: SceneSound::Silent,
};
/// How far the brightness of a frame may be from its picture's on average, of 255: what the encoder loses.
const LOSS_MAX: f64 = 3.0;

fn at(milliseconds: i64) -> SessionTime {
    SessionTime::new(Nanos::new(milliseconds * 1_000_000))
}

fn short<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text.to_owned()).expect("short")
}

/// Puts the robot into the project of `session`, turned by the track of [turning].
fn with_robot(session: &TestSession) {
    turning(session);
    let part = NewPartOwned {
        path: DataPathOwned(short(FILE)),
        at: Bytes::new(0),
        content: PartContentOwned::Bytes(MaxLen::new(ARM.as_bytes().to_vec()).expect("one part")),
        is_last: true,
        replace: false,
        whole: Some(Bytes::new(ARM.len() as u64)),
    };
    let (served, person) = (session.served(), CallContext::local());
    block_on(served.data().put_file(&person, part)).expect("put in");
    block_on(served.poses().write(&person, short("turner"), short(SET))).expect("a pose set");
}

/// The picture of the robot at `milliseconds` for the caller of `cx`.
fn taken(h: &mut App, session: &TestSession, (cx, milliseconds): (&CallContext, i64)) -> PictureOwned {
    let robot = RobotPictureOwned {
        set: short("turner"),
        at: Some(at(milliseconds)),
        width: 320,
        height: 240,
        theme: None,
    };
    let served = session.served();
    while_drawn(h, served.picture().take(cx, SubjectOwned::Robot(robot), Percent::new(100))).expect("a picture")
}

/// What `picture` says of the joint.
fn turned(picture: &PictureOwned) -> &str {
    let joint = picture
        .about
        .widgets
        .iter()
        .find(|seen| seen.kind.as_str() == "Joint" && seen.name.as_str() == "turn");
    joint.expect("the joint is told").value.as_str()
}

#[test]
fn an_agent_gets_the_robot_at_the_time_it_asks_for() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let session = on_files(folder.path());
    with_robot(&session);
    let mut h = app_drawn(session.clone());
    let agent = agent(&session);
    // the playhead of the window stands at 2 s
    for (milliseconds, wanted) in [(0, "0.0°"), (1_500, "10.0°"), (3_000, "30.0°")] {
        let picture = taken(&mut h, &session, (&agent, milliseconds));
        assert_eq!(turned(&picture), wanted, "at {milliseconds} ms");
        assert_eq!((picture.size.width, picture.size.height), (320, 240));
    }
}

#[test]
fn each_frame_of_a_film_is_the_picture_of_its_time() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let session = on_files(folder.path());
    with_robot(&session);
    let mut h = app_drawn(session.clone());
    let agent = agent(&session);
    let scene = SceneOwned::Robot {
        set: short("turner"),
        beside: None,
        span: TimeRange { start: at(500), end: at(3_500) },
        follows: None,
        width: 320,
        height: 240,
    };
    let served = session.served();
    let picture = served.picture();
    let rendered = while_drawn(&mut h, picture.video().render(&agent, scene, HOW)).expect("it is drawn");
    let info = loop {
        let info = while_drawn(&mut h, picture.video().wait(&agent, rendered.clip, Millis::new(60_000))).expect("the clip is there");
        if !matches!(info.state, ClipStateOwned::Rendering(_)) {
            break info;
        }
    };
    assert_eq!(info.state, ClipStateOwned::Ready(ClipEnd::Done));
    let file = block_on(picture.video().file(&agent, rendered.clip)).expect("its file");
    let mut movie = Movie::open(File::open(file.path.as_str()).expect("it is there")).expect("a whole film");
    // the arm stands at 0, 10, 20 and 30 degrees; ten frames of the film are a second, as thirty of `within` are
    let stills = [700, 1_700, 2_700, 3_300].map(|milliseconds| (milliseconds, taken(&mut h, &session, (&agent, milliseconds))));
    for (milliseconds, still) in &stills {
        let since = u64::try_from(milliseconds - 500).expect("after the start");
        let frame = movie.frame(within(since * 30 / 1_000)).expect("a frame");
        let own = loss(&frame, still);
        assert!(own < LOSS_MAX, "at {milliseconds} ms: {own}");
        for (other, picture) in stills.iter().filter(|(other, _)| other != milliseconds) {
            assert!(loss(&frame, picture) > own, "the frame at {milliseconds} ms is nearer to that at {other} ms");
        }
    }
}

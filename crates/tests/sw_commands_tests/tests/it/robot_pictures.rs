//! Pictures and films of a robot through the gate (FILE-36): an agent gets those of its own project, and nothing is drawn of another.

use crate::Bench;
use crate::moved::second_session;
use crate::pictures::shown;
use crate::poses::{at, crane};
use crate::session::{name, refused};
use crate::spectrogram::sound_named;
use crate::videos::{DRAWN, filmed};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{LookupError, TimeRange, TrackId};
use sw_commands::Framed;
use sw_picture_api::video::{SceneOwned, VideoError, Videos as _};
use sw_picture_api::{PictureError, Pictures as _, RobotPictureOwned, SubjectOwned};
use sw_session_api::{Jobs as _, Session as _};
use ww_si::Percent;

const FULL: Percent<u8> = Percent::new(100);

/// The robot of the pose set `set` at 13 s.
fn robot(set: &str) -> RobotPictureOwned {
    RobotPictureOwned {
        set: name(set),
        at: Some(at(13_000)),
        width: 640,
        height: 480,
        theme: None,
    }
}

/// Five seconds of the pose set `set`, with the lane `beside` below it.
fn scene(set: &str, beside: Option<TrackId>) -> SceneOwned {
    SceneOwned::Robot {
        set: name(set),
        beside,
        span: TimeRange { start: at(10_000), end: at(15_000) },
        follows: None,
        width: 640,
        height: 480,
    }
}

#[tokio::test(start_paused = true)]
async fn an_agent_gets_a_picture_of_a_robot_of_its_project_alone() {
    let bench = Bench::on_files();
    let (_seat, app) = shown(&bench);
    crane(&bench).await;
    let (area, cx) = (bench.served.picture(), Bench::agent());
    area.take(&cx, SubjectOwned::Robot(robot("crane")), FULL).await.expect("its own robot");
    let wanted = app.wanted().pop().expect("the app is asked");
    assert_eq!((wanted.session, wanted.view), (bench.commands.focused(), Framed::Robot(robot("crane"))));

    let asked = app.wanted().len();
    let unknown = area.take(&cx, SubjectOwned::Robot(robot("nobody")), FULL).await;
    assert_eq!(refused(unknown), Some(PictureError::NotDrawn));
    // the person opens another project, whose robots are not those of the first
    second_session(&bench).await;
    let foreign = area.take(&Bench::person(), SubjectOwned::Robot(robot("crane")), FULL).await;
    assert_eq!(refused(foreign), Some(PictureError::NotDrawn));
    assert_eq!(app.wanted().len(), asked, "nothing of either is drawn");
    area.take(&cx, SubjectOwned::Robot(robot("crane")), FULL).await.expect("its own, behind the other");
}

#[tokio::test(start_paused = true)]
async fn an_agent_films_a_robot_of_its_project_beside_a_lane_of_it() {
    let bench = Bench::on_files();
    let (_seat, films) = filmed(&bench);
    crane(&bench).await;
    let lane = bench.commands.recorded_from("base", "angle").expect("it was recorded").0;
    let picture = bench.served.picture();
    let (video, cx) = (picture.video(), Bench::agent());
    let drawn = video.render(&cx, scene("crane", Some(lane)), DRAWN).await.expect("it runs unasked");
    let drawing = films.drawing();
    let [wanted] = &drawing[..] else {
        panic!("one film, not {}", drawing.len())
    };
    assert_eq!((wanted.job, &wanted.scene), (drawn.job, &scene("crane", Some(lane))));

    let session = bench.served.session();
    let before = session.jobs().list(&cx).await.expect("the jobs");
    second_session(&bench).await;
    let foreign = sound_named(&bench, "foreign.wav").await.track;
    let nobody = refused(video.render(&cx, scene("nobody", None), DRAWN).await);
    assert_eq!(nobody, Some(VideoError::Picture { picture: PictureError::NotDrawn }));
    let lookup = LookupError::UnknownTrack;
    let beside = refused(video.render(&cx, scene("crane", Some(foreign)), DRAWN).await);
    assert_eq!(
        beside,
        Some(VideoError::Picture { picture: PictureError::Lookup { lookup } }),
        "a lane of another project"
    );
    let theirs = refused(video.render(&Bench::person(), scene("crane", None), DRAWN).await);
    assert_eq!(theirs, Some(VideoError::Picture { picture: PictureError::NotDrawn }), "a robot of another project");
    assert_eq!(session.jobs().list(&cx).await.expect("the jobs").len(), before.len(), "no job started");
}

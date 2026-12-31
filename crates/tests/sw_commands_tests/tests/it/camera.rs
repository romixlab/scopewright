//! `camera` through the gate (CAM-1, CAM-3): the frame at a time, the steps from frame to frame, a gap, and an agent's leave to
//! see frames. The camera is made up in memory; no test opens a real one.

use crate::Bench;
use crate::pictures::shown;
use crate::session::refused;
use sw_actors_api::Actors as _;
use sw_api::Scopewright as _;
use sw_api_types::{AnswerOwned, KeepsOwned, SessionTime, TileNumber, TrackRef, cut_text};
use sw_camera::fixtures::{Camera, FRAME};
use sw_camera_api::{Camera as _, CameraErrorOwned, FrameStep};
use sw_commands::CameraLeave;
use sw_picture_api::{Pictures as _, Subject};
use sw_view_api::{CursorId, View as _};
use ww_si::{Nanos, Percent};

/// Frames of the camera of a test.
const FRAMES: i64 = 40;
/// The frames that camera lost, counted from 0.
const LOST: std::ops::Range<i64> = 12..20;

fn at(ns: i64) -> SessionTime {
    SessionTime::new(Nanos::new(ns))
}

/// The middle of frame `number`, counted from 0, of a camera that began at 0.
fn middle(number: i64) -> SessionTime {
    at(number * FRAME.0 + FRAME.0 / 2)
}

/// A camera without the frames [LOST] in the project of `bench`.
fn recorded(bench: &Bench) -> TrackRef {
    Camera::of_frames(FRAMES).without(LOST).record(&bench.commands.captures(), 1)
}

/// The person puts the playhead of `bench` to `to`.
async fn put(bench: &Bench, to: SessionTime) {
    let view = bench.served.view();
    view.set_cursor(&Bench::person(), CursorId::Playhead, Some(to)).await.expect("the person moves it");
}

/// Places spread over the camera and a little past its end, the same in each run.
fn places() -> impl Iterator<Item = i64> {
    let length = (FRAMES + 2) * FRAME.0;
    let next = |last: &u64| Some(last.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407));
    let drawn = std::iter::successors(Some(7_u64), next).skip(1);
    drawn.take(100).map(move |drawn| i64::try_from(drawn >> 20).expect("44 bits") % length)
}

#[tokio::test(start_paused = true)]
async fn the_frame_at_the_playhead_is_told_at_a_hundred_places() {
    let bench = Bench::new();
    let track = recorded(&bench);
    let lost = LOST.end - LOST.start;
    for place in places() {
        put(&bench, at(place)).await;
        let seen = bench.served.camera().frame(&Bench::person(), track, None).await.expect("a camera");
        assert_eq!(seen.at, at(place));
        let number = place / FRAME.0;
        let is_missing = LOST.contains(&number) || number >= FRAMES;
        let Some(frame) = seen.frame else {
            assert!(is_missing, "frame {number} is there at {place}");
            continue;
        };
        assert!(!is_missing, "frame {number} was lost, yet one shows at {place}");
        let counted = number + 1 - if number >= LOST.end { lost } else { 0 };
        assert_eq!(i64::try_from(frame.number.get()).expect("small"), counted, "at {place}");
        assert_eq!((frame.start, frame.end), (at(number * FRAME.0), at((number + 1) * FRAME.0)));
    }
}

#[tokio::test(start_paused = true)]
async fn a_step_moves_the_playhead_a_frame_and_over_a_gap() {
    let bench = Bench::new();
    let track = recorded(&bench);
    let (camera, person) = (bench.served.camera(), Bench::person());
    put(&bench, middle(10)).await;
    let mut went = Vec::new();
    for way in [
        FrameStep::Forward,
        FrameStep::Forward,
        FrameStep::Forward,
        FrameStep::Back,
        FrameStep::Back,
    ] {
        let frame = camera.step(&person, track, way).await.expect("one further");
        assert_eq!(bench.commands.playhead(), Some(frame.start), "the playhead goes with it");
        went.push(frame.start.raw() / FRAME.0);
    }
    assert_eq!(went, [11, LOST.end, LOST.end + 1, LOST.end, 11], "the frames lost are stepped over");

    put(&bench, at(0)).await;
    let first = camera.step(&person, track, FrameStep::Back).await;
    assert_eq!(refused(first), Some(CameraErrorOwned::NoFrameFurther));
    put(&bench, middle(FRAMES - 1)).await;
    let last = camera.step(&person, track, FrameStep::Forward).await;
    assert_eq!(refused(last), Some(CameraErrorOwned::NoFrameFurther));
    assert_eq!(bench.commands.playhead(), Some(middle(FRAMES - 1)), "a refused step moves nothing");
}

#[tokio::test(start_paused = true)]
async fn a_jump_goes_to_the_start_of_the_frame_and_nowhere_in_a_gap() {
    let bench = Bench::new();
    let track = recorded(&bench);
    let (camera, person) = (bench.served.camera(), Bench::person());
    assert_eq!(refused(camera.jump(&person, track).await), Some(CameraErrorOwned::NoPlayhead));
    put(&bench, middle(5)).await;
    let frame = camera.jump(&person, track).await.expect("on a frame");
    assert_eq!((frame.start, bench.commands.playhead()), (at(5 * FRAME.0), Some(at(5 * FRAME.0))));

    put(&bench, middle(15)).await;
    assert_eq!(refused(camera.jump(&person, track).await), Some(CameraErrorOwned::NoFrameHere));
    assert_eq!(bench.commands.playhead(), Some(middle(15)), "it stays");
    let back = camera.step(&person, track, FrameStep::Back).await.expect("the frame before the gap");
    assert_eq!(back.start, at((LOST.start - 1) * FRAME.0));
}

#[tokio::test(start_paused = true)]
async fn an_agent_reads_when_frames_came_and_moves_nobody_who_does_not_follow_it() {
    let bench = Bench::new();
    let track = recorded(&bench);
    let (camera, agent) = (bench.served.camera(), Bench::agent());
    put(&bench, middle(3)).await;
    let seen = camera.frame(&agent, track, None).await.expect("nobody is asked");
    assert_eq!(seen.frame.map(|frame| frame.number.get()), Some(4));
    let step = camera.step(&agent, track, FrameStep::Forward).await;
    assert_eq!(refused(step), Some(CameraErrorOwned::NotFollowed));
    assert_eq!(bench.commands.playhead(), Some(middle(3)));

    bench
        .served
        .view()
        .follow(&Bench::person(), Bench::agent_id(), true)
        .await
        .expect("the person follows it");
    camera.step(&agent, track, FrameStep::Forward).await.expect("it leads");
    assert_eq!(bench.commands.playhead(), Some(at(4 * FRAME.0)));
}

/// The agent asks to see the frames, on a task of its own.
fn asks(bench: &Bench) -> tokio::task::JoinHandle<bool> {
    let served = bench.served.clone();
    tokio::spawn(async move { served.camera().see_frames(&Bench::agent()).await.is_ok() })
}

#[tokio::test(start_paused = true)]
async fn an_agent_sees_frames_once_the_person_said_yes_and_no_picture_before_shows_one() {
    let bench = Bench::new();
    let (_seat, app) = shown(&bench);
    recorded(&bench);
    let (camera, agent, pictures) = (bench.served.camera(), Bench::agent(), bench.served.picture());
    let (tile, full) = (Subject::Tile(TileNumber(1)), Percent::new(100));
    let leaves = || app.wanted().iter().map(|wanted| wanted.cameras).collect::<Vec<_>>();
    assert!(!camera.sees_frames(&agent).await.expect("a read"));
    assert!(camera.sees_frames(&Bench::person()).await.expect("a read"), "a person sees what they record");
    pictures.take(&agent, tile, full).await.expect("the app takes it");
    assert_eq!(leaves(), [CameraLeave::None], "the app is told to blank the cameras");

    for (nth, answer) in [AnswerOwned::Refuse { why: cut_text("not now") }, AnswerOwned::Once].into_iter().enumerate() {
        let call = asks(&bench);
        let asked = bench.pending().await.remove(0);
        assert_eq!(asked.path.as_str(), "camera.see_frames");
        assert!(
            matches!(asked.keeps, KeepsOwned::Not { .. }),
            "no yes is kept for later projects: {:?}",
            asked.keeps
        );
        bench.served.actors().answer(&Bench::person(), asked.id, answer).await.expect("the person answers");
        assert_eq!(call.await.expect("it ends"), nth == 1);
        assert_eq!(camera.sees_frames(&agent).await.expect("a read"), nth == 1);
    }
    assert!(asks(&bench).await.expect("it ends"), "once a project: nobody is asked again");

    pictures.take(&agent, tile, full).await.expect("the app takes it");
    pictures.take(&Bench::person(), tile, full).await.expect("the app takes it");
    let own = CameraLeave::Of(bench.commands.focused());
    assert_eq!(leaves(), [CameraLeave::None, own, CameraLeave::All]);
}

#[tokio::test(start_paused = true)]
async fn the_leave_is_for_the_project_it_was_asked_in() {
    let bench = Bench::new();
    let (camera, agent) = (bench.served.camera(), Bench::agent());
    let call = asks(&bench);
    bench.approve_next().await;
    assert!(call.await.expect("it ends"));
    assert!(camera.sees_frames(&agent).await.expect("a read"));
    crate::moved::second_session(&bench).await;
    bench.agent_to_front().await;
    assert!(!camera.sees_frames(&agent).await.expect("a read"), "another project is asked for anew");
}

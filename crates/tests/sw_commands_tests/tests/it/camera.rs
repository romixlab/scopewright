//! `camera` through the gate (CAM-1, CAM-3): the frame at a time, the steps from frame to frame, a gap, and an agent's leave to
//! see frames. The camera is made up in memory; no test opens a real one.

use crate::Bench;
use crate::pictures::shown;
use crate::session::refused;
use std::time::Duration;
use sw_actors_api::Actors as _;
use sw_analyses_api::{Analyses as _, AnalysisSettingsOwned, ProgrammedSettingsOwned};
use sw_api::Scopewright as _;
use sw_api::sw_data_api::{Data as _, DeriveWhatOwned, NewDerivedOwned};
use sw_api_types::{AnswerOwned, CursorId, DataPathOwned, KeepsOwned, SessionTime, TileNumber, TimeRange, TrackRef, cut_text};
use sw_camera::fixtures::{Camera, FRAME};
use sw_camera_api::{Camera as _, CameraErrorOwned, FrameStep};
use sw_capture_api::{Capture as _, Detail, ItemDetailOwned, ItemPlace, ItemQueryOwned};
use sw_commands::CameraLeave;
use sw_exports_api::{ExportWhatOwned, Exports as _, ItemsExport};
use sw_picture_api::{Pictures as _, SubjectOwned};
use sw_session_api::Session as _;
use sw_view_api::View as _;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::{Index, Nanos, Percent};

/// How long the same question of an agent is refused without asking the person, after they refused it once.
const REFUSED_FOR: Duration = Duration::from_secs(10);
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
    let (tile, full) = (SubjectOwned::Tile(TileNumber(1)), Percent::new(100));
    let leaves = || app.wanted().iter().map(|wanted| wanted.cameras).collect::<Vec<_>>();
    assert!(!camera.sees_frames(&agent).await.expect("a read"));
    assert!(camera.sees_frames(&Bench::person()).await.expect("a read"), "a person sees what they record");
    pictures.take(&agent, tile.clone(), full).await.expect("the app takes it");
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
        // the same question is refused unasked for 10 s after a refusal
        tokio::time::advance(REFUSED_FOR).await;
    }
    assert!(asks(&bench).await.expect("it ends"), "once a project: nobody is asked again");

    pictures.take(&agent, tile.clone(), full).await.expect("the app takes it");
    pictures.take(&Bench::person(), tile.clone(), full).await.expect("the app takes it");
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

/// The first item of `track`, as `cx` reads it.
async fn first(bench: &Bench, cx: &CallContext, track: TrackRef) -> ItemDetailOwned {
    let item = ItemPlace { track, at: at(0), nth: Index::new(0) };
    bench.served.capture().item(cx, item).await.expect("the frame is there")
}

/// Whether `reply` was refused for the leave to see frames that its caller lacks. Any other refusal of what the caller may do
/// fails the test, so that one that only reads differently is never taken for frames handed out.
fn is_hidden<T, E: core::fmt::Display>(way: &str, reply: Result<T, CallError<E>>) -> bool {
    let Err(error) = reply else { return false };
    let asks_for_leave = error.to_string().contains("camera.see_frames");
    let is_denied = matches!(error, CallError::Denied(_));
    assert_eq!(is_denied, asks_for_leave, "{way} is refused for another reason: {error}");
    is_denied
}

/// Which ways that hand `track` on refuse the caller of `cx` for its lack of the leave: the text of an export, its preview, a
/// table, a program.
async fn hidden(bench: &Bench, cx: &CallContext, track: TrackRef) -> [bool; 4] {
    let session = bench.served.session();
    let what = ExportWhatOwned::Items(ItemsExport { track, span: None });
    let text = session.exports().text(cx, what.clone(), MaxLen::default()).await;
    let preview = session.exports().preview(cx, what, crate::exports::id("csv"), MaxLen::default()).await;
    let table = NewDerivedOwned {
        path: DataPathOwned(cut_text("data/frames")),
        track,
        range: None,
        what: DeriveWhatOwned::Events { fields: MaxLen::default() },
        note: MaxLen::default(),
        replace: false,
    };
    let table = bench.served.data().derive(cx, table).await;
    // no such program is there: who may read the track hears that
    let program = AnalysisSettingsOwned::Program(ProgrammedSettingsOwned {
        program: cut_text("tech.vhrd.none"),
        pipeline: cut_text("none"),
        settings: MaxLen::default(),
    });
    let program = session.analyses().start(cx, track, None, program).await;
    assert!(program.is_err(), "there is no such program");
    [
        is_hidden("the text", text),
        is_hidden("the preview", preview),
        is_hidden("the table", table),
        is_hidden("the program", program),
    ]
}

#[tokio::test(start_paused = true)]
async fn no_way_of_the_api_gives_an_agent_a_frame_before_the_person_said_yes() {
    let bench = Bench::on_files();
    let track = recorded(&bench);
    let (person, agent) = (Bench::person(), Bench::agent());
    let own = first(&bench, &person, track).await;
    assert!(own.payload.contains(&0x5a), "the bytes of the frame");
    let kept = first(&bench, &agent, track).await;
    assert!(kept.payload.is_empty(), "no byte of it");
    assert_eq!((&kept.view, kept.payload_size), (&own.view, own.payload_size), "when it came and its size are told");
    assert_eq!(hidden(&bench, &agent, track).await, [true; 4]);
    assert_eq!(hidden(&bench, &person, track).await, [false; 4], "a person reads what they record");

    let call = asks(&bench);
    bench.approve_next().await;
    assert!(call.await.expect("it ends"));
    assert_eq!(first(&bench, &agent, track).await, own);
    assert_eq!(hidden(&bench, &agent, track).await, [false; 4]);
}

#[tokio::test(start_paused = true)]
async fn the_items_of_a_camera_are_told_without_their_bytes() {
    let bench = Bench::new();
    let track = recorded(&bench);
    let query = ItemQueryOwned {
        track,
        range: TimeRange { start: at(0), end: middle(FRAMES) },
        filter: crate::reads::unfiltered(),
        after: None,
        limit: 20,
        detail: Detail::Fields,
    };
    let page = bench.served.capture().items(&Bench::agent(), query).await.expect("nobody is asked");
    assert_eq!(page.items.len(), 20);
    let told = format!("{:?}", page.items).to_lowercase();
    assert!(!["5a5a", "5a 5a", "90, 90"].iter().any(|bytes| told.contains(bytes)), "{told}");
}

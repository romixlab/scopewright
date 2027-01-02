//! A made-up camera recorded beside a made-up device (CAM-4): the same moment in both, a disk that fills up, and a kill of the
//! app. No test opens a real camera.

use crate::camera_asks::{Eyes, camera_until, onto_tape, source, webcam};
use crate::record::{of_pw0, recorded, tracks};
use crate::strays::{killed, saved, strays};
use crate::{Bench, TokioTasks, WALL_ZERO};
use eventfull_camera_in::{Ask, CameraInput as _, CameraStream as _, FakeCamera, FakeInput, FourCc, read_picture};
use eventfull_core::Packet;
use eventfull_packets::packet_bytes;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use sw_api::Scopewright as _;
use sw_api_types::{RunId, SessionTime, SourceRefOwned, TapeRun, TrackRef};
use sw_camera_api::{Camera as _, CameraState};
use sw_camera_take::DELAY_MAX;
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture::{Captures, ClockPlace};
use sw_capture_api::Capture as _;
use sw_commands::{Commands, Limits, Tick};
use sw_reader::{ALL_TIME, TrackReader, TrackSource};
use sw_session_host::Clock;
use wire_weaver::call::BoxFuture;
use ww_api::prelude::DeserializeShrinkWrap as _;
use ww_si::prefix::Milli;
use ww_si::units::Ampere;
use ww_si::{Count, Fixed, Nanos};

const ID: &str = FakeCamera::WEBCAM_ID;
/// A frame time at 30 a second.
const FRAME: i64 = 33_333_333;
/// What the setting `data.keep_free` leaves on the disk as it comes.
const KEPT_FREE: u64 = 10 << 30;

/// The session clock as the test moves it, the same on every thread.
#[derive(Default)]
pub(crate) struct HandClock(AtomicI64);

impl HandClock {
    pub(crate) fn advance(&self, by: i64) {
        self.0.fetch_add(by, Ordering::SeqCst);
    }
}

impl Clock for HandClock {
    fn now(&self) -> SessionTime {
        SessionTime::new(Nanos::new(self.0.load(Ordering::SeqCst)))
    }

    fn wall_zero(&self) -> Tick {
        WALL_ZERO
    }

    fn sleep_until(&self, _at: SessionTime) -> BoxFuture<'static, ()> {
        // nothing of these tests waits for a time
        Box::pin(core::future::pending())
    }
}

/// A bench on files whose clock the test moves.
pub(crate) fn on_hand() -> (Bench, Arc<HandClock>) {
    let hand = Arc::new(HandClock::default());
    let clock = Arc::clone(&hand);
    let bench = Bench::made(move |actors, _tokio, root| {
        let folders = sw_paths::Folders::under(root.to_owned());
        Commands::on_files(actors, clock, Arc::new(TokioTasks), folders, [7; 16], Limits::default()).expect("an untitled project")
    });
    (bench, hand)
}

/// The lane of the camera in `captures`, in a run that is written or in one that is closed.
fn lane(captures: &Captures) -> TrackRef {
    let snapshot = captures.store().snapshot().expect("the store reads");
    let of_run = |run| {
        let described = captures.store().described(run).expect("described");
        let lane = described.tracks.values().find(|def| def.label == "Fake webcam").map(track_def_id);
        lane.map(|track| TrackRef { run, track })
    };
    snapshot
        .runs
        .keys()
        .chain(&snapshot.closed)
        .find_map(|run| of_run(*run))
        .expect("the camera has a lane")
}

/// Records the camera and the current of `pw0`.
async fn record_both(bench: &Bench) -> (SourceRefOwned, TapeRun) {
    let camera = source(bench, "Fake webcam").await;
    let mut both = of_pw0(&["plug.current"]).sources.expect("named").into_inner();
    both.push(camera.clone());
    let started = bench.served.capture().record(&Bench::person(), onto_tape(both)).await.expect("records");
    assert!(started.refused.is_empty(), "both open: {:?}", started.refused);
    (camera, started.at())
}

/// Lets `count` frames out, the clock with them, until the recording holds `after` of them.
async fn frames(bench: &Bench, hand: &HandClock, (eyes, camera): (&Eyes, &SourceRefOwned), (count, after): (u64, u64)) {
    hand.advance(FRAME * i64::try_from(count).expect("few"));
    eyes.input.release(ID, count);
    camera_until(bench, "the frames are written", camera, |camera| camera.frames.get() >= after).await;
}

fn milliamperes(current: i32) -> Fixed<Ampere, Milli, i32> {
    Fixed::new(current)
}

/// Where the clock of `run`, the time of day of the PC, sits on the session's clock, which the test moves.
fn place(captures: &Captures, run: RunId) -> Option<ClockPlace> {
    let store = captures.store();
    let described = store.described(run).expect("described");
    let mut places = described
        .clocks
        .values()
        .map(|clock| captures.placement().place(store.clock_names().name(run, clock.key())));
    places.next().expect("a clock")
}

/// When the first lit frame of the lane `at` starts, in session time.
fn first_lit(captures: &Captures, at: TrackRef, count: u64) -> i64 {
    let format = FakeInput::new([FakeCamera::webcam()])
        .open(ID, Ask::new(FourCc::MJPG, 1_920, 1_080, 30))
        .map(|stream| stream.info().format)
        .expect("opens");
    // as the app reads a run that is closed, of a project in memory too
    let source = TrackSource::Stored {
        run: at.run,
        held: Box::new(captures.store().read_relations(at.run).expect("held")),
    };
    let reader = TrackReader::open(&source, at.track, ClockPlace::SESSION, 0).expect("reads").expect("a track");
    let items: Vec<_> = reader.items(&ALL_TIME).expect("reads").map(|item| item.expect("reads")).collect();
    assert_eq!(items.len() as u64, count, "every frame is there");
    let lit = items.iter().find_map(|item| {
        let packet = Packet::from_ww_bytes(&item.payload).expect("a packet");
        let picture = read_picture(&format, packet_bytes(&packet).expect("padded")).expect("a picture");
        picture.lit.then_some(item.start.0)
    });
    lit.expect("the flash was seen") + place(captures, at.run).expect("its clock stands on the session's").zero().0
}

#[tokio::test]
async fn a_flash_lies_at_the_same_place_in_the_camera_and_in_the_converter() {
    const FLASH: u64 = 30;
    let (bench, hand) = on_hand();
    let start = FakeCamera::START.get();
    let on = u64::try_from(FRAME).expect("positive") * FLASH;
    let camera = webcam().with_flash(Nanos::new(start + on), Nanos::new(start + on + 200_000_000));
    let eyes = Eyes::of(&bench, [camera]);
    let (camera, tape) = record_both(&bench).await;
    for number in 1..=45 {
        if number == FLASH + 1 {
            // the light goes on now, before the next frame: the converter sees it at once
            bench.device.plug().measure(milliamperes(900));
            recorded(&bench, tape, 1).await;
        }
        frames(&bench, &hand, (&eyes, &camera), (1, number)).await;
    }
    bench.served.capture().stop(&Bench::person(), None).await.expect("stops");
    let measured = tracks(&bench, tape)
        .into_iter()
        .flatten()
        .map(|(at, _)| at)
        .next()
        .expect("the current was recorded");
    assert_eq!(measured, i64::try_from(on).expect("a second"));
    let late = first_lit(&bench.commands.captures(), lane(&bench.commands.captures()), 45) - measured;
    // a frame may begin just before the light and show it only in the next one
    assert!(
        (-FRAME..=DELAY_MAX.get() + FRAME).contains(&late),
        "the camera shows it {late} ns after the converter"
    );
}

#[tokio::test]
async fn a_full_disk_stops_the_camera_and_not_the_converter() {
    let (bench, hand) = on_hand();
    let eyes = Eyes::of(&bench, [webcam()]);
    // a project in memory takes no disk
    let kept = tempfile::tempdir().expect("a folder");
    saved(&bench, &kept.path().join("saved.wwt")).await;
    bench.commands.answer_disk_left(Count::new(KEPT_FREE));
    let (camera, tape) = record_both(&bench).await;
    frames(&bench, &hand, (&eyes, &camera), (10, 10)).await;
    bench.commands.answer_disk_left(Count::new(KEPT_FREE - 1));
    // the room is looked at each second of the frames
    hand.advance(40 * FRAME);
    eyes.input.release(ID, 40);
    camera_until(&bench, "the camera stops", &camera, |camera| camera.state == CameraState::Closed).await;
    let told = crate::camera_asks::cameras(&bench).await.remove(0);
    assert!(told.why.is_some(), "it says why: {told:?}");

    let now = bench.served.capture().recorded(&Bench::person()).await.expect("readable");
    let paths: Vec<&str> = now.iter().map(|source| source.path.as_str()).collect();
    assert_eq!(paths, ["plug.current"], "the signals go on");
    bench.device.plug().measure(milliamperes(300));
    recorded(&bench, tape, 1).await;
    let refused = bench.served.capture().record(&Bench::person(), onto_tape(vec![camera])).await;
    assert!(
        refused.is_err() || !refused.expect("answered").refused.is_empty(),
        "no camera begins on a full disk"
    );
}

#[tokio::test]
async fn a_kill_leaves_all_of_the_camera_but_the_last_seconds() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("saved.wwt");
    let (bench, hand) = on_hand();
    let eyes = Eyes::of(&bench, [webcam()]);
    saved(&bench, &file).await;
    let (camera, _) = record_both(&bench).await;
    // ten seconds, a frame at a time
    for number in 1..=300 {
        frames(&bench, &hand, (&eyes, &camera), (1, number)).await;
    }

    let again = killed(&file).await;
    let captures = again.commands.captures();
    let at = lane(&captures);
    let found = strays(&again).await;
    let stray = found.iter().find(|stray| stray.run == at.run).unwrap_or_else(|| panic!("it is offered: {found:?}"));
    assert_eq!(stray.name.as_str(), "Fake webcam", "its tape is named after the camera");
    assert!(stray.length.get() >= 7_000_000_000, "all but the last seconds of ten: {stray:?}");
    let from = stray.start.expect("its time is known");
    let place = SessionTime::new(Nanos::new(from.raw() + 7_000_000_000 - FRAME));
    let seen = again.served.camera().frame(&Bench::person(), at, Some(place)).await.expect("a camera");
    assert!(seen.frame.is_some(), "a frame near the seventh second");
}

/// A Stop that comes while what was asked for opens means that too: nothing begins another recording after it.
#[tokio::test]
async fn a_stop_while_a_camera_or_a_stream_opens_stops_that_too() {
    let (bench, _hand) = on_hand();
    let eyes = Eyes::of(&bench, [webcam()]);
    let camera = onto_tape(vec![source(&bench, "Fake webcam").await]);
    for joins in [camera, of_pw0(&["console[0].received"])] {
        crate::record::record(&bench, of_pw0(&["plug.current"])).await.expect("it records");
        let (capture, person) = (bench.served.capture(), Bench::person());
        // the record is asked for first, and waits before it opens anything
        let (joined, stopped) = tokio::join!(capture.record(&person, joins.clone()), capture.stop(&person, None));
        stopped.expect("it recorded");
        // a camera opens on a thread of its own: it was stopped before that or after it
        let now = capture.recorded(&person).await.expect("readable");
        assert!(now.is_empty(), "nothing records after the Stop: {now:?}, asked for {joins:?}: {joined:?}");
    }
    assert!(!eyes.input.is_open(ID), "the camera is off");
}

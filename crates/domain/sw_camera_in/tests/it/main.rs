//! The cameras of a PC previewed and recorded, each a made-up one: no test opens a real camera.

mod place;

use eventfull_camera_in::{FakeCamera, FakeInput, FakePace, FakeStep};
use place::{Kept, NotedPlace};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use sw_api_types::SourceRefOwned;
use sw_camera_api::{CameraErrorOwned, CameraInputOwned, CameraSetUp, CameraSize, CameraState};
use sw_camera_in::{Cameras, Counted, Leave, NO_ROOM, Room, Without};
use ww_si::{Count, Nanos};

const ID: &str = FakeCamera::WEBCAM_ID;

/// The cameras of a test, and what plugs and counts them.
struct Bench {
    cameras: Cameras,
    input: FakeInput,
    pc: Arc<Counted>,
}

impl Bench {
    fn of(camera: FakeCamera) -> Self {
        let input = FakeInput::new([camera]);
        let pc = Arc::new(Counted::new(input.clone()));
        let cameras = Cameras::default();
        cameras.use_instead(pc.clone());
        Self { cameras, input, pc }
    }

    fn now(&self) -> CameraInputOwned {
        let cameras = self.cameras.inputs(|_| CameraSetUp::default()).cameras.into_inner();
        cameras.into_iter().next().expect("one camera")
    }

    fn source(&self) -> SourceRefOwned {
        self.now().source
    }

    /// Waits until the camera stands so that `is_so`.
    fn until(&self, what: &str, is_so: impl Fn(&CameraInputOwned) -> bool) -> CameraInputOwned {
        // so many looks take minutes: only a fault ends them
        for _ in 0..60_000 {
            let now = self.now();
            if is_so(&now) {
                return now;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("{what}: {:?}", self.now());
    }

    fn record(&self, kept: &Arc<Kept>, room: Room) -> Result<sw_take::TakeStop, CameraErrorOwned> {
        let place = Box::new(NotedPlace::new(kept));
        self.cameras.record((Leave::of_a_person(), &self.source(), CameraSetUp::default()), (place, room))
    }
}

fn stepped() -> FakeCamera {
    FakeCamera::webcam().paced(FakePace::Stepped)
}

fn enough() -> Room {
    Arc::new(|| true)
}

fn refusal(error: CameraErrorOwned) -> String {
    match error {
        CameraErrorOwned::Refused { why } => why.into_inner(),
        other => panic!("another error: {other:?}"),
    }
}

#[test]
fn listing_the_cameras_opens_none() {
    let bench = Bench::of(stepped());
    let camera = bench.now();
    assert_eq!((camera.name.as_str(), camera.state), ("Fake webcam", CameraState::Closed));
    assert!(camera.offers.is_empty(), "nobody asked it yet: {:?}", camera.offers);
    assert_eq!(bench.cameras.as_inputs().len(), 1);
    assert_eq!(bench.pc.opens(), Count::new(0));
}

#[test]
fn a_preview_shows_the_newest_frame_and_its_end_closes_the_camera() {
    let bench = Bench::of(stepped());
    let source = bench.source();
    bench.cameras.preview(&Leave::of_a_person(), &source, CameraSetUp::default()).expect("it opens");
    let open = bench.now();
    assert_eq!((open.state, open.previews), (CameraState::Open, true));
    assert_eq!(open.format.map(|format| (format.width, format.height, format.rate)), Some((1_920, 1_080, 30_000)));
    bench.input.release(ID, 3);
    bench.until("no third frame", |_| {
        bench.cameras.picture(&source).is_some_and(|picture| picture.number.get() == 2)
    });
    assert_eq!(bench.cameras.open().len(), 1, "the bottom bar names it");
    bench.cameras.end_preview(&source).expect("it was open");
    bench.until("still open", |camera| camera.state == CameraState::Closed);
    assert!(!bench.input.is_open(ID));
    assert!(bench.cameras.picture(&source).is_none(), "no picture is kept");
}

#[test]
fn a_recording_joins_the_preview_and_the_camera_stays_open_for_the_other() {
    let bench = Bench::of(stepped());
    let (source, kept) = (bench.source(), Kept::new());
    bench.cameras.preview(&Leave::of_a_person(), &source, CameraSetUp::default()).expect("it opens");
    let opens = bench.pc.opens();
    let stop = bench.record(&kept, enough()).expect("it records");
    bench.until("not taken up", |camera| camera.state == CameraState::Recording);
    bench.input.release(ID, 5);
    bench.until("not five frames", |camera| camera.frames.get() == 5);
    assert_eq!(bench.pc.opens(), opens, "the open camera is used");
    stop.stop_within(Duration::from_secs(60));
    assert_eq!(kept.runs().len(), 1);
    let camera = bench.until("still recording", |camera| camera.state != CameraState::Recording);
    assert_eq!((camera.state, camera.previews), (CameraState::Open, true), "the preview goes on");
}

#[test]
fn frames_that_were_lost_are_counted() {
    let bench = Bench::of(stepped().with_step(3, FakeStep::Lose(Count::new(4))));
    let kept = Kept::new();
    let _stop = bench.record(&kept, enough()).expect("it records");
    bench.input.release(ID, 6);
    let camera = bench.until("not six frames", |camera| camera.frames.get() == 6);
    assert_eq!((camera.lost, camera.is_loss_unknown), (Count::new(4), false));
}

#[test]
fn an_unplugged_camera_goes_on_once_it_is_back() {
    let bench = Bench::of(stepped());
    let kept = Kept::new();
    let stop = bench.record(&kept, enough()).expect("it records");
    bench.input.release(ID, 3);
    bench.until("not three frames", |camera| camera.frames.get() == 3);
    bench.input.unplug(ID);
    let away = bench.until("not awaited", |camera| camera.state == CameraState::Waiting);
    assert_eq!(away.why.as_ref().map(|why| why.as_str()), Some("The camera was unplugged."));
    assert_eq!(kept.runs().len(), 1, "what came is on the tape");
    bench.input.plug(ID);
    bench.until("not back", |camera| camera.state == CameraState::Recording);
    bench.input.release(ID, 2);
    bench.until("not five frames", |camera| camera.frames.get() == 5);
    stop.stop_within(Duration::from_secs(60));
    assert_eq!(kept.runs().len(), 2);
}

#[test]
fn a_stop_ends_the_wait_for_an_unplugged_camera() {
    let bench = Bench::of(stepped());
    let kept = Kept::new();
    let stop = bench.record(&kept, enough()).expect("it records");
    bench.input.release(ID, 1);
    bench.until("no frame", |camera| camera.frames.get() == 1);
    bench.input.unplug(ID);
    bench.until("not awaited", |camera| camera.state == CameraState::Waiting);
    let opens = bench.pc.opens();
    stop.stop_within(Duration::from_secs(60));
    bench.input.plug(ID);
    bench.until("still open", |camera| camera.state == CameraState::Closed);
    assert_eq!(bench.pc.opens(), opens, "nobody opens it after the stop");
}

#[test]
fn a_full_disk_ends_the_recording_and_says_why() {
    let bench = Bench::of(stepped());
    let (kept, has_room) = (Kept::new(), Arc::new(AtomicBool::new(true)));
    let room = Arc::clone(&has_room);
    let _stop = bench.record(&kept, Arc::new(move || room.load(Ordering::SeqCst))).expect("it records");
    bench.input.release(ID, 10);
    bench.until("not ten frames", |camera| camera.frames.get() == 10);
    has_room.store(false, Ordering::SeqCst);
    // the room is looked at each second of the frames
    bench.input.release(ID, 40);
    let camera = bench.until("still open", |camera| camera.state == CameraState::Closed);
    assert_eq!(camera.why.as_ref().map(|why| why.as_str()), Some(NO_ROOM));
    assert_eq!((kept.runs().len(), kept.has_ended()), (1, true), "what came is kept");
    let refused = bench.record(&Kept::new(), Arc::new(|| false)).map(drop).expect_err("no room to begin with");
    assert_eq!(refusal(refused), NO_ROOM);
}

#[test]
fn dim_light_is_told_with_both_rates() {
    let bench = Bench::of(stepped().with_step(20, FakeStep::Darken));
    let _stop = bench.record(&Kept::new(), enough()).expect("it records");
    bench.input.release(ID, 80);
    // the light goes amid the first 30 frames measured, whose rate lies between the two: the last 30 are all in the dark
    let camera = bench.until("not all frames", |camera| camera.frames.get() == 80);
    assert!(camera.is_dark, "it says why it is slow");
    let slowed = camera.rate_now.expect("a measured rate");
    assert!((14_000..=16_000).contains(&slowed), "half of 30 a second: {slowed}");
    assert_eq!(camera.format.map(|format| format.rate), Some(30_000));
    assert!(camera.second.is_some_and(|second| second.get() > 0), "the size of a second is measured");
}

#[test]
fn a_camera_that_cannot_be_opened_says_what_to_do() {
    let busy = Bench::of(stepped().used_by(4_711, "firefox"));
    let camera = busy.now();
    assert_eq!(camera.state, CameraState::Busy);
    assert_eq!(camera.why.as_ref().map(|why| why.as_str()), Some("firefox uses this camera. Close it there first."));
    let refused = busy.cameras.preview(&Leave::of_a_person(), &camera.source, CameraSetUp::default());
    assert!(refusal(refused.expect_err("firefox has it")).starts_with("firefox"));
    assert_eq!(busy.pc.opens(), Count::new(0));

    let denied = Bench::of(stepped().denied());
    assert_eq!(denied.now().state, CameraState::NoAccess);
    assert!(denied.now().why.is_some());

    let crowded = Bench::of(stepped().crowded());
    let refused = crowded.record(&Kept::new(), enough()).map(drop).expect_err("the bus is full");
    assert!(refusal(refused).contains("another port"));
    crowded.until("left open", |camera| camera.state == CameraState::Closed);
}

#[test]
fn a_set_up_counts_as_the_camera_opens_and_does_not_change_while_it_is_open() {
    let bench = Bench::of(stepped());
    let source = bench.source();
    let set_up = CameraSetUp {
        size: Some(CameraSize { width: 1_280, height: 720 }),
        rate: Some(60_000),
        exposure: Some(Nanos::new(5_000_000)),
        keeps_rate: true,
    };
    bench.cameras.may_set_up(&source).expect("it is closed");
    bench.cameras.preview(&Leave::of_a_person(), &source, set_up).expect("it opens");
    let format = bench.now().format.expect("open");
    assert_eq!((format.width, format.height, format.rate), (1_280, 720, 60_000));
    bench.cameras.may_set_up(&source).expect_err("it is open");
}

#[test]
fn asking_for_the_sizes_leaves_the_camera_closed() {
    let bench = Bench::of(stepped());
    bench.cameras.ask_offers(&Leave::of_a_person(), &bench.source()).expect("it answers");
    let camera = bench.now();
    assert_eq!(camera.state, CameraState::Closed);
    let sizes: Vec<_> = camera.offers.iter().map(|offer| (offer.width, offer.height)).collect();
    assert_eq!(sizes, [(1_920, 1_080), (1_280, 720)], "raw sizes are left out");
    assert_eq!((camera.takes_exposure, camera.takes_rate_kept), (Some(true), Some(true)));
}

#[test]
fn a_pc_without_cameras_says_why() {
    let cameras = Cameras::default();
    cameras.use_instead(Arc::new(Without("Not on this system.")));
    let told = cameras.inputs(|_| CameraSetUp::default());
    assert_eq!(told.off.as_ref().map(|why| why.as_str()), Some("Not on this system."));
    assert!(told.cameras.is_empty());
}

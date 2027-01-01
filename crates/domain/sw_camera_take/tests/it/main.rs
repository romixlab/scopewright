//! The frames of a made-up camera on a run, at the time they came and with their losses marked. No test opens a real camera.

use eventfull_camera_in::{
    Ask, CameraInput as _, CameraStream as _, Captured, EventOwned, FakeCamera, FakeInput, FakeStep, FourCc, FrameMark, SourceOwned,
    read_picture,
};
use eventfull_packets::{TrackFile, packet_bytes};
use sw_api_types::TrackRef;
use sw_camera_take::{CameraTake, CameraTakeError, Finished, Onto, Shift, Tally};
use sw_capture::{Captures, Tick};
use sw_session_clock::SessionClock;
use ww_si::{Count, Nanos};
use ww_tape::TrackDefOwned;

/// The time of day as the camera starts.
const START: Tick = Tick(1_700_000_000_000_000_000);
/// A frame time at 30 a second.
const FRAME: i64 = 33_333_333;

fn captures() -> Captures {
    Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory")
}

/// A project file in `folder`: the packets of a run that is closed are read from one alone.
fn on_file(folder: &tempfile::TempDir) -> Captures {
    let file = folder.path().join("camera.wwt");
    Captures::open(&file, 1, SessionClock::new([1; 16], Tick(0))).expect("a new project file")
}

/// Records `frames` frames of `camera` into `captures`.
fn recorded(captures: &Captures, camera: FakeCamera, frames: u64) -> (Finished, Tally) {
    let input = FakeInput::new([camera]);
    let listed = input.cameras().expect("lists").remove(0).camera;
    let mut stream = input.open(&listed.id, Ask::new(FourCc::MJPG, 1_280, 720, 30)).expect("opens");
    let source = SourceOwned::new(listed, stream.info().clone(), stream.controls().to_vec(), "");
    stream.start().expect("starts");
    let (mut take, mut tally) = (None, Tally::default());
    while tally.frames.get() < frames {
        match stream.next(core::time::Duration::from_secs(1)).expect("streams").expect("something at once") {
            Captured::Frame { mark, bytes } => {
                let take: &mut CameraTake = take.get_or_insert_with(|| begun(captures, &source, &mark).expect("begins"));
                take.frame(&mark, bytes).expect("written");
                tally.frames = Count::new(tally.frames.get() + 1);
            }
            Captured::Event(event) => {
                let is_missing = tally.hear(&event);
                if let Some(take) = &mut take {
                    take.event(&event, is_missing).expect("written");
                }
            }
        }
    }
    let finished = take.expect("a frame came").finish().expect("closes");
    (finished.expect("it holds frames"), tally)
}

fn begun(captures: &Captures, source: &SourceOwned, mark: &FrameMark) -> Result<CameraTake, CameraTakeError> {
    let arrived = i64::try_from(mark.arrival.get() - FakeCamera::START.get()).expect("moments");
    let shift = Shift::of((START, FakeCamera::START), (Tick(START.0 + arrived), mark.arrival)).expect("sound numbers");
    let onto = Onto {
        captures,
        nonce: 1,
        clock: captures.file_clock(1),
        name: "Fake webcam",
        role: "camera-1",
    };
    CameraTake::begin(onto, source, (shift, mark))
}

/// The packet track of `finished`.
fn packets(captures: &Captures, finished: Finished) -> TrackDefOwned {
    let described = captures.store().described(finished.run).expect("described");
    let found = described.tracks.values().find(|def| def.label == "Fake webcam").cloned();
    found.expect("the lane of the camera")
}

#[test]
fn every_frame_stands_at_its_time_with_the_bytes_the_camera_sent() {
    let folder = tempfile::tempdir().expect("a folder");
    let captures = on_file(&folder);
    let (finished, tally) = recorded(&captures, FakeCamera::webcam(), 90);
    assert_eq!((tally.frames, tally.lost), (Count::new(90), Count::new(0)));
    let def = packets(&captures, finished);
    let track = sw_capture::eventfull_store::describe::track_def_id(&def);
    let mut file = TrackFile::open(captures.store(), finished.run, track).expect("opens");
    assert_eq!(file.items(), 90);
    let format = FakeInput::new([FakeCamera::webcam()])
        .open(FakeCamera::WEBCAM_ID, Ask::new(FourCc::MJPG, 1_280, 720, 30))
        .map(|stream| stream.info().format)
        .expect("opens");
    for number in 0..90_u32 {
        let item = file.item(u64::from(number)).expect("reads").expect("held");
        assert!(
            (item.start - START.0 - i64::from(number) * FRAME).abs() <= 1_000,
            "frame {number} at {}",
            item.start
        );
        let packet = item.packet().expect("a packet");
        assert!(packet.keyframe, "each JPEG stands alone");
        let picture = read_picture(&format, packet_bytes(&packet).expect("padded")).expect("the picture of the fake");
        assert_eq!(picture.counter.get(), number);
    }
}

#[test]
fn a_flash_lies_within_the_delay_of_the_camera() {
    let folder = tempfile::tempdir().expect("a folder");
    let captures = on_file(&folder);
    let start = FakeCamera::START.get();
    let (on, off) = (1_000_000_000, 1_200_000_000);
    let camera = FakeCamera::webcam().with_flash(Nanos::new(start + on), Nanos::new(start + off));
    let (finished, _) = recorded(&captures, camera, 60);
    let def = packets(&captures, finished);
    let track = sw_capture::eventfull_store::describe::track_def_id(&def);
    let mut file = TrackFile::open(captures.store(), finished.run, track).expect("opens");
    let format = FakeInput::new([FakeCamera::webcam()])
        .open(FakeCamera::WEBCAM_ID, Ask::new(FourCc::MJPG, 1_280, 720, 30))
        .map(|stream| stream.info().format)
        .expect("opens");
    let lit = (0..60).find_map(|number| {
        let item = file.item(number).expect("reads").expect("held");
        let packet = item.packet().expect("a packet");
        let picture = read_picture(&format, packet_bytes(&packet).expect("padded")).expect("a picture");
        picture.lit.then_some(item.start)
    });
    let late = lit.expect("the flash was seen") - START.0 - i64::try_from(on).expect("a second");
    assert!((0..=sw_camera_take::DELAY_MAX.get() + FRAME).contains(&late), "{late} ns after the flash");
}

#[test]
fn lost_frames_are_a_gap_with_their_count() {
    let captures = captures();
    let camera = FakeCamera::webcam().with_step(10, FakeStep::Lose(Count::new(5)));
    let (finished, tally) = recorded(&captures, camera, 20);
    assert_eq!((tally.lost, tally.is_loss_unknown), (Count::new(5), false));
    let def = packets(&captures, finished);
    let track = sw_capture::eventfull_store::describe::track_def_id(&def);
    let gaps = captures.store().gaps(finished.run, track);
    assert_eq!(gaps.len(), 1, "{gaps:?}");
    assert!(gaps[0].end().0 - gaps[0].start().0 >= 4 * FRAME, "five frame times without one: {gaps:?}");
}

#[test]
fn the_track_is_a_camera_and_the_only_lane_of_its_run() {
    let captures = captures();
    let (finished, _) = recorded(&captures, FakeCamera::webcam(), 5);
    let def = packets(&captures, finished);
    let track = sw_capture::eventfull_store::describe::track_def_id(&def);
    let of = |track| TrackRef { run: finished.run, track };
    assert!(sw_camera::is_camera(captures.store(), of(track)).expect("reads"));
    let described = captures.store().described(finished.run).expect("described");
    let labels: Vec<&str> = described.tracks.values().map(|def| def.label.as_str()).collect();
    for beside in ["Fake webcam.frames", "Fake webcam.events", "Fake webcam.keys"] {
        assert!(labels.contains(&beside), "{beside} in {labels:?}");
    }
    assert_eq!(finished.span.start(), START);
}

#[test]
fn a_loss_that_nobody_counted_is_told_as_that() {
    let mut tally = Tally::default();
    assert!(tally.hear(&EventOwned::Lost { at: ww_si::exact_units::Index::new(3), frames: None }));
    assert_eq!((tally.lost, tally.is_loss_unknown), (Count::new(0), true));
    assert!(!tally.hear(&EventOwned::Started { at: Nanos::new(1) }));
}

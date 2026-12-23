//! The loop's director stepped as the timeline steps it: a scene's store while it shows, none at rest, a new one each
//! time round.

use std::path::Path;
use std::sync::LazyLock;
use sw_capture::TickSpan;
use sw_demo::{Camera, Director, FILTERS, HEAT_MAP_LABEL, LOOP, LaneKind, STEP_MAX};
use ww_si::Micros;
use ww_snapshots::Resolver;

/// The snapshots a build of this workspace sees, from its `Cargo.lock` only: `exact_units`' for a CAN frame's fields.
static SNAPSHOTS: LazyLock<Resolver> = LazyLock::new(|| Resolver::offline(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")));

/// A frame of the timeline at 60 frames a second.
const FRAME: Micros<u32> = Micros::new(16_667);

/// Steps `director` frame by frame until its loop time reaches `at`.
fn step_to(director: &mut Director, at: Micros<u32>) {
    while director.at() < at {
        director.advance(FRAME).expect("the demo writes its scene");
    }
}

/// Whether the store of the scene shown holds a run with a track, being written or closed.
fn holds_a_track(director: &Director) -> bool {
    let Some(captures) = director.captures() else { return false };
    let store = captures.store();
    let written = store.snapshot().expect("a snapshot").runs.values().any(|run| !run.tracks.is_empty());
    let closed = store.project().state().runs.values().any(|run| !run.tracks.is_empty());
    written || closed
}

#[test]
fn the_bits_scene_records_then_fits_the_word_then_rests() {
    let mut director = Director::new(Some(&SNAPSHOTS));
    director.advance(FRAME).expect("the first step");
    assert!(holds_a_track(&director), "the GPIO track is there from the first step");
    assert_eq!(director.camera(), Camera::Follow, "the view follows while the word records");
    step_to(&mut director, Micros::new(3_000_000));
    assert_eq!(director.camera(), Camera::Follow, "still recording at 3 s");
    step_to(&mut director, Micros::new(6_200_000));
    let Camera::Fit(span) = director.camera() else {
        panic!("the whole word is written by 6.2 s")
    };
    assert_eq!(span.end().0, 3_072_832 * 2_000, "the fit spans the word's samples, 2 µs each");
    step_to(&mut director, Micros::new(10_000_000));
    let Camera::Show(diving) = director.camera() else {
        panic!("scene 2 moves the view itself")
    };
    assert!(diving.end().0 - diving.start().0 < span.end().0, "it dives in from the whole word");
    assert!(director.mark().is_some(), "the column it dives into is marked");
    step_to(&mut director, Micros::new(17_050_000));
    assert_eq!(director.begun(), 2, "scene 3 begins in a store of its own");
}

/// Once the word is written the scene's run ends with it: the scene's time goes on, and a lane that held the last
/// sample up to that time drew the top row's last high level past the word.
#[test]
fn the_bits_scenes_run_ends_with_the_word_while_the_scene_goes_on() {
    let mut director = Director::new(Some(&SNAPSHOTS));
    step_to(&mut director, Micros::new(3_000_000));
    assert_eq!(director.run_end(), director.now(), "while the word records, the run reaches the scene's time");
    step_to(&mut director, Micros::new(8_000_000));
    assert_eq!(director.run_end().0, 3_072_832 * 2_000, "the run ends with the word's samples, 2 µs each");
    assert!(director.now() > director.run_end(), "the scene's time goes on past the word");
}

#[test]
fn the_sound_scene_records_then_paints_its_spectrogram_then_rests() {
    let mut director = Director::new(Some(&SNAPSHOTS));
    step_to(&mut director, Micros::new(17_050_000));
    let lanes = director.lanes();
    assert_eq!(lanes.iter().map(|lane| lane.kind).collect::<Vec<_>>(), [LaneKind::Sound], "the sound alone records");
    assert_eq!(director.camera(), Camera::Follow, "the view follows while the sound records");
    step_to(&mut director, Micros::new(23_100_000));
    let Camera::Fit(span) = director.camera() else {
        panic!("the whole sound is recorded by 23.1 s")
    };
    assert_eq!(span.end().0, 6_000_000_000, "the fit spans the 6 s of sound");
    let kinds = director.lanes().iter().map(|lane| lane.kind).collect::<Vec<_>>();
    assert_eq!(kinds, [LaneKind::Sound, LaneKind::Spectrogram], "the spectrogram's lane comes under the sound");
    step_to(&mut director, Micros::new(25_100_000));
    let heat = director.lanes()[1].track;
    let captures = director.captures().expect("the scene's store");
    let store = captures.store();
    let layer = store.layers(heat).into_iter().next().expect("the spectrogram shows over its track");
    let held = store.read_run(layer.run).expect("its run reads");
    let steps = held.chain_of(heat).grid_index(heat).map_or(0, |index| index.items().end);
    assert_eq!(steps, 278, "the spectrogram is written whole by 25.1 s: a step a frame of the 6 s");
    step_to(&mut director, Micros::new(29_050_000));
    assert_eq!(director.begun(), 3, "scene 4 begins in a store of its own");
}

#[test]
fn the_pwm_scene_records_its_four_lanes_then_zooms_into_the_carrier_then_rests() {
    let mut director = Director::new(Some(&SNAPSHOTS));
    step_to(&mut director, Micros::new(29_050_000));
    let kinds = director.lanes().iter().map(|lane| lane.kind).collect::<Vec<_>>();
    let each = [LaneKind::Pwm, LaneKind::Filtered];
    assert_eq!(kinds, [each, each].concat(), "each PWM with its filtered output under it");
    let xy = director.xy().expect("the filtered outputs drawn against each other");
    assert_eq!([xy.x, xy.y], [director.lanes()[1].track, director.lanes()[3].track]);
    assert!(xy.growing, "the pen draws");
    assert_eq!(director.camera(), Camera::Follow, "the view follows while the PWM records");
    step_to(&mut director, Micros::new(37_100_000));
    assert!(!director.xy().expect("still shown").growing, "the pen drew the whole path by 37.1 s");
    let Camera::Show(zooming) = director.camera() else {
        panic!("the view zooms into the PWM once it is recorded")
    };
    assert!(zooming.end().0 - zooming.start().0 < 8_000_000_000, "it zooms in from the whole 8 s");
    step_to(&mut director, Micros::new(40_000_000));
    let Camera::Show(periods) = director.camera() else {
        panic!("the view stays on the periods")
    };
    let shown = periods.end().0 - periods.start().0;
    assert!(
        (800_000..820_000).contains(&shown),
        "8 carrier periods of 100 µs and what the camera crept back: {shown}"
    );
    let captures = director.captures().expect("the scene's store");
    let held = captures.store().read_run(xy.run).expect("the run reads");
    let (timeline, _) = held.chain_of(xy.x).series_timeline(xy.x).expect("the X output's samples");
    let written: u64 = timeline.stretches().iter().map(|s| s.end_item.get() - s.first_item.get()).sum();
    assert_eq!(written, 160_000, "8 s of the X output at 20 kHz, all sealed");
    step_to(&mut director, Micros::new(42_050_000));
    assert!(director.xy().is_none(), "the XY tile goes with scene 4");
    assert_eq!(director.begun(), 4, "scene 5 begins in a store of its own");
}

#[test]
fn the_can_scene_records_through_its_filters_then_folds_them_into_a_heat_map_then_rests() {
    let mut director = Director::new(Some(&SNAPSHOTS));
    step_to(&mut director, Micros::new(42_050_000));
    let kinds = director.lanes().iter().map(|lane| lane.kind).collect::<Vec<_>>();
    let filtered = vec![LaneKind::FilteredFrames; FILTERS];
    assert_eq!(kinds, [vec![LaneKind::Frames], filtered].concat(), "the frames, then a lane per filter");
    assert_eq!(director.camera(), Camera::Follow, "the view follows while the frames record");
    step_to(&mut director, Micros::new(48_100_000));
    let Camera::Fit(span) = director.camera() else {
        panic!("every frame is recorded by 48.1 s")
    };
    assert_eq!(span.end().0, 6_000_000_000, "the fit spans the 6 s of frames");
    let captures = director.captures().expect("the scene's store");
    let store = captures.store();
    let lanes = director.lanes();
    // The frames' run is still written, so no layer names it yet: the snapshot does.
    let written = store.snapshot().expect("a snapshot").runs.keys().copied().collect::<Vec<_>>();
    let events = |track| {
        let mut runs = store.layers(track).into_iter().map(|layer| layer.run).chain(written.iter().copied());
        let held = runs.find_map(|run| store.read_run(run).ok().filter(|held| held.chain_of(track).sealed_end(track).is_ok()));
        held.unwrap_or_else(|| panic!("a run holds {track:?}: {written:?} {:?}", store.layers(track)))
            .chain_of(track)
            .sealed_end(track)
            .expect("its events")
            .items
    };
    for lane in &lanes {
        eprintln!("{lane:?} layers {:?}", store.layers(lane.track).len());
    }
    if let Ok(held) = store.read_run(written[0]) {
        eprintln!("frames: {:?}", held.chain_of(lanes[0].track).sealed_end(lanes[0].track).map(|e| e.items));
    }
    let frames = events(lanes[0].track);
    let passed: u64 = lanes[1..].iter().map(|lane| events(lane.track)).sum();
    assert_eq!(passed, frames, "each frame passes one filter: the lanes split the 128 identifiers");
    assert!(lanes[1..].iter().all(|lane| events(lane.track) > 0), "the word reaches every filter lane");
    let filters: Vec<_> = lanes[1..].iter().map(|lane| lane.track).collect();

    step_to(&mut director, Micros::new(50_100_000));
    let lanes = director.lanes();
    assert_eq!(lanes.iter().map(|lane| lane.kind).collect::<Vec<_>>(), [LaneKind::Frames, LaneKind::FramesPerId]);
    let captures = director.captures().expect("the scene's store");
    let store = captures.store();
    let heat = lanes[1].track;
    let layer = store.layers(heat).into_iter().next().expect("the heat map shows over its track");
    let held = store.read_run(layer.run).expect("its run reads");
    let index = held.chain_of(heat).grid_index(heat).expect("a grid");
    assert_eq!((index.items().end, index.shape().axes[0].extent.0), (120, 32), "a window a column, a bin a row");
    let described = store.described(layer.run).expect("described");
    let label = described.track_by_id(heat).map(|def| def.label.as_str());
    assert_eq!(label, Some(HEAT_MAP_LABEL));
    assert!(filters.iter().all(|&track| store.layers(track).is_empty()), "the filter lanes are gone");
    step_to(&mut director, Micros::new(57_050_000));
    assert!(director.captures().is_none(), "the rest shows the plain start page");
    assert_eq!(director.begun(), 4);
}

#[test]
fn each_time_round_the_scene_begins_in_a_new_store() {
    let mut director = Director::new(Some(&SNAPSHOTS));
    director.advance(FRAME).expect("the first step");
    step_to(&mut director, Micros::new(LOOP.get() - FRAME.get()));
    while director.begun() < 5 {
        director.advance(FRAME).expect("a step");
    }
    assert!(director.at() < Micros::new(100_000), "the loop started again: {:?}", director.at());
    assert!(holds_a_track(&director), "the new store holds the new run's track");
}

#[test]
fn a_late_frame_moves_the_loop_on_by_no_more_than_a_step() {
    let mut director = Director::new(Some(&SNAPSHOTS));
    director.advance(Micros::new(30_000_000)).expect("a late step");
    assert_eq!(director.at(), STEP_MAX);
}

/// Frames a fit shows at most, the timeline gliding to it: once it arrived, it is one picture.
const FIT_FRAMES_MAX: usize = 31;

#[test]
fn the_camera_never_stands_still_while_a_scene_shows() {
    let mut director = Director::new(Some(&SNAPSHOTS));
    let mut last: Option<(Camera, TickSpan)> = None;
    let mut fits = 0;
    director.advance(FRAME).expect("the first step");
    while director.captures().is_some() {
        match director.camera() {
            Camera::Follow => (last, fits) = (None, 0),
            Camera::Fit(_) => {
                fits += 1;
                assert!(fits <= FIT_FRAMES_MAX, "the fit is held at {:?}", director.at());
            }
            camera @ Camera::Show(span) => {
                assert!(last != Some((camera, span)), "the camera stands still at {:?}", director.at());
                (last, fits) = (Some((camera, span)), 0);
            }
        }
        director.advance(FRAME).expect("the demo writes its scene");
    }
}

/// The hold begins where the fit before it ended, and scene 2 dives from where the hold crept to.
#[test]
fn the_camera_creeps_on_from_where_it_was() {
    let mut director = Director::new(Some(&SNAPSHOTS));
    step_to(&mut director, Micros::new(6_200_000));
    let Camera::Fit(word) = director.camera() else {
        panic!("the word is fitted")
    };
    let mut before = word;
    step_to(&mut director, Micros::new(6_640_000));
    while director.at() < Micros::new(9_100_000) {
        director.advance(FRAME).expect("a step");
        let span = match director.camera() {
            Camera::Show(span) | Camera::Fit(span) => span,
            Camera::Follow => panic!("the word is recorded"),
        };
        let moved = (span.start().0 - before.start().0).abs().max((span.end().0 - before.end().0).abs());
        assert!(moved < (word.end().0 - word.start().0) / 50, "a jump of {moved} ticks at {:?}", director.at());
        before = span;
    }
}

//! The loop's director stepped as the timeline steps it: a scene's store while it shows, none at rest, a new one each
//! time round.

use sw_demo::{Camera, Director, LOOP, LaneKind, STEP_MAX};
use ww_si::Micros;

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
    let mut director = Director::new();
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
    step_to(&mut director, Micros::new(9_050_000));
    let Camera::Show(diving) = director.camera() else {
        panic!("scene 2 moves the view itself")
    };
    assert!(diving.end().0 - diving.start().0 < span.end().0, "it dives in from the whole word");
    assert!(director.mark().is_some(), "the column it dives into is marked");
    step_to(&mut director, Micros::new(17_050_000));
    assert_eq!(director.begun(), 2, "scene 3 begins in a store of its own");
}

#[test]
fn the_sound_scene_records_then_paints_its_spectrogram_then_rests() {
    let mut director = Director::new();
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
    let mut director = Director::new();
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
        panic!("the zoom holds")
    };
    assert_eq!(periods.end().0 - periods.start().0, 800_000, "8 carrier periods of 100 µs");
    let captures = director.captures().expect("the scene's store");
    let held = captures.store().read_run(xy.run).expect("the run reads");
    let (timeline, _) = held.chain_of(xy.x).series_timeline(xy.x).expect("the X output's samples");
    let written: u64 = timeline.stretches().iter().map(|s| s.end_item.get() - s.first_item.get()).sum();
    assert_eq!(written, 160_000, "8 s of the X output at 20 kHz, all sealed");
    step_to(&mut director, Micros::new(42_050_000));
    assert!(director.captures().is_none() && director.xy().is_none(), "the rest shows the plain start page");
    assert_eq!(director.begun(), 3);
}

#[test]
fn each_time_round_the_scene_begins_in_a_new_store() {
    let mut director = Director::new();
    director.advance(FRAME).expect("the first step");
    step_to(&mut director, Micros::new(LOOP.get() - FRAME.get()));
    while director.begun() < 4 {
        director.advance(FRAME).expect("a step");
    }
    assert!(director.at() < Micros::new(100_000), "the loop started again: {:?}", director.at());
    assert!(holds_a_track(&director), "the new store holds the new run's track");
}

#[test]
fn a_late_frame_moves_the_loop_on_by_no_more_than_a_step() {
    let mut director = Director::new();
    director.advance(Micros::new(30_000_000)).expect("a late step");
    assert_eq!(director.at(), STEP_MAX);
}

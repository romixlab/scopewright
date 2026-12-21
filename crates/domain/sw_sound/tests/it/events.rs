//! A sound card's events read in words, with the numbers a filter and the event table name (TL-299).

use eventfull_audio_in::{EventOwned, StopCauseOwned};
use sw_describe::{Describe as _, Description};
use sw_sound::{EVENT_LOSS, EVENT_NOTE, EventDescriber};
use ww_api::prelude::SerializeShrinkWrapOwned as _;

/// `event` as the events track stores it, told.
fn told(event: EventOwned) -> Description {
    let mut event = event;
    let bytes = event.to_ww_bytes_owned().expect("encodes");
    EventDescriber.describe(&bytes, 0, 0).expect("an event")
}

fn numbers(of: &Description) -> Vec<(&'static str, f64)> {
    of.numbers().map(|(name, value, _)| (name, value)).collect()
}

#[test]
fn a_start_and_a_stop_asked_for_are_notes() {
    let started = told(EventOwned::Started { at: 5_u64.into() });
    assert_eq!(
        (started.line.as_str(), started.short.as_str(), started.class),
        ("recording started", "started", EVENT_NOTE)
    );
    let stopped = told(EventOwned::Stopped { cause: StopCauseOwned::Caller });
    assert_eq!((stopped.line.as_str(), stopped.class), ("recording stopped", EVENT_NOTE));
}

#[test]
fn a_stop_nobody_asked_for_is_a_loss() {
    let gone = told(EventOwned::Stopped { cause: StopCauseOwned::DeviceGone });
    assert_eq!((gone.short.as_str(), gone.class), ("stopped by itself", EVENT_LOSS));
}

#[test]
fn lost_frames_are_numbers() {
    let lost = told(EventOwned::Overrun { at: 480_u64.into(), frames: 96_u64.into() });
    assert_eq!(lost.class, EVENT_LOSS);
    assert_eq!(numbers(&lost), [("frame", 480.0), ("lost", 96.0)]);
}

#[test]
fn bytes_that_are_no_event_are_not_told() {
    assert!(EventDescriber.describe(&[], 0, 0).is_none());
}

//! What is new in the takes of the sound roles, told once.

use eventfull_audio_in::{EventOwned, Rate, StopCauseOwned, TakeOwned};
use exact_units::{Count, Index};
use sw_audio_in::watch::{Taking, Watch};

/// Take `number` at 96 kHz, `frames` long, with a gap at each of `gaps` and stopped by `stopped` at its end.
fn taking(number: u32, frames: u64, gaps: &[u64], stopped: Option<StopCauseOwned>) -> Taking {
    let mut take = TakeOwned::new(Count::new(number));
    take.length = Count::new(frames);
    for at in gaps {
        let gap = EventOwned::Discontinuity { at: Index::new(*at), lost: Some(Count::new(960)), flagged: true };
        take.mark(Count::new(*at), &gap);
    }
    let running = stopped.is_none();
    if let Some(cause) = stopped {
        take.mark(Count::new(frames), &EventOwned::Stopped { cause });
    }
    Taking { take, rate: Rate::new(96_000), running }
}

/// What `watch` tells of a read of audio0.
fn told(watch: &mut Watch, taking: Option<Taking>) -> Vec<String> {
    watch.read("audio0", taking.as_ref()).into_iter().map(|told| told.what).collect()
}

#[test]
fn each_mark_is_told_once_and_none_from_before_the_first_read() {
    let mut watch = Watch::default();
    assert!(told(&mut watch, Some(taking(1, 96_000, &[10], None))).is_empty(), "before anyone watched");

    assert_eq!(told(&mut watch, Some(taking(1, 192_000, &[10, 100_000], None))), ["960 frames lost"]);
    assert!(told(&mut watch, Some(taking(1, 193_000, &[10, 100_000], None))).is_empty(), "told once");
    assert_eq!(told(&mut watch, Some(taking(2, 9_600, &[10], None))), ["960 frames lost"], "a new take starts over");
}

#[test]
fn marks_the_take_no_longer_holds_do_not_hide_a_new_one() {
    let mut watch = Watch::default();
    told(&mut watch, Some(taking(1, 96_000, &[10, 20], None)));
    let mut next = taking(1, 192_000, &[20, 30], None);
    next.take.marks_dropped = Count::new(1);

    assert_eq!(told(&mut watch, Some(next)).len(), 1);
}

#[test]
fn a_stop_asked_is_not_told_and_a_device_gone_once() {
    let mut watch = Watch::default();
    told(&mut watch, None);
    assert!(told(&mut watch, Some(taking(1, 96_000, &[], None))).is_empty());
    assert_eq!(watch.running().count(), 1);
    assert!(told(&mut watch, Some(taking(1, 96_000, &[], Some(StopCauseOwned::Caller)))).is_empty(), "asked for");
    assert_eq!(watch.running().count(), 0);

    told(&mut watch, Some(taking(2, 96_000, &[], None)));
    let gone = watch.read("audio0", None);
    assert_eq!(gone.len(), 1);
    assert_eq!(
        (gone[0].what.as_str(), gone[0].place.as_str()),
        ("device gone", "recording stopped at 0:01.00, take kept")
    );
    assert!(gone[0].ended);
    assert!(told(&mut watch, None).is_empty(), "told once");
    let back = taking(2, 96_000, &[], Some(StopCauseOwned::DeviceGone));
    assert!(told(&mut watch, Some(back)).is_empty(), "nor again by the card once it is back");
}

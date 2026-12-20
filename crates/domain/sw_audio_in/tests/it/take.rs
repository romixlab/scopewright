//! A take in the panel's words: its size, its marks, what a toast says of one.

use eventfull_audio_in::{EventOwned, Gain, Rate, StopCauseOwned, TakeOwned, VolumeOwned};
use exact_units::{Count, Nanos};
use sw_audio_in::take;

const RATE: Rate = Rate::new(96_000);

/// The device's gain turned to `master` dB on both channels.
fn turned(master: f32, mute: bool) -> EventOwned {
    let gain = Gain::try_new(master).expect("finite");
    let volume = VolumeOwned {
        master: gain,
        scalar: exact_units::Fixed::try_new(0.5).expect("finite"),
        channels: vec![gain; 2],
    };
    EventOwned::StateChanged { volume, mute }
}

/// A gap of `lost` frames the device flagged, at `at`.
fn gap(at: u64, lost: Option<u64>) -> EventOwned {
    EventOwned::Discontinuity {
        at: exact_units::Index::new(at),
        lost: lost.map(Count::new),
        flagged: true,
    }
}

/// Take 3 of five minutes at 96 kHz with `marks`, each at its frame.
fn marked(marks: &[(u64, EventOwned)]) -> TakeOwned {
    let mut take = TakeOwned::new(Count::new(3));
    take.length = Count::new(28_800_000);
    for (at, event) in marks {
        assert!(take.mark(Count::new(*at), event), "kept: {event:?}");
    }
    take
}

#[test]
fn a_size_is_decimal_with_one_decimal() {
    assert_eq!(take::size(Count::new(0)), "0 B");
    assert_eq!(take::size(Count::new(999)), "999 B");
    assert_eq!(take::size(Count::new(1_000)), "1.0 kB");
    assert_eq!(take::size(Count::new(133_920_000)), "133.9 MB");
    assert_eq!(take::size(Count::new(999_960_000)), "1.0 GB", "never 1000.0 MB");
}

#[test]
fn marks_say_where_and_what_in_a_few_words() {
    let gone = EventOwned::Stopped { cause: StopCauseOwned::DeviceGone };
    let take = marked(&[
        (15_465_600, turned(-6.0, false)),
        (23_040_000, gap(23_040_000, Some(960))),
        (28_800_000, gone),
    ]);

    let said: Vec<_> = take
        .marks
        .iter()
        .map(|mark| format!("{} {}", take::mark_place(mark, RATE), take::mark_word(&mark.event)))
        .collect();

    assert_eq!(said, ["2:41 gain \u{2212}6 dB", "4:00 gap", "5:00.00 device gone"]);
    assert_eq!(take::mark_count(&take), "3 marks");
    assert_eq!(take::mark_count(&marked(&[])), "no marks");
}

#[test]
fn marks_not_kept_are_named() {
    let mut take = marked(&[(96_000, gap(96_000, None))]);
    take.marks_dropped = Count::new(3);

    assert_eq!(take::mark_count(&take), "1 mark, 3 older not kept");
}

#[test]
fn the_strip_tints_where_the_device_scaled_the_samples() {
    let take = marked(&[
        (1_000, turned(-6.0, false)),
        (2_000, gap(2_000, Some(1))),
        (3_000, turned(0.0, false)),
        (4_000, turned(0.0, true)),
    ]);

    let spans: Vec<_> = take::scaled(&take).iter().map(|(from, to)| (from.get(), to.get())).collect();

    assert_eq!(spans, [(1_000, 3_000), (4_000, 28_800_000)], "muted at 0 dB counts");
}

#[test]
fn a_toast_says_what_happened_and_where() {
    let take = marked(&[
        (23_040_000, gap(23_040_000, Some(960))),
        (23_040_001, gap(23_040_001, None)),
        (23_136_000, EventOwned::Stalled { waited: Nanos::new(30_000_000) }),
        (28_800_000, EventOwned::Stopped { cause: StopCauseOwned::DeviceGone }),
    ]);

    let told: Vec<_> = take.marks.iter().map(|mark| take::told(mark, RATE)).collect();

    assert_eq!(
        (told[0].what.as_str(), told[0].place.as_str()),
        ("960 frames lost", "at 4:00.00, flagged by the device")
    );
    assert_eq!(told[1].what, "a gap, its length not told");
    assert!(told[2].what.starts_with("no data for 30"), "{}", told[2].what);
    assert_eq!(
        (told[3].what.as_str(), told[3].place.as_str()),
        ("device gone", "recording stopped at 5:00.00, take kept")
    );
    assert_eq!(told.iter().map(|told| told.ended).collect::<Vec<_>>(), [false, false, false, true]);
}

//! What a file holds, as the app is told before its changes are read.

use crate::keep::Tracks;
use crate::vcd::{Head, SIGNALS_MAX, Signals, Told};
use eventfull_reader_module::api::{FoundClockOwned, FoundOwned, LeftOutOwned, RecordingOwned};
use eventfull_reader_module::tables::{NoteLevel, NoteOwned, Place, name, sentence};
use eventfull_reader_module::{BundleOwned, Result as ReadResult, failed};
use eventfull_time::{ClockDefOwned, ClockKey, ClockOrigin, Rate};
use sw_items::definitions::{SOURCE_API_HASH, SOURCE_BUNDLE, type_ref_owned};
use sw_items::wave::{WAVE_SCOPES_PATH, WaveScopesOwned};
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_si::Count;
use ww_si::units::Item;
use ww_tape::{ClockNum, Magnitude, MagnitudeOf, TypedItemOwned};

/// The clock of the file.
const CLOCK: ClockNum = ClockNum::new(1);
/// Its ticks in a second.
const PER_SECOND: u64 = 1_000_000_000;

/// Why nothing of a file with `signals` can be shown; `None` where something can.
pub(super) fn nothing(signals: &Signals) -> Option<String> {
    if !signals.taken().is_empty() {
        return None;
    }
    if signals.defined().get() == 0 {
        return Some("The file defines no signals.".to_owned());
    }
    if signals.scopes.is_none_met() {
        return Some("The file has none of the scopes that are picked.".to_owned());
    }
    Some(match signals.unfit().texts().first() {
        Some(why) => sentence(&format!("None of the signals can be shown. {why}")),
        None => "The scopes that are picked have no signals.".to_owned(),
    })
}

/// What the file called `file_name` holds: the `tracks` of the signals that `head` defines, and its scopes.
///
/// # Errors
///
/// The list of scopes cannot be written.
pub(super) fn found(file_name: &str, head: &Head, tracks: &Tracks) -> ReadResult<FoundOwned> {
    let file_name = name(file_name);
    let signals = head.signals();
    let (tracks, mut bundles) = tracks.defined(signals, (&file_name, CLOCK));
    // the list of scopes needs its definition too
    if !bundles.iter().any(|known| known.hash == SOURCE_API_HASH) {
        bundles.push(BundleOwned { hash: SOURCE_API_HASH.to_vec(), bytes: SOURCE_BUNDLE.to_vec() });
    }
    let recording = RecordingOwned {
        name: file_name,
        conditions: vec![],
        start: None,
        about: Some(about(signals)?),
        clocks: vec![FoundClockOwned { number: CLOCK, clock: clock() }],
        bundles,
        tracks,
    };
    Ok(FoundOwned {
        recordings: vec![recording],
        notes: notes(head),
        left_out: left_out(signals),
        ..FoundOwned::default()
    })
}

/// The scopes of `signals`, for a person to pick from.
fn about(signals: &Signals) -> ReadResult<TypedItemOwned> {
    let (scopes, is_folded) = signals.scopes.listed();
    let item = WaveScopesOwned {
        scopes: MaxLen::new(scopes).map_err(|error| failed(format!("The scopes of the file cannot be listed: {error:?}.")))?,
        signals: signals.defined(),
        signals_max: Count::new(SIGNALS_MAX as u32),
        is_folded,
    };
    let value = item.to_ww_bytes_owned();
    let value = value.map_err(|error| failed(format!("The scopes of the file cannot be listed: {error:?}.")))?;
    Ok(TypedItemOwned { ty: type_ref_owned(WAVE_SCOPES_PATH), value })
}

/// A clock that counts nanoseconds from the zero of the file.
fn clock() -> ClockDefOwned {
    ClockDefOwned {
        key: ClockKey(1),
        origin: ClockOrigin::RunStart,
        rate: Rate::new(Magnitude::new(PER_SECOND, 1, 0, 0, 0)),
        resolution: MagnitudeOf::new(Magnitude::new(1, PER_SECOND, 0, 0, 0)),
        label: "nanoseconds".to_owned(),
    }
}

/// What to know of the definitions.
fn notes(head: &Head) -> Vec<NoteOwned> {
    let signals = head.signals();
    let mut notes = Vec::new();
    let mut add = |level, text: String| notes.push(NoteOwned { level, place: Place::All, text: sentence(&text) });
    if head.step().is_none() {
        let text = "The file does not say in what unit it counts its times. They are read as nanoseconds.";
        add(NoteLevel::Doubtful, text.to_owned());
    }
    let missing: Vec<_> = signals.scopes.missing().collect();
    if !missing.is_empty() {
        add(
            NoteLevel::Doubtful,
            format!("Scopes that are picked and that the file does not have: {}.", missing.join(", ")),
        );
    }
    let counted = [
        (head.damaged(), "Damaged places in the definitions"),
        (
            signals.scopes.merged(),
            "Scopes past the most that are told apart, whose signals count for the scope around them",
        ),
    ];
    for (count, text) in counted {
        if count.get() > 0 {
            add(NoteLevel::Doubtful, format!("{text}: {}.", count.get()));
        }
    }
    for text in told(signals.twins(), "Further signals with a second name") {
        add(NoteLevel::Told, text);
    }
    notes
}

/// The signals that are left out, with the reasons.
fn left_out(signals: &Signals) -> Vec<LeftOutOwned> {
    let over = signals.over();
    let over = (over.get() > 0).then(|| {
        format!(
            "{} signals are left out, as at most {SIGNALS_MAX} are taken in at once. Pick the scopes to take in.",
            over.get()
        )
    });
    let unfit = told(signals.unfit(), "Further signals that cannot be shown");
    let texts = over.into_iter().chain(unfit);
    texts.map(|text| LeftOutOwned { text: sentence(&text), at: None }).collect()
}

/// The sentences of `told`, and at the end how many `further` there are.
fn told(told: &Told, further: &str) -> Vec<String> {
    let more: Count<Item, u64> = told.more();
    let last = (more.get() > 0).then(|| format!("{further}: {}.", more.get()));
    told.texts().iter().cloned().chain(last).collect()
}

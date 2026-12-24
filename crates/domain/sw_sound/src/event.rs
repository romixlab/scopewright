//! What happened to a sound card's stream while it was recorded, as a person and an agent read it (TL-299, AI-20): in
//! words, its class by whether samples are missing. Its fields are its kind, the frame it is at and the frames lost,
//! so a filter and the event table name them.

use eventfull_audio_in::{EventOwned, NoticeOwned, StopCauseOwned};
use sw_describe::{Describe, Description, FieldDef, FieldValue, Holds, ItemKind};
use ww_api::prelude::DeserializeShrinkWrapOwned as _;

/// The crate that defines a stream's event.
const EVENT_CRATE: &str = "eventfull_audio_in";
/// An event's type in [EVENT_CRATE].
const EVENT_PATH: &str = "Event";

/// Class of an event that says nothing is wrong: a start, a stop asked for.
pub const EVENT_NOTE: u8 = 0;
/// Class of an event after which samples are missing: frames lost, a stall, a stop nobody asked for.
pub const EVENT_LOSS: u8 = 1;
/// Class of an event after which samples are other than before: the device's gain or mute, bits set below the valid.
pub const EVENT_CHANGE: u8 = 2;

/// The fields of the events of every kind; one event has those of its kind.
const FIELDS: &[FieldDef] = &[
    FieldDef::text("event"),
    FieldDef::integer("frame", ""),
    FieldDef::integer("lost", ""),
    FieldDef::integer("samples", ""),
    FieldDef::integer("offset", ""),
    FieldDef::integer("events", ""),
    FieldDef::number("gain", "dB"),
    FieldDef::flag("muted"),
];

/// Tells an [EventOwned] in shrink_wrap bytes, as the events track of a sound card's recording stores it.
#[derive(Clone, Copy, Debug, Default)]
pub struct EventDescriber;

impl Describe for EventDescriber {
    fn kind(&self) -> ItemKind {
        ItemKind { krate: EVENT_CRATE, path: EVENT_PATH }
    }

    fn fields(&self) -> Option<&'static [FieldDef]> {
        Some(FIELDS)
    }

    fn holds(&self) -> Option<Holds> {
        Some(Holds {
            text: "recording events",
            hover: "What happened to the sound card's stream as it was recorded: start and stop, frames lost, gain or mute changed.",
        })
    }

    fn describe(&self, payload: &[u8], _flags: u32, _digits: u8) -> Option<Description> {
        let event = EventOwned::from_ww_bytes_owned(payload).ok()?;
        let (kind, class) = kind(&event);
        let mut told = Description::new(line(&event), kind.to_owned(), class);
        let marked = told.row("event", kind.to_owned());
        if class != EVENT_NOTE {
            marked.mark();
        }
        told.text("event", kind.to_owned());
        numbers(&mut told, &event);
        Some(told)
    }
}

/// `event` in one line.
fn line(event: &EventOwned) -> String {
    match event {
        EventOwned::Started { .. } => "recording started".to_owned(),
        EventOwned::StartOffset { frames } => format!("the device counts frames from {}, nothing is lost", frames.get()),
        EventOwned::Stopped { cause: StopCauseOwned::Caller } => "recording stopped".to_owned(),
        other => NoticeOwned::Stream { event: other.clone() }.to_string(),
    }
}

/// A short name for the kind of `event`, and its class.
// spirit-level: allow(function-complexity) one name per variant, a split would scatter them
fn kind(event: &EventOwned) -> (&'static str, u8) {
    match event {
        EventOwned::Started { .. } => ("started", EVENT_NOTE),
        EventOwned::StartOffset { .. } => ("start offset", EVENT_NOTE),
        EventOwned::Discontinuity { .. } => ("frames lost", EVENT_LOSS),
        EventOwned::Overrun { .. } => ("overrun", EVENT_LOSS),
        EventOwned::Stalled { .. } => ("stalled", EVENT_LOSS),
        EventOwned::StateChanged { .. } => ("gain changed", EVENT_CHANGE),
        EventOwned::EventsLost { .. } => ("events lost", EVENT_LOSS),
        EventOwned::Stopped { cause: StopCauseOwned::Caller } => ("stopped", EVENT_NOTE),
        EventOwned::Stopped { .. } => ("stopped by itself", EVENT_LOSS),
        EventOwned::Padding { .. } => ("bits below valid", EVENT_CHANGE),
        EventOwned::Unknown(_) => ("unknown", EVENT_NOTE),
    }
}

/// Adds the numbers of `event` to `told`, each a row and a field.
fn numbers(told: &mut Description, event: &EventOwned) {
    match event {
        EventOwned::Discontinuity { at, lost, .. } => {
            count(told, "frame", at.get());
            if let Some(lost) = lost {
                count(told, "lost", lost.get());
            }
        }
        EventOwned::Overrun { at, frames } => {
            count(told, "frame", at.get());
            count(told, "lost", frames.get());
        }
        EventOwned::Padding { at, samples } => {
            count(told, "frame", at.get());
            count(told, "samples", samples.get());
        }
        EventOwned::StartOffset { frames } => count(told, "offset", frames.get()),
        EventOwned::EventsLost { count: lost } => count(told, "events", lost.get()),
        EventOwned::StateChanged { volume, mute } => {
            let gain = f64::from(volume.master.get());
            told.row("gain", gain.to_string()).unit("dB");
            told.field("gain", FieldValue::Number { value: gain, unit: "dB".into() });
            told.row("muted", if *mute { "yes" } else { "no" }.to_owned());
            told.field("muted", FieldValue::Flag(*mute));
        }
        EventOwned::Started { .. } | EventOwned::Stalled { .. } | EventOwned::Stopped { .. } | EventOwned::Unknown(_) => {}
    }
}

/// Adds `value` as the row and the field `name`.
fn count(told: &mut Description, name: &'static str, value: u64) {
    told.row(name, value.to_string());
    if let Ok(value) = i64::try_from(value) {
        told.field(name, FieldValue::Integer { value, unit: "".into() });
    }
}

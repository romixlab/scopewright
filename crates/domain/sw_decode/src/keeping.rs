//! What a decoder finds, told to the keep rules of the tracks it was made from (REC-27): a rule keeps the raw data around the items
//! it names, and lets go of the rest once the decoder is past it.

use crate::pass::Recipe;
use crate::tracks::decoded_by;
use std::sync::Arc;
use sw_capture::{Captures, RunId, TrackId};
use sw_describe::{Describe, Describers, Description};
use sw_items::keep_rule::{StoredKeepAroundOwned, StoredKeepItemsOwned};
use sw_keeps::{Found, KeepReader};
use sw_link::PutOwned;
use ww_si::Nanos;

/// The significant digits of an item's line, which is why its data is kept.
const DIGITS: u8 = 3;

/// An output of the decoder.
struct Output {
    track: TrackId,
    /// Tells its items; `None` for a type that the app has no words for.
    describer: Option<Arc<dyn Describe>>,
}

/// What a pass tells the tracks that its input was made from.
pub(crate) struct Keeping {
    reader: KeepReader,
    /// By the decoder's list.
    outputs: Vec<Output>,
    /// It ends without having read all: what it did not read waits for the decoder to begin again.
    is_held: bool,
}

/// Who keeps: the role of the decoder and the name of its judges.
pub type Keeper<'a> = (&'a str, &'a str);

impl Keeping {
    /// What the decoder of `recipe`, called `keeper`, tells the raw tracks behind `tracks` of `run`; `None` when no rule lets go of
    /// any of them. `outputs` are the tracks it writes, by its list.
    pub(crate) fn begin(
        captures: &Captures,
        (recipe, describers): (&Recipe, &Describers),
        (run, tracks): (RunId, &[TrackId]),
        (keeper, outputs): (Keeper<'_>, &[TrackId]),
    ) -> Option<Self> {
        let (run, tracks) = raw_of(captures, (run, tracks))?;
        let reader = captures.keep_reader((run, &tracks), keeper)?;
        let of = |(track, port): (&TrackId, &sw_decode_api::Port)| Output {
            track: *track,
            describer: describers.of(&port.item.krate, &port.item.path).cloned(),
        };
        let outputs = outputs.iter().zip(recipe.kind.about.outputs.iter()).map(of).collect();
        Some(Self { reader, outputs, is_held: false })
    }

    /// Has the data stay around those of `puts` that a rule names.
    pub(crate) fn look(&mut self, puts: &[PutOwned]) {
        if puts.is_empty() || !self.reader.looks_for_items() {
            return;
        }
        for put in puts {
            // a held value that is no longer known has no bytes
            let output = self.outputs.get(usize::from(put.port)).filter(|_| !put.item.is_empty());
            let Some(Output { track, describer: Some(describer) }) = output else {
                continue;
            };
            let Some(told) = describer.describe(&put.item, 0, DIGITS) else {
                continue;
            };
            let found = Found { on: *track, start: put.start, end: put.end, line: &told.line };
            self.reader.found(found, |around| names(around, &told, describer.kind().name()));
        }
    }

    /// The decoder read all that starts before `time`, and [Self::look] saw what it made of that.
    pub(crate) fn read_to(&mut self, time: Nanos<i64>) {
        self.reader.read_to(time);
    }

    /// The decoder had nothing to read by `now`, while its input is still recorded.
    pub(crate) fn quiet_to(&mut self, now: Nanos<i64>) {
        self.reader.quiet_to(now);
    }

    /// What the decoder did not read stays for it once it ended.
    pub(crate) fn hold(&mut self) {
        self.is_held = true;
    }

    /// The decoder ended.
    pub(crate) fn end(self) {
        if self.is_held {
            // dropped without a word, its judges wait for one of their name
            return;
        }
        self.reader.finished();
    }
}

/// Whether `around` names the item `told`, of the type called `kind`.
fn names(around: &StoredKeepAroundOwned, told: &Description, kind: &str) -> bool {
    match &around.items {
        StoredKeepItemsOwned::Errors => told.is_trouble(),
        StoredKeepItemsOwned::Warnings => told.is_warning(),
        StoredKeepItemsOwned::Kind(wanted) => told.like.as_deref() == Some(wanted.as_str()) || wanted.as_str() == kind,
        // a person sets markers, no decoder makes one; the other came with the project of a newer version
        StoredKeepItemsOwned::Markers | StoredKeepItemsOwned::Unknown(_) => false,
    }
}

/// The recorded run and tracks that `tracks` of `run` were made from: themselves unless a decoder wrote them, whose run names them.
fn raw_of(captures: &Captures, (run, tracks): (RunId, &[TrackId])) -> Option<(RunId, Vec<TrackId>)> {
    let store = captures.store();
    let described = store.described(run).ok()?;
    if tracks.iter().all(|track| described.track_by_id(*track).and_then(decoded_by).is_none()) {
        return Some((run, tracks.to_vec()));
    }
    let record = store.run_record(run).ok()?;
    let first = record.inputs.first()?;
    Some((first.run, first.tracks.iter().map(|track| track.identity.id()).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_describe::Tone;
    use ww_api::prelude::MaxLen;

    fn around(items: StoredKeepItemsOwned) -> StoredKeepAroundOwned {
        StoredKeepAroundOwned { items, on: None, before: Nanos::new(0), after: Nanos::new(0) }
    }

    #[test]
    fn a_rule_names_errors_or_items_of_one_kind() {
        let mut nack = Description::new("no answer".to_owned(), String::new(), 1).like("0x50".to_owned());
        nack.row("outcome", String::new()).outcome(Tone::Error);
        let done = Description::new("2 B".to_owned(), String::new(), 0).like("0x51".to_owned());
        let kind = |text: &str| around(StoredKeepItemsOwned::Kind(MaxLen::new(text.to_owned()).expect("short")));
        let named = |around: &StoredKeepAroundOwned| [&nack, &done].map(|told| names(around, told, "I2cCall"));
        assert_eq!(named(&around(StoredKeepItemsOwned::Errors)), [true, false]);
        assert_eq!(named(&kind("0x51")), [false, true], "as its card names it");
        assert_eq!(named(&kind("I2cCall")), [true, true], "or by its type");
        assert_eq!(named(&around(StoredKeepItemsOwned::Markers)), [false, false]);
    }

    /// Who keeps the data around warnings keeps it around errors too.
    #[test]
    fn warnings_are_what_is_not_as_asked_and_errors() {
        let outcome = |tone| {
            let mut told = Description::new("a command".to_owned(), String::new(), 0);
            told.row("outcome", String::new()).outcome(tone);
            told
        };
        let told = [Tone::Plain, Tone::Warn, Tone::Error].map(outcome);
        let named = |items: StoredKeepItemsOwned| told.each_ref().map(|told| names(&around(items.clone()), told, "Command"));
        assert_eq!(named(StoredKeepItemsOwned::Warnings), [false, true, true]);
        assert_eq!(named(StoredKeepItemsOwned::Errors), [false, false, true]);
    }
}

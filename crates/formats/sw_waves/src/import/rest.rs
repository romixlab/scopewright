//! What only the reading of the changes showed.

use crate::counts::Counts;
use eventfull_reader_module::api::{LeftOutOwned, RestOwned};
use eventfull_reader_module::tables::{NoteLevel, NoteOwned, Place};
use ww_si::Count;
use ww_si::units::Item;

/// What the `counts` of a file whose changes are read say.
pub(super) fn rest(counts: &Counts) -> RestOwned {
    let notes = [
        (counts.back, "Times that go back, whose changes stand at the time before them"),
        (counts.cut, "Values with more bits than their signal, or texts, that are too long and are cut"),
        (counts.inexact, "Whole numbers past 2 to the power of 53, which stand as the nearest real number"),
        (counts.pauses, "Pauses in which the simulation wrote no values, and each signal keeps its last one"),
    ];
    let left_out = [
        (counts.damaged, "Damaged places among the changes"),
        (counts.unknown, "Changes of signals that the file does not define"),
        (counts.other_kind, "Values of another kind than their signal has"),
        (counts.not_finite, "Real numbers that are infinite or no number"),
        (counts.strengths, "Values with strengths, as extended VCD files have them"),
    ];
    let ends = [
        (counts.is_broken, "The file is damaged in the midst of its changes. All before that is read."),
        (
            counts.is_cut,
            "The file ends in the midst of a change or a time, as if it were cut. All before that is read.",
        ),
        (
            counts.is_past,
            "The file has times past the end of the timeline, some 292 years. All before them is read.",
        ),
    ];
    let ends = ends.into_iter().filter(|(is_so, _)| *is_so).map(|(_, text)| text.to_owned());
    let counted = left_out.into_iter().filter_map(|(items, text)| told(items, text));
    let left_out = ends.chain(counted).map(|text| LeftOutOwned { text, at: None });
    let notes = notes.into_iter().filter_map(|(items, text)| told(items, text));
    RestOwned {
        notes: notes.map(|text| NoteOwned { level: NoteLevel::Doubtful, place: Place::All, text }).collect(),
        left_out: left_out.collect(),
        ..RestOwned::default()
    }
}

/// How many `items` there are of what `text` says; `None` without any.
fn told(items: Count<Item, u64>, text: &str) -> Option<String> {
    (items.get() > 0).then(|| format!("{text}: {}.", items.get()))
}

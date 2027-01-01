//! What a file does not hold exactly, in sentences.

use crate::opened::Given;
use eventfull_export_host::api::{LossOwned, Place, ShapeOwned, TrackOwned, VerdictOwned};

/// What the file does not hold exactly, each sentence once: runs often lose the same.
pub(crate) fn losses(verdict: &VerdictOwned, given: &Given) -> Vec<String> {
    let tracks = given.tracks();
    let mut all: Vec<String> = Vec::new();
    for loss in &verdict.losses {
        let of = match loss.place {
            Place::Part { track, .. } => tracks.get(usize::from(track)),
            _ => None,
        };
        let sentence = of.map_or_else(|| loss.text.clone(), |track| told(loss, track));
        if !all.contains(&sentence) {
            all.push(sentence);
        }
    }
    all
}

/// `loss` as a sentence, with the name of the column or channel of `track` it is of.
fn told(loss: &LossOwned, track: &TrackOwned) -> String {
    let Place::Part { part, .. } = loss.place else {
        return loss.text.clone();
    };
    let at = usize::from(part);
    let name = match &track.shape {
        ShapeOwned::Table { columns, .. } => columns.get(at).map(|column| &column.name),
        ShapeOwned::Samples { channels, .. } | ShapeOwned::SampleBlocks { channels, .. } => channels.get(at).map(|channel| &channel.name),
        ShapeOwned::CanFrames { buses, .. } => buses.get(at),
        ShapeOwned::Levels { signals, .. } => signals.get(at),
        ShapeOwned::Grid { cell, .. } => Some(&cell.name),
        // a bank tells the number of its signals, not their names
        ShapeOwned::SignalBlocks { .. } | ShapeOwned::Unknown(_) => None,
    };
    name.map_or_else(|| loss.text.clone(), |name| format!("{name}: {}", loss.text))
}

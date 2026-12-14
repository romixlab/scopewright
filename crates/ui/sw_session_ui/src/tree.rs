//! The Sources tree: each device by its role, with its sources as check boxes that pick what the next recording
//! writes.

use crate::model::{Key, Shown};
use egui::Ui;
use std::collections::BTreeSet;
use sw_api::sw_session_api::{RecordBlock, SourceInfoOwned, SourceKind};
use ve_theme::props::Checkbox;
use ve_theme::{Tokens, Tone, UiExt as _};

/// Why a pick cannot change while a tape records.
const RECORDING: &str = "A recording runs: it writes the sources it started with. Stop it to pick others";

/// Draws the tree of `shown`, ticking a source on and off in `picked`.
pub(crate) fn tree(ui: &mut Ui, shown: &Shown, picked: &mut BTreeSet<Key>) {
    let mut roles: Vec<&str> = Vec::new();
    for source in &shown.sources {
        let role = source.source.role.0.as_str();
        if !roles.contains(&role) {
            roles.push(role);
        }
    }
    for role in roles {
        let sources: Vec<&SourceInfoOwned> = shown.sources.iter().filter(|s| s.source.role.0.as_str() == role).collect();
        ui.push_id(role, |ui| device(ui, shown, role, &sources, picked));
    }
}

/// One device: its role, ticking every source of it at once, and its sources below.
fn device(ui: &mut Ui, shown: &Shown, role: &str, sources: &[&SourceInfoOwned], picked: &mut BTreeSet<Key>) {
    let recording = is_recording(shown);
    let open: Vec<Key> = sources.iter().filter(|s| why_not(s).is_none()).map(|s| Key::of(&s.source)).collect();
    let ticked = |keys: &BTreeSet<Key>| open.iter().filter(|key| keys.contains(key)).count();
    let marks = if recording { &shown.recorded } else { &*picked };
    let on_now = ticked(marks);
    let mut all = !open.is_empty() && on_now == open.len();
    let why = if recording {
        Some(RECORDING)
    } else if open.is_empty() {
        Some("None of its sources can be recorded: hover each one for why")
    } else {
        None
    };
    let tooltip = format!("{role}: tick to pick every source of it that can be recorded, untick to drop them all");
    let some = on_now > 0 && !all;
    let check = Checkbox::new(&mut all, role).indeterminate(some).tooltip(tooltip).disabled_because(why);
    if ui.add(check).changed() {
        for key in open {
            if all {
                picked.insert(key);
            } else {
                picked.remove(&key);
            }
        }
    }
    ui.indent("sources", |ui| {
        for source in sources {
            ui.push_id(source.source.path.as_str(), |ui| row(ui, shown, source, picked, recording));
        }
    });
}

/// One source: its check box, what kind it is and, while it records, a badge.
fn row(ui: &mut Ui, shown: &Shown, source: &SourceInfoOwned, picked: &mut BTreeSet<Key>, recording: bool) {
    let key = Key::of(&source.source);
    let records = shown.recorded.contains(&key);
    ui.horizontal(|ui| {
        let mut on = if recording { records } else { picked.contains(&key) };
        let why = if recording { Some(RECORDING.to_owned()) } else { why_not(source) };
        let tooltip = format!("{}: tick to record it with the next recording", source.name.as_str());
        let check = Checkbox::new(&mut on, source.source.path.as_str()).tooltip(tooltip).disabled_because(why);
        if ui.add(check).changed() {
            if on {
                picked.insert(key);
            } else {
                picked.remove(&key);
            }
        }
        let (kind, what) = kind(source.kind);
        ui.muted_label(kind).on_hover_text(what);
        if records {
            ui.add_space(Tokens::of_ui(ui).space.xs);
            ui.badge("rec", Tone::Crit, "The running recording writes this source onto its tape");
        }
    });
}

/// Whether a tape records, as last read.
fn is_recording(shown: &Shown) -> bool {
    matches!(shown.state, sw_api::sw_capture_api::CaptureState::Recording { .. })
}

/// Why `source` cannot be recorded now, and what would let it; `None` when it can.
pub(crate) fn why_not(source: &SourceInfoOwned) -> Option<String> {
    if !source.live {
        return Some(format!("{} is not connected: it records once it is back", source.source.role.0.as_str()));
    }
    let why = match source.blocked? {
        RecordBlock::Positioned => "The stream is counted or reliable, which a recording cannot open yet (TL-3 counted-streams-recorded)",
        RecordBlock::Batched => "The stream sends batches, which a recording cannot open yet (TL-3 counted-streams-recorded)",
        RecordBlock::Arguments => "The stream opens only with arguments; open it from the device's API view instead",
        RecordBlock::WireLine => {
            "The device's API has no stable wire version, so its items could not be read back later: update its firmware"
        }
        RecordBlock::Unknown(_) => "A newer Scopewright knows why this stream cannot be recorded",
    };
    Some(why.to_owned())
}

/// A short word for `kind` and what it means.
fn kind(kind: SourceKind) -> (&'static str, &'static str) {
    match kind {
        SourceKind::Port => ("port", "A bus or port of the device: UART, I2C, GPIO"),
        SourceKind::Meter => ("meter", "A measurement of the device: power, an ADC channel"),
        SourceKind::Decoded => ("decoded", "The output of a decoder"),
        SourceKind::Tape => ("tape", "A track of a tape whose device is not connected"),
        SourceKind::Unknown(_) => ("other", "A kind of source a newer Scopewright knows"),
    }
}

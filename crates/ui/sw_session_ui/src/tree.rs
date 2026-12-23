//! The Sources tree: each device by its role, with its sources as check boxes. While nothing records they pick what
//! Record starts; while a recording runs a tick starts or stops its source at once, the others going on (TL-275).

use crate::model::{Command, Key, Shown};
use egui::Ui;
use std::collections::BTreeSet;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_session_api::{RecordBlock, SourceInfoOwned, SourceKind};
use ve_theme::props::Checkbox;
use ve_theme::{Tip, Tokens, Tone, UiExt as _};

/// A command a tick asks for, with its words for a notice.
pub(crate) type Ask = Option<(Command, String)>;

/// Draws the tree of `shown`, ticking a source on and off in `picked`; while a recording runs, the command a tick
/// asks for.
pub(crate) fn tree(ui: &mut Ui, shown: &Shown, picked: &mut BTreeSet<Key>) -> Ask {
    let mut roles: Vec<&str> = Vec::new();
    for source in &shown.sources {
        let role = source.source.role.0.as_str();
        if !roles.contains(&role) {
            roles.push(role);
        }
    }
    let mut ask = None;
    for role in roles {
        let sources: Vec<&SourceInfoOwned> = shown.sources.iter().filter(|s| s.source.role.0.as_str() == role).collect();
        let asked = ui.push_id(role, |ui| device(ui, shown, role, &sources, picked)).inner;
        ask = ask.or(asked);
    }
    ask
}

/// One device: its role, ticking every source of it at once, and its sources below.
fn device(ui: &mut Ui, shown: &Shown, role: &str, sources: &[&SourceInfoOwned], picked: &mut BTreeSet<Key>) -> Ask {
    let recording = is_recording(shown);
    let open: Vec<&SourceInfoOwned> = sources.iter().copied().filter(|s| can_tick(shown, s)).collect();
    let marks = if recording { &shown.recorded } else { &*picked };
    let on_now = open.iter().filter(|s| marks.contains(&Key::of(&s.source))).count();
    let mut all = !open.is_empty() && on_now == open.len();
    let why = open.is_empty().then_some("None of its sources can be recorded: hover each one for why");
    let tooltip = if recording {
        format!("{role}: tick to record every source of it now, untick to stop them; the other devices go on")
    } else {
        format!("{role}: tick to pick every source of it that can be recorded, untick to drop them all")
    };
    let some = on_now > 0 && !all;
    let check = Checkbox::new(&mut all, role).indeterminate(some).tooltip(tooltip).disabled_because(why);
    let mut ask = None;
    if ui.add(check).changed() {
        let changed: Vec<SourceRefOwned> = open
            .iter()
            .filter(|s| marks.contains(&Key::of(&s.source)) != all)
            .map(|s| s.source.clone())
            .collect();
        ask = toggled(picked, changed, all, recording);
    }
    ui.indent("sources", |ui| {
        for source in sources {
            let asked = ui.push_id(source.source.path.as_str(), |ui| row(ui, shown, source, picked)).inner;
            ask = ask.take().or(asked);
            ask = ask.take().or(takes(ui, shown, source));
        }
    });
    ask
}

/// Why nothing of a layout changes while its source records.
const RECORDS: &str = "The source records now: stop it first. The layout counts from the next recording on";

/// How `source`'s next recording is laid out, for one with a choice; the command a change asks for. While it
/// records, it is shown and does not change.
fn takes(ui: &mut Ui, shown: &Shown, source: &SourceInfoOwned) -> Ask {
    let takes = source.takes.as_ref()?;
    let why = shown.recorded.contains(&Key::of(&source.source)).then_some(RECORDS);
    let layout = ui
        .indent(("takes", source.source.path.as_str()), |ui| sw_panels::take_layout(ui, takes, why))
        .inner?;
    let what = format!("Lay out {}", source.source.role.0.as_str());
    Some((Command::LayOut(source.source.clone(), layout), what))
}

/// One source: its check box, what kind it is and, while it records, a badge.
fn row(ui: &mut Ui, shown: &Shown, source: &SourceInfoOwned, picked: &mut BTreeSet<Key>) -> Ask {
    let recording = is_recording(shown);
    let key = Key::of(&source.source);
    let records = shown.recorded.contains(&key);
    ui.horizontal(|ui| {
        let mut on = if recording { records } else { picked.contains(&key) };
        let why = if records { None } else { why_not(source) };
        let name = source.name.as_str();
        let tooltip = match (recording, records) {
            (false, _) => format!("{name}: tick to record it with the next recording"),
            (true, true) => format!("{name}: untick to stop recording it; the other sources go on"),
            (true, false) => format!("{name}: tick to record it now, beside the sources that record"),
        };
        let check = Checkbox::new(&mut on, source.source.path.as_str()).tooltip(tooltip).disabled_because(why);
        let ask = if ui.add(check).changed() {
            toggled(picked, vec![source.source.clone()], on, recording)
        } else {
            None
        };
        let (kind, what) = kind(source.kind);
        Tip::new(kind).text(what).show(ui.muted_label(kind));
        if records {
            ui.add_space(Tokens::of_ui(ui).space.xs);
            ui.badge("rec", Tone::Crit, "The session records this source now");
        }
        ask
    })
    .inner
}

/// `sources` ticked `on` or off: picked for the next recording, and while one runs, started or stopped at once.
fn toggled(picked: &mut BTreeSet<Key>, sources: Vec<SourceRefOwned>, on: bool, recording: bool) -> Ask {
    for source in &sources {
        if on {
            picked.insert(Key::of(source));
        } else {
            picked.remove(&Key::of(source));
        }
    }
    if !recording || sources.is_empty() {
        return None;
    }
    let what = |verb: &str| match sources.as_slice() {
        [one] => format!("{verb} {}", one.path.as_str()),
        many => format!("{verb} {} sources", many.len()),
    };
    Some(if on {
        let what = what("Record");
        (Command::Record(sources), what)
    } else {
        let what = what("Stop");
        (Command::Stop(Some(sources)), what)
    })
}

/// Whether `source` can be ticked: it records now, or it can be recorded.
fn can_tick(shown: &Shown, source: &SourceInfoOwned) -> bool {
    shown.recorded.contains(&Key::of(&source.source)) || why_not(source).is_none()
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
        SourceKind::Property => ("property", "A property of the device that is observed: its value holds until the next"),
        SourceKind::Unknown(_) => ("other", "A kind of source a newer Scopewright knows"),
    }
}

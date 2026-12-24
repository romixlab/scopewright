//! The panel's first line: Record for the ticked inputs, Stop of every one, why Record is off, and the disk space left.

use crate::drawn::Drawn;
use crate::model::{Ask, Key};
use crate::{list, row};
use egui::Ui;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_capture_api::CaptureState;
use sw_api::sw_session_api::SourceInfoOwned;
use ve_theme::{ActionButton, Tip, UiExt as _};

/// The Record button's label while at most one input is meant and nothing records.
pub const RECORD: &str = "Record";
/// The Stop button's label while at most one input records.
pub const STOP: &str = "Stop";
/// The Stop button's label while several inputs record.
const STOP_ALL: &str = "Stop all";

/// What Record does.
const RECORD_TIP: &str = "Records every ticked input, all starting together. What records already goes on.";
/// What Record does with a single input.
const RECORD_ONE_TIP: &str = "Records the input until Stop.";
/// What Stop does.
const STOP_TIP: &str = "Stops every recording and saves it.";

/// Why Record waits for the answer of the last command.
pub(crate) const BUSY: &str = "A command of this panel is on its way";
/// Why Stop waits for the answer of the last one.
pub(crate) const STOPS: &str = "A stop is on its way";
/// Why Stop is off.
const NOTHING_RECORDS: &str = "nothing records";
/// Why Record is off without any connected input.
const NONE_CONNECTED: &str = "no input is connected";
/// Why Record is off without a tick.
const NONE_TICKED: &str = "no input is ticked";
/// Why Record is off once every ticked input records.
const ALL_RECORD: &str = "everything ticked is recording";
/// Why Record is off while the only input records.
const ONE_RECORDS: &str = "it is recording";

/// The inputs Record is meant for, and what stops the rest.
struct Wanted {
    /// Those it starts, in the order the session lists them.
    ready: Vec<SourceRefOwned>,
    /// The first that cannot record, with why.
    left_out: Option<(String, String)>,
    /// Why there is nothing to start; `None` when there is.
    why: Option<String>,
}

/// Draws Record and Stop, the space left on the disk, and why Record is off.
pub(crate) fn header(ui: &mut Ui, drawn: &mut Drawn<'_>) -> Option<Ask> {
    let wanted = wanted(drawn);
    let runs = !drawn.shown.recorded.is_empty() || matches!(drawn.shown.state, CaptureState::Recording { .. });
    let ask = ui
        .horizontal(|ui| {
            let record = record(ui, drawn, (&wanted, runs));
            let stop = stop(ui, drawn, runs);
            space(ui, drawn);
            record.or(stop)
        })
        .inner;
    // what is ticked and cannot start says so also while others record
    if let Some(why) = wanted.why.as_ref().filter(|_| !runs || wanted.left_out.is_some()) {
        ui.muted_label(format!("Cannot record: {why}."));
    } else if let Some((name, why)) = wanted.left_out.as_ref().filter(|_| wanted.why.is_none()) {
        ui.muted_label(format!("{name} is left out: {why}."));
    }
    ask
}

/// The Record button; `runs` says whether something records already.
fn record(ui: &mut Ui, drawn: &Drawn<'_>, (wanted, runs): (&Wanted, bool)) -> Option<Ask> {
    let label = match wanted.ready.len() {
        0 => RECORD.to_owned(),
        count if runs => format!("{RECORD} {count} more"),
        1 => RECORD.to_owned(),
        count => format!("{RECORD} {count} ticked"),
    };
    let tip = if list::only_input(drawn.shown).is_some() {
        RECORD_ONE_TIP
    } else {
        RECORD_TIP
    };
    let why = if drawn.busy { Some(BUSY.to_owned()) } else { wanted.why.clone() };
    let button = ActionButton::new(label, tip).primary().disabled_because(why);
    ui.add(button).clicked().then(|| Ask::Record(wanted.ready.clone()))
}

/// The Stop button; `runs` says whether something records.
fn stop(ui: &mut Ui, drawn: &Drawn<'_>, runs: bool) -> Option<Ask> {
    let label = if drawn.shown.recorded.len() > 1 { STOP_ALL } else { STOP };
    let why = if drawn.stopping {
        Some(STOPS)
    } else {
        (!runs).then_some(NOTHING_RECORDS)
    };
    let button = ActionButton::new(label, STOP_TIP).disabled_because(why);
    ui.add(button).clicked().then_some(Ask::Stop(None))
}

/// The space left on the project's disk, or that it could not be read; nothing where nobody tells it.
fn space(ui: &mut Ui, drawn: &Drawn<'_>) {
    if let Some(left) = drawn.shown.disk_left {
        Tip::new("Disk space left")
            .text("What is free on the disk the project is on. Recordings are written there.")
            .show(ui.muted_label(format!("{} free", row::size(left))));
    } else if let Some(why) = drawn.shown.disk_unread.as_deref() {
        Tip::new("Disk space left")
            .text(format!("The free space could not be read: {why}"))
            .show(ui.muted_label("free space unknown"));
    }
}

/// What Record is meant for: the ticked inputs, and the only input without a tick.
fn wanted(drawn: &Drawn<'_>) -> Wanted {
    let shown = drawn.shown;
    let only = list::only_input(shown).map(|source| Key::of(&source.source));
    let is_meant = |source: &&SourceInfoOwned| {
        let key = Key::of(&source.source);
        Some(&key) == only.as_ref() || drawn.view.ticked.contains(&key)
    };
    let meant: Vec<&SourceInfoOwned> = shown.sources.iter().filter(is_meant).collect();
    let (mut ready, mut left_out) = (Vec::new(), None);
    for source in meant.iter().filter(|source| !shown.records(&source.source)) {
        match row::why_not(drawn, source) {
            None => ready.push(source.source.clone()),
            Some(why) if left_out.is_none() => left_out = Some((source.name.as_str().to_owned(), why)),
            Some(_) => {}
        }
    }
    let why = if !ready.is_empty() {
        None
    } else if let Some((_, why)) = &left_out {
        Some(why.clone())
    } else if !meant.is_empty() {
        Some(if only.is_some() { ONE_RECORDS } else { ALL_RECORD }.to_owned())
    } else if shown.sources.iter().any(|source| row::why_not(drawn, source).is_none()) {
        Some(NONE_TICKED.to_owned())
    } else {
        let mut inputs = shown.sources.iter().filter(|source| list::is_input(shown, source));
        Some(inputs.find_map(|source| row::why_not(drawn, source)).unwrap_or_else(|| NONE_CONNECTED.to_owned()))
    };
    Wanted { ready, left_out, why }
}

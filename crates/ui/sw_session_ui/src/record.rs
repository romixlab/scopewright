//! The record controls: Record with the sources picked, or Stop of every source with the length of the recording that
//! runs.

use crate::model::{Command, Key, Now, Shown};
use crate::tree::why_not;
use egui::Ui;
use std::collections::BTreeSet;
use std::time::Duration;
use sw_api::sw_api_types::{SessionTime, SourceRefOwned};
use sw_api::sw_capture_api::CaptureState;
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};
use ww_si::Millis;
use ww_si::prefix::Nano;

/// The Record button's label.
pub const RECORD: &str = "Record";
/// The Stop button's label: it stops every source.
pub const STOP: &str = "Stop";

/// How often the length of a running recording is drawn anew.
const TICK: Millis<u32> = Millis::new(1_000);

/// Draws Record or Stop; the command a click asks for, with its words for a notice. `busy` while a command is on
/// its way.
pub(crate) fn controls(ui: &mut Ui, shown: Option<&Shown>, picked: &BTreeSet<Key>, busy: bool, now: &Now) -> Option<(Command, String)> {
    ui.horizontal(|ui| match shown.map(|shown| shown.state) {
        Some(CaptureState::Recording { since, .. }) => stop(ui, since, busy, now),
        Some(CaptureState::Idle) => record(ui, shown.map(|s| sources(s, picked)), busy),
        Some(CaptureState::Unknown(_)) => {
            let why = Some("The capture state is one a newer Scopewright knows");
            ui.add(ActionButton::new(RECORD, "Records the picked sources").disabled_because(why));
            None
        }
        None => record(ui, None, busy),
    })
    .inner
}

/// Record, with the sources it records: `None` before the first read.
fn record(ui: &mut Ui, sources: Option<Vec<SourceRefOwned>>, busy: bool) -> Option<(Command, String)> {
    let count = sources.as_ref().map_or(0, Vec::len);
    let why = match &sources {
        None => Some("The sources are not read yet"),
        Some(sources) if sources.is_empty() => Some("Nothing is picked: tick the sources to record in the tree below"),
        Some(_) if busy => Some("A command of this tab is on its way"),
        Some(_) => None,
    };
    let what = format!("Record {count} {}", if count == 1 { "source" } else { "sources" });
    let help = format!("{what} onto a new tape, from now until Stop");
    let clicked = ui.add(ActionButton::new(RECORD, help).primary().disabled_because(why)).clicked();
    Tip::new("Picked")
        .text("The sources ticked below that can be recorded now")
        .show(ui.muted_label(format!("{count} picked")));
    clicked.then(|| (Command::Record(sources.unwrap_or_default()), what))
}

/// Stop, with how long the recording runs.
fn stop(ui: &mut Ui, since: SessionTime, busy: bool, now: &Now) -> Option<(Command, String)> {
    let why = busy.then_some("A command of this tab is on its way");
    let help = "Stops every source: the tape keeps what was written. To stop one source alone, untick it below";
    let clicked = ui.add(ActionButton::new(STOP, help).primary().disabled_because(why)).clicked();
    ui.badge(
        "recording",
        Tone::Crit,
        "A tape records the sources marked rec below; tick or untick one to start or stop it",
    );
    Tip::new("Recorded for")
        .text("How long the recording runs, in minutes and seconds of session time")
        .show(ui.monospace(length(since, now())));
    ui.ctx().request_repaint_after(TICK.into());
    clicked.then(|| (Command::Stop(None), "Stop the recording".to_owned()))
}

/// The sources picked that can be recorded now, in the order the session lists them.
fn sources(shown: &Shown, picked: &BTreeSet<Key>) -> Vec<SourceRefOwned> {
    let open = shown.sources.iter().filter(|source| why_not(source).is_none());
    open.filter(|source| picked.contains(&Key::of(&source.source)))
        .map(|source| source.source.clone())
        .collect()
}

/// From `since` to `now` as minutes and seconds: "1:15"; "0:00" when `now` is before it.
// spirit-level: allow(near-duplicate-fns) the Record panel replaces this one, which goes with REC-21
fn length(since: SessionTime, now: SessionTime) -> String {
    let span = now
        .checked_diff(since)
        .and_then(|span| span.to::<Nano, u64>())
        .map_or(Duration::ZERO, Duration::from);
    ve_basics::countdown(0, i64::try_from(span.as_secs()).unwrap_or(i64::MAX))
}

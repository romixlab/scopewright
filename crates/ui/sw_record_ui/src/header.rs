//! The panel's first line: Record for the ticked inputs, or Stop of every one, and why it is off.

use crate::drawn::Drawn;
use crate::model::Ask;
use egui::Ui;
use std::time::Duration;
use sw_api::sw_api_types::{SessionTime, SourceRefOwned};
use sw_api::sw_capture_api::CaptureState;
use ve_theme::{ActionButton, Tip, UiExt as _};
use ww_si::Millis;
use ww_si::prefix::Nano;

/// The Record button's label.
pub const RECORD: &str = "Record";
/// The Stop button's label: it stops every input.
pub const STOP: &str = "Stop";

/// Why Record waits for the answer of the last command.
const BUSY: &str = "A command of this panel is on its way";

/// How often the length of a running recording is drawn anew.
const TICK: Millis<u32> = Millis::new(1_000);

/// Draws Record or Stop, with the reason beside it when it is off.
// TODO(REC-1): the disk space left, one input without ticks
pub(crate) fn header(ui: &mut Ui, drawn: &mut Drawn<'_>) -> Option<Ask> {
    ui.horizontal(|ui| {
        if let CaptureState::Recording { since, .. } = drawn.shown.state {
            let stop = ActionButton::new(STOP, "Stops every input that records").primary();
            let stop = stop.disabled_because(drawn.busy.then_some(BUSY));
            let clicked = ui.add(stop).clicked();
            Tip::new("Recorded for")
                .text("How long the recording runs, in minutes and seconds")
                .show(ui.monospace(length(since, drawn.now)));
            ui.ctx().request_repaint_after(TICK.into());
            return clicked.then_some(Ask::Stop(None));
        }
        let ticked = ticked(drawn);
        let why = if ticked.is_empty() {
            Some("Tick the inputs to record")
        } else {
            drawn.busy.then_some(BUSY)
        };
        let record = ActionButton::new(RECORD, "Records the ticked inputs, from now until Stop").primary();
        let clicked = ui.add(record.disabled_because(why)).clicked();
        if let Some(why) = why {
            ui.muted_label(why);
        }
        clicked.then_some(Ask::Record(ticked))
    })
    .inner
}

/// From `since` to `now` as minutes and seconds: "1:15"; "0:00" when `now` is before it.
fn length(since: SessionTime, now: SessionTime) -> String {
    let span = now
        .checked_diff(since)
        .and_then(|span| span.to::<Nano, u64>())
        .map_or(Duration::ZERO, Duration::from);
    ve_basics::countdown(0, i64::try_from(span.as_secs()).unwrap_or(i64::MAX))
}

/// The ticked inputs that can record now, in the order the session lists them.
fn ticked(drawn: &Drawn<'_>) -> Vec<SourceRefOwned> {
    let open = drawn.shown.sources.iter().filter(|source| source.live && source.blocked.is_none());
    open.filter(|source| drawn.view.ticked.contains(&crate::Key::of(&source.source)))
        .map(|source| source.source.clone())
        .collect()
}

//! The signals of the file, each with its tick, and the mistakes of the file with their lines.

use super::Signals;
use crate::saved::{Edit, Kept};
use crate::send::name;
use egui::{Button, Checkbox, Role, ScrollArea, TextEdit, TextStyle, Ui, WidgetInfo};
use sw_can::bench::LANES_MAX;
use sw_can::id_text;
use sw_dbc::{Database, lane_name};
use ve_theme::{Tip, Tone, UiExt as _, props};
use ww_can_bus::CanId;

/// Mistakes shown before the rest is folded away.
const FAULTS_SHOWN: usize = 3;
/// Height of the list of signals, in points.
const LIST_HEIGHT: f32 = 160.0;
/// Width of the field that finds a signal, in points.
const FIND_WIDTH: f32 = 160.0;

impl Signals {
    /// Draws the signals of `database`, each with its tick.
    pub(super) fn list(&mut self, ui: &mut Ui, kept: &mut Kept, database: &Database) {
        let off = kept.off().map(str::to_owned);
        let ticked = kept.seen().lanes.clone();
        let mut edit = None;
        ui.horizontal_wrapped(|ui| {
            let find = ui.add(TextEdit::singleline(&mut self.find).hint_text("find a signal").desired_width(FIND_WIDTH));
            name(&find, Role::TextInput, "Find a signal");
            Tip::new("Find a signal").text("Shows the signals whose name holds this").show(find);
            let count = ui.muted_label(format!("{} of at most {} ticked", ticked.len(), LANES_MAX.get()));
            Tip::new("Ticked")
                .text("How many signals get a lane of their own, those of another file too")
                .show(count);
            let why = off.as_deref().or_else(|| ticked.is_empty().then_some("No signal is ticked"));
            let none = ui.add_enabled(why.is_none(), Button::new("Untick all"));
            if Tip::new("Untick all")
                .text("No signal gets a lane of its own")
                .off_because(why)
                .show(none)
                .clicked()
            {
                edit = Some(Edit::NoLanes);
            }
        });
        let find = self.find.trim().to_lowercase();
        let shown: Vec<_> = lanes(database).filter(|(_, lane, _)| lane.to_lowercase().contains(&find)).collect();
        if shown.is_empty() {
            ui.muted_label("The file has no such signal.");
        }
        let height = ui.text_style_height(&TextStyle::Body).max(ui.spacing().interact_size.y);
        let area = ScrollArea::vertical()
            .id_salt("can.signals.list")
            .max_height(LIST_HEIGHT)
            .auto_shrink([false, true]);
        area.show_rows(ui, height, shown.len(), |ui, seen| {
            for signal in shown.get(seen).unwrap_or_default() {
                edit = tick(ui, signal, &ticked, off.as_deref()).or(edit.take());
            }
        });
        if let Some(edit) = edit {
            kept.edit(edit);
        }
    }
}

/// The signals of `database`: the identifier of each one's message, the name of its lane, and its unit.
pub(super) fn lanes(database: &Database) -> impl Iterator<Item = (CanId, String, &str)> {
    let signals = database
        .messages
        .iter()
        .flat_map(|(id, message)| message.signals.iter().map(move |signal| (*id, message, signal)));
    signals.map(|(id, message, signal)| (id, lane_name(message, signal), signal.unit.as_str()))
}

/// Draws the tick of a signal; the change it asks for.
fn tick(ui: &mut Ui, (id, lane, unit): &(CanId, String, &str), ticked: &[String], off: Option<&str>) -> Option<Edit> {
    let mut is_on = ticked.contains(lane);
    let is_full = !is_on && ticked.len() >= LANES_MAX.get() as usize;
    let why = off.or_else(|| is_full.then_some("As many signals are ticked as get a lane: untick one first"));
    let text = if unit.is_empty() {
        lane.clone()
    } else {
        format!("{lane}  [{unit}]")
    };
    let tick = ui.add_enabled(why.is_none(), Checkbox::new(&mut is_on, text));
    tick.widget_info(|| WidgetInfo::selected(Role::CheckBox, tick.enabled(), is_on, lane));
    let about = format!("A signal of the message {}. A tick gives it a lane of its own on the timeline", id_text(*id));
    let tick = Tip::new(lane.as_str()).text(about).off_because(why).show(tick);
    tick.changed().then(|| Edit::Lane(lane.clone(), is_on))
}

/// Draws the mistakes of the file with their lines, the first few outside the fold.
pub(super) fn faults(ui: &mut Ui, database: &Database) {
    let (first, rest) = database.problems.split_at(FAULTS_SHOWN.min(database.problems.len()));
    if first.is_empty() {
        return;
    }
    props::notice(ui, Tone::Warn, "The file has mistakes. What they stand in is left out, the rest holds:");
    for problem in first {
        ui.label(problem.to_string());
    }
    let more = u64::from(database.more_problems.get());
    if rest.is_empty() && more == 0 {
        return;
    }
    // spirit-level: allow(ui-more-count) the header of a fold that opens to every mistake kept
    let header = format!("{} more mistakes", rest.len() as u64 + more);
    let (header, _) = ve_basics::fold_rest(ui, "can.faults", header, |ui| {
        for problem in rest {
            ui.label(problem.to_string());
        }
        if more > 0 {
            ui.muted_label(format!("The file has {more} more, which are not kept: mend these first."));
        }
    });
    Tip::new("More mistakes").text("Shows the mistakes further down in the file").show(header);
}

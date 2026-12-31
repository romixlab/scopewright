//! The signals of the file, each with its tick, and the mistakes of the file with their lines. The messages that occur among
//! the frames of the panel come first, each signal with the count of its frames.

use crate::saved::{Edit, Kept};
use crate::send::name;
use egui::{Button, Checkbox, Role, ScrollArea, TextEdit, TextStyle, Ui, WidgetInfo};
use std::sync::Arc;
use sw_can::bench::LANES_MAX;
use sw_can::id_text;
use sw_can::table::FrameTable;
use sw_dbc::{Database, Message, Signal, lane_name};
use ve_theme::{Tip, Tone, UiExt as _, props};
use ww_can_bus::CanId;
use ww_si::Count;
use ww_si::units::Item;

/// Mistakes shown before the rest is folded away.
const FAULTS_SHOWN: usize = 3;
/// Height of the list of signals, in points.
const LIST_HEIGHT: f32 = 160.0;
/// Width of the field that finds a signal, in points.
const FIND_WIDTH: f32 = 160.0;

/// A signal of the file.
struct Line {
    /// The identifier of its message.
    id: CanId,
    /// The name of its lane.
    lane: String,
    unit: String,
    /// What a search looks through: the lane and the identifier in small letters.
    text: String,
}

/// The signals of the file as the list shows them. They are put in order anew only when the file, the search or the
/// identifiers that occur are others: a file has thousands.
#[derive(Default)]
pub(super) struct List {
    /// What the name of a signal holds that is looked for.
    find: String,
    /// The file the lines are of.
    of: Option<Arc<Database>>,
    lines: Vec<Line>,
    /// The search and the identifiers with frames that [Self::shown] was made for.
    found: String,
    occurring: Vec<CanId>,
    /// The lines that are shown, by their places, those with frames first.
    shown: Vec<usize>,
    /// How many messages of the file have frames.
    messages: usize,
}

impl List {
    /// The lanes among `ticked` that the file has.
    pub(super) fn ticked(&self, ticked: &[String]) -> Vec<String> {
        let lanes = self.lines.iter().map(|line| &line.lane);
        lanes.filter(|lane| ticked.contains(lane)).cloned().collect()
    }

    /// Follows the file `database`, the frames of `table` and the search.
    fn follow(&mut self, database: &Arc<Database>, table: &FrameTable) {
        let is_new = !self.of.as_ref().is_some_and(|of| Arc::ptr_eq(of, database));
        if is_new {
            self.of = Some(Arc::clone(database));
            self.lines = lines(database);
        }
        let find = self.find.trim().to_lowercase();
        let occurring = || table.rows().map(|(id, _)| *id);
        if !is_new && find == self.found && occurring().eq(self.occurring.iter().copied()) {
            return;
        }
        // in order, as the table gives them
        self.occurring = occurring().collect();
        let has_frames = |id: CanId| self.occurring.binary_search(&id).is_ok();
        let found = self.lines.iter().enumerate().filter(|(_, line)| line.text.contains(&find));
        let (first, rest): (Vec<_>, Vec<_>) = found.partition(|(_, line)| has_frames(line.id));
        self.shown = first.into_iter().chain(rest).map(|(at, _)| at).collect();
        self.messages = database.messages.iter().filter(|(id, _)| has_frames(**id)).count();
        self.found = find;
    }

    /// Draws the signals of `database`, each with its tick and the count of its frames in `table`.
    pub(super) fn ui(&mut self, ui: &mut Ui, kept: &mut Kept, (database, table): (&Arc<Database>, &FrameTable)) {
        let off = kept.off().map(str::to_owned);
        let ticked = kept.seen().lanes.clone();
        self.follow(database, table);
        let mut edit = self.head(ui, database, (&ticked, off.as_deref()));
        // the search may be another one now
        self.follow(database, table);
        if self.shown.is_empty() {
            ui.muted_label("The file has no such signal.");
        }
        let height = ui.text_style_height(&TextStyle::Body).max(ui.spacing().interact_size.y);
        let area = ScrollArea::vertical()
            .id_salt("can.signals.list")
            .max_height(LIST_HEIGHT)
            .auto_shrink([false, true]);
        area.show_rows(ui, height, self.shown.len(), |ui, seen| {
            let shown = self.shown.get(seen).unwrap_or_default();
            for line in shown.iter().filter_map(|at| self.lines.get(*at)) {
                let count = table.row(line.id).map(|row| row.count);
                edit = tick(ui, (line, count), &ticked, off.as_deref()).or(edit.take());
            }
        });
        if let Some(edit) = edit {
            kept.edit(edit);
        }
    }

    /// Draws the search, the counts and the way to untick all; the change it asks for. `off` says why nothing can be changed.
    fn head(&mut self, ui: &mut Ui, database: &Database, (ticked, off): (&[String], Option<&str>)) -> Option<Edit> {
        ui.horizontal_wrapped(|ui| {
            let find = ui.add(TextEdit::singleline(&mut self.find).hint_text("find a signal").desired_width(FIND_WIDTH));
            name(&find, Role::TextInput, "Find a signal");
            Tip::new("Find a signal")
                .text("Shows the signals whose name, message or identifier holds this")
                .show(find);
            let count = ui.muted_label(format!("{} of at most {} ticked", ticked.len(), LANES_MAX.get()));
            Tip::new("Ticked")
                .text("How many signals get a lane of their own, those of another file too")
                .show(count);
            let occurring = ui.muted_label(format!("{} of {} messages have frames", self.messages, database.messages.len()));
            Tip::new("Messages with frames")
                .text("How many messages of the file occur in the table below; their signals come first in the list")
                .show(occurring);
            let why = off.or_else(|| ticked.is_empty().then_some("No signal is ticked"));
            let none = ui.add_enabled(why.is_none(), Button::new("Untick all"));
            let none = Tip::new("Untick all").text("No signal gets a lane of its own").off_because(why).show(none);
            none.clicked().then_some(Edit::NoLanes)
        })
        .inner
    }
}

/// The signals of `database`, in the order of its messages.
fn lines(database: &Database) -> Vec<Line> {
    let messages = database.messages.iter();
    let signals = messages.flat_map(|(id, message)| message.signals.iter().map(move |signal| (*id, message, signal)));
    let line = |(id, message, signal): (CanId, &Message, &Signal)| {
        let lane = lane_name(message, signal);
        let text = format!("{lane} {}", id_text(id)).to_lowercase();
        Line { id, lane, unit: signal.unit_text().to_owned(), text }
    };
    signals.map(line).collect()
}

/// Draws the tick of the signal of `line`, whose message has `count` frames; the change it asks for.
fn tick(ui: &mut Ui, (line, count): (&Line, Option<Count<Item, u64>>), ticked: &[String], off: Option<&str>) -> Option<Edit> {
    let Line { id, lane, unit, .. } = line;
    let mut is_on = ticked.contains(lane);
    let is_full = !is_on && ticked.len() >= LANES_MAX.get() as usize;
    let why = off.or_else(|| is_full.then_some("As many signals are ticked as get a lane: untick one first"));
    let text = if unit.is_empty() {
        lane.clone()
    } else {
        format!("{lane}  [{unit}]")
    };
    ui.horizontal(|ui| {
        let tick = ui.add_enabled(why.is_none(), Checkbox::new(&mut is_on, text));
        tick.widget_info(|| WidgetInfo::selected(Role::CheckBox, tick.enabled(), is_on, lane));
        let about = format!("A signal of the message {}. A tick gives it a lane of its own on the timeline", id_text(*id));
        let tick = Tip::new(lane.as_str()).text(about).off_because(why).show(tick);
        let frames = match count.map(Count::get) {
            None => ui.muted_label("no frame"),
            Some(1) => ui.label("1 frame"),
            Some(count) => ui.label(format!("{count} frames")),
        };
        Tip::new("Frames").text("How many frames of its message the table below has").show(frames);
        tick.changed().then(|| Edit::Lane(lane.clone(), is_on))
    })
    .inner
}

/// Draws what the file leaves unsaid, and its mistakes with their lines, the first few outside the fold.
pub(super) fn faults(ui: &mut Ui, database: &Database) {
    if let Some(unmarked) = &database.unmarked {
        props::hint(ui, unmarked.to_string());
    }
    let (first, rest) = database.problems.split_at(FAULTS_SHOWN.min(database.problems.len()));
    if first.is_empty() {
        return;
    }
    props::notice(ui, Tone::Warn, "The file has mistakes. What cannot be read is left out, the rest holds:");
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

#[cfg(test)]
mod tests {
    use super::*;
    use sw_can::table::Came;

    /// Three messages, one signal each.
    const FILE: &[u8] = b"BO_ 256 Engine: 8 Ecu\n SG_ Speed : 0|16@1+ (1,0) [0|0] \"rpm\" Dash\nBO_ 512 Body: 8 Ecu\n SG_ Door : 0|1@1+ (1,0) [0|0] \"\" Dash\nBO_ 768 Brake: 8 Ecu\n SG_ Speed : 0|16@1+ (1,0) [0|0] \"\" Dash\n";

    fn lanes(list: &List) -> Vec<&str> {
        list.shown.iter().map(|at| list.lines[*at].lane.as_str()).collect()
    }

    #[test]
    fn the_messages_that_occur_come_first_and_a_search_finds_names_and_identifiers() {
        let database = Arc::new(sw_dbc::parse(FILE));
        let mut table = FrameTable::default();
        let mut list = List::default();
        list.follow(&database, &table);
        assert_eq!((lanes(&list), list.messages), (vec!["Engine.Speed", "Body.Door", "Brake.Speed"], 0));

        let id = CanId::standard(0x300).expect("11 bits");
        table.push(Came {
            at: None,
            frame: sw_can::data_frame(id, &[1, 2]).expect("a frame"),
        });
        list.follow(&database, &table);
        assert_eq!((lanes(&list), list.messages), (vec!["Brake.Speed", "Engine.Speed", "Body.Door"], 1));

        " sPEED ".clone_into(&mut list.find);
        list.follow(&database, &table);
        assert_eq!(lanes(&list), ["Brake.Speed", "Engine.Speed"]);
        "200".clone_into(&mut list.find);
        list.follow(&database, &table);
        assert_eq!(lanes(&list), ["Body.Door"]);
        assert_eq!(list.ticked(&["Body.Door".to_owned(), "Other.Signal".to_owned()]), ["Body.Door"]);
    }
    #[test]
    fn a_file_of_2000_signals_is_put_in_order_once() {
        let messages = (0..2_000).map(|id| format!("BO_ {id} M{id}: 8 Ecu\n SG_ S : 0|8@1+ (1,0) [0|0] \"\" Dash\n"));
        let database = Arc::new(sw_dbc::parse(messages.collect::<String>().as_bytes()));
        let mut table = FrameTable::default();
        let mut push = |id| {
            let id = CanId::standard(id).expect("11 bits");
            table.push(Came { at: None, frame: sw_can::data_frame(id, &[1]).expect("a frame") });
            table.clone()
        };
        let mut list = List::default();
        list.follow(&database, &push(0x700));
        assert_eq!((list.shown.len(), list.shown.first()), (2_000, Some(&0x700)));
        let (lines, shown) = (list.lines.as_ptr(), list.shown.as_ptr());
        list.follow(&database, &push(0x700));
        assert_eq!((list.lines.as_ptr(), list.shown.as_ptr()), (lines, shown), "another frame of it changes no order");
        list.follow(&database, &push(5));
        assert_eq!(list.lines.as_ptr(), lines, "the file is taken apart once");
        assert_eq!(list.shown.get(..2), Some(&[5, 0x700][..]));
    }
}

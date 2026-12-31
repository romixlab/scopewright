//! The frames and losses as they came. The table follows the end until the person scrolls up or opens a row; then it holds
//! the lines in sight while new ones come and old ones go, says so, and offers to go back.

use super::below::{Below, NOTHING, name};
use super::by_id::message_cell;
use super::columns::{Column, Grid, LINE_BYTES, bytes, mono};
use super::folds::{At, Folds};
use super::{hex, time_text};
use egui::{Button, ScrollArea, Ui};
use std::collections::BTreeSet;
use sw_can::id_text;
use sw_can::table::{Came, Entry, FrameTable, Place};
use sw_dbc::Database;
use ve_theme::{Tip, Tokens, UiExt as _};
use ww_si::Count;
use ww_si::units::Item;

const TIME: usize = 0;
const IDENTIFIER: usize = 1;
const LENGTH: usize = 2;
const DATA: usize = 3;
const MESSAGE: usize = 4;

/// The columns, in the order of the places above.
const COLUMNS: [Column; 5] = [
    Column {
        head: "Time",
        about: "When the frame was received, in seconds: of the device's clock, or since the first frame of a recorded track.",
        chars: 16.0,
        order: None,
    },
    Column {
        head: "Identifier",
        about: "The identifier in hex: 3 digits for 11 bits, 8 for 29.",
        chars: 12.0,
        order: None,
    },
    Column {
        head: "Length",
        about: "How many bytes of data the frame has.",
        chars: 8.0,
        order: None,
    },
    Column {
        head: "Data",
        about: "The bytes of the frame in hex.",
        chars: 26.0,
        order: None,
    },
    Column {
        head: "Message",
        about: "The name a DBC file gives the identifier.",
        chars: 24.0,
        order: None,
    },
];

/// How far from the end still counts as the end, in points.
const NEAR: f32 = 0.5;

/// What the person set for the frames as they came.
#[derive(Clone, Default)]
pub(super) struct AsCame {
    open: BTreeSet<Place>,
    /// The line the table holds; `None` while it follows the end.
    held: Option<Held>,
}

/// The first line in sight of a table that does not follow the end.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Held {
    /// The entry of the line.
    place: Place,
    /// How many lines below the entry's own it is.
    below: usize,
    /// From the top of the line to the top of the view, in points.
    into: f32,
    /// The scroll offset it was seen at.
    offset: f32,
}

impl Held {
    /// The offset at which the line stands where it was, `step` the height of a line; the top once its entry is gone.
    fn offset_in(&self, table: &FrameTable, folds: &Folds, step: f32) -> f32 {
        let at = table.position(self.place);
        at.map_or(0.0, |row| ((folds.line_of(row) + self.below) as f32 * step + self.into).max(0.0))
    }
}

impl AsCame {
    /// Goes to the end and follows it.
    pub(super) fn follow(&mut self) {
        self.held = None;
    }

    /// Says whether the table follows the end, and offers to go back to it.
    pub(super) fn strip(&mut self, ui: &mut Ui) {
        let is_held = self.held.is_some();
        let back = ui.add_enabled(is_held, Button::new("Back to the end"));
        let off = (!is_held).then_some("The table follows the last frame; scroll up to stop it");
        if Tip::new("Back to the end")
            .text("Go to the last frame and follow it")
            .off_because(off)
            .show(back)
            .clicked()
        {
            self.follow();
        }
        let (text, about) = if self.held.is_some() {
            (
                "Stopped here; new frames come below",
                "The table holds these rows, as you scrolled up or opened one",
            )
        } else {
            ("Follows the last frame", "The last frame stays in sight; scroll up to stop")
        };
        let state = ui.muted_label(text);
        Tip::new("Following").text(about).show(state);
    }

    /// Draws the entries of `table`.
    pub(super) fn ui(&mut self, ui: &mut Ui, table: &FrameTable, names: Option<&Database>) {
        self.open = self.open.split_off(&table.first());
        let grid = Grid::new(ui, &COLUMNS);
        grid.widen(ui);
        grid.heads(ui, None);
        let folds = self.folds(table, names);
        let gap = ui.spacing().item_spacing.y;
        let step = grid.height + gap;
        let end = (folds.total() as f32 * step - gap - ui.available_height()).max(0.0);
        let mut area = ScrollArea::vertical().id_salt("can.frames").auto_shrink(false);
        // the offset is set only where the lines moved under it, so that the scrolling of the person goes on by itself
        match &self.held {
            None => area = area.vertical_scroll_offset(end),
            Some(held) => {
                let offset = held.offset_in(table, &folds, step);
                if (offset - held.offset).abs() > NEAR / 2.0 {
                    area = area.vertical_scroll_offset(offset);
                }
            }
        }
        let mut toggled = None;
        let shown = area.show_rows(ui, grid.height, folds.total(), |ui, seen| {
            let first = seen.start;
            for line in seen {
                let clicked = self.line(ui, &grid, (line, folds.at(line)), table, names);
                toggled = clicked.or(toggled);
            }
            first
        });
        let (offset, last) = (shown.state.clamped_offset().y, shown.content_size.y - shown.inner_rect.height());
        let at_end = offset >= last - NEAR;
        // a row that opens at the end holds the table, else its lines would leave the view with the next frames
        self.held = if at_end && toggled.is_none() {
            None
        } else {
            let at = folds.at(shown.inner);
            table.entry(at.row).map(|(place, _)| Held {
                place,
                below: at.below.map_or(0, |below| below + 1),
                into: offset - shown.inner as f32 * step,
                offset,
            })
        };
        if let Some(place) = toggled
            && !self.open.remove(&place)
        {
            self.open.insert(place);
        }
    }

    /// Draws the line `nth`, which lies `at` an entry of `table`. The entry when its fold was clicked.
    fn line(&self, ui: &mut Ui, grid: &Grid, (nth, at): (usize, At), table: &FrameTable, names: Option<&Database>) -> Option<Place> {
        let (place, entry) = table.entry(at.row)?;
        match (entry, at.below) {
            (Entry::Frame(came), Some(below)) => {
                Below::new(&came.frame, names).ui(ui, (grid, DATA), (nth, below), None);
                None
            }
            (Entry::Frame(came), None) => self.row(ui, grid, nth, (place, came), names).then_some(place),
            (Entry::Lost(count), _) => {
                lost(ui, grid, nth, *count);
                None
            }
        }
    }

    /// The lines of all entries, the open ones with those below them.
    fn folds(&self, table: &FrameTable, names: Option<&Database>) -> Folds {
        let open = self.open.iter().filter_map(|place| {
            let at = table.position(*place)?;
            match table.entry(at)? {
                (_, Entry::Frame(came)) => Some((at, Below::new(&came.frame, names).lines())),
                (_, Entry::Lost(_)) => None,
            }
        });
        Folds::new(table.recent().len(), open)
    }

    /// Draws a frame as the line `nth`. True when its fold was clicked.
    fn row(&self, ui: &mut Ui, grid: &Grid, nth: usize, (place, came): (Place, &Came), names: Option<&Database>) -> bool {
        let (frame, at) = (&came.frame, time_text(came.at));
        let (id, data) = (id_text(frame.id), &frame.data);
        let whole = format!("{at}  {id}  {}  {} {}", data.len(), hex(data), name(names, frame.id));
        let line = grid.line(ui, nth, &whole);
        let why = (Below::new(frame, names).lines() == 0).then_some(NOTHING);
        let fold = ui.scope_id().with(("can.frame.fold", place));
        let is_clicked = grid.fold(ui, line, fold, (format!("Fold of {id} at {at}").as_str(), self.open.contains(&place), why));

        let time = grid.cell(ui, line, TIME, mono(format!("{at:>14}")));
        Tip::new("Time")
            .text("When it was received, in seconds: of the device's clock, or since the first frame of a recorded track")
            .show(time);
        let kind = if frame.id.is_extended() {
            "An identifier of 29 bits"
        } else {
            "An identifier of 11 bits"
        };
        Tip::new("Identifier").text(kind).show(grid.cell(ui, line, IDENTIFIER, mono(id)));
        let length = grid.cell(ui, line, LENGTH, mono(format!("{:>2}", data.len())));
        Tip::new("Length").text("Bytes of data").show(length);
        let shown = bytes(ui, data, 0, None);
        let about = if data.len() > LINE_BYTES {
            "The first bytes of the frame, in hex; the fold of the row opens the others"
        } else {
            "The bytes of the frame, in hex"
        };
        Tip::new("Data").text(about).show(grid.cell(ui, line, DATA, shown));
        message_cell(ui, (grid, MESSAGE), line, names, frame.id);
        is_clicked
    }
}

/// Draws a loss as the line `nth`: `count` frames that did not come.
fn lost(ui: &mut Ui, grid: &Grid, nth: usize, count: Count<Item, u64>) {
    let text = match count.get() {
        1 => "1 frame lost here".to_owned(),
        count => format!("{count} frames lost here"),
    };
    let warn = Tokens::of_ui(ui).colors.warn;
    let line = grid.line(ui, nth, &text);
    let shown = grid.stretch(ui, line, (grid.start(IDENTIFIER), f32::INFINITY), mono(text).color(warn));
    Tip::new("Lost frames")
        .text("The device or the link dropped them between the frames above and below")
        .show(shown);
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_can::table::RECENT_MAX;
    use ww_can_bus::CanId;

    fn push(table: &mut FrameTable) {
        let id = CanId::standard(1).expect("11 bits");
        let frame = sw_can::data_frame(id, &[0; 20]).expect("a frame");
        table.push(Came { at: None, frame });
    }

    #[test]
    fn a_held_line_stays_while_older_frames_go() {
        let mut table = FrameTable::default();
        for _ in 0..RECENT_MAX.get() {
            push(&mut table);
        }
        let mut came = AsCame::default();
        let open = table.entry(3).expect("an entry").0;
        came.open.insert(open);
        let place = table.entry(10).expect("an entry").0;
        let held = Held { place, below: 0, into: 2.0, offset: 0.0 };
        // the row 3 has two lines of data below it
        assert_eq!(held.offset_in(&table, &came.folds(&table, None), 10.0), 122.0);
        push(&mut table);
        assert_eq!(held.offset_in(&table, &came.folds(&table, None), 10.0), 112.0);
        for _ in 0..4 {
            push(&mut table);
        }
        assert_eq!(held.offset_in(&table, &came.folds(&table, None), 10.0), 52.0, "the open row is gone");
        for _ in 0..6 {
            push(&mut table);
        }
        assert_eq!(held.offset_in(&table, &came.folds(&table, None), 10.0), 0.0, "the line is gone");
    }
}

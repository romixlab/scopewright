//! The heads of the event table as fields to drag (TL-383): a column is a field of the items of its track, dropped on a lane or
//! an axis, and offered the same in a menu.
//!
//! The table widget drags a column by its number, to put it beside another one. Outside the table that is of no use, so a column
//! that is dragged goes on as a [DraggedField], and over the table it is its number again.

use egui::{Button, DragAndDrop, Rect, Response, Ui};
use egui_tabular::ColumnUid;
use eventfull_view::table::{Column, EventTable};
use std::sync::Arc;
use sw_api_types::{SessionId, TrackId};
use sw_capture::Captures;
use sw_commands::Commands;
use sw_fields_ui::{self as field, DraggedField, Puts};
use sw_panels::Api;
use ve_theme::Tip;

/// The columns of an event table that can be dragged.
#[derive(Default)]
pub(crate) struct Heads {
    /// The looks and the end of the events that [Self::fields] are of.
    of: Option<(u64, u64)>,
    fields: Vec<DraggedField>,
    /// Where the table was drawn last.
    drawn: Option<Rect>,
    puts: Puts,
}

/// Whether a column of another table was dragged before this one was drawn.
pub(crate) struct Dragging {
    is_foreign: bool,
}

/// The name of the column `uid` of `table`; `None` for one of the times, which every item has.
fn name_of(table: &EventTable, uid: ColumnUid) -> Option<&str> {
    let column = table.columns().nth(usize::try_from(uid.0).ok()?)?;
    matches!(column, Column::Field(_)).then(|| table.head(column).map(|head| head.name)).flatten()
}

/// The one of `fields` that a column called `name` holds: by its whole path, or by its last name where only one has that.
fn field_of<'f>(fields: &'f [DraggedField], name: &str) -> Option<&'f DraggedField> {
    let whole = fields.iter().find(|field| field.path() == Some(name));
    whole.or_else(|| {
        let is_last = |field: &&DraggedField| field.path().and_then(|path| path.rsplit('.').next()) == Some(name);
        let mut ending = fields.iter().filter(is_last);
        ending.next().filter(|_| ending.next().is_none())
    })
}

impl Heads {
    /// Reads the fields of `track`, called `name`, when the looks changed or events came: `read_to` is their end. A track of
    /// another project than the one in front has none, as a command reads that one.
    pub(crate) fn read(&mut self, (commands, captures): (&Commands, &Captures), (track, name): (TrackId, &str), read_to: u64) {
        let of = (commands.looks_revision(), read_to);
        if self.of == Some(of) {
            return;
        }
        self.of = Some(of);
        let is_front = Arc::ptr_eq(captures.store(), commands.captures().store());
        self.fields = if is_front {
            field::of_recorded(commands, track, name)
        } else {
            Vec::new()
        };
    }

    /// Draws the button with the menu of the fields, and sends what was chosen there.
    pub(crate) fn menu(&mut self, ui: &mut Ui, project: SessionId, api: Option<&Api>) {
        let off = self.fields.is_empty();
        let why = off.then_some("The track has no field that a view shows, or its project is not in front");
        let about = "Shows a column in a lane of the timeline or on an axis of an XY view. A drag of its head does the same.";
        let button = ui.add_enabled(!off, Button::new("Fields").small());
        let button = Tip::new("Fields").text(about).off_because(why).show(button);
        if let Some(chosen) = field::click_menu(&button, project, &self.fields) {
            self.puts.send(ui.ctx(), api, chosen);
        }
        self.puts.frame(ui.ctx());
    }

    /// Gives a column of `table` that is dragged over it back to the table widget, which puts it beside another.
    pub(crate) fn before(&self, ui: &Ui, table: Option<&EventTable>) -> Dragging {
        let is_foreign = DragAndDrop::has_payload_of_type::<ColumnUid>(ui.ctx());
        if let Some(dragged) = field::dragged(ui.ctx())
            && self.drawn.is_some_and(|drawn| ui.rect_contains_pointer(drawn))
            && let Some(table) = table
        {
            let is_own = |uid: &ColumnUid| name_of(table, *uid).and_then(|name| field_of(&self.fields, name)) == Some(&*dragged);
            if let Some(uid) = (0_u32..).map(ColumnUid).take(table.columns().count()).find(is_own) {
                DragAndDrop::set_payload(ui.ctx(), uid);
            }
        }
        Dragging { is_foreign }
    }

    /// Makes a column of `table`, drawn as `response`, that is dragged by its head a [DraggedField] for whoever is drawn next.
    pub(crate) fn after(&mut self, ui: &Ui, dragging: Dragging, (table, response): (Option<&EventTable>, Option<&Response>)) {
        self.drawn = response.map(|response| response.rect);
        let uid = DragAndDrop::payload::<ColumnUid>(ui.ctx()).filter(|_| !dragging.is_foreign);
        let name = uid.zip(table).and_then(|(uid, table)| name_of(table, *uid));
        if let Some(field) = name.and_then(|name| field_of(&self.fields, name)) {
            DragAndDrop::set_payload(ui.ctx(), field.clone());
        }
    }
}

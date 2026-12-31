//! The inspector of the selection, driven by the shared view, and what every track says at the playhead.
//!
//! [Inspector] draws the right panel of a window. The details of an entry of the Data page come from the page itself, through
//! `sw_panels::inspected`; those of an item selected on the timeline, in a table or in a terminal are still to come. While
//! nothing is picked, and on a tab beside the details, it lists the value of every track at the playhead (TL-382).

mod copying;
mod fields;
mod list;
mod look;
mod reads;
mod rows;
mod words;

use crate::list::List;
use egui::{Rect, Ui, UiBuilder, vec2};
use std::sync::{Arc, Mutex, Weak};
use sw_commands::Commands;
use sw_panels::Api;
use sw_panels::inspected::{self, Details, Inspected};
use ve_theme::props::Segmented;
use ve_theme::{Tip, UiExt as _};

// The edge of the crate map; the `as _` goes once code names the crate.
use sw_capture as _;

/// The inspector's title, in the right panel's header.
pub const INSPECTOR_TITLE: &str = "Inspector";

/// What the inspector says with nothing selected.
const INSPECTOR_EMPTY: &str = "Nothing selected";
/// The name of the list, on its tab and as its heading.
const AT_THE_PLAYHEAD: &str = "At the playhead";

/// What the panel shows while something is picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Details,
    Playhead,
}

/// The inspector of a window.
pub struct Inspector {
    list: List,
    tab: Tab,
    /// The details shown in the last frame: others go first.
    known: Option<Weak<Mutex<dyn Inspected>>>,
}

impl Inspector {
    /// The inspector of the window whose session is `commands`, read through `api`.
    pub fn new(api: Api, commands: Commands) -> Self {
        Self { list: List::new(api, commands), tab: Tab::Details, known: None }
    }

    /// Draws `details`, what is picked in the window, and the list on a tab beside them; the list alone without them.
    pub fn ui(&mut self, ui: &mut Ui, details: Option<&Details>) {
        let now = details.map(Arc::downgrade);
        let is_same = match (&self.known, &now) {
            (Some(known), Some(now)) => known.ptr_eq(now),
            (None, None) => true,
            _ => false,
        };
        if !is_same {
            (self.known, self.tab) = (now, Tab::Details);
        }
        let Some(details) = details else {
            nothing_selected(ui);
            return self.list_ui(ui);
        };
        let tabs = Segmented::new(&mut self.tab)
            .id_salt("inspector.tabs")
            .item(Tab::Details, "Details", "What was picked last in the window")
            .item(Tab::Playhead, AT_THE_PLAYHEAD, "What every track of the project says at the playhead")
            .fill_width();
        tabs.show(ui);
        match self.tab {
            Tab::Details => below(ui, |ui| inspected::show(ui, details)),
            Tab::Playhead => self.list_ui(ui),
        }
    }

    fn list_ui(&mut self, ui: &mut Ui) {
        // the panel scrolls what is higher than it: the list takes the room left and scrolls by itself
        let height = (ui.clip_rect().bottom() - ui.tokens().space.s - ui.cursor().top()).max(0.0);
        let room = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), height));
        ui.scope_builder(UiBuilder::new().max_rect(room), |ui| self.list.ui(ui));
    }
}

/// Draws what `draw` draws with the rest of the panel below the cursor as all that is seen of it.
fn below(ui: &mut Ui, draw: impl FnOnce(&mut Ui)) {
    let mut seen = ui.clip_rect();
    // what is drawn there counts the margin above it as the panel has it
    seen.min.y = seen.min.y.max(ui.cursor().top() - ui.tokens().space.s);
    ui.scope(|ui| {
        ui.set_clip_rect(seen);
        draw(ui);
    });
}

fn nothing_selected(ui: &mut Ui) {
    // TODO(AI-1): an edit of a field runs the command that writes it (a register, a property).
    let empty = ui.muted_label(INSPECTOR_EMPTY);
    Tip::new(INSPECTOR_EMPTY)
        .text(
            "Select an item on the timeline or in a table: its fields, bit fields and register names show here. An entry picked \
             on the Data page shows what it holds, where it came from and what can be done with it.",
        )
        .show(empty);
}

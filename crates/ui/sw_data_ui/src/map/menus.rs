//! The menus that lie over a map, at the names of its axes and of its bar of colours (DATA-10).

use super::{MapView, Way, controls};
use crate::controls::spot::{self, CARET, Lies, Sign};
use egui::{Popup, Ui};
use eventfull_dataset_view::MapSpec;
use sw_panels::shown_name;
use ve_chart::{AxisPart, AxisSide, NameRoom};
use ve_theme::Tip;

/// What the menu at the bar of colours is called.
const COLOUR_BAR: &str = "Colour bar";

impl MapView {
    /// Whether a cell drawn is several of the grid.
    fn is_merged(&self) -> bool {
        self.read.as_ref().is_some_and(|read| read.merged)
    }

    /// Keeps room after each name for the caret of its menu.
    pub(super) fn make_name_room(&mut self) {
        let mut room = NameRoom::default();
        room.after = CARET;
        self.view.set_name_room(room);
    }

    /// The menus at the names of the axes and of the bar of colours, over the map that `lies` says.
    pub(super) fn menus(&mut self, ui: &Ui, lies: &Lies, spec: &mut MapSpec) {
        let merged = self.is_merged();
        for (way, side) in [(Way::Across, AxisSide::Across), (Way::Up, AxisSide::Up)] {
            let named = spot::named(self.view.scene(), lies, AxisPart::Axis(side));
            let rect = named.map_or_else(|| spot::bare(lies, side), |(rect, _)| rect);
            let (name, about) = controls::axis_names(way);
            let now = shown_name(if way == Way::Across { &spec.across } else { &spec.up });
            let button = spot::button(ui, (ui.scope_id().with(("map-axis", name)), rect), Sign::Caret, name);
            let button = Tip::new(name).value(now.as_str()).text(about).show(button);
            let (source, choices) = (&*self.grid.source, &mut self.choices);
            Popup::menu(&button).show(|ui| controls::axis_menu(ui, source, way, (&mut *spec, choices)));
        }
        let named = spot::named(self.view.scene(), lies, AxisPart::Colours);
        let rect = named.map_or_else(|| spot::bare(lies, AxisSide::Right), |(rect, _)| rect);
        let button = spot::button(ui, (ui.scope_id().with("map-colours"), rect), Sign::Caret, COLOUR_BAR);
        let about = "Opens which number of each cell is shown, its colours, and where they end.";
        let button = Tip::new(COLOUR_BAR).text(about).show(button);
        let (source, choices) = (&*self.grid.source, &mut self.choices);
        Popup::menu(&button).show(|ui| controls::numbers(ui, source, spec, choices, merged));
    }

    /// The same menus in a row, while there is no map: they are the way to one that can be read.
    pub(super) fn menus_row(&mut self, ui: &mut Ui, spec: &mut MapSpec) {
        let merged = self.is_merged();
        controls::row(ui, &*self.grid.source, (spec, &mut self.choices), merged);
    }
}

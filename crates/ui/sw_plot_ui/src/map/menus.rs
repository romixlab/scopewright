//! The menus that lie over a map, at the names of its axes and of its bar of colours (DATA-10).

use super::{MapView, Way, controls};
use crate::controls::spot::{self, CARET, Lies, Sign};
use egui::{Id, Popup, Ui};
use eventfull_dataset_view::MapSpec;
use sw_panels::shown_name;
use ve_chart::{AxisPart, AxisSide, NameRoom};
use ve_theme::Tip;

/// What the menu at the bar of colours is called.
const COLOUR_BAR: &str = "Colour bar";

/// The button at the name of the axis that lies `way`.
fn axis_id(ui: &Ui, way: Way) -> Id {
    ui.scope_id().with(("map-axis", controls::axis_names(way).0))
}

fn colours_id(ui: &Ui) -> Id {
    ui.scope_id().with("map-colours")
}

/// The tips of the menus over the map of `spec`, as these lay in the last frame. They come before the map: it has a tip of
/// its own over a name that is cut, and only the first one of a frame shows.
pub(super) fn menu_tips(ui: &Ui, spec: &MapSpec) {
    for way in [Way::Across, Way::Up] {
        if let Some(button) = ui.ctx().read_response(axis_id(ui, way)) {
            let (name, about) = controls::axis_names(way);
            let now = shown_name(if way == Way::Across { &spec.across } else { &spec.up });
            Tip::new(name).value(now).text(about).show(button);
        }
    }
    if let Some(button) = ui.ctx().read_response(colours_id(ui)) {
        let about = "Opens which number of each cell is shown, its colours, and where they end.";
        Tip::new(COLOUR_BAR).text(about).show(button);
    }
}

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
            let button = spot::button(ui, (axis_id(ui, way), rect), Sign::Caret, controls::axis_names(way).0);
            let (source, choices) = (&*self.grid.source, &mut self.choices);
            Popup::menu(&button).show(|ui| controls::axis_menu(ui, source, way, (&mut *spec, choices)));
        }
        let named = spot::named(self.view.scene(), lies, AxisPart::Colours);
        let rect = named.map_or_else(|| spot::bare(lies, AxisSide::Right), |(rect, _)| rect);
        let button = spot::button(ui, (colours_id(ui), rect), Sign::Caret, COLOUR_BAR);
        let (source, choices) = (&*self.grid.source, &mut self.choices);
        Popup::menu(&button).show(|ui| controls::numbers(ui, source, spec, choices, merged));
    }

    /// The same menus in a row, while there is no map: they are the way to one that can be read.
    pub(super) fn menus_row(&mut self, ui: &mut Ui, spec: &mut MapSpec) {
        let merged = self.is_merged();
        controls::row(ui, &*self.grid.source, (spec, &mut self.choices), merged);
    }
}

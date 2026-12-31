//! The menu that chooses what stands above the rows of a table: its plot, or a chart of the sciences.

use egui::{Button, ScrollArea, TextWrapMode, Ui};
use eventfull_dataset::Columns;
use sw_chart_tables::{Kind, kind_title, offers_of};
use ve_theme::Tip;

/// The plot of any column over any other.
const PLOT: &str = "Plot of columns";
const PLOT_ABOUT: &str = "Any column over any other, with a second axis, logarithmic axes and other tables underneath.";

/// The share of the window that the menu may take before it scrolls.
const HEIGHT_SHARE: f32 = 0.7;

/// What was chosen.
#[derive(Clone, Copy)]
pub(crate) enum Chosen {
    Plot,
    Kind(&'static Kind),
}

/// What the menu says of itself.
pub(crate) const ABOUT: &str = "What stands above the rows: the plot of the columns, or a chart of chemistry, physics, materials or \
                                radio that also reads its values.";

/// What the menu is called while `now` shows.
pub(crate) fn title(now: Option<&Kind>) -> String {
    now.map_or_else(|| PLOT.to_owned(), kind_title)
}

/// The menu of the kinds a table with `columns` has, `now` the one that shows. Those it lacks are off with the reason.
pub(crate) fn ui(ui: &mut Ui, now: Option<&Kind>, columns: &Columns) -> Option<Chosen> {
    let height_points = ui.ctx().content_rect().height() * HEIGHT_SHARE;
    let list = ScrollArea::vertical().max_height(height_points).min_scrolled_height(height_points);
    list.show(ui, |ui| {
        ui.style_mut().wrap_mode = Some(TextWrapMode::Extend);
        entries(ui, now, columns)
    })
    .inner
}

fn entries(ui: &mut Ui, now: Option<&Kind>, columns: &Columns) -> Option<Chosen> {
    let mut chosen = None;
    let plot = Tip::new(PLOT).text(PLOT_ABOUT).show(ui.add(Button::selectable(now.is_none(), PLOT)));
    if plot.clicked() {
        chosen = Some(Chosen::Plot);
    }
    for offer in offers_of(columns) {
        let title = kind_title(offer.kind);
        let is_shown = now.is_some_and(|now| now.name == offer.kind.name);
        let entry = ui.add_enabled(offer.off.is_none(), Button::selectable(is_shown, title.as_str()));
        let entry = Tip::new(title.as_str()).text(offer.kind.text).off_because(offer.off.as_deref()).show(entry);
        if entry.clicked() && !is_shown {
            chosen = Some(Chosen::Kind(offer.kind));
        }
    }
    chosen
}

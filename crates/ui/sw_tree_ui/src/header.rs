//! The view's header: the root trait and the API's version, how arrays and values show, and "open all".

use crate::dedicated;
use crate::label;
use crate::level::Draw;
use crate::request::Ask;
use crate::state::{Arrays, Values};
use egui::{Button, RichText, Ui, WidgetType};
use sw_tree::Path;
use ve_theme::UiExt as _;
use ve_theme::icons::ph;

/// Draws the header of the API `named` "crate x.y.z"; `walking` while "open all" reads the arrays on its way.
pub(crate) fn header(draw: &mut Draw<'_>, ui: &mut Ui, named: &str, walking: bool) {
    // It wraps at the view's width, so the controls never lie over the name.
    ui.horizontal_wrapped(|ui| {
        let root = RichText::new(&draw.model.root.trait_name).strong();
        ui.label(root).on_hover_text("The trait at the root of the device's API");
        ui.muted_label(named)
            .on_hover_text("The crate of the device's API and its version, as the device tells");
        ui.separator();
        arrays(draw, ui);
        ui.separator();
        values(draw, ui);
        ui.separator();
        let mut shown = !draw.settings.hide_docs;
        let about = "Show the API's doc comments above each item and trait";
        if ui.checkbox(&mut shown, "Docs").on_hover_text(about).changed() {
            draw.settings.hide_docs = !shown;
        }
        ui.separator();
        crate::level::fold_buttons(draw, ui, "", &Path::root());
        open_all(draw, ui, walking);
        ui.separator();
        crate::question::switch(draw, ui);
    });
}

/// The wand that opens a dedicated view for every place of a trait that has one.
fn open_all(draw: &mut Draw<'_>, ui: &mut Ui, walking: bool) {
    let why = if walking {
        Some("Reading the arrays on the way; the views open once they are read")
    } else if !dedicated::any_known(draw.model) {
        Some("No trait of this API has a dedicated view")
    } else {
        None
    };
    let accent = ui.tokens().colors.accent;
    let wand = ui.add_enabled(why.is_none(), Button::new(RichText::new(ph::MAGIC_WAND).color(accent)));
    let about = "Show UI for all known traits: open a dedicated view for every place of a trait that has one";
    let wand = wand.on_hover_text(about).on_disabled_hover_text(why.unwrap_or_default());
    label::name(&wand, WidgetType::Button, "Open all dedicated views");
    if wand.clicked() {
        draw.asks.push(Ask::OpenAll);
    }
}

/// How values are written: Rust expressions or the model's debug form.
fn values(draw: &mut Draw<'_>, ui: &mut Ui) {
    ui.label("Values:").on_hover_text("How answers and stream items are written");
    let values = &mut draw.settings.values;
    ui.selectable_value(values, Values::Rust, "Rust")
        .on_hover_text("Write values as Rust expressions, as the fields read them: Mode::Fast, q!(120 Ω)");
    ui.selectable_value(values, Values::Debug, "Debug")
        .on_hover_text("Write values as the model holds them, in Rust's debug form: every number with its type");
}

/// How arrays show: one element with a selector, or all; changing it opens or folds every trait.
fn arrays(draw: &mut Draw<'_>, ui: &mut Ui) {
    ui.label("Arrays:").on_hover_text("How the elements of arrays show");
    let modes = [
        (
            Arrays::Stack,
            "Stack",
            "Show one element of each array, with a selector of its index, each trait open",
        ),
        (Arrays::Unroll, "Unroll", "Show all elements of each array at once, each trait folded"),
    ];
    for (mode, text, about) in modes {
        let chosen = ui.selectable_label(draw.settings.arrays == mode, text).on_hover_text(about);
        if chosen.clicked() {
            draw.settings.arrays = mode;
            draw.asks.push(Ask::Fold { at: Path::root(), open: mode == Arrays::Stack });
        }
    }
}

//! The view's header: the root trait and the API's version, how arrays and values show, and "open all".

use crate::dedicated;
use crate::draw::Draw;
use crate::maker::Maker;
use crate::request::Ask;
use crate::state::{Arrays, Values};
use egui::{RichText, Ui};
use sw_tree::Path;
use ve_theme::segments::{Segment, Segments, picture};
use ve_theme::{Tip, UiExt as _};

/// Draws the header of the API `named` "crate x.y.z", with the control of the `maker` of panels; `walking` while "open all" reads
/// the arrays on its way.
pub(crate) fn header(draw: &mut Draw<'_>, ui: &mut Ui, (named, walking): (&str, bool), maker: &mut Maker) {
    // It wraps at the view's width, so the controls never lie over the name.
    ui.horizontal_wrapped(|ui| {
        let root = RichText::new(&draw.model.root.trait_name).strong();
        Tip::new("Root").text("The trait at the root of the device's API").show(ui.label(root));
        Tip::new("API")
            .text("The crate of the device's API and its version, as the device tells")
            .show(ui.muted_label(named));
        ui.separator();
        arrays(draw, ui);
        ui.separator();
        values(draw, ui);
        ui.separator();
        let mut shown = !draw.settings.hide_docs;
        let about = "Show the API's doc comments above each item and trait";
        let docs = ui.checkbox(&mut shown, "Docs");
        if Tip::new("Docs").text(about).show(docs).changed() {
            draw.settings.hide_docs = !shown;
        }
        ui.separator();
        crate::level::fold_buttons(draw, ui, ("", &Path::root()), Some(open_all(draw, walking)));
        ui.separator();
        crate::question::switch(draw, ui);
        ui.separator();
        maker.switch(ui);
    });
}

/// The wand that opens a dedicated view for every place of a trait that has one.
fn open_all(draw: &Draw<'_>, walking: bool) -> Segment {
    let why = if walking {
        Some("Reading the arrays on the way; the views open once they are read")
    } else if !dedicated::any_known(draw.model) {
        Some("No trait of this API has a dedicated view")
    } else {
        None
    };
    let about = "Show UI for all known traits: open a dedicated view for every place of a trait that has one";
    Segment::picture(picture::WAND, "Open all dedicated views", about).off_because(why)
}

/// How values are written: Rust expressions or the model's debug form.
fn values(draw: &mut Draw<'_>, ui: &mut Ui) {
    Tip::new("Values").text("How answers and stream items are written").show(ui.muted_label("Values"));
    let modes = [
        (
            Values::Rust,
            Segment::text("Rust", "Write values as Rust expressions, as the fields read them: Mode::Fast, q!(120 Ω)"),
        ),
        (
            Values::Debug,
            Segment::text("Debug", "Write values as the model holds them, in Rust's debug form: every number with its type"),
        ),
    ];
    let out = Segments::new("tree.values").choice(&draw.settings.values, modes).show(ui);
    if let Some(picked) = out.picked {
        draw.settings.values = picked;
    }
}

/// How arrays show: one element with a selector, or all; changing it opens or folds every trait.
fn arrays(draw: &mut Draw<'_>, ui: &mut Ui) {
    Tip::new("Arrays").text("How the elements of arrays show").show(ui.muted_label("Arrays"));
    let modes = [
        (
            Arrays::Stack,
            Segment::text("Stack", "Show one element of each array, with a selector of its index, each trait open"),
        ),
        (
            Arrays::Unroll,
            Segment::text("Unroll", "Show all elements of each array at once, each trait folded"),
        ),
    ];
    let out = Segments::new("tree.arrays").choice(&draw.settings.arrays, modes).show(ui);
    if let Some(mode) = out.picked {
        draw.settings.arrays = mode;
        draw.asks.push(Ask::Fold { at: Path::root(), open: mode == Arrays::Stack });
    }
}

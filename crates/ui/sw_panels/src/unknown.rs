//! The parts of a device's API this app knows no definition of, as one line that unfolds.

use egui::{RichText, TextStyle, TextWrapMode, Ui, WidgetText};
use ve_basics::FoldRest;
use ve_theme::{Tip, Tone, UiExt as _};

/// Why the parts are not known, for all of them.
const WHY: &str = "The device did not send their definitions, and this app has none. A newer Scopewright may know them, and so \
                   would firmware that sends the definitions with its API. Everything else of the device works.";
/// What the line's tooltip adds.
const UNFOLDS: &str = "Click to list them.";
/// The room the fold's triangle takes beside the text, in points.
const TRIANGLE_WIDTH: f32 = 24.0;

/// Draws one line that says how many parts of the API of the device `called` are not known to this app. Opened, it lists
/// each of `parts`, a name and why that one is not known, with the common reason once. The caller gives `ui` an id of its
/// own for each device.
pub fn unknown_parts(ui: &mut Ui, called: &str, parts: &[(&str, &str)]) {
    let text = match parts.len() {
        0 => return,
        1 => format!("{called}: 1 part of its API is not known to this app"),
        count => format!("{called}: {count} parts of its API are not known to this app"),
    };
    let ink = Tone::Warn.ink(&ui.tokens());
    let width = (ui.available_width() - TRIANGLE_WIDTH).max(TRIANGLE_WIDTH);
    let galley =
        WidgetText::from(RichText::new(text.as_str()).color(ink)).into_galley(ui, Some(TextWrapMode::Wrap), width, TextStyle::Body);
    let mut fold = FoldRest::new(ui, "unknown-parts");
    let header = fold.header(ui, galley);
    Tip::new(text.as_str()).text(format!("{WHY} {UNFOLDS}")).show(header);
    fold.body(ui, |ui| {
        ui.muted_label(WHY);
        for (name, why) in parts {
            Tip::new(*name).text(*why).show(ui.label(*name));
        }
    });
}

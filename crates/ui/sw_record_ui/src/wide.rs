//! The panel from [WIDE_FROM] on: the list beside a large level of the input selected in it.

use crate::drawn::Drawn;
use crate::model::{Ask, Key};
use crate::{list, meter};
use egui::{ScrollArea, Ui};

/// The width from which the panel is wide, in points.
pub const WIDE_FROM: f32 = 720.0;

/// Draws the list and the large level of the selected input; what the person asked for.
// TODO(REC-8): the two columns, a click that selects, the next input when the selected one goes
pub(crate) fn wide(ui: &mut Ui, drawn: &mut Drawn<'_>) -> Option<Ask> {
    let shown = drawn.shown;
    let selected = drawn.view.selected.clone();
    let source = shown.sources.iter().find(|source| Some(Key::of(&source.source)) == selected);
    let large = source.and_then(|source| meter::meter(ui, drawn, source, meter::Size::Large));
    let listed = ScrollArea::vertical().auto_shrink(false).show(ui, |ui| list::list(ui, drawn)).inner;
    large.or(listed)
}

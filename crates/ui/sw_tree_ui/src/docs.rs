//! The doc comments of the API above each item, and above a trait those of its definition too; the header's switch
//! hides them, saved with the view.

use egui::{Label, RichText, Ui};
use ve_theme::UiExt as _;
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiItemOwned};

/// The text of the doc lines `docs`, as the comment wrote it without its `///`.
pub(crate) fn text(docs: &[String]) -> String {
    let lines = docs.iter().map(|line| line.strip_prefix(' ').unwrap_or(line).trim_end());
    lines.collect::<Vec<_>>().join("\n").trim().to_owned()
}

/// Draws `docs` muted, when there are any.
pub(crate) fn draw(ui: &mut Ui, docs: &[String]) {
    let text = text(docs);
    if !text.is_empty() {
        let muted = ui.tokens().colors.text_muted;
        ui.add(Label::new(RichText::new(text).small().color(muted)).wrap());
    }
}

/// The docs above the item `item`: its own, and for a trait those of the trait's definition unless the same.
pub(crate) fn above(ui: &mut Ui, item: &ApiItemOwned, model: &ApiBundleOwned) {
    draw(ui, &item.docs);
    if let ApiItemKindOwned::Trait { .. } = item.kind
        && let Ok(level) = item.get_as_level(model)
        && level.docs != item.docs
    {
        draw(ui, &level.docs);
    }
}

#[cfg(test)]
mod tests {
    use super::text;

    #[test]
    fn the_text_drops_the_space_after_the_slashes_and_blank_ends() {
        let docs = [" Turns VBUS off.", "", "   Then on again.", ""].map(str::to_owned);
        assert_eq!(text(&docs), "Turns VBUS off.\n\n  Then on again.");
    }
}

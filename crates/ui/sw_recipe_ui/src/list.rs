//! A list that shows its first items and folds the rest.

use egui::Ui;
use ve_theme::Tip;

/// How many of a list are shown before the rest goes under a fold.
const FIRST: usize = 8;

/// Shows each of `items`: the first few, and the rest under a fold that says it holds more `what`.
pub fn listed<T>(ui: &mut Ui, what: &str, items: &[T], mut each: impl FnMut(&mut Ui, &T)) {
    let (first, rest) = items.split_at(items.len().min(FIRST));
    first.iter().for_each(|item| each(ui, item));
    if rest.is_empty() {
        return;
    }
    // spirit-level: allow(ui-more-count) the header of a fold that opens to every item
    let title = format!("{} more {what}", rest.len());
    let (header, _) = ve_basics::fold_rest(ui, ("step-list", what), title, |ui| {
        rest.iter().for_each(|item| each(ui, item));
    });
    Tip::new("The rest of the list").text("Opens or closes it.").show(header);
}

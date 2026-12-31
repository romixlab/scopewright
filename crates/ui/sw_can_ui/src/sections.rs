//! The folds between the send bar and the table: the timers, the saved frames and the signals. Their heads tell how much is
//! in them, so the frames keep the room.

use egui::Ui;
use egui::collapsing_header::CollapsingState;
use serde::{Deserialize, Serialize};
use ve_basics::FoldRest;
use ve_theme::Tip;

/// Which sections are open; saved with the panel's tab.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sections {
    /// The timers. `None` until the person opened or folded them: open while one runs.
    pub timers: Option<bool>,
    /// The saved frames.
    pub saved: bool,
    /// The signals of a DBC file.
    pub signals: bool,
}

/// Draws the head `title` with `count`, and below it what `add` draws while the section is open. `is_open` says whether it is,
/// whatever the window remembers; the answer is whether it is after a click.
pub(crate) fn section<R>(
    ui: &mut Ui,
    (title, count, about): (&str, &str, &str),
    is_open: bool,
    add: impl FnOnce(&mut Ui) -> R,
) -> (bool, Option<R>) {
    let salt = ("can.section", title);
    let mut state = CollapsingState::load_with_default_open(ui.ctx(), ui.make_persistent_id(salt), is_open);
    if state.is_open() != is_open {
        state.set_open(is_open);
        state.store(ui.ctx());
    }
    let mut fold = FoldRest::new(ui, salt).default_open(ui, is_open);
    let head = fold.header(ui, format!("{title} ({count})"));
    Tip::new(title).text(about.to_owned()).show(head);
    let is_open = fold.is_open();
    (is_open, fold.body(ui, add))
}

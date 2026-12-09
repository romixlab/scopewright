//! The inspector of the selection and the item table, driven by the shared view.
//!
//! [`inspector`] draws the right panel: the fields of the item selected anywhere (timeline, table, terminal).
//! Nothing can be selected yet, so it says what will appear there.

use egui::Ui;
use ve_theme::EmptyState;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_api as _;
use sw_capture as _;

/// The inspector's title, in the right panel's header.
pub const INSPECTOR_TITLE: &str = "Inspector";

/// What the inspector says with nothing selected.
const INSPECTOR_EMPTY: &str = "Nothing selected";

/// The inspector of the selection: empty until the shared view has one (AI-5).
pub fn inspector(ui: &mut Ui) {
    // TODO(AI-1): an edit of a field runs the command that writes it (a register, a property).
    let out = EmptyState::new(INSPECTOR_EMPTY)
        .text("Select an item on the timeline or in a table: its fields, bit fields and register names show here.")
        .show(ui);
    debug_assert!(out.clicked.is_none(), "the empty inspector offers no action");
}

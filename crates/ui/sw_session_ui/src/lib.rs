//! The Sources tree, the record controls and the session tabs.
//!
//! [`sources`] draws the Sources tab of the left panel: the devices and imports of the session with their
//! interfaces and tracks. A session has none yet, so the tab says what will appear there.

use egui::Ui;
use ve_theme::EmptyState;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_api as _;
use sw_session as _;

/// The Sources tab's title, in the left panel's header and on its rail.
pub const SOURCES_TITLE: &str = "Sources";

/// What the empty Sources tree says.
const SOURCES_EMPTY: &str = "No sources yet";

/// The Sources tree of the session: empty until devices and captures join one (PLAT-8).
pub fn sources(ui: &mut Ui) {
    // TODO(AI-1): a click on a track's checkbox or row runs the command that records, shows or selects it.
    let out = EmptyState::new(SOURCES_EMPTY)
        .text(
            "Connected devices and opened captures show here, each with its interfaces and their tracks: \
             PW-1 › I2C1 › transactions.",
        )
        .show(ui);
    debug_assert!(out.clicked.is_none(), "the empty Sources tree offers no action");
}

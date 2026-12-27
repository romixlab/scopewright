//! The strip with the caption of a tour.
// TODO(SCR-13): it draws nothing yet, and nobody sets a caption.

use egui::{Rect, Ui};
use sw_view_api::CaptionOwned;

/// Draws `caption` at the lower edge of `lanes`; whether its Next button was pressed.
pub(crate) const fn strip(_ui: &Ui, _lanes: Rect, _caption: &CaptionOwned) -> bool {
    false
}

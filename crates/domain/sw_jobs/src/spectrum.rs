//! What a series lane and a selection offer to see the spectrum of a span (TL-291): Analyse ▸ Spectrum and Analyse
//! span ▸ Spectrum, which open the Spectrum view bound to the series. The view follows the timeline's selection.

use crate::offer::{ANALYSE, Offer};

/// The kind of the Spectrum view in a layout.
pub const SPECTRUM_VIEW: &str = "spectrum-view";
/// The id of Analyse ▸ Spectrum.
pub const SPECTRUM: &str = "analyse.spectrum";

/// A series lane's Analyse ▸ Spectrum.
pub fn analyse_entry() -> Offer {
    Offer {
        id: SPECTRUM.to_owned(),
        label: "Spectrum".to_owned(),
        hover: "Opens the Spectrum view of this lane: its level against frequency, averaged over the timeline's \
                selection. It follows the next selection."
            .to_owned(),
        off: None,
        menu: vec![ANALYSE.to_owned()],
        checked: None,
    }
}

/// The hover of Analyse span ▸ Spectrum over the span said `over`.
pub(crate) fn span_hover(over: &str) -> String {
    format!(
        "Opens the Spectrum view of this lane over the selected span, {over}: its level against frequency, averaged \
         over the span. It follows the selection from then on."
    )
}

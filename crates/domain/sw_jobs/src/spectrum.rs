//! What a sound lane and a selection offer to see the spectrum of a span (TL-291): Analyse ▸ Spectrum and Analyse
//! span ▸ Spectrum, which open the Spectrum view bound to the sound. The view follows the timeline's selection and, without
//! one, its visible window.

use crate::offer::{ANALYSE, Offer};
use sw_api_types::{TrackId, TrackRef};
use sw_capture::eventfull_store::Store;

/// The kind of the Spectrum view in a layout.
pub const SPECTRUM_VIEW: &str = "spectrum-view";
/// The id of Analyse ▸ Spectrum.
pub const SPECTRUM: &str = "analyse.spectrum";

/// A sound lane's Analyse ▸ Spectrum.
pub fn analyse_entry() -> Offer {
    Offer {
        id: SPECTRUM.to_owned(),
        label: "Spectrum".to_owned(),
        hover: "Opens the Spectrum view of this sound: its level against frequency, averaged over the timeline's \
                selection or, without one, over its visible window. It follows both."
            .to_owned(),
        off: None,
        menu: vec![ANALYSE.to_owned()],
        checked: None,
    }
}

/// The hover of Analyse span ▸ Spectrum over the span said `over`.
pub(crate) fn span_hover(over: &str) -> String {
    format!(
        "Opens the Spectrum view of this sound over the selected span, {over}: its level against frequency, averaged \
         over the span. It follows the selection from then on."
    )
}

/// The first sound track of `store` among `tracks`, or among every track of it when `None`.
pub fn sound_in(store: &Store, tracks: Option<&[TrackId]>) -> Option<TrackRef> {
    match tracks {
        Some(tracks) => tracks.iter().find_map(|track| crate::spectrogram::sound_of(store, *track)),
        None => {
            let shown = store.snapshot().ok()?;
            shown.layers.keys().find_map(|track| crate::spectrogram::sound_of(store, *track))
        }
    }
}

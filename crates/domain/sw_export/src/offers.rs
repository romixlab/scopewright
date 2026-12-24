//! What of a track can be exported to which format.

use crate::formats::formats;
use crate::preview::bounded;
use eventfull_store::Store;
use sw_api_types::TrackId;
use sw_session_api::{ExportKind, ExportOfferOwned};

/// Why a track has no spectrum.
const NO_SERIES: &str = "A spectrum needs a series of numbers sampled at a rate, such as a sound or an ADC channel.";

/// Every kind of export of `track` in every format, with the reason where it cannot be written.
pub fn offers(store: &Store, track: TrackId) -> Vec<ExportOfferOwned> {
    let off = sw_jobs::series::series_of(store, track).is_none().then_some(NO_SERIES);
    formats()
        .into_iter()
        .map(|format| ExportOfferOwned {
            kind: ExportKind::Spectrum,
            format: format.id,
            off: off.map(bounded),
        })
        .collect()
}

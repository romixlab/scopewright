//! What of a track can be exported to which format.

use crate::formats::{Writer, all};
use crate::preview::bounded;
use crate::{items, lanes, series};
use sw_api_types::TrackId;
use sw_capture::Captures;
use sw_session_api::{ExportKind, ExportOfferOwned};

/// Why a track has no spectrum.
const NO_SERIES: &str = "A spectrum needs a series of numbers sampled at a rate, such as a sound or an ADC channel.";

/// Every kind of export of `track` in every format that writes the kind, with the reason where the track does not allow
/// it.
pub fn offers(captures: &Captures, track: TrackId) -> Vec<ExportOfferOwned> {
    let spectrum = sw_jobs::series::series_of(captures.store(), track).is_none().then_some(NO_SERIES);
    let of = |kind, off: Option<&str>| {
        let writers = all().filter(move |writer| writer.takes(kind));
        writers.map(|writer| offer(kind, writer, off.map(str::to_owned))).collect::<Vec<_>>()
    };
    let samples = series::head(captures, track);
    let series = all().filter(|writer| writer.takes(ExportKind::Series)).map(|writer| {
        let off = match (&samples, writer) {
            (Err(why), _) => Some((*why).to_owned()),
            // A type or a rate the format does not take, told before anything is written.
            (Ok(head), Writer::Samples(format)) => format.fits(head).err().map(|unfit| unfit.to_string()),
            (Ok(_), _) => None,
        };
        offer(ExportKind::Series, writer, off)
    });
    let mut offers = of(ExportKind::Spectrum, spectrum);
    offers.extend(series);
    offers.extend(of(ExportKind::Items, items::off(captures, track)));
    offers.extend(of(ExportKind::Frames, lanes::frames_off(captures, track)));
    offers.extend(of(ExportKind::Levels, lanes::levels_off(captures, track)));
    offers
}

/// The offer of `kind` through `writer`, unavailable for `off`.
fn offer(kind: ExportKind, writer: Writer, off: Option<String>) -> ExportOfferOwned {
    ExportOfferOwned {
        kind,
        format: bounded(writer.info().id),
        off: off.as_deref().map(bounded),
    }
}

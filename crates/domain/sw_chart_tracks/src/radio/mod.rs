//! Charts of radio signals, from the samples of a lane: constellation, spectrum against its mask, and waterfall.
//!
//! A signal has I and Q as complex samples or on two channels; one real channel has a spectrum from 0 Hz up.

mod constellation;
mod settings;
mod source;
mod spectra;
mod spectrum;
mod waterfall;

use crate::figure::Figure;
use crate::progress::Progress;
use crate::protocol::Place;
use crate::{ChartKind, NoChart};

pub use settings::{MASK_POINTS_MAX, MODULATIONS, MaskReference, Modulation, POINTS, RadioSettings};
pub(crate) use source::{Lanes, lacks};

/// The chart of `kind` of what `lanes` have read.
pub(crate) fn draw(
    lanes: &Lanes,
    (kind, settings): (ChartKind, &RadioSettings),
    (place, progress): (Place, &Progress),
) -> Result<Figure, NoChart> {
    match kind {
        ChartKind::Constellation => constellation::draw(lanes, settings, place),
        ChartKind::Waterfall => waterfall::draw(lanes, settings, (place, progress)),
        _ => spectrum::draw(lanes, settings, (place, progress)),
    }
}

//! `session.bands`: the band of uncertainty around the curve of a track, and the switch that turns it off (TL-387).

use crate::SessionError;
use sw_api_types::TrackId;
use ww_api::prelude::*;

/// Longest text about the band of a track, in bytes.
pub const BAND_WORDS_MAX: usize = 1_000;

/// The bands of uncertainty of the caller's session. A track has one where somebody says how far off its values may be: the
/// device that declares the accuracy of an item, or the spread of the samples the app averaged. None is ever assumed.
#[ww_trait(local = "Bands")]
pub trait BandsApi {
    /// Where the band of `track` comes from and whether it is turned on. Where there is none, `why` tells the reason, which is no
    /// error. The uncertainty of one value stands beside it in `capture.values_at`.
    #[effect(read)]
    fn get(track: TrackId) -> Result<TrackBandInfo<'i>, SessionError>;

    /// Turns the band of `track` on, as it is at first, or off. Its values keep their uncertainty. Kept with the project, and undone as
    /// any edit.
    #[effect(edit)]
    fn show(track: TrackId, shows: bool) -> Result<(), SessionError>;
}

/// The band of uncertainty of a track.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TrackBandInfo<'i> {
    /// Who says how far off the values may be, with the numbers; `None` where nobody does.
    pub source: Option<MaxLen<&'i str, BAND_WORDS_MAX>>,
    /// Whether the band is turned on. It can only be drawn where there is a source.
    pub shows: bool,
    /// Why there is no band to draw; `None` where there is a source.
    pub why: Option<MaxLen<&'i str, BAND_WORDS_MAX>>,
}

/// `Bands`, the level as an async trait, generated with the area's.
#[cfg(feature = "local")]
pub use crate::local::{Bands, BandsDyn};

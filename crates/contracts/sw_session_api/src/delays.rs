//! How far what is drawn of each source is behind, as `session.sources.delays` tells it (REC-26).

use sw_api_types::SourceRef;
#[cfg(feature = "std")]
use sw_api_types::SourceRefOwned;
use ww_api::prelude::*;
use ww_si::Micros;

/// Most sources `session.sources.delays` tells.
pub const DELAYS_MAX: usize = 256;

/// The middle and the 95 % of a time over the last 10 s.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct DelaySpread {
    /// Half of the samples took no longer.
    pub median: Micros<u32>,
    /// 95 % of the samples took no longer.
    pub most: Micros<u32>,
}

/// How far what is drawn of a source is behind, over the last 10 s.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct SourceDelay<'i> {
    /// The source.
    pub source: SourceRef<'i>,
    /// The parts that are known, together: with `to_pc` or `to_frame` unknown it is at least so much.
    pub behind: DelaySpread,
    /// From the device to the PC, by the device's own time; `None` where the device gives none or its clock is not read
    /// yet.
    pub to_pc: Option<DelaySpread>,
    /// How far `to_pc` may be off either way, as the device's clock is known.
    pub clock_error: Option<Micros<u32>>,
    /// From the arrival at the PC to the session's store.
    pub to_store: DelaySpread,
    /// From the store to the first frame that drew it; `None` while no frame does.
    pub to_frame: Option<DelaySpread>,
    /// It grows steadily: the PC does not keep up.
    pub grows: bool,
    /// The source that records the delay as a track, for `capture.record` and `capture.stop`; `None` while the source
    /// itself does not record.
    pub track: Option<SourceRef<'i>>,
}

//! The band of uncertainty of a lane, for the views of this process (TL-387).

use crate::Commands;
use sw_api_types::TrackId;
use sw_data::track_settings::is_band_shown;
use sw_jobs::bands::{Band, band_of};

impl Commands {
    /// Where the band of `track` in the project shown comes from, `None` without a source, and whether it is turned on.
    pub fn band_of(&self, track: TrackId) -> (Option<Band>, bool) {
        let captures = self.captures();
        let store = captures.store();
        (band_of(store, self.describers(), track), is_band_shown(store, track))
    }
}

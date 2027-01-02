//! `session.bands`: the band of uncertainty around the curve of a track, and the switch that turns it off (TL-387).

use super::{Reply, of_track};
use crate::process::Process;
use std::sync::Arc;
use sw_api_types::TrackId;
use sw_data::track_settings::{BAND_OFF, band_key, is_band_shown};
use sw_jobs::bands::{NO_SOURCE, band_of};
use sw_session_api::{BAND_WORDS_MAX, TrackBandInfoOwned};
use sw_session_host::calls::cut;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// The `bands` level of `session`, as [Commands](crate::Commands) serves it.
pub struct BandsLevel<'a> {
    process: &'a Arc<Process>,
}

impl<'a> BandsLevel<'a> {
    pub(super) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }
}

/// The start of `text` that an answer holds.
fn short(text: &str) -> MaxLen<String, BAND_WORDS_MAX> {
    MaxLen::new(cut(text, BAND_WORDS_MAX).to_owned()).expect("cut to BAND_WORDS_MAX")
}

impl sw_session_api::bands::Bands for BandsLevel<'_> {
    async fn get(&self, cx: &CallContext, track: TrackId) -> Reply<TrackBandInfoOwned> {
        of_track::check(self.process, cx, track)?;
        let captures = self.process.session(cx)?.tapes().captures().clone();
        let band = band_of(captures.store(), &self.process.describers, track);
        Ok(TrackBandInfoOwned {
            source: band.as_ref().map(|band| short(&band.words)),
            shows: is_band_shown(captures.store(), track),
            why: band.is_none().then(|| short(NO_SOURCE)),
        })
    }

    async fn show(&self, cx: &CallContext, track: TrackId, shows: bool) -> Reply<()> {
        of_track::check(self.process, cx, track)?;
        let captures = self.process.session(cx)?.tapes().captures().clone();
        if is_band_shown(captures.store(), track) == shows {
            return Ok(());
        }
        // on is what a track has without a setting
        let value = (!shows).then(|| MaxLen::new(BAND_OFF.to_owned()).expect("a short value"));
        of_track::keep(self.process, cx, band_key(track), value).await
    }
}

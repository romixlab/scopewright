//! The charts a lane offers under Analyse, Charts (TL-375): each opens a chart tile that reads the lane.

use crate::offer::{ANALYSE, Offer};
use sw_api_types::TrackId;
use sw_capture::eventfull_store::Store;
use sw_chart_tracks::{ChartKind, Spec, lane_of, offers_of};

/// The submenu of the charts, in Analyse.
pub const CHARTS: &str = "Charts";
/// What begins the id of an entry; the name of the kind follows.
pub const PREFIX: &str = "analyse.chart.";

/// An entry for each kind of chart, those the lane of `track` lacks off with the reason.
pub(crate) fn analyse_entries(store: &Store, track: TrackId) -> Vec<Offer> {
    let Some(lane) = lane_of(store, track) else { return Vec::new() };
    let entry = |offer: sw_chart_tracks::ChartOffer| Offer {
        id: format!("{PREFIX}{}", offer.kind.name()),
        label: offer.kind.title().to_owned(),
        hover: format!("Opens a chart beside the timeline. {}", offer.kind.about()),
        off: offer.off.map(str::to_owned),
        menu: vec![ANALYSE.to_owned(), CHARTS.to_owned()],
        checked: None,
    };
    offers_of(store, lane).into_iter().map(entry).collect()
}

/// The chart that entry `id` opens on the lane of `track`; `None` for another entry's id, or a lane `store` lacks.
pub fn chosen(store: &Store, track: TrackId, id: &str) -> Option<Spec> {
    let kind = ChartKind::named(id.strip_prefix(PREFIX)?)?;
    Some(Spec::new(kind, lane_of(store, track)?))
}

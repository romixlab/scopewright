//! `layouts.panel_lanes`, `layouts.set_panel_lane` and `view.show_target` (TL-379): the small lanes of the open panels.
//!
//! A panel holds a [PanelLaneLink] for each of its lanes and tells there what the lane shows. A command leaves the look it
//! wants with the link, and the panel takes that before its next frame and keeps it with the layout.

use crate::Commands;
use crate::process::Process;
use std::sync::{Arc, Mutex, Weak};
use sw_api_types::{TargetOwned, TileNumber, TrackId, TrackRef};
use sw_capture::Tick;
use sw_layouts_api::{LayoutError, PANEL_LANE_SPAN_MAX, PANEL_LANES_MAX, PanelLaneLook, PanelLaneOwned, PanelLaneScale};
use sw_session::Mover;
use sw_session_api::ChangeKind;
use sw_session_host::calls::invalid;
use sw_session_host::lock::locked;
use sw_view_api::ViewError;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// What a small lane shows now, as its panel tells it.
pub type PanelLaneTold = PanelLaneOwned;

/// A small lane of an open panel as the commands reach it: the panel holds it for as long as it draws the lane.
#[derive(Debug, Default)]
pub struct PanelLaneLink {
    /// `None` until the lane was drawn.
    told: Mutex<Option<PanelLaneTold>>,
    wanted: Mutex<Option<PanelLaneLook>>,
}

impl PanelLaneLink {
    /// Tells what the lane shows from now on.
    pub fn tell(&self, told: PanelLaneTold) {
        *locked(&self.told) = Some(told);
    }

    /// The look a command wanted last, once.
    pub fn take(&self) -> Option<PanelLaneLook> {
        locked(&self.wanted).take()
    }

    fn is(&self, tile: TileNumber, name: &str) -> bool {
        locked(&self.told).as_ref().is_some_and(|told| told.tile == tile && told.name.as_str() == name)
    }
}

/// The small lanes of the open panels, in the order they opened.
#[derive(Default)]
pub(crate) struct PanelLanes {
    open: Vec<Weak<PanelLaneLink>>,
}

impl Commands {
    /// Makes a small lane known to the commands for as long as its panel holds the link.
    pub fn panel_lane(&self) -> Arc<PanelLaneLink> {
        let mut lanes = locked(&self.process.panel_lanes);
        let link = Arc::new(PanelLaneLink::default());
        lanes.open.retain(|lane| lane.strong_count() > 0);
        lanes.open.push(Arc::downgrade(&link));
        link
    }

    /// Where the project this handle reads has `track` recorded at `at` of its session's time; `None` where it has not.
    pub fn recorded_at(&self, _track: TrackId, _at: Tick) -> Option<TrackRef> {
        // TODO(TL-379): the run of the project whose track holds that moment
        None
    }
}

/// The lanes drawn so far.
fn open(process: &Process) -> Vec<Arc<PanelLaneLink>> {
    locked(&process.panel_lanes).open.iter().filter_map(Weak::upgrade).collect()
}

/// What each open lane shows.
pub(crate) fn list(process: &Process) -> MaxLen<Vec<PanelLaneOwned>, PANEL_LANES_MAX> {
    let told = open(process).into_iter().filter_map(|lane| locked(&lane.told).clone());
    MaxLen::new(told.take(PANEL_LANES_MAX).collect()).expect("at most PANEL_LANES_MAX are taken")
}

/// Wants `look` of the lane `name` of the panel in `tile`.
pub(crate) fn set(process: &Process, tile: TileNumber, name: &str, look: PanelLaneLook) -> Result<(), CallError<LayoutError>> {
    if matches!(look.scale, PanelLaneScale::Unknown(_)) {
        return Err(invalid(2, "a scale of a later version"));
    }
    if look.span.get() == 0 {
        return Err(invalid(2, "a span of 0 ms shows nothing"));
    }
    if look.span > PANEL_LANE_SPAN_MAX {
        return Err(CallError::Api(LayoutError::PanelLaneSpan));
    }
    let lane = open(process).into_iter().find(|lane| lane.is(tile, name));
    let lane = lane.ok_or(CallError::Api(LayoutError::UnknownPanelLane))?;
    *locked(&lane.wanted) = Some(look);
    process.note(ChangeKind::Layout);
    Ok(())
}

/// Selects and shows `target` of the caller's session, as `by`.
pub(crate) fn show_target(process: &Process, cx: &CallContext, by: Mover, target: &TargetOwned) -> Result<(), CallError<ViewError>> {
    // TODO(TL-379): a stretch of a track that holds nothing then is refused as not recorded
    sw_links::show_target(process, process.session(cx)?.id, by, target)
}

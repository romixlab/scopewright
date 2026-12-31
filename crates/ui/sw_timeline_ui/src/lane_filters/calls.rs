//! What the person does with a filter (TL-380), as commands of the session: an agent over MCP can do the same.

use std::future::Future;
use sw_api::Caller;
use sw_api::sw_analyses_api::{
    Analyses as _, AnalysisSettingsOwned, FIELD_PATH_MAX, FieldFilterOwned, FilterSettingsOwned, PacketsSettingsOwned,
};
use sw_api::sw_session_api::{LANE_FILTER_MAX, LaneFilters as _};
use sw_api_types::{TrackId, TrackRef};
use sw_lane_filter::{Keep, TriedFilter};
use sw_panels::Failed;
use ww_api::prelude::MaxLen;

/// A change of a lane's filter.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Call {
    /// `session.lane_filters.set`.
    Set(TrackId, MaxLen<String, LANE_FILTER_MAX>),
    /// `session.lane_filters.clear`.
    Clear(TrackId),
    /// `session.analyses.start`: a track of the matches alone.
    Keep(TrackRef, AnalysisSettingsOwned),
}

/// A change that waits for its turn.
pub(super) struct Change {
    pub(super) call: Call,
    /// What the lane shows until the session made the change.
    pub(super) tried: Option<TriedFilter>,
}

impl From<Call> for Change {
    fn from(call: Call) -> Self {
        Self { call, tried: None }
    }
}

/// Calls `call` on `api` as the person at the window.
pub(super) fn send(api: Caller, call: Call) -> impl Future<Output = Result<(), Failed>> + Send + 'static {
    async move {
        let (cx, session) = (api.cx(), api.session());
        match call {
            Call::Set(track, text) => session.lane_filters().set(&cx, track, text).await.map_err(Failed::from),
            Call::Clear(track) => session.lane_filters().clear(&cx, track).await.map_err(Failed::from),
            Call::Keep(input, settings) => {
                let started = session.analyses().start(&cx, input, None, settings).await;
                started.map(drop).map_err(Failed::from)
            }
        }
    }
}

/// The settings of the analysis that keeps `keep` on a track; `None` for a name or a text longer than an analysis takes.
pub(super) fn settings(keep: Keep) -> Option<AnalysisSettingsOwned> {
    Some(match keep {
        Keep::Packets(filter) => PacketsSettingsOwned { filter: MaxLen::new(filter).ok()?, label: None }.into(),
        Keep::Range { field, above, below } => {
            let field = MaxLen::<String, FIELD_PATH_MAX>::new(field).ok()?;
            FilterSettingsOwned { filter: FieldFilterOwned { field, above, below }, label: None }.into()
        }
    })
}

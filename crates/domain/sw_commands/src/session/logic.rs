//! `session.logic`: the logic analyzers of the devices, and captures of their channels (LA-1), whose rows a
//! person names (LA-4).

use super::{Reply, edit_in};
use crate::edits::Args;
use crate::process::Process;
use std::sync::Arc;
use sw_api_types::eventfull_core::{ItemsOwned, TrackKindOwned};
use sw_api_types::{LookupError, SourceRefOwned, TrackId};
use sw_capture::eventfull_store::Store;
use sw_logic::port::{ANALYZER_TRAIT, LOGIC_CRATE};
use sw_logic_commands::sources_with;
use sw_session_api::{ANALYZERS_MAX, JobId, ROW_NAME_MAX, ROWS_NAMED_MAX, SessionError};
use sw_session_host::calls::{invalid, too_many};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_logic_analyzer::{CaptureConfigOwned, LaCapabilitiesOwned, StreamConfigOwned};
use ww_si::Index;
use ww_si::units::Channel;
use ww_tape::{Element, ElementDesc};

const _: () = assert!(ROW_NAME_MAX == sw_items::row_name::ROW_NAME_MAX, "a project keeps every name the command takes");

/// The `logic` level of `session`, as [Commands](crate::Commands) serves it.
pub struct LogicLevel<'a> {
    process: &'a Arc<Process>,
}

impl<'a> LogicLevel<'a> {
    pub(super) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }
}

/// Refuses a `channel` that no row of a digital lane of `track` in `store` shows.
fn has_row(store: &Store, track: TrackId, channel: Index<Channel, u16>) -> Reply<()> {
    let def = sw_chart_tracks::lane_of(store, track)
        .and_then(|at| store.described(at.run).ok())
        .and_then(|described| described.track_by_id(track).cloned());
    let Some(def) = def else {
        return Err(CallError::Api(SessionError::Lookup { lookup: LookupError::UnknownTrack }));
    };
    match (&def.kind, &def.items) {
        (TrackKindOwned::Series(grid), ItemsOwned::Numbers { element, .. }) if *element == ElementDesc::of(Element::Bool) => {
            if u32::from(channel.get()) < grid.channels.0 {
                Ok(())
            } else {
                Err(invalid(1, "the track has no such channel"))
            }
        }
        _ => Err(invalid(0, "the track holds no levels")),
    }
}

/// `name` without the blanks around it; refused when nothing is left.
fn trimmed(name: &str) -> Reply<MaxLen<String, ROW_NAME_MAX>> {
    match name.trim() {
        "" => Err(invalid(2, "the name is not blank")),
        name => Ok(MaxLen::new(name.to_owned()).expect("a trimmed name is no longer than it was")),
    }
}

impl sw_session_api::Logic for LogicLevel<'_> {
    async fn analyzers(&self, cx: &CallContext) -> Reply<MaxLen<Vec<SourceRefOwned>, ANALYZERS_MAX>> {
        let found = sources_with(&**self.process, cx, (LOGIC_CRATE, ANALYZER_TRAIT), ANALYZERS_MAX).await;
        MaxLen::new(found).map_err(|_more| too_many(ANALYZERS_MAX))
    }

    async fn capabilities(&self, cx: &CallContext, analyzer: SourceRefOwned) -> Reply<LaCapabilitiesOwned> {
        sw_logic_commands::capabilities(&**self.process, cx, &analyzer).await
    }

    async fn capture(&self, cx: &CallContext, analyzer: SourceRefOwned, config: CaptureConfigOwned) -> Reply<JobId> {
        sw_logic_commands::capture(&**self.process, cx, analyzer, config).await
    }

    async fn stream(&self, cx: &CallContext, analyzer: SourceRefOwned, config: StreamConfigOwned) -> Reply<JobId> {
        sw_logic_commands::stream(&**self.process, cx, analyzer, config).await
    }

    async fn name_row(
        &self,
        cx: &CallContext,
        track: TrackId,
        channel: Index<Channel, u16>,
        name: Option<MaxLen<String, ROW_NAME_MAX>>,
    ) -> Reply<()> {
        let session = self.process.session(cx)?;
        let name = name.map(|name| trimmed(name.as_str())).transpose()?;
        let (store, named) = {
            let tapes = session.tapes();
            (Arc::clone(tapes.captures().store()), sw_session::row_names(tapes.captures()))
        };
        has_row(&store, track, channel)?;
        let at = (track, channel);
        let had = named.get(&at).map(String::as_str);
        if had == name.as_ref().map(|name| name.as_str()) {
            return Ok(());
        }
        if had.is_none() && named.len() >= ROWS_NAMED_MAX {
            return Err(too_many(ROWS_NAMED_MAX));
        }
        edit_in(&session, cx, Args::FIRST, |tapes, by| match name {
            Some(name) => tapes.name_row(by, at, name),
            None => tapes.unname_row(by, at),
        })?;
        Ok(())
    }
}

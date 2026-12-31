//! `session.logic`: the logic analyzers of the devices, and captures of their channels (LA-1).

use super::Reply;
use crate::process::Process;
use std::sync::Arc;
use sw_api_types::SourceRefOwned;
use sw_logic::port::{ANALYZER_TRAIT, LOGIC_CRATE};
use sw_logic_commands::sources_with;
use sw_session_api::{ANALYZERS_MAX, JobId};
use sw_session_host::calls::too_many;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_logic_analyzer::{CaptureConfigOwned, LaCapabilitiesOwned, StreamConfigOwned};

/// The `logic` level of `session`, as [Commands](crate::Commands) serves it.
pub struct LogicLevel<'a> {
    process: &'a Arc<Process>,
}

impl<'a> LogicLevel<'a> {
    pub(super) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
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
}

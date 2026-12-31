//! `session.spi`: the SPI buses of the devices, watched (SPI-2).

use super::Reply;
use crate::process::Process;
use std::sync::Arc;
use sw_api_types::SourceRefOwned;
use sw_logic_commands::sources_with;
use sw_session_api::{JobId, SPI_BUSES_MAX};
use sw_session_host::calls::too_many;
use sw_spi::{SPI_CRATE, SPI_TRAIT};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_spi::SpiMonitorConfig;

/// The `spi` level of `session`, as [Commands](crate::Commands) serves it.
pub struct SpiLevel<'a> {
    process: &'a Arc<Process>,
}

impl<'a> SpiLevel<'a> {
    pub(super) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }
}

impl sw_session_api::Spi for SpiLevel<'_> {
    async fn buses(&self, cx: &CallContext) -> Reply<MaxLen<Vec<SourceRefOwned>, SPI_BUSES_MAX>> {
        let found = sources_with(&**self.process, cx, (SPI_CRATE, SPI_TRAIT), SPI_BUSES_MAX).await;
        MaxLen::new(found).map_err(|_more| too_many(SPI_BUSES_MAX))
    }

    async fn watch(&self, cx: &CallContext, bus: SourceRefOwned, config: SpiMonitorConfig) -> Reply<JobId> {
        sw_spi_commands::watch(&**self.process, cx, bus, config).await
    }
}

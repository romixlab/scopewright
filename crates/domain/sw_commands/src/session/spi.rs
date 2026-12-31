//! `session.spi`: the SPI buses of the devices, watched (SPI-2).

use super::{Reply, with_trait};
use crate::process::Process;
use std::sync::Arc;
use sw_api_types::SourceRefOwned;
use sw_session_api::{JobId, SPI_BUSES_MAX};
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
        with_trait(self.process, cx, (SPI_CRATE, SPI_TRAIT)).await
    }

    async fn watch(&self, cx: &CallContext, bus: SourceRefOwned, config: SpiMonitorConfig) -> Reply<JobId> {
        sw_spi_commands::watch(&**self.process, cx, bus, config).await
    }
}

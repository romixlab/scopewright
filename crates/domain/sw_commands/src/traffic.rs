//! `traffic`: the network cards and USB buses of this PC, and the capture of their packets, through [sw_traffic] (NET-8).

use crate::process::Process;
use std::sync::Arc;
use sw_traffic::{Reply, TrafficSettings};
use sw_traffic_api::{TrafficProgramOwned, TrafficRunOwned, TrafficSourcesOwned, TrafficSpecOwned, TrafficStartedOwned};
use wire_weaver::CallContext;

impl crate::commands::Commands {
    /// The capture that runs in the shown session, in words (NET-8).
    pub fn live_traffic(&self) -> Option<TrafficRunOwned> {
        self.process.traffic.running(self.focused())
    }

    /// The settings of the program `id` in use that makes packets of a capture (NET-8).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn traffic_settings(&self, id: &str) -> Option<TrafficSettings> {
        sw_traffic::settings(self.process.export_modules.programs().in_use(), id)
    }

    /// The browser runs no program.
    #[cfg(target_arch = "wasm32")]
    pub fn traffic_settings(&self, _id: &str) -> Option<TrafficSettings> {
        None
    }

    /// Captures `pc` in the place of this PC, for a test.
    #[cfg(feature = "test-support")]
    pub fn use_traffic_of(&self, pc: Arc<dyn sw_traffic::Pc>) {
        self.process.traffic.use_instead(pc);
    }
}

/// The `traffic` area, as [Commands](crate::Commands) serves it.
pub struct TrafficArea<'a> {
    process: &'a Arc<Process>,
}

impl<'a> TrafficArea<'a> {
    pub(crate) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }

    /// The programs in use that make packets of a capture.
    #[cfg(not(target_arch = "wasm32"))]
    fn programs(&self) -> Vec<TrafficProgramOwned> {
        sw_traffic::programs(self.process.export_modules.programs().in_use())
    }

    /// The browser runs no program.
    #[cfg(target_arch = "wasm32")]
    fn programs(&self) -> Vec<TrafficProgramOwned> {
        Vec::new()
    }
}

impl sw_traffic_api::Traffic for TrafficArea<'_> {
    async fn sources(&self, cx: &CallContext) -> Reply<TrafficSourcesOwned> {
        let session = self.process.session(cx)?;
        Ok(self.process.traffic.sources(session.id, self.programs()))
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn record(&self, cx: &CallContext, spec: TrafficSpecOwned) -> Reply<TrafficStartedOwned> {
        let of = sw_traffic::Of {
            process: self.process,
            project: self.process.fixed(cx)?,
            by_person: self.process.is_person(sw_session_host::calls::connection(cx)),
        };
        self.process.traffic.record(&of, self.process.export_modules.programs().in_use(), spec)
    }

    #[cfg(target_arch = "wasm32")]
    async fn record(&self, _cx: &CallContext, _spec: TrafficSpecOwned) -> Reply<TrafficStartedOwned> {
        Err(wire_weaver::call::CallError::Api(sw_traffic_api::TrafficErrorOwned::NoProgram))
    }
}

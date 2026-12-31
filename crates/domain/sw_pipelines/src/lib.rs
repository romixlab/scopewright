//! A decoder or an analysis of a program, run on one track of a session (DEC-7).
//!
//! - [sources] gives those of the modules in use to [sw_jobs], which lists and starts them.
//! - [live_sources] gives the sources among them: they take no track, and record what the app opens for them (NET-8).
//! - A program is given one track, or a copy of a part of one, and nothing else of the project.
//! - What it sends goes into a run of its own. The app names its tracks, so none stands in the place of another.

#[cfg(not(target_arch = "wasm32"))]
mod live;
#[cfg(not(target_arch = "wasm32"))]
mod part;
mod ports;
#[cfg(not(target_arch = "wasm32"))]
mod results;
#[cfg(not(target_arch = "wasm32"))]
mod run;
mod settings;

#[cfg(not(target_arch = "wasm32"))]
pub use live::{LiveEnd, LiveNews, LiveSource, LiveWork, live_sources};

use eventfull_pipeline_api::PipelineInfoOwned;
use std::sync::Arc;
use sw_api_types::{RunId, TrackRef};
use sw_capture::eventfull_store::Store;
use sw_jobs::program::{ProgramJob, ProgramSource, RunProgram};
use sw_modules::{InUse, PipelineModule};
use wire_weaver::call::BoxFuture;

/// The decoders and analyses of the programs among `modules`.
pub fn sources(modules: InUse) -> Vec<ProgramSource> {
    let mut sources = Vec::new();
    for module in modules.pipelines {
        let module = Arc::new(module);
        // a source takes no track: live_sources gives it
        for info in module.offers.iter().filter(|info| info.source.is_none()) {
            sources.push(ProgramSource {
                program: module.id.clone(),
                pipeline: info.id.clone(),
                label: info.label.clone(),
                about: info.about.clone(),
                version: module.version.clone(),
                has_network: module.has_network,
                run: Arc::new(Pipeline { module: Arc::clone(&module), info: info.clone() }),
            });
        }
    }
    sources
}

/// One decoder or analysis of a program in use.
#[derive(Clone)]
struct Pipeline {
    module: Arc<PipelineModule>,
    info: PipelineInfoOwned,
}

impl RunProgram for Pipeline {
    fn takes(&self, store: &Store, input: TrackRef) -> Result<(), String> {
        let described = store.described(input.run).map_err(|error| format!("the track does not read: {error}"))?;
        let def = described.track_by_id(input.track).ok_or("the track is not there")?;
        ports::input_for(&self.info, def).map(drop)
    }

    fn check(&self, json: &str) -> Result<(), String> {
        settings::values(&self.module.groups, &self.info.settings, json).map(drop)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn run(&self, job: ProgramJob) -> BoxFuture<'static, Result<Option<RunId>, String>> {
        run::run(self.clone(), job)
    }

    #[cfg(target_arch = "wasm32")]
    fn run(&self, _: ProgramJob) -> BoxFuture<'static, Result<Option<RunId>, String>> {
        Box::pin(core::future::ready(Err("a browser starts no programs".to_owned())))
    }
}

//! A module of pipelines in use: decoders and analyses that take tracks and give tracks.

use crate::Listed;
#[cfg(not(target_arch = "wasm32"))]
use crate::Stopping;
#[cfg(not(target_arch = "wasm32"))]
use core::any::Any;
use eventfull_pipeline_api::PipelineInfoOwned;

/// A module of pipelines in use: a program the person allowed. The app has none of its own.
pub type PipelineModule = Listed<StartedPipeline, PipelineInfoOwned>;

/// A program of pipelines that was started for one job. A browser starts none, so there it has nothing in it.
pub struct StartedPipeline {
    /// The program.
    #[cfg(not(target_arch = "wasm32"))]
    pub program: eventfull_pipeline_client::PipelineProgram,
    /// What it holds while it runs, such as its place among the programs that run at once: drop it after the program.
    #[cfg(not(target_arch = "wasm32"))]
    pub held: Box<dyn Any + Send>,
    /// Whether it is to end: what it was started for is to stop, or the program must not run any more. Who runs the job asks.
    #[cfg(not(target_arch = "wasm32"))]
    pub stopped: Stopping,
}

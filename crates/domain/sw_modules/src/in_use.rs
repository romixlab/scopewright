//! The modules in use: the app's own, then the programs the person allowed.

use crate::{CallModule, Listed, PipelineModule};
use eventfull_reader_api::{ReaderInfoOwned, ReaderModuleDyn};
use eventfull_step_api::{StepInfoOwned, StepModuleDyn};
use ww_si::Count;
use ww_si::units::Item;

/// A module of steps in use.
pub type StepModule = Listed<dyn StepModuleDyn, StepInfoOwned>;
/// A module of readers in use.
pub type ReaderModule = Listed<dyn ReaderModuleDyn, ReaderInfoOwned>;

/// The readers of a program that waits for the person to allow it. They are what its files say of it: nothing of it ran.
#[derive(Debug, Clone, PartialEq)]
pub struct WaitingReaders {
    /// The id of the module.
    pub id: String,
    /// Its name in a window.
    pub label: String,
    /// Its version.
    pub version: String,
    /// Its readers, in its order.
    pub offers: Vec<ReaderInfoOwned>,
}

/// The modules of steps, readers, pipelines and calls in use.
#[derive(Clone)]
pub struct InUse {
    /// Those of steps, the app's own first.
    pub steps: Vec<StepModule>,
    /// Those of readers, the app's own first.
    pub readers: Vec<ReaderModule>,
    /// Those of pipelines, all of them programs.
    pub pipelines: Vec<PipelineModule>,
    /// Those that a menu entry calls, all of them programs (DATA-26).
    pub calls: Vec<CallModule>,
    /// The programs of steps or readers that wait for the person to allow them.
    pub waiting: Count<Item, u32>,
    /// The programs of pipelines that do.
    pub waiting_pipelines: Count<Item, u32>,
    /// The programs with menu entries that call them that do.
    pub waiting_calls: Count<Item, u32>,
    /// The readers of those of [waiting](Self::waiting) that have some, for the list of importers.
    pub waiting_readers: Vec<WaitingReaders>,
}

/// The app's own module of readers, made in this process: where there is no worker, a feed is attached to it directly.
pub fn own_readers() -> eventfull_reader_module::Module {
    sw_readers::built_in()
}

impl InUse {
    /// The app's own modules alone.
    ///
    /// # Panics
    ///
    /// When the app's own modules do not describe themselves, which their tests exclude.
    pub fn own() -> Self {
        let (steps, readers) = (sw_steps::built_in(), sw_readers::built_in());
        let step_shape = steps.shape().expect("the app's own steps describe themselves, as their tests hold");
        let reader_shape = readers.shape().expect("the app's own readers describe themselves, as their tests hold");
        let steps = Listed::own(step_shape, steps.steps().steps.clone(), || -> Box<dyn StepModuleDyn> {
            Box::new(sw_steps::built_in())
        });
        let readers = Listed::own(reader_shape, readers.readers().readers.clone(), || -> Box<dyn ReaderModuleDyn> {
            Box::new(sw_readers::built_in())
        });
        Self {
            steps: vec![steps],
            readers: vec![readers],
            pipelines: Vec::new(),
            calls: Vec::new(),
            waiting: Count::new(0),
            waiting_pipelines: Count::new(0),
            waiting_calls: Count::new(0),
            waiting_readers: Vec::new(),
        }
    }
}

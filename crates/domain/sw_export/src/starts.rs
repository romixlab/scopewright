//! The programs of modules: how one is started, and what a started one gives.

use eventfull_export_host::api::ExportModuleDyn;
use eventfull_module_host::{Grants, ModuleFile};
use std::sync::Arc;
use wire_weaver::call::BoxFuture;

/// Tells whether what waits is to stop.
pub type Stopping = Arc<dyn Fn() -> bool + Send + Sync>;

/// Who a program is started for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartedBy {
    /// A person.
    Person,
    /// An agent, a tool or a script. All of them together leave a share of the places to the person.
    Other,
}

/// Starts the programs of modules.
pub trait Starts: Send + Sync {
    /// Starts the program of `module`, its file with the grants known of it, for `by` and waits until it serves, as long as
    /// `stopping` does not say to stop. The person's permission is asked for again here: where it grants more than is known,
    /// nothing starts.
    ///
    /// # Errors
    ///
    /// [StartFailed]. Nothing is left running.
    fn start(&self, module: (&ModuleFile, &Grants), by: StartedBy, stopping: Stopping) -> Result<Arc<dyn Program>, StartFailed>;
}

/// A started program of a module. It ends when the last hold on it is dropped.
pub trait Program: Send + Sync {
    /// The module it serves.
    fn module(&self) -> &dyn ExportModuleDyn;

    /// Ready once the export it was started for is to stop.
    fn stopped(&self) -> BoxFuture<'_, ()>;

    /// What it wrote to standard error so far, the last of it.
    fn said(&self) -> String;
}

/// Why a program did not start.
#[derive(Debug)]
pub enum StartFailed {
    /// It was to stop before it served.
    Stopped,
    /// It was refused or did not come up.
    Failed(Box<dyn core::error::Error + Send + Sync>),
}

impl core::fmt::Display for StartFailed {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Stopped => f.write_str("the export was stopped while its program started"),
            Self::Failed(e) => write!(f, "{e}"),
        }
    }
}

impl core::error::Error for StartFailed {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Stopped => None,
            Self::Failed(e) => e.source(),
        }
    }
}

//! The Python package `scopewright`: a project read without the app (SCR-11), and values of a program put on the timeline of
//! the running app (SCR-3). The reading is that of [sw_project_reader], the sending that of [sw_own_tracks]; this crate turns
//! arguments and results into Python's, allocates each numpy array once and has it filled with the interpreter released.

mod arrow;
mod columns;
mod data;
mod events;
mod live;
mod overview;
mod project;
mod quantity;
mod samples;
mod told;
mod track;

use pyo3::prelude::*;
use std::path::PathBuf;

/// Opens the project at `path` to read it as it is now.
#[pyfunction]
fn open(py: Python<'_>, path: PathBuf) -> PyResult<project::Project> {
    project::Project::open(py, path)
}

/// The extension module behind the package.
#[pymodule]
mod _scopewright {
    use pyo3::prelude::*;

    #[pymodule_export]
    use crate::columns::Columns;
    #[pymodule_export]
    use crate::data::{Data, Entry, File, Grid, GridAxis, Table};
    #[pymodule_export]
    use crate::events::Events;
    #[pymodule_export]
    use crate::live::Tracks;
    #[pymodule_export]
    use crate::open;
    #[pymodule_export]
    use crate::overview::Overview;
    #[pymodule_export]
    use crate::project::{Project, Run};
    #[pymodule_export]
    use crate::quantity::Quantity;
    #[pymodule_export]
    use crate::samples::Samples;
    #[pymodule_export]
    use crate::told::{Gap, Note};
    #[pymodule_export]
    use crate::track::Track;

    #[pymodule_init]
    fn init(module: &Bound<'_, PyModule>) -> PyResult<()> {
        module.add("__version__", env!("CARGO_PKG_VERSION"))
    }
}

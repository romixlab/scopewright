//! The Python package `scopewright` (SCR-11): a project read without the app. The reading is that of
//! [sw_project_reader]; this crate turns arguments and results into Python's, allocates each numpy array once and has it
//! filled with the interpreter released.

mod arrow;
mod columns;
mod data;
mod events;
mod overview;
mod project;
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
    use crate::open;
    #[pymodule_export]
    use crate::overview::Overview;
    #[pymodule_export]
    use crate::project::{Project, Run};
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

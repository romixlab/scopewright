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
fn _scopewright(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add("__version__", env!("CARGO_PKG_VERSION"))?;
    module.add_function(wrap_pyfunction!(open, module)?)?;
    module.add_class::<project::Project>()?;
    module.add_class::<project::Run>()?;
    module.add_class::<track::Track>()?;
    module.add_class::<samples::Samples>()?;
    module.add_class::<overview::Overview>()?;
    module.add_class::<events::Events>()?;
    module.add_class::<columns::Columns>()?;
    module.add_class::<told::Gap>()?;
    module.add_class::<told::Note>()?;
    module.add_class::<data::Data>()?;
    module.add_class::<data::Entry>()?;
    module.add_class::<data::Table>()?;
    module.add_class::<data::Grid>()?;
    module.add_class::<data::GridAxis>()?;
    module.add_class::<data::File>()
}

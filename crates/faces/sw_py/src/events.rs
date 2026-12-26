//! `Events`: columns with the gaps of the track they are of.

use crate::told::{self, Gap, Note};
use crate::{arrow, columns};
use pyo3::prelude::*;
use pyo3::types::{PyCapsule, PyDict};

/// The events of a span of a track.
#[pyclass(frozen, module = "scopewright")]
pub(crate) struct Events {
    pub(crate) of: sw_project_reader::Events,
}

#[pymethods]
impl Events {
    #[getter]
    fn names(&self) -> Vec<String> {
        self.of.columns().all().iter().map(|column| column.name.clone()).collect()
    }

    #[getter]
    fn units<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        columns::units(py, self.of.columns())
    }

    #[getter]
    fn gaps(&self) -> Vec<Gap> {
        told::gaps(self.of.gaps())
    }

    #[getter]
    fn notes(&self) -> Vec<Note> {
        told::notes(self.of.notes())
    }

    fn numpy<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        columns::numpy(py, self.of.columns())
    }

    fn __getitem__<'py>(&self, py: Python<'py>, name: &str) -> PyResult<Bound<'py, PyAny>> {
        columns::named(py, self.of.columns(), name)
    }

    fn __len__(&self) -> usize {
        self.of.columns().rows()
    }

    #[pyo3(signature = (requested_schema=None))]
    fn __arrow_c_stream__<'py>(&self, py: Python<'py>, requested_schema: Option<Bound<'py, PyAny>>) -> PyResult<Bound<'py, PyCapsule>> {
        // a stream may answer with its own types whatever was asked for
        drop(requested_schema);
        arrow::stream(py, self.of.columns())
    }

    fn __arrow_c_schema__<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyCapsule>> {
        arrow::schema(py, self.of.columns())
    }

    fn __repr__(&self) -> String {
        format!("Events({} rows of {})", self.of.columns().rows(), self.names().join(", "))
    }
}

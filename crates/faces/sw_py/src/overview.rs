//! `Overview`.

use crate::samples::filled;
use crate::told::{self, Gap, Note};
use pyo3::prelude::*;

/// The least and the greatest sample of each part of a span.
#[pyclass(frozen, module = "scopewright")]
pub(crate) struct Overview {
    pub(crate) of: sw_project_reader::Overview,
}

impl Overview {
    fn points(&self) -> usize {
        self.of.min.first().map_or(0, Vec::len)
    }

    /// `lines` as an array: a row for each channel, none for a single one.
    fn array<'py>(&self, py: Python<'py>, lines: &[Vec<f64>]) -> PyResult<Bound<'py, PyAny>> {
        let rows = Some(lines.len()).filter(|rows| *rows != 1);
        filled::<f64>(py, (rows, self.points()), |rows| {
            rows.iter_mut().zip(lines).for_each(|(row, line)| row.copy_from_slice(line));
            Ok(())
        })
    }
}

#[pymethods]
impl Overview {
    #[getter]
    fn min<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        self.array(py, &self.of.min)
    }

    #[getter]
    fn max<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        self.array(py, &self.of.max)
    }

    #[getter]
    fn times<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        filled::<f64>(py, (None, self.points()), |rows| {
            rows.iter_mut().for_each(|row| self.of.times_into(row));
            Ok(())
        })
    }

    #[getter]
    fn unit(&self) -> &str {
        &self.of.unit
    }

    #[getter]
    fn channels(&self) -> Vec<String> {
        self.of.lanes.clone()
    }

    #[getter]
    fn gaps(&self) -> Vec<Gap> {
        told::gaps(&self.of.gaps)
    }

    #[getter]
    fn notes(&self) -> Vec<Note> {
        told::notes(&self.of.notes)
    }

    fn __len__(&self) -> usize {
        self.points()
    }

    fn __repr__(&self) -> String {
        format!("Overview({}, channels={})", self.points(), self.of.lanes.len())
    }
}

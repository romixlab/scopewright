//! `Overview`.

use crate::samples::filled;
use crate::told::{self, Gap, Note};
use pyo3::prelude::*;

/// Nanoseconds a second.
const NANOS: f64 = 1e9;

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
        filled::<f64>(py, (rows, self.points(), "float64"), |rows| {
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
        let (start, step) = (self.of.start.get() as f64, self.of.step);
        filled::<f64>(py, (None, self.points(), "float64"), |rows| {
            let times = rows.iter_mut().flat_map(|row| row.iter_mut()).enumerate();
            times.for_each(|(at, time)| *time = (start + at as f64 * step) / NANOS);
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

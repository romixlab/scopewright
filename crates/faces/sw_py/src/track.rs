//! `Track`.

use crate::events::Events;
use crate::overview::Overview;
use crate::project::Run;
use crate::samples::{Samples, dtype_of};
use crate::told::{self, released};
use pyo3::prelude::*;
use pyo3::types::PyDict;
use sw_project_reader::{ProjectError, TrackKind};

/// A track of a run.
#[pyclass(frozen, module = "scopewright")]
pub(crate) struct Track {
    pub(crate) of: sw_project_reader::Track,
}

/// A channel as a caller names it.
#[derive(FromPyObject)]
enum Channel {
    At(usize),
    Named(String),
}

impl Track {
    /// The numbers of `channels` among those of a sample.
    fn lanes(&self, channels: Vec<Channel>) -> Result<Vec<usize>, ProjectError> {
        let names = self.of.lanes()?;
        let lane = |channel| match channel {
            Channel::At(at) => Ok(at),
            Channel::Named(name) => {
                let at = names.iter().position(|own| *own == name);
                at.ok_or_else(|| ProjectError::Refused(format!("no channel is named {name:?}: there are {}", names.join(", "))))
            }
        };
        channels.into_iter().map(lane).collect()
    }
}

#[pymethods]
impl Track {
    #[getter]
    fn name(&self) -> &str {
        self.of.name()
    }

    #[getter]
    fn kind(&self) -> &'static str {
        match self.of.kind() {
            TrackKind::Samples => "samples",
            TrackKind::Events => "events",
            TrackKind::Grid => "grid",
        }
    }

    #[getter]
    fn unit(&self) -> String {
        self.of.unit()
    }

    #[getter]
    fn run(&self) -> Run {
        Run { of: self.of.run().clone() }
    }

    #[getter]
    fn dimensions<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let all = PyDict::new(py);
        for (name, value) in self.of.dimensions() {
            all.set_item(name, value)?;
        }
        Ok(all)
    }

    #[getter]
    fn rate<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let rate = released(py, || self.of.rate())?;
        py.import("fractions")?.getattr("Fraction")?.call1(rate)
    }

    #[getter]
    fn channels(&self, py: Python<'_>) -> PyResult<Vec<String>> {
        released(py, || self.of.lanes())
    }

    #[getter]
    fn dtype<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        let scalar = released(py, || self.of.scalar())?;
        py.import("numpy")?.call_method1("dtype", (dtype_of(scalar),))
    }

    #[pyo3(signature = (start=None, stop=None, *, channels=None))]
    fn samples(
        &self,
        py: Python<'_>,
        start: Option<&Bound<'_, PyAny>>,
        stop: Option<&Bound<'_, PyAny>>,
        channels: Option<Vec<Channel>>,
    ) -> PyResult<Samples> {
        let span = told::span(start, stop)?;
        let of = released(py, || {
            let lanes = channels.map(|channels| self.lanes(channels)).transpose()?;
            self.of.samples(span, lanes.as_deref())
        })?;
        told::warn(py, of.notes())?;
        Ok(Samples::new(of))
    }

    #[pyo3(signature = (points=2000, start=None, stop=None))]
    fn overview(
        &self,
        py: Python<'_>,
        points: usize,
        start: Option<&Bound<'_, PyAny>>,
        stop: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Overview> {
        let span = told::span(start, stop)?;
        let of = released(py, || self.of.overview(span, points))?;
        told::warn(py, &of.notes)?;
        Ok(Overview { of })
    }

    #[pyo3(signature = (start=None, stop=None))]
    fn events(&self, py: Python<'_>, start: Option<&Bound<'_, PyAny>>, stop: Option<&Bound<'_, PyAny>>) -> PyResult<Events> {
        let span = told::span(start, stop)?;
        let of = released(py, || self.of.events(span))?;
        told::warn(py, of.notes())?;
        Ok(Events { of })
    }

    fn __repr__(&self) -> String {
        format!("Track({:?}, kind={:?})", self.name(), self.kind())
    }
}

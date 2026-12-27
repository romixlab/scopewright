//! `Project` and `Run`.

use crate::data::Data;
use crate::told::{self, Note, released};
use crate::track::Track;
use pyo3::prelude::*;
use std::path::{Path, PathBuf};
use sw_project_reader::RunKind;

/// A project open to read.
#[pyclass(frozen, module = "scopewright")]
pub(crate) struct Project {
    of: sw_project_reader::Project,
    path: PathBuf,
}

/// A run of a project.
#[pyclass(frozen, module = "scopewright")]
pub(crate) struct Run {
    pub(crate) of: sw_project_reader::Run,
}

impl Project {
    pub(crate) fn open(py: Python<'_>, path: PathBuf) -> PyResult<Self> {
        let of = released(py, || sw_project_reader::Project::open(&path))?;
        told::warn(py, of.notes())?;
        Ok(Self { of, path })
    }
}

#[pymethods]
impl Project {
    #[getter]
    fn path(&self) -> &Path {
        &self.path
    }

    #[getter]
    fn runs(&self) -> Vec<Run> {
        self.of.runs().iter().cloned().map(|of| Run { of }).collect()
    }

    #[getter]
    fn data(&self) -> Data {
        Data { of: self.of.clone() }
    }

    #[getter]
    fn notes(&self) -> Vec<Note> {
        told::notes(self.of.notes())
    }

    fn __getitem__(&self, py: Python<'_>, name: &str) -> PyResult<Run> {
        let of = self.of.run(name).map_err(|error| told::to_py(py, &error))?;
        Ok(Run { of })
    }

    fn __len__(&self) -> usize {
        self.of.runs().len()
    }

    fn __iter__(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        Ok(self.runs().into_pyobject(py)?.try_iter()?.into_any().unbind())
    }

    fn __repr__(&self) -> String {
        format!("Project({:?}, runs={})", self.path, self.of.runs().len())
    }
}

#[pymethods]
impl Run {
    #[getter]
    fn name(&self) -> &str {
        self.of.name()
    }

    #[getter]
    fn kind(&self) -> &'static str {
        match self.of.kind() {
            RunKind::Recording => "recording",
            RunKind::Bench => "bench",
            RunKind::File => "file",
            RunKind::Result => "result",
        }
    }

    #[getter]
    fn tape(&self) -> Option<&str> {
        self.of.tape()
    }

    #[getter]
    fn finished(&self) -> bool {
        !self.of.is_open()
    }

    #[getter]
    fn started_ns(&self, py: Python<'_>) -> PyResult<Option<i64>> {
        Ok(released(py, || self.of.started())?.map(|at| at.get()))
    }

    #[getter]
    fn tracks(&self, py: Python<'_>) -> PyResult<Vec<Track>> {
        let (tracks, notes) = released(py, || Ok((self.of.tracks()?, self.of.notes()?)))?;
        told::warn(py, &notes)?;
        Ok(tracks.into_iter().map(|of| Track { of }).collect())
    }

    fn __getitem__(&self, py: Python<'_>, name: &str) -> PyResult<Track> {
        let of = released(py, || self.of.track(name))?;
        Ok(Track { of })
    }

    fn __iter__(&self, py: Python<'_>) -> PyResult<Py<PyAny>> {
        Ok(self.tracks(py)?.into_pyobject(py)?.try_iter()?.into_any().unbind())
    }

    fn __repr__(&self) -> String {
        format!("Run({:?}, kind={:?})", self.name(), self.kind())
    }
}

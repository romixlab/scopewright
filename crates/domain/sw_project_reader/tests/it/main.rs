//! Projects on disk read as a program reads them: whole, damaged, cut short and while a run is written (SCR-11).
#![cfg(not(target_arch = "wasm32"))]

mod broken;
mod data;
mod tracks;

use std::path::PathBuf;
use sw_project_reader::{Project, ProjectError, Samples, Span};
use sw_py_testkit::PROJECT;
use tempfile::TempDir;
use ww_si::Nanos;

/// The made projects in a folder of the test's own.
struct Made(TempDir);

impl Made {
    fn new() -> Self {
        let folder = tempfile::tempdir().expect("a scratch folder");
        sw_py_testkit::write_all(folder.path()).expect("the projects written");
        Self(folder)
    }

    /// The path of the project of `case`.
    fn path(&self, case: &str) -> PathBuf {
        self.0.path().join(case).join(PROJECT)
    }

    fn open(&self, case: &str) -> Result<Project, ProjectError> {
        Project::open(&self.path(case))
    }

    fn whole(&self) -> Project {
        self.open("whole").expect("a whole project opens")
    }
}

/// From `start` to `stop`, in nanoseconds.
fn span(start: i64, stop: i64) -> Span {
    Span { start: Some(Nanos::new(start)), stop: Some(Nanos::new(stop)) }
}

/// The numbers of the one row of `samples`.
fn numbers(samples: &Samples) -> Result<Vec<i16>, ProjectError> {
    let mut row = vec![0; samples.len()];
    samples.read_into(&mut [&mut row])?;
    Ok(row)
}

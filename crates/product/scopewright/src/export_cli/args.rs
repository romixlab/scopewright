//! What `scopewright export` takes on the command line.

use super::names::{files, formats, projects, tracks, windows};
use super::wanted::time;
use clap::ValueHint;
use clap_complete::engine::{ArgValueCandidates, ArgValueCompleter};
use std::ffi::OsString;
use std::path::PathBuf;
use sw_serve::Window;

/// What `export` takes.
#[derive(Debug, PartialEq, Eq, clap::Args)]
pub struct ExportArgs {
    /// The project's file; left out with --project
    #[arg(value_name = "FILE", add = ArgValueCompleter::new(files))]
    pub file: Option<OsString>,
    /// The track, by the name on its lane
    #[arg(value_name = "TRACK", add = ArgValueCompleter::new(tracks))]
    pub track: Option<String>,
    /// Export from the project NAME that is open in the running app
    #[arg(long, value_name = "NAME", add = ArgValueCompleter::new(projects))]
    pub project: Option<String>,
    /// The window that has the project open, by number [default: all that run]
    #[arg(long, value_name = "N", requires = "project", add = ArgValueCandidates::new(windows))]
    pub window: Option<Window>,
    /// The format, as arrow, csv or wav; one of another program as MODULE/FORMAT
    #[arg(long, value_name = "F", add = ArgValueCompleter::new(formats))]
    pub format: String,
    /// Leave out what is before TIME
    #[arg(long, value_name = "TIME", value_parser = time)]
    pub from: Option<exact_units::Nanos<i64>>,
    /// Leave out what is at TIME and after
    #[arg(long, value_name = "TIME", value_parser = time)]
    pub to: Option<exact_units::Nanos<i64>>,
    /// Write to FILE; - is standard output, also the default where that is no terminal
    #[arg(short, long, value_name = "FILE", value_hint = ValueHint::FilePath)]
    pub output: Option<PathBuf>,
}

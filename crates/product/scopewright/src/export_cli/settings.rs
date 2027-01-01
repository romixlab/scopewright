//! The settings a project brings with it (DATA-11), for `scopewright config show --project`: from the project's file without the
//! app, or from an open project through the running one.

use super::{open_project, stored};
use crate::told::Told;
use clap_complete::engine::{ArgValueCandidates, ArgValueCompleter};
use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::path::Path;
use sw_serve::Window;
use sw_settings::project_keys::ProjectValue;
use vc_ui::{Exit, ExitError};

/// What the command is called in the Agents panel of a window it asks.
const COMMAND: &str = "scopewright config show";

/// The project whose settings lie over those of the person.
#[derive(Debug, PartialEq, Eq, clap::Args)]
pub struct ProjectArgs {
    /// Show what holds in a project, each value with its origin: PATH is its file, NAME is one open in the running app
    #[arg(long, value_name = "PATH|NAME", add = ArgValueCompleter::new(super::names::files_and_projects))]
    pub project: Option<OsString>,
    /// The window that has the project NAME open, by number [default: all that run]
    #[arg(long, value_name = "N", requires = "project", add = ArgValueCandidates::new(super::names::windows))]
    pub window: Option<Window>,
}

/// What a project sets.
pub struct ProjectSettings {
    /// Where that was read, as an origin names it.
    pub from: String,
    /// Each value, whether it can be used or not.
    pub values: Vec<ProjectValue>,
}

/// What the project that `args` name sets; `None` where they name none. A file goes before an open project of the same name.
///
/// # Errors
///
/// There is no such project, or it does not read.
pub fn project_settings(args: &ProjectArgs, err: &mut dyn Write) -> Result<Option<ProjectSettings>, ExitError> {
    let Some(project) = &args.project else { return Ok(None) };
    let file = Path::new(project);
    if file.is_file() {
        if args.window.is_some() {
            return Err(Exit::BAD_ARGS.error("--window goes with the NAME of an open project, not with a file"));
        }
        let (from, values) = (file.display().to_string(), stored::settings(file)?);
        return Ok(Some(ProjectSettings { from, values }));
    }
    let name = name(project)?;
    let told = Told::of(COMMAND, err);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| Exit::FAILURE.error("the running app cannot be asked").with_source(error))?;
    let values = runtime.block_on(open_project::settings((name, args.window), &told))?;
    let from = format!("{name}, open in the app");
    Ok(Some(ProjectSettings { from, values }))
}

/// The name of an open project that `project`, which is no file, may be.
fn name(project: &OsStr) -> Result<&str, ExitError> {
    let no_file = || Exit::BAD_ARGS.error(format!("there is no file {}", Path::new(project).display()));
    let is_path = Path::new(project).components().count() != 1;
    project.to_str().filter(|_| !is_path).ok_or_else(no_file)
}

#[cfg(test)]
mod tests {
    use super::name;
    use std::ffi::OsStr;

    #[test]
    fn a_path_is_no_name_of_an_open_project() {
        assert_eq!(name(OsStr::new("bench rig")).ok(), Some("bench rig"));
        for path in ["folder/bench.wwt", "/bench.wwt", ""] {
            assert!(name(OsStr::new(path)).is_err(), "{path}");
        }
    }
}

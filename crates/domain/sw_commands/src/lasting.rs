//! Links that outlast the session, as the app makes and follows them (PLAT-86).
//!
//! A link names a project by its id. Following one never opens a file here: [Commands::project_file] only reads the id of a
//! file the caller may open, and the app opens it with `session.open` once the person agreed.

use crate::commands::Commands;
use sw_api_types::{ProjectId, SessionId, TargetOwned};

/// The name of the look for a project's file, run through [Commands::blocking].
pub const PROJECT_LOOK_TASK: &str = "find the project of a link";

/// Why a project that was never saved gives no link.
const NOT_SAVED: &str = "Save the project first: a link finds a saved project alone";
/// Why the demo gives none.
const DEMO: &str = "The demo is made anew on each PC, so no link leads into it";
/// Why a link has no path in a browser.
const NO_PATH: &str = "A browser does not tell where a file lies. The link without a path works";

/// Whom a link is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LinkFor {
    /// Anybody who has the project: the link names it by id and name.
    Anyone,
    /// This PC: the link has the project's path here too.
    ThisPc,
}

impl Commands {
    /// Whether the project shown gives a link for `whom`.
    ///
    /// # Errors
    ///
    /// Why not, in words.
    pub fn may_link(&self, whom: LinkFor) -> Result<(), String> {
        self.linked_path(whom).map(drop)
    }

    /// The path of the project shown that a link for `whom` has.
    fn linked_path(&self, whom: LinkFor) -> Result<Option<String>, String> {
        let session = self.focused();
        if self.is_demo(session) {
            return Err(DEMO.to_owned());
        }
        let path = self.session_info(session).and_then(|info| info.path).ok_or(NOT_SAVED)?;
        match whom {
            LinkFor::Anyone => Ok(None),
            LinkFor::ThisPc if cfg!(target_arch = "wasm32") => Err(NO_PATH.to_owned()),
            LinkFor::ThisPc => Ok(Some(path.0.into_inner())),
        }
    }

    /// The text of a link to `target` of the project shown, for `whom`: with what the timeline shows, and the layout loaded.
    ///
    /// # Errors
    ///
    /// In words, for a project never saved and for a target that is gone.
    pub fn lasting_link(&self, target: &TargetOwned, whom: LinkFor) -> Result<String, String> {
        let path = self.linked_path(whom)?;
        let session = self.focused();
        let name = self.session_info(session).map(|info| info.name.into_inner()).unwrap_or_default();
        let place = sw_links::place_in(&*self.process, session, (&name, target)).map_err(|why| why.to_string())?;
        let layout = self.shown().view().get().layout.clone().map(ww_api::prelude::MaxLen::into_inner);
        Ok(sw_address::Place { path, layout, ..place }.text())
    }

    /// Shows what of `place` is in `session`, as a click on a link does; what is not there, in words.
    ///
    /// # Errors
    ///
    /// In words, when the session closed or holds another project, or the caller may not move its view.
    pub fn show_lasting(&self, session: SessionId, place: &sw_address::Place) -> Result<Vec<String>, String> {
        if self.project_id(session) != Some(place.project) {
            return Err("this is another project than the one of the link".to_owned());
        }
        let shown = sw_links::show_lasting(&*self.process, session, self.person_here()?, place);
        shown.map_err(|why| why.to_string())
    }

    /// The id of the project of `session`; `None` once it closed.
    pub fn project_id(&self, session: SessionId) -> Option<ProjectId> {
        self.captures_of(session).map(|captures| captures.store().project().id())
    }

    /// The open session of `project`.
    pub fn session_of_project(&self, project: ProjectId) -> Option<SessionId> {
        crate::compare::holder(&self.process, project).map(|session| session.id)
    }

    /// The first of `files` that holds `project`; one that is gone or holds no project is passed over. It reads the head of each
    /// file, so it runs on [Self::blocking].
    #[cfg(not(target_arch = "wasm32"))]
    pub fn project_file(files: &[std::path::PathBuf], project: ProjectId) -> Option<&std::path::Path> {
        let is_it = |file: &&std::path::PathBuf| {
            let is_file = std::fs::metadata(file).is_ok_and(|about| about.is_file());
            is_file && sw_capture::eventfull_store::ProjectFile::read_id(file).is_ok_and(|id| id == project)
        };
        files.iter().find(is_it).map(std::path::PathBuf::as_path)
    }
}

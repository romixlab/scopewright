//! The folder a program starts in on this PC (AI-38): the project's, unless the person typed one for it. Never the home
//! folder by itself.

#[cfg(not(target_arch = "wasm32"))]
use super::shared::Project;
use super::{StartPage, field};
use egui::Ui;
#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};
use sw_agent::KeptHere;
#[cfg(not(target_arch = "wasm32"))]
use sw_agent::{Here, expanded};

/// How the folder on the page came there.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum From {
    /// It is the project's.
    #[default]
    Project,
    /// The person typed it for this project.
    Person,
    /// The tile's program ran in it before.
    Tile,
}

/// The folder a start uses.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Folder {
    /// The folder.
    pub(super) path: PathBuf,
    /// The person chose it.
    pub(super) is_chosen: bool,
}

/// The folder of a tile's last start `kept` that a new conversation starts in too. The home folder is one only where the
/// person chose it: an earlier app took it when it knew no other.
pub(super) fn own(kept: &KeptHere) -> Option<&std::path::Path> {
    let folder = kept.folder.as_deref()?;
    (kept.is_folder_chosen || std::env::home_dir().as_deref() != Some(folder)).then_some(folder)
}

/// The folder that a start uses with `typed` on its page, which came there as `from` says, for `project` in a tile last
/// started as `kept`. A start that goes on with a conversation (`resumes`) stays where that one is.
///
/// # Errors
///
/// Why there is none, in words: nothing starts in the home folder instead.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn choose(
    (typed, from): (&str, From),
    (project, here): (&Project, &Here),
    (kept, resumes): (Option<&KeptHere>, bool),
) -> Result<Folder, String> {
    let last = kept.and_then(|kept| Some((kept.folder.clone()?, kept.is_folder_chosen)));
    if let Some((path, is_chosen)) = last.filter(|_| resumes && from != From::Tile) {
        return Ok(Folder { path, is_chosen });
    }
    let typed = typed.trim();
    if from != From::Project && !typed.is_empty() {
        let path = expanded(typed, std::env::home_dir().as_deref());
        let is_chosen = project.folder.as_ref() != Some(&path);
        return Ok(Folder { path, is_chosen });
    }
    if let Some(folder) = earlier((project, here), kept).filter(|_| from == From::Project) {
        return Ok(folder);
    }
    let path = project.folder.clone().ok_or("this app keeps no projects: type a folder for the program")?;
    Ok(Folder { path, is_chosen: false })
}

/// The folder of the tile's last start `kept`, else the one the person chose for `project`.
#[cfg(not(target_arch = "wasm32"))]
fn earlier((project, here): (&Project, &Here), kept: Option<&KeptHere>) -> Option<Folder> {
    if let Some((path, kept)) = kept.and_then(|kept| Some((own(kept)?, kept))) {
        return Some(Folder { path: path.to_owned(), is_chosen: kept.is_folder_chosen });
    }
    let path = project.file.as_deref().and_then(|file| here.folder_of(file))?;
    Some(Folder { path: path.to_owned(), is_chosen: true })
}

/// Makes the folder the app keeps `projects` in, if `folder` is that one: before the first save there is none.
///
/// # Errors
///
/// Why it is not there, in words.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn made(folder: &Path, projects: Option<&Path>) -> Result<(), String> {
    if projects != Some(folder) {
        return Ok(());
    }
    std::fs::create_dir_all(folder).map_err(|error| format!("the folder {} was not made: {error}", folder.display()))
}

impl StartPage {
    /// Draws the folder the program starts in, and says why it is this one.
    pub(crate) fn folder_ui(&mut self, ui: &mut Ui) {
        let tip = format!("{} An agent reads and changes files there", self.why_folder());
        if field(ui, &mut self.folder, ("Folder", "The project's folder", &tip)) {
            self.from = match self.from {
                From::Tile => From::Tile,
                From::Project | From::Person => From::Person,
            };
        }
    }

    /// Why the program starts in the folder shown.
    fn why_folder(&self) -> String {
        let projects = self
            .project
            .as_ref()
            .and_then(|project| project.folder.as_ref())
            .map(|folder| folder.display().to_string());
        let is_saved = self.project.as_ref().is_some_and(|project| project.file.is_some());
        let why = match (self.from, projects) {
            (From::Tile, _) => "The program of this tile ran in this folder last.".to_owned(),
            (From::Person, Some(folder)) => format!("You typed this folder for this project. Empty it for {folder}."),
            (From::Person, None) => "You typed this folder for this project.".to_owned(),
            (From::Project, Some(folder)) if is_saved => format!("The project's file is in this folder: {folder}."),
            (From::Project, Some(folder)) => {
                format!("This project has no file yet, so it is the folder the app keeps projects in: {folder}. The first start makes it.")
            }
            (From::Project, None) => "The folder the program starts in.".to_owned(),
        };
        // the conversation of a tile that an earlier app started in the home folder is still there
        let elsewhere = self.known.kept.as_ref().filter(|kept| self.from != From::Tile && own(kept).is_none());
        match elsewhere.and_then(|kept| kept.folder.as_ref()) {
            Some(folder) => format!("{why} Resume goes on in {}, where the conversation is.", folder.display()),
            None => why,
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::super::shared::Project;
    use super::{Folder, From, choose, made, own};
    use crate::start::StartPage;
    use std::path::{Path, PathBuf};
    use sw_agent::{Here, KeptHere};
    use sw_api::sw_api_types::SessionId;

    const NEW: (Option<&KeptHere>, bool) = (None, false);

    /// The project in the file `/bench/NAME`.
    fn saved(name: &str) -> Project {
        Project {
            session: SessionId(1),
            file: Some(Path::new("/bench").join(name)),
            folder: Some("/bench".into()),
        }
    }

    /// A project without a file, in an app that keeps projects in `/projects`.
    fn untitled() -> Project {
        Project {
            session: SessionId(1),
            file: None,
            folder: Some("/projects".into()),
        }
    }

    fn ran_in(folder: impl Into<PathBuf>) -> KeptHere {
        KeptHere { folder: Some(folder.into()), ..KeptHere::default() }
    }

    fn home() -> PathBuf {
        std::env::home_dir().expect("this user has a home folder")
    }

    fn at(path: impl Into<PathBuf>, is_chosen: bool) -> Result<Folder, String> {
        Ok(Folder { path: path.into(), is_chosen })
    }

    #[test]
    fn a_program_starts_in_the_projects_folder_and_never_at_home() {
        let here = Here::default();
        let shown = ("", From::Project);
        assert_eq!(choose(shown, (&saved("a.wwt"), &here), NEW), at("/bench", false));
        assert_eq!(choose(shown, (&untitled(), &here), NEW), at("/projects", false), "a project without a file");
        let nowhere = Project { folder: None, ..untitled() };
        assert!(choose(shown, (&nowhere, &here), NEW).expect_err("no folder").contains("type a folder"));
    }

    #[test]
    fn a_folder_typed_for_a_project_wins_there_and_nowhere_else() {
        let mut here = Here::default();
        let (one, other) = (saved("one.wwt"), saved("other.wwt"));
        here.keep_folder(Path::new("/bench/one.wwt"), Some(Path::new("/work")));
        assert_eq!(choose(("", From::Project), (&one, &here), NEW), at("/work", true));
        assert_eq!(
            choose(("/bench", From::Project), (&other, &here), NEW),
            at("/bench", false),
            "beside it on the disk"
        );
        assert_eq!(choose(("/new", From::Person), (&one, &here), NEW), at("/new", true), "typed since");
        assert_eq!(choose(("  ", From::Person), (&one, &here), NEW), at("/bench", false), "emptied");
        assert_eq!(
            choose(("/bench", From::Person), (&one, &here), NEW),
            at("/bench", false),
            "typed back to the project's"
        );
    }

    #[test]
    fn a_home_folder_nobody_chose_does_not_stay() {
        let here = Here::default();
        let old = ran_in(home());
        assert_eq!(own(&old), None);
        let again = choose(("/bench", From::Project), (&saved("a.wwt"), &here), (Some(&old), false));
        assert_eq!(again, at("/bench", false), "a new conversation");
        let resumed = choose(("/bench", From::Project), (&saved("a.wwt"), &here), (Some(&old), true));
        assert_eq!(resumed, at(home(), false), "the old one is still there");
        let chosen = KeptHere { is_folder_chosen: true, ..old };
        assert_eq!(own(&chosen), Some(home().as_path()));
    }

    #[test]
    fn a_tile_goes_on_where_its_program_ran() {
        let here = Here::default();
        let kept = ran_in("/tile");
        for resumes in [false, true] {
            let folder = choose(("", From::Project), (&saved("a.wwt"), &here), (Some(&kept), resumes));
            assert_eq!(folder, at("/tile", false), "before the page read what this PC keeps");
            let moved = choose(("/moved", From::Tile), (&saved("a.wwt"), &here), (Some(&kept), resumes));
            assert_eq!(moved, at("/moved", true), "the person changed it on the tile");
        }
    }

    #[test]
    fn only_the_apps_own_folder_is_made() {
        let root = tempfile::tempdir().expect("a scratch folder");
        let (projects, other) = (root.path().join("app/projects"), root.path().join("other"));
        made(&projects, Some(&projects)).expect("made");
        made(&other, Some(&projects)).expect("nothing to do");
        assert!(projects.is_dir() && !other.exists());
        std::fs::write(&other, "").expect("a file");
        assert!(made(&other, Some(&other)).expect_err("a file is there").contains("was not made"));
    }

    #[test]
    fn the_page_says_why_it_is_this_folder() {
        let page = |project, from| StartPage { project: Some(project), from, ..StartPage::default() };
        let why = page(saved("a.wwt"), From::Project).why_folder();
        assert!(why.contains("project's file") && why.contains("/bench"), "{why}");
        let why = page(untitled(), From::Project).why_folder();
        assert!(
            why.contains("no file yet") && why.contains("/projects") && why.contains("first start makes it"),
            "{why}"
        );
        let why = page(saved("a.wwt"), From::Person).why_folder();
        assert!(why.contains("You typed") && why.contains("Empty it for /bench"), "{why}");
        let mut old = page(saved("a.wwt"), From::Project);
        old.known.kept = Some(ran_in(home()));
        assert!(old.why_folder().contains("Resume goes on in"), "{}", old.why_folder());
    }
}

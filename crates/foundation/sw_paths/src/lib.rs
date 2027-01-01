//! Config, data and cache folders per release channel.
//!
//! [Folders] names the folders of the app under one root. The binary chooses the root, one per release channel;
//! a test chooses a scratch folder. [Folders] touches no disk; [migrate_projects] moves the projects out of the data
//! folder once, and [write_private] writes a file only the person's user opens.

#[cfg(not(target_arch = "wasm32"))]
mod migrate;
#[cfg(not(target_arch = "wasm32"))]
mod private;
#[cfg(not(target_arch = "wasm32"))]
mod writers;

#[cfg(not(target_arch = "wasm32"))]
pub use migrate::{Moved, migrate_projects};
#[cfg(not(target_arch = "wasm32"))]
pub use private::{make_private, open_own, take_turn, write_private};
#[cfg(not(target_arch = "wasm32"))]
pub use writers::is_kept_from_others;

use std::path::{Path, PathBuf};

/// The name of the folder the person sees, under their home folder.
pub const HOME_FOLDER_NAME: &str = "Scopewright";

/// The name of the app's own trash folder under the root, while the folders do not use the system's ([Trash]).
pub const TRASH_FOLDER_NAME: &str = "trash";

/// `~/Scopewright`: `%USERPROFILE%\Scopewright` on Windows, `$HOME/Scopewright` elsewhere. `var` reads an
/// environment variable; `None` when the person's home folder is unknown.
pub fn user_folder(var: impl Fn(&str) -> Option<PathBuf>, windows: bool) -> Option<PathBuf> {
    let home = var(if windows { "USERPROFILE" } else { "HOME" }).filter(|home| !home.as_os_str().is_empty())?;
    Some(home.join(HOME_FOLDER_NAME))
}

/// [user_folder] of this process: its environment and operating system.
pub fn this_user_folder() -> Option<PathBuf> {
    user_folder(|name| std::env::var_os(name).map(PathBuf::from), cfg!(windows))
}

/// Where the app puts what it removes that a person may want back: a project's folder of pieces once joined into
/// one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trash {
    /// The trash of the operating system, where the person finds it.
    System,
    /// A folder of the app's own, which a test chooses.
    Folder(PathBuf),
}

/// The folders of the app, under one root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folders {
    root: PathBuf,
    home: PathBuf,
    trash: Trash,
}

impl Folders {
    /// The folders under `root`; the trash is the folder [TRASH_FOLDER_NAME] in it until [Self::with_trash] says
    /// otherwise.
    pub fn under(root: PathBuf) -> Self {
        Self::split(root.clone(), root)
    }

    /// The folders under `root`, except the projects and the untitled ones, which lie under `home`
    /// ([this_user_folder]). The trash is as [Self::under] has it.
    pub fn split(root: PathBuf, home: PathBuf) -> Self {
        let trash = Trash::Folder(root.join(TRASH_FOLDER_NAME));
        Self { root, home, trash }
    }

    /// These folders, what the app removes for the person going to `trash`.
    #[must_use]
    pub fn with_trash(self, trash: Trash) -> Self {
        Self { trash, ..self }
    }

    /// Where the app puts what it removes that a person may want back.
    pub fn trash(&self) -> &Trash {
        &self.trash
    }

    /// The folder the person finds their projects in; [Self::projects] and [Self::untitled] lie in it.
    pub fn home(&self) -> &Path {
        &self.home
    }

    /// The root every folder lies in.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Layout files going in and out of the app; an agent's layout files stay in here.
    pub fn layouts(&self) -> PathBuf {
        self.root.join("layouts")
    }

    /// The saved layouts, one file each, inside [Self::layouts].
    pub fn saved_layouts(&self) -> PathBuf {
        self.layouts().join("saved")
    }

    /// The projects the app saves; an agent's project files stay in here.
    pub fn projects(&self) -> PathBuf {
        self.home.join("projects")
    }

    /// The films of the app (PLAT-82), beside the projects.
    pub fn videos(&self) -> PathBuf {
        self.home.join("videos")
    }

    /// The films agents took, inside [Self::videos]: those nobody kept go as the app closes.
    pub fn agent_videos(&self) -> PathBuf {
        self.videos().join("agents")
    }

    /// The project of each session not yet saved under a name, a file per session; outside [Self::projects], so no
    /// agent reaches it by a path.
    pub fn untitled(&self) -> PathBuf {
        self.home.join("untitled")
    }

    /// Sound files to open into a session (FILE-2); an agent's sound files stay in here.
    pub fn sounds(&self) -> PathBuf {
        self.root.join("sounds")
    }

    /// Files to take into the data of a project (DATA-6); an agent's stay in here.
    pub fn imports(&self) -> PathBuf {
        self.root.join("imports")
    }

    /// The I2C transaction lists saved per bus (I2C-1), one file each.
    pub fn i2c_lists(&self) -> PathBuf {
        self.root.join("library").join("i2c")
    }

    /// How each source is recorded, kept by its device (TL-296): one file.
    pub fn sources(&self) -> PathBuf {
        self.root.join("library").join("sources.json")
    }

    /// How this PC last started the agents' tiles (AI-25): one file.
    pub fn agents(&self) -> PathBuf {
        self.root.join("library").join("agents.json")
    }

    /// The line settings of each serial port a terminal opened on this PC (UART-6): one file.
    pub fn terminals(&self) -> PathBuf {
        self.root.join("library").join("terminals.json")
    }

    /// The projects the person opened from outside [Self::projects] (FILE-12): one file, in a folder only they open.
    pub fn opened_projects(&self) -> PathBuf {
        self.root.join("recent").join("opened.json")
    }

    /// What the person always allows agents on this PC (AI-42): a folder only they open.
    pub fn allowed_agents(&self) -> PathBuf {
        self.root.join("allowed_agents")
    }

    /// The links to projects of this PC that the person keeps past the app (SHR-1): a folder only they open, as each file holds
    /// the secret of its link.
    pub fn shares(&self) -> PathBuf {
        self.root.join("shares")
    }

    /// What was read of the projects of other PCs opened by a link (SHR-2): a folder only the person opens, one in it per
    /// link until it is left.
    pub fn opened_links(&self) -> PathBuf {
        self.root.join("opened_links")
    }

    /// The output of running scripts that is too long to keep in memory (SCR-1); a file goes with its run.
    pub fn script_output(&self) -> PathBuf {
        self.root.join("script_output")
    }

    /// The bug reports kept as a public issue was opened, for the person to drop into it (PLAT-80).
    pub fn reports(&self) -> PathBuf {
        self.root.join("reports")
    }

    /// The app's own logs, one logweaver project per process that logs at the same time.
    pub fn logs(&self) -> PathBuf {
        self.root.join("logs")
    }
}

#[cfg(test)]
mod tests {
    use super::{Folders, Trash};
    use std::path::PathBuf;

    #[test]
    fn each_folder_lies_under_the_root() {
        let folders = Folders::under(PathBuf::from("/data/scopewright"));
        assert!(folders.layouts().starts_with(folders.root()), "layouts under the root");
        assert!(folders.saved_layouts().starts_with(folders.layouts()), "saved layouts with the layout files");
        assert!(folders.projects().starts_with(folders.root()), "projects under the root");
        assert_ne!(folders.layouts(), folders.projects(), "two folders");
        assert!(folders.agent_videos().starts_with(folders.videos()), "the films of agents with the films");
        assert!(!folders.videos().starts_with(folders.projects()), "films apart from the projects");
        assert!(!folders.untitled().starts_with(folders.projects()), "untitled projects apart from the saved ones");
        assert_eq!(folders.home(), folders.root(), "one root for a test");
        assert_eq!(folders.logs(), PathBuf::from("/data/scopewright/logs"), "the logs beside them");
        assert_eq!(folders.i2c_lists(), PathBuf::from("/data/scopewright/library/i2c"), "I2C lists in the library");
        assert_eq!(folders.sounds(), PathBuf::from("/data/scopewright/sounds"), "sound files of agents");
        assert!(folders.opened_projects().starts_with(folders.root()), "where opened projects lie, under the root");
        assert_eq!(folders.script_output(), PathBuf::from("/data/scopewright/script_output"), "long output of scripts");
        assert_eq!(folders.trash(), &Trash::Folder(PathBuf::from("/data/scopewright/trash")), "a trash of its own");
        let folders = folders.with_trash(Trash::System);
        assert_eq!(folders.trash(), &Trash::System, "until told the system's");
    }

    #[test]
    fn projects_lie_in_the_user_folder_apart_from_the_data() {
        let folders = Folders::split(PathBuf::from("/h/.local/share/scopewright"), PathBuf::from("/h/Scopewright"));
        assert_eq!(folders.projects(), PathBuf::from("/h/Scopewright/projects"));
        assert_eq!(folders.untitled(), PathBuf::from("/h/Scopewright/untitled"));
        assert_eq!(
            folders.logs(),
            PathBuf::from("/h/.local/share/scopewright/logs"),
            "the rest stays in the data folder"
        );
        assert_eq!(folders.sounds(), PathBuf::from("/h/.local/share/scopewright/sounds"));
    }

    #[test]
    fn the_user_folder_follows_the_system() {
        let env = |name: &str| match name {
            "HOME" => Some(PathBuf::from("/home/ann")),
            "USERPROFILE" => Some(PathBuf::from("C:\\Users\\Ann")),
            _ => None,
        };
        assert_eq!(super::user_folder(env, false), Some(PathBuf::from("/home/ann/Scopewright")), "Linux");
        assert_eq!(super::user_folder(env, true), Some(PathBuf::from("C:\\Users\\Ann").join("Scopewright")), "Windows");
        assert_eq!(super::user_folder(|_| None, false), None, "no home");
        assert_eq!(super::user_folder(|_| Some(PathBuf::new()), true), None, "an empty one is none");
    }
}

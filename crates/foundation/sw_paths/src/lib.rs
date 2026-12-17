//! Config, data and cache folders per release channel.
//!
//! [Folders] names the folders of the app under one root. The binary chooses the root, one per release channel;
//! a test chooses a scratch folder. Nothing here touches the disk.

use std::path::{Path, PathBuf};

/// The folders of the app, under one root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folders {
    root: PathBuf,
}

impl Folders {
    /// The folders under `root`.
    pub fn under(root: PathBuf) -> Self {
        Self { root }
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
        self.root.join("projects")
    }

    /// The project of each session not yet saved under a name, a file per session; outside [Self::projects], so no
    /// agent reaches it by a path.
    pub fn untitled(&self) -> PathBuf {
        self.root.join("untitled")
    }

    /// Sound files to open into a session (FILE-2); an agent's sound files stay in here.
    pub fn sounds(&self) -> PathBuf {
        self.root.join("sounds")
    }

    /// The I2C transaction lists saved per bus (I2C-1), one file each.
    pub fn i2c_lists(&self) -> PathBuf {
        self.root.join("library").join("i2c")
    }

    /// The app's own logs, one logweaver project per process that logs at the same time.
    pub fn logs(&self) -> PathBuf {
        self.root.join("logs")
    }
}

#[cfg(test)]
mod tests {
    use super::Folders;
    use std::path::PathBuf;

    #[test]
    fn each_folder_lies_under_the_root() {
        let folders = Folders::under(PathBuf::from("/data/scopewright"));
        assert!(folders.layouts().starts_with(folders.root()), "layouts under the root");
        assert!(folders.saved_layouts().starts_with(folders.layouts()), "saved layouts with the layout files");
        assert!(folders.projects().starts_with(folders.root()), "projects under the root");
        assert_ne!(folders.layouts(), folders.projects(), "two folders");
        assert!(!folders.untitled().starts_with(folders.projects()), "untitled projects apart from the saved ones");
        assert_eq!(folders.logs(), PathBuf::from("/data/scopewright/logs"), "the logs beside them");
        assert_eq!(folders.i2c_lists(), PathBuf::from("/data/scopewright/library/i2c"), "I2C lists in the library");
        assert_eq!(folders.sounds(), PathBuf::from("/data/scopewright/sounds"), "sound files of agents");
    }
}

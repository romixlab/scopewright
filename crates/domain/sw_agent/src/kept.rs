//! What a project keeps of an agent's tile, and what only this PC keeps.
//!
//! A project may come from someone else: it names a preset and never a command line, a folder or a program, so opening
//! one starts nothing and shows nothing of another PC. Neither keeps the text, the environment or the token.

use crate::{Preset, REMOTES_MAX, Remote, TileId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};

/// Most tiles this PC keeps the start of; the oldest used goes first.
pub const HERE_MAX: usize = 256;

/// Most projects this PC keeps a chosen folder of.
pub const FOLDERS_MAX: usize = 256;

/// Most bytes read of this PC's file: far more than [HERE_MAX] tiles take.
const FILE_BYTES_MAX: u64 = 4 * 1024 * 1024;

/// What a file that is not readable is called from then on, after its own name.
const BROKEN: &str = ".broken";

/// A tile as its project keeps it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptTile {
    /// The tile; `None` until it is first shown, and on the web.
    pub tile: Option<TileId>,
    /// What it runs; `None` for a tile that still offers the presets.
    pub preset: Option<Preset>,
    /// Its name: "Claude 2".
    #[serde(default)]
    pub name: String,
}

/// How a tile was last started, on this PC alone.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptHere {
    /// What it ran: the conversation is this one's alone. `None` in a file of an earlier app.
    #[serde(default)]
    pub preset: Option<Preset>,
    /// The id of the agent's conversation, for Resume.
    pub conversation: Option<String>,
    /// The folder it runs in.
    pub folder: Option<PathBuf>,
    /// The person chose that folder; `false` for one the app chose, and in a file of an earlier app.
    #[serde(default)]
    pub is_folder_chosen: bool,
    /// The command line the person typed, for [Preset::Other].
    pub typed: Option<String>,
    /// The agent on another PC it was; `None` for a program of this one.
    #[serde(default)]
    pub remote: Option<Remote>,
    /// The mark of the tile's starts on another PC, in the text of a [crate::Token]: the next start ends by it what an
    /// earlier one left running there. It opens nothing.
    #[serde(default)]
    pub run: Option<String>,
    /// When it was last started, seconds since 1970: past [HERE_MAX] the oldest goes.
    #[serde(default)]
    pub used: u64,
}

/// Why this PC's file of the tiles was not read or written.
#[derive(Debug)]
pub enum KeptError {
    /// The file.
    File(io::Error),
    /// Its text is not this file's.
    Format(serde_json::Error),
}

impl core::fmt::Display for KeptError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::File(error) => write!(f, "how the agents were started is not kept: {error}"),
            Self::Format(error) => write!(f, "the file of the agents' starts is not readable, and kept beside as {BROKEN}: {error}"),
        }
    }
}

impl core::error::Error for KeptError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::File(error) => Some(error),
            Self::Format(error) => Some(error),
        }
    }
}

/// The folder the person chose for the programs of a project, in place of the one its file lies in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectFolder {
    /// The project's file.
    pub project: PathBuf,
    /// The folder its programs start in.
    pub folder: PathBuf,
}

/// What this PC keeps of the agents' tiles.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Here {
    /// Where each program lies, when the person named the file.
    #[serde(default)]
    pub programs: BTreeMap<String, PathBuf>,
    /// The folders the person chose for a project's programs, the last one last.
    #[serde(default)]
    pub folders: Vec<ProjectFolder>,
    /// Each tile's last start.
    #[serde(default)]
    pub tiles: BTreeMap<TileId, KeptHere>,
    /// The agents on other PCs the person started, the last one last (AI-32).
    #[serde(default)]
    pub remotes: Vec<Remote>,
}

/// `file` with `ending` after its whole name.
fn beside(file: &Path, ending: &str) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(ending);
    name.into()
}

/// The bytes of `file`, at most [FILE_BYTES_MAX].
fn bytes_of(file: &Path) -> io::Result<Vec<u8>> {
    let mut text = Vec::new();
    File::open(file)?.take(FILE_BYTES_MAX + 1).read_to_end(&mut text)?;
    if u64::try_from(text.len()).is_ok_and(|len| len <= FILE_BYTES_MAX) {
        Ok(text)
    } else {
        let why = format!("it has more than {FILE_BYTES_MAX} bytes");
        Err(io::Error::new(io::ErrorKind::InvalidData, why))
    }
}

/// Writes `text` to `file`, a new one only this user may read, down to the disk.
fn write_new(file: &Path, text: &[u8]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut new = options.open(file)?;
    new.write_all(text)?;
    new.sync_all()
}

/// Puts `text` in the place of `file` at once: whoever reads it finds the old text or the new one.
fn replace(file: &Path, text: &[u8]) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    // named after the process: two apps on this PC write their own
    let new = beside(file, &format!(".{}.new", std::process::id()));
    match fs::remove_file(&new) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    write_new(&new, text).and_then(|()| fs::rename(&new, file)).inspect_err(|_| {
        // the first error says why; a rest of the new file is removed at the next write
        _ = fs::remove_file(&new);
    })
}

impl Here {
    /// The folder the person chose for the programs of the project in the file `project`.
    pub fn folder_of(&self, project: &Path) -> Option<&Path> {
        self.folders.iter().find(|kept| kept.project == project).map(|kept| kept.folder.as_path())
    }

    /// Keeps `folder` as the one of the project in the file `project`, or forgets the one kept; past [FOLDERS_MAX] the
    /// first goes.
    pub fn keep_folder(&mut self, project: &Path, folder: Option<&Path>) {
        self.folders.retain(|kept| kept.project != project);
        self.folders
            .extend(folder.map(|folder| ProjectFolder { project: project.to_owned(), folder: folder.to_owned() }));
        let over = self.folders.len().saturating_sub(FOLDERS_MAX);
        self.folders.drain(..over);
    }

    /// Keeps `remote` as the last one, in place of the one of its name; past [REMOTES_MAX] the first goes.
    pub fn keep_remote(&mut self, remote: Remote) {
        self.forget_remote(&remote.name);
        self.remotes.push(remote);
        let over = self.remotes.len().saturating_sub(REMOTES_MAX);
        self.remotes.drain(..over);
    }

    /// Forgets the agent on another PC called `name`.
    pub fn forget_remote(&mut self, name: &str) {
        self.remotes.retain(|kept| kept.name != name);
    }

    /// Reads `file`; empty when there is none. One that is not this file's text is renamed to end in `.broken`, in place
    /// of an earlier one, so nothing overwrites it.
    ///
    /// # Errors
    ///
    /// [KeptError] when it is not readable: the caller goes on with an empty one and says so.
    pub fn read(file: &Path) -> Result<Self, KeptError> {
        let text = match bytes_of(file) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(KeptError::File(error)),
        };
        serde_json::from_slice(&text).map_err(|error| match fs::rename(file, beside(file, BROKEN)) {
            Ok(()) => KeptError::Format(error),
            Err(error) => KeptError::File(error),
        })
    }

    /// Writes `file`, which only this user may read, with the [HERE_MAX] tiles used last. A file there that is not
    /// readable is kept beside, as [Self::read] does.
    ///
    /// # Errors
    ///
    /// [KeptError] when it is not written: the file is as it was.
    pub fn write(&self, file: &Path) -> Result<(), KeptError> {
        match Self::read(file) {
            Ok(_) | Err(KeptError::Format(_)) => {}
            Err(error) => return Err(error),
        }
        let text = serde_json::to_vec_pretty(&self.newest()).map_err(KeptError::Format)?;
        replace(file, &text).map_err(KeptError::File)
    }

    /// This with the [HERE_MAX] tiles used last.
    fn newest(&self) -> Self {
        let mut kept = self.clone();
        let mut by_use: Vec<(u64, TileId)> = kept.tiles.iter().map(|(tile, here)| (here.used, *tile)).collect();
        by_use.sort_unstable();
        let over = by_use.len().saturating_sub(HERE_MAX);
        for (_, tile) in by_use.into_iter().take(over) {
            kept.tiles.remove(&tile);
        }
        kept
    }
}

#[cfg(test)]
mod tests {
    use super::{FILE_BYTES_MAX, HERE_MAX, Here, KeptError, KeptHere, KeptTile};
    use crate::{Preset, TileId};
    use std::path::Path;

    #[test]
    fn a_project_keeps_no_command_line_and_this_pc_reads_its_file_back() {
        let tile = KeptTile {
            tile: Some(TileId(7)),
            preset: Some(Preset::Other),
            name: "Command 1".to_owned(),
        };
        let text = serde_json::to_string(&tile).expect("writes");
        assert_eq!(text, r#"{"tile":7,"preset":"other","name":"Command 1"}"#);
        let folder = tempfile::tempdir().expect("a scratch folder");
        let file = folder.path().join("agents.json");
        assert_eq!(Here::read(&file).expect("none yet"), Here::default());
        let typed = KeptHere { typed: Some("aider --x".to_owned()), ..KeptHere::default() };
        let here = Here { tiles: [(TileId(7), typed)].into(), ..Here::default() };
        here.write(&file).expect("writes");
        assert_eq!(Here::read(&file).expect("reads"), here);
    }

    /// The names in `folder`, sorted.
    fn names(folder: &std::path::Path) -> Vec<String> {
        let files = std::fs::read_dir(folder).expect("a folder");
        let mut names: Vec<_> = files.map(|file| file.expect("a file").file_name().display().to_string()).collect();
        names.sort();
        names
    }

    #[test]
    fn the_file_is_this_users_alone_and_nothing_is_left_beside() {
        let folder = tempfile::tempdir().expect("a scratch folder");
        let file = folder.path().join("library/agents.json");
        Here::default().write(&file).expect("the folder is made too");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = |file| std::fs::metadata(file).expect("written").permissions().mode() & 0o777;
            assert_eq!(mode(&file), 0o600);
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).expect("ours");
            Here::default().write(&file).expect("writes again");
            assert_eq!(mode(&file), 0o600, "also in place of one everybody could read");
        }
        assert_eq!(names(&folder.path().join("library")), ["agents.json"]);
    }

    #[test]
    fn past_the_most_tiles_those_used_longest_ago_go() {
        let folder = tempfile::tempdir().expect("a scratch folder");
        let file = folder.path().join("agents.json");
        let count = u64::try_from(HERE_MAX).expect("small") + 2;
        // the tile with the lowest number was used last
        let tiles = (0..count).map(|tile| (TileId(tile), KeptHere { used: count - tile, ..KeptHere::default() }));
        Here { tiles: tiles.collect(), ..Here::default() }.write(&file).expect("writes");
        let kept = Here::read(&file).expect("reads");
        assert_eq!(kept.tiles.len(), HERE_MAX);
        assert!(kept.tiles.contains_key(&TileId(0)), "the last used stays");
        assert_eq!(kept.tiles.keys().next_back(), Some(&TileId(count - 3)), "the two oldest went");
    }

    #[test]
    fn an_agent_on_another_pc_is_kept_once_by_name() {
        let on = |name: &str, host: &str| crate::Remote {
            name: name.to_owned(),
            host: host.to_owned(),
            preset: Preset::Claude,
            command: "claude".to_owned(),
            folder: String::new(),
        };
        let mut here = Here::default();
        here.keep_remote(on("a", "one"));
        here.keep_remote(on("b", "two"));
        here.keep_remote(on("a", "three"));
        assert_eq!(here.remotes, [on("b", "two"), on("a", "three")]);
        for number in 0..crate::REMOTES_MAX {
            here.keep_remote(on(&number.to_string(), "many"));
        }
        assert_eq!(here.remotes.len(), crate::REMOTES_MAX);
        assert!(here.remotes.iter().all(|kept| kept.host == "many"), "the oldest went");
    }

    #[test]
    fn a_folder_is_kept_by_the_projects_file() {
        let mut here = Here::default();
        let (one, other) = (Path::new("/p/one.wwt"), Path::new("/p/other.wwt"));
        here.keep_folder(one, Some(Path::new("/work")));
        assert_eq!((here.folder_of(one), here.folder_of(other)), (Some(Path::new("/work")), None));
        here.keep_folder(one, None);
        assert_eq!(here, Here::default(), "forgotten");
        for number in 0..=super::FOLDERS_MAX {
            here.keep_folder(Path::new(&number.to_string()), Some(one));
        }
        assert_eq!(here.folders.len(), super::FOLDERS_MAX);
        assert_eq!(here.folder_of(Path::new("0")), None, "the first went");
    }

    #[test]
    fn a_broken_file_is_said_and_kept_aside() {
        let folder = tempfile::tempdir().expect("a scratch folder");
        let file = folder.path().join("agents.json");
        let aside = folder.path().join("agents.json.broken");
        std::fs::write(&file, "{ \"tiles\": ").expect("writes");
        let error = Here::read(&file).expect_err("it is cut");
        assert!(matches!(error, KeptError::Format(_)), "{error}");
        assert!(error.to_string().contains(".broken"), "it says where the file is: {error}");
        assert_eq!(std::fs::read_to_string(&aside).expect("kept"), "{ \"tiles\": ");
        assert_eq!(Here::read(&file).expect("none now"), Here::default());

        // one that broke since it was read is not overwritten either
        std::fs::write(&file, "nonsense").expect("writes");
        Here::default().write(&file).expect("writes");
        assert_eq!(std::fs::read_to_string(&aside).expect("kept"), "nonsense");
        assert_eq!(Here::read(&file).expect("reads"), Here::default());
    }

    #[test]
    fn a_file_far_too_long_is_neither_read_nor_overwritten() {
        let folder = tempfile::tempdir().expect("a scratch folder");
        let file = folder.path().join("agents.json");
        let long = std::fs::File::create(&file).expect("creates");
        long.set_len(FILE_BYTES_MAX + 1).expect("a file of zeros");
        assert!(matches!(Here::read(&file), Err(KeptError::File(_))));
        assert!(Here::default().write(&file).is_err());
        assert_eq!(std::fs::metadata(&file).expect("there").len(), FILE_BYTES_MAX + 1);
    }
}

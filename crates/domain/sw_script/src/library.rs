//! What this person keeps about scripts on this PC, in one folder: the scripts taken along from project to project,
//! and the texts that are known here ([Known]).
//!
//! | Path | What |
//! |---|---|
//! | `scripts/<name>.rhai` | a script of the library |
//! | `known-scripts.txt` | the scripts this person, or an agent of theirs, wrote, and those the person ran |
//! | `seen-scripts.txt` | the programs the person ran after they saw what they do |
//! | `ran-scripts.txt` | what the scripts of each project did when the person ran them |
//! | `far-scripts.txt` | the scripts that an agent on another PC wrote any of ([FarTexts]) |
//! | `agreed-scripts.txt` | what the person agreed that play starts, per entry of each project |
//!
//! No project holds any of it and no agent writes the lists: `sw_commands` decides what is added.

use crate::far::FarTexts;
use crate::known::Known;
use std::fs;
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use sw_script_api::{SCRIPT_NAME_MAX, SCRIPT_TEXT_MAX};

/// The file extension of a script.
const EXTENSION: &str = "rhai";
/// Most scripts the library lists.
const LIBRARY_MAX: usize = 1024;
/// Longest list of texts read: far more than [crate::known::KNOWN_MAX] lines.
const LIST_BYTES_MAX: u64 = 1 << 20;
/// The list of [FarTexts], and the file that is locked while it changes.
const FAR: (&str, &str) = ("far-scripts.txt", "far-scripts.lock");
/// Longest such list read: more than [crate::far::FAR_MAX] lines with the longest names.
const FAR_BYTES_MAX: u64 = 16 << 20;

/// Held while a list is read and written again, so two runs that end together both stay in it.
// spirit-level: allow(static-interior-mutability) a lock of files of this PC that any [Library] may write; it holds no state
static LISTS: Mutex<()> = Mutex::new(());

/// A list of texts of this PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum List {
    /// The analyses and decoders that need no first run.
    Known,
    /// The programs whose list of commands the person saw.
    Seen,
    /// What each script did when the person ran it.
    Ran,
    /// What the person agreed that play starts (SCR-13).
    Agreed,
}

impl List {
    fn file(self) -> &'static str {
        match self {
            Self::Known => "known-scripts.txt",
            Self::Seen => "seen-scripts.txt",
            Self::Ran => "ran-scripts.txt",
            Self::Agreed => "agreed-scripts.txt",
        }
    }
}

/// Why the library did not take or give a script.
#[derive(Debug)]
pub enum LibraryError {
    /// A script of this file name is there; it was not touched. Ask, then [Library::replace] it.
    Exists,
    /// No such script.
    Unknown,
    /// The file is longer than a script may be, or is no text.
    NotAScript,
    /// The disk refused.
    Io(io::Error),
}

impl core::fmt::Display for LibraryError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Exists => f.write_str("the library has a script of this name"),
            Self::Unknown => f.write_str("the library has no such script"),
            Self::NotAScript => write!(f, "the file is no script: it is no text, or longer than {SCRIPT_TEXT_MAX} bytes"),
            Self::Io(error) => write!(f, "the library's folder: {error}"),
        }
    }
}

impl core::error::Error for LibraryError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Exists | Self::Unknown | Self::NotAScript => None,
        }
    }
}

/// The folder of what is kept about scripts. Its calls block on the disk.
#[derive(Debug, Clone)]
pub struct Library {
    folder: PathBuf,
}

impl Library {
    /// The one in `folder`, which is made by the first write.
    #[must_use]
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    /// The names of the scripts there, sorted, at most `LIBRARY_MAX`.
    ///
    /// # Errors
    ///
    /// When the folder cannot be read. One that is not there yet has no script.
    pub fn names(&self) -> io::Result<Vec<String>> {
        let entries = match fs::read_dir(self.scripts()) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let name = |path: PathBuf| {
            let stem = path.file_stem()?.to_str()?;
            let is_ours = path.extension().is_some_and(|ext| ext == EXTENSION) && file_name(stem) == stem;
            is_ours.then(|| stem.to_owned())
        };
        let mut names: Vec<_> = entries.filter_map(|entry| name(entry.ok()?.path())).take(LIBRARY_MAX).collect();
        names.sort();
        Ok(names)
    }

    /// The text of the script `name`.
    ///
    /// # Errors
    ///
    /// [LibraryError::Unknown], [LibraryError::NotAScript], [LibraryError::Io].
    pub fn read(&self, name: &str) -> Result<String, LibraryError> {
        let file = fs::File::open(self.script(name)).map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => LibraryError::Unknown,
            _ => LibraryError::Io(error),
        })?;
        let longest = u64::try_from(SCRIPT_TEXT_MAX).unwrap_or(u64::MAX);
        let mut text = String::new();
        file.take(longest.saturating_add(1)).read_to_string(&mut text).map_err(|error| match error.kind() {
            io::ErrorKind::InvalidData => LibraryError::NotAScript,
            _ => LibraryError::Io(error),
        })?;
        if text.len() > SCRIPT_TEXT_MAX {
            Err(LibraryError::NotAScript)
        } else {
            Ok(text)
        }
    }

    /// Adds the script `name` with `text`; its file name, without the extension.
    ///
    /// # Errors
    ///
    /// [LibraryError::Exists] when a script has that file name, which stays as it is; [LibraryError::Io].
    pub fn add(&self, name: &str, text: &str) -> Result<String, LibraryError> {
        let aside = aside(&self.scripts(), text).map_err(LibraryError::Io)?;
        aside.persist_noclobber(self.script(name)).map_err(|error| match error.error.kind() {
            io::ErrorKind::AlreadyExists => LibraryError::Exists,
            _ => LibraryError::Io(error.error),
        })?;
        Ok(file_name(name))
    }

    /// Writes `text` over the script `name`, once the person said so; its file name, without the extension.
    ///
    /// # Errors
    ///
    /// [LibraryError::Io].
    pub fn replace(&self, name: &str, text: &str) -> Result<String, LibraryError> {
        write(&self.scripts(), &self.script(name), text).map_err(LibraryError::Io)?;
        Ok(file_name(name))
    }

    /// The texts of `list`; none before the first was added.
    ///
    /// # Errors
    ///
    /// When the file cannot be read.
    pub fn listed(&self, list: List) -> io::Result<Known> {
        let file = match fs::File::open(self.folder.join(list.file())) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Known::default()),
            Err(error) => return Err(error),
        };
        let mut bytes = Vec::new();
        file.take(LIST_BYTES_MAX).read_to_end(&mut bytes)?;
        Ok(Known::parse(&String::from_utf8_lossy(&bytes)))
    }

    /// Adds `texts` to `list` on the disk. What another window of the app added meanwhile stays.
    ///
    /// # Errors
    ///
    /// When the file cannot be read or written; it is then as it was.
    pub fn remember(&self, list: List, texts: &[String]) -> io::Result<()> {
        // the lock guards no data, so what a panic left behind it is whole
        let _alone = LISTS.lock().unwrap_or_else(PoisonError::into_inner);
        let mut known = self.listed(list)?;
        if texts.iter().all(|text| known.holds(text)) {
            return Ok(());
        }
        texts.iter().for_each(|text| known.add(text));
        write(&self.folder, &self.folder.join(list.file()), &known.to_text())
    }

    /// The texts that agents on other PCs wrote any of; none before the first was added.
    ///
    /// # Errors
    ///
    /// When the file cannot be read.
    pub fn far(&self) -> io::Result<FarTexts> {
        let file = match fs::File::open(self.folder.join(FAR.0)) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(FarTexts::default()),
            Err(error) => return Err(error),
        };
        let mut text = String::new();
        file.take(FAR_BYTES_MAX).read_to_string(&mut text)?;
        Ok(FarTexts::parse(&text))
    }

    /// Adds `texts` to those of [Self::far]. What another process of the app added meanwhile stays.
    ///
    /// # Errors
    ///
    /// When the file cannot be read whole or written; it is then as it was. [io::ErrorKind::InvalidData] for a damaged one,
    /// which makes every text one that asks.
    pub fn remember_far(&self, texts: &FarTexts) -> io::Result<()> {
        let _turn = self.far_turn()?;
        let mut all = self.far()?;
        if all.is_unread() {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "the list of the scripts of other PCs is damaged"));
        }
        all.join(texts.clone());
        write(&self.folder, &self.folder.join(FAR.0), &all.to_text())
    }

    /// Takes every text out of [Self::far], once the person said so. A damaged list is whole again.
    ///
    /// # Errors
    ///
    /// When the file cannot be written; it is then as it was.
    pub fn clear_far(&self) -> io::Result<()> {
        let _turn = self.far_turn()?;
        write(&self.folder, &self.folder.join(FAR.0), &FarTexts::default().to_text())
    }

    /// The turn of this process to change [Self::far], held until the file closes.
    fn far_turn(&self) -> io::Result<fs::File> {
        fs::create_dir_all(&self.folder)?;
        let turn = fs::File::create(self.folder.join(FAR.1))?;
        turn.lock()?;
        Ok(turn)
    }

    fn scripts(&self) -> PathBuf {
        self.folder.join("scripts")
    }

    fn script(&self, name: &str) -> PathBuf {
        self.scripts().join(format!("{}.{EXTENSION}", file_name(name)))
    }
}

/// The file name a script called `name` gets, without its extension: letters, digits, `-` and `_` of ASCII alone, any
/// other character as `_`. So no name leaves the folder, hides the file or is one Windows keeps for itself.
#[must_use]
pub fn file_name(name: &str) -> String {
    let safe = |c: char| {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            c
        } else {
            '_'
        }
    };
    let made: String = name.chars().take(SCRIPT_NAME_MAX).map(safe).collect();
    if made.is_empty() || is_device(&made) {
        format!("_{made}")
    } else {
        made
    }
}

/// Whether Windows opens a device under `name`, with any extension.
fn is_device(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    let is_numbered = |port: &str| {
        name.strip_prefix(port)
            .is_some_and(|rest| rest.len() == 1 && rest.bytes().all(|b| b.is_ascii_digit()))
    };
    matches!(name.as_str(), "CON" | "PRN" | "AUX" | "NUL") || is_numbered("COM") || is_numbered("LPT")
}

/// Writes `text` to `file` of `folder`, whole or not at all.
fn write(folder: &Path, file: &Path, text: &str) -> io::Result<()> {
    aside(folder, text)?.persist(file).map(drop).map_err(|error| error.error)
}

/// `text` in a new file beside its place in `folder`, which is made when it is not there.
fn aside(folder: &Path, text: &str) -> io::Result<tempfile::NamedTempFile> {
    fs::create_dir_all(folder)?;
    let mut aside = tempfile::Builder::new().prefix(".").tempfile_in(folder)?;
    aside.write_all(text.as_bytes())?;
    aside.as_file().sync_all()?;
    Ok(aside)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::known::TextHash;
    use sw_actors::FarText;

    fn library() -> (tempfile::TempDir, Library) {
        let root = tempfile::tempdir().expect("a scratch folder");
        let library = Library::new(root.path().join("library"));
        (root, library)
    }

    #[test]
    fn a_name_never_leaves_the_folder() {
        for (name, file) in [
            ("power cycle", "power_cycle"),
            ("../../.bashrc", "_______bashrc"),
            ("a/b\\c:d\0e", "a_b_c_d_e"),
            ("Spannungs\u{fc}berwachung", "Spannungs_berwachung"),
            ("", "_"),
            ("nul", "_nul"),
            ("com1", "_com1"),
            ("com10", "com10"),
        ] {
            assert_eq!(file_name(name), file, "the file name of {name:?}");
        }
    }

    #[test]
    fn a_script_of_the_library_is_never_written_over_unasked() {
        let (_root, library) = library();
        assert_eq!(library.names().expect("no folder yet"), Vec::<String>::new(), "an empty library");
        assert_eq!(library.add("a b", "1").expect("added"), "a_b", "the name it got");
        assert!(matches!(library.add("a_b", "2"), Err(LibraryError::Exists)), "another name with the same file");
        assert_eq!(library.read("a_b").expect("it is there"), "1", "the first one is untouched");
        library.replace("a_b", "2").expect("the person said so");
        assert_eq!(library.read("a_b").expect("it is there"), "2", "replaced");
        assert_eq!(library.names().expect("listed"), ["a_b"], "nothing is left beside it");
    }

    #[test]
    fn what_is_no_script_is_not_read() {
        let (_root, library) = library();
        assert!(matches!(library.read("a"), Err(LibraryError::Unknown)), "no such file");
        library.replace("long", &"x".repeat(SCRIPT_TEXT_MAX + 1)).expect("written");
        assert!(matches!(library.read("long"), Err(LibraryError::NotAScript)), "too long");
        fs::write(library.script("bytes"), [0xff, 0xfe]).expect("written");
        assert!(matches!(library.read("bytes"), Err(LibraryError::NotAScript)), "no text");
    }

    #[test]
    fn what_is_known_stays_on_the_disk() {
        let (_root, library) = library();
        library.remember(List::Known, &["one".to_owned()]).expect("written");
        library.remember(List::Known, &["two".to_owned(), "three".to_owned()]).expect("written");
        let known = library.listed(List::Known).expect("read");
        assert!(["one", "two", "three"].iter().all(|text| known.holds(text)), "all stay");
        let seen = library.listed(List::Seen).expect("read");
        assert_eq!(seen, Known::default(), "the other list has neither");
    }

    #[test]
    fn who_wrote_on_another_pc_stays_on_the_disk() {
        let (_root, library) = library();
        let far = FarText::Of { program: "Claude".to_owned(), pc: "ann@build".to_owned() };
        let [one, two] = ["one", "two"].map(TextHash::of);
        let only = |hash: TextHash, far: FarText| {
            let mut texts = FarTexts::default();
            texts.add(hash, far);
            texts
        };
        library.remember_far(&only(one, far.clone())).expect("written");
        library.remember_far(&only(two, FarText::Unknown)).expect("written");
        let read = library.far().expect("read");
        assert_eq!([read.of(one), read.of(two)], [far, FarText::Unknown]);
        fs::write(library.folder.join(FAR.0), "damaged").expect("written");
        assert!(library.far().expect("read").is_unread());
        let error = library.remember_far(&only(two, FarText::Unknown)).expect_err("a damaged list is not written over");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);

        library.clear_far().expect("the person said so");
        assert!(library.far().expect("read").is_empty(), "a damaged list is cleared too");
        library.remember_far(&only(two, FarText::Unknown)).expect("written");
        let read = library.far().expect("read");
        assert_eq!([read.of(one), read.of(two)], [FarText::Absent, FarText::Unknown], "it goes on from there");
    }
}

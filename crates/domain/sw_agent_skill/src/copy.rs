//! The skill as a copy with a mark, where the system allows no links: written, told apart from somebody's own folder, and
//! taken away file by file.

use crate::SkillError;
use crate::record::MadeFile;
use sha2::{Digest as _, Sha256};
use std::fs::{self, DirEntry, File, FileType};
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};

/// The file in a copy that says who made it, of which release.
pub const MARK_FILE: &str = "MADE-BY-SCOPEWRIGHT.txt";
/// Most files of the skill.
const FILES_MAX: usize = 64;
/// Most folders in one another.
const DEPTH_MAX: usize = 4;
/// Most bytes of one file.
const FILE_BYTES_MAX: u64 = 256 * 1024;

/// A file of the skill, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Text {
    /// Its path in the skill, with `/`.
    pub(crate) name: String,
    pub(crate) bytes: Vec<u8>,
}

impl Text {
    /// Its line in the record.
    fn made(&self) -> MadeFile {
        MadeFile { name: self.name.clone(), sha256: sha256(&self.bytes) }
    }
}

/// The SHA-256 of `bytes`, as hexadecimal digits.
fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The mark of a copy of `release`.
fn mark(release: &str) -> Text {
    let text = format!(
        "Scopewright {release} made this folder: a copy of its skill for coding agents.\n\
         The app renews it with each release, until a file here is changed or added: then it leaves the folder alone.\n\
         `scopewright self skill remove` takes it away.\n"
    );
    Text { name: MARK_FILE.to_owned(), bytes: text.into_bytes() }
}

/// The files of the skill in `folder` of a release.
///
/// # Errors
///
/// One does not read, is a link or no file, or there are more or bigger ones than a skill has.
pub(crate) fn texts(folder: &Path) -> Result<Vec<Text>, SkillError> {
    let mut texts = Vec::new();
    read_into(&mut texts, (folder, ""), 0)?;
    texts.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(texts)
}

/// Reads the files of `folder`, whose path in the skill is `at`, into `texts`.
fn read_into(texts: &mut Vec<Text>, (folder, at): (&Path, &str), depth: usize) -> Result<(), SkillError> {
    let bad = |path: &Path, why| SkillError::BadSkill { path: path.to_owned(), why };
    if depth > DEPTH_MAX {
        return Err(bad(folder, "lies too deep"));
    }
    for entry in fs::read_dir(folder).map_err(SkillError::at(folder))? {
        let (path, name, kind) = named(&entry.map_err(SkillError::at(folder))?)?;
        let name = format!("{at}{name}");
        if kind.is_dir() {
            read_into(texts, (&path, &format!("{name}/")), depth + 1)?;
        } else if kind.is_file() {
            add(texts, name, &path)?;
        } else {
            return Err(bad(&path, "is neither a file nor a folder"));
        }
    }
    Ok(())
}

/// Reads the file `path`, named `name` in the skill, into `texts`, which hold [FILES_MAX] at most.
fn add(texts: &mut Vec<Text>, name: String, path: &Path) -> Result<(), SkillError> {
    if texts.len() >= FILES_MAX {
        return Err(SkillError::BadSkill { path: path.to_owned(), why: "is one file too many for a skill" });
    }
    texts.push(Text { name, bytes: read(path)? });
    Ok(())
}

/// The path of `entry`, its name as text, and what it is itself, no link followed.
fn named(entry: &DirEntry) -> Result<(PathBuf, String, FileType), SkillError> {
    let path = entry.path();
    let kind = entry.file_type().map_err(SkillError::at(&path))?;
    match entry.file_name().to_str() {
        Some(name) => Ok((path, name.to_owned(), kind)),
        None => Err(SkillError::BadSkill { path, why: "has a name that is no text" }),
    }
}

/// The bytes of the file `path`, at most [FILE_BYTES_MAX].
fn read(path: &Path) -> Result<Vec<u8>, SkillError> {
    let mut bytes = Vec::new();
    let file = File::open(path).map_err(SkillError::at(path))?;
    file.take(FILE_BYTES_MAX + 1).read_to_end(&mut bytes).map_err(SkillError::at(path))?;
    if bytes.len() as u64 > FILE_BYTES_MAX {
        return Err(SkillError::BadSkill { path: path.to_owned(), why: "is too big" });
    }
    Ok(bytes)
}

/// What a copy of `texts` of `release` holds, the mark first: written first and taken away last, so half a copy is known too.
pub(crate) fn marked(texts: Vec<Text>, release: &str) -> Vec<Text> {
    core::iter::once(mark(release)).chain(texts).collect()
}

/// The lines of the record for `texts`.
pub(crate) fn made(texts: &[Text]) -> Vec<MadeFile> {
    texts.iter().map(Text::made).collect()
}

/// Whether the folder `at` is a copy with the `files` of the record: it has the mark, and nothing in it but those files as they
/// were written. Some may be missing, as after a copy that was cut short.
pub(crate) fn is_as_made(at: &Path, files: &[MadeFile]) -> bool {
    let Ok(found) = texts(at) else { return false };
    let is_made = |text: &Text| files.contains(&text.made());
    found.iter().any(|text| text.name == MARK_FILE) && found.iter().all(is_made)
}

/// Writes `texts` as the new folder `at`. Nothing that is there is overwritten.
pub(crate) fn write(at: &Path, texts: &[Text]) -> Result<(), SkillError> {
    fs::create_dir(at).map_err(SkillError::at(at))?;
    write_in(at, texts).inspect_err(|_| {
        // without its mark nothing tells whose an empty folder is; one with files in it stays for the caller
        fs::remove_dir(at).ok();
    })
}

/// Writes `texts` into the folder `at`, each as a new file.
pub(crate) fn write_in(at: &Path, texts: &[Text]) -> Result<(), SkillError> {
    for text in texts {
        let path = at.join(&text.name);
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder).map_err(SkillError::at(folder))?;
        }
        let file = File::options().write(true).create_new(true).open(&path);
        let written = file.and_then(|mut file| file.write_all(&text.bytes));
        written.map_err(SkillError::at(&path))?;
    }
    Ok(())
}

/// Takes away the copy at `at`: the `files` of the record, then the folders they left empty. A file that somebody adds
/// meanwhile stays, with the folder it is in.
pub(crate) fn take_away(at: &Path, files: &[MadeFile]) -> Result<(), SkillError> {
    let is_mark = |file: &&MadeFile| file.name == MARK_FILE;
    let texts = files.iter().filter(|file| !is_mark(file));
    let mut folders = Vec::new();
    for file in texts {
        let path = at.join(&file.name);
        gone(fs::remove_file(&path)).map_err(SkillError::at(&path))?;
        let above = Path::new(&file.name).ancestors().skip(1).filter(|folder| !folder.as_os_str().is_empty());
        folders.extend(above.map(|folder| at.join(folder)));
    }
    // the deepest first
    folders.sort_by_key(|folder| core::cmp::Reverse(folder.components().count()));
    folders.dedup();
    for folder in &folders {
        gone(fs::remove_dir(folder)).map_err(SkillError::at(folder))?;
    }
    let mark = at.join(MARK_FILE);
    gone(fs::remove_file(&mark)).map_err(SkillError::at(&mark))?;
    gone(fs::remove_dir(at)).map_err(SkillError::at(at))
}

/// `removed`, where what is gone already counts as removed.
fn gone(removed: io::Result<()>) -> io::Result<()> {
    match removed {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

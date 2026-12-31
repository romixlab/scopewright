//! Programs signed by Scopewright (DATA-23): the text a signature is made over, the signature file beside a program, and
//! whether it fits.
//!
//! - The signature is not made over the program alone, but over a text that names its purpose first, then the module, its
//!   version, the system it is for, and the hashes of the program and of its shape file. So a signature made for a release or
//!   anything else counts for no module, and one of a module for no other.
//! - The text is never read from a disk. It is made here from the files, so nothing beside the program says what was signed.
//! - The hashes are taken in one pass with the hash that the start of a program checks its own copy by ([ModuleFile::hash]).
//!   A text counts only for files of that hash, so the program started is the one whose signature was checked.

use crate::judge::One;
use crate::withdrawn::{WITHDRAWN_BYTES_MAX, WithdrawnList};
use core::fmt;
use eventfull_module_api::{SHAPE_FILE_SUFFIX, SHAPE_MAX};
use eventfull_module_host::{ModuleFile, ModuleHash, read_module};
use minisign_verify::{Error as KeyError, PublicKey, Signature as Minisign};
use sha2::{Digest as _, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read as _, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use sw_session_host::lock::locked;

/// The first line of each signed text: what the signature is for, and the form of the text.
const PURPOSE: &str = "scopewright module v1";
/// What follows the whole name of a program in the name of its signature file.
pub(crate) const SIGNATURE_FILE_SUFFIX: &str = ".minisig";
/// The most bytes of a signature file that are read; minisign writes about 300.
const SIGNATURE_BYTES_MAX: u64 = 4 << 10;
/// The most bytes of a program that are read: the host of modules takes no larger one.
const PROGRAM_BYTES_MAX: u64 = 1 << 30;

/// Why a signature by the right key does not count for a program.
const OF_OTHER_FILES: &str = "it is of other files, or of another module, version or system";

/// The keys whose signatures allow a program: the release key and its backup.
///
/// The key of the nightlies is none of them. It lies in a build service, so who takes that could sign programs.
#[derive(Clone, Debug)]
pub struct ModuleKeys {
    release: PublicKey,
    backup: PublicKey,
}

impl ModuleKeys {
    /// The keys of the lines `release` and `backup`, each the base64 line of a `minisign.pub` file.
    ///
    /// # Errors
    ///
    /// One of them is no minisign public key.
    pub fn of(release: &str, backup: &str) -> Result<Self, KeyError> {
        Ok(Self {
            release: PublicKey::from_base64(release)?,
            backup: PublicKey::from_base64(backup)?,
        })
    }

    /// The list of withdrawn programs that `text` holds, where one of the keys made `signature`, the text of a minisign file,
    /// over it.
    ///
    /// # Errors
    ///
    /// Why the list does not count, for a person.
    pub fn withdrawn(&self, text: &str, signature: &str) -> Result<WithdrawnList, String> {
        if text.len() > WITHDRAWN_BYTES_MAX {
            return Err("it is too long".to_owned());
        }
        if signature.len() as u64 > SIGNATURE_BYTES_MAX {
            return Err("its signature is too long for one".to_owned());
        }
        let signature = Minisign::decode(signature).map_err(|e| format!("its signature is no minisign signature: {e}"))?;
        let checked = self.check(text, &signature, "it is of another text");
        checked.map_err(|why| format!("its signature does not count: {why}"))?;
        // read only now: nobody vouched for the text before
        WithdrawnList::parse(text)
    }

    /// Whether one of the keys made `signature` over `text`, or why it does not count: `other` where one made it over
    /// something else.
    fn check(&self, text: &str, signature: &Minisign, other: &str) -> Result<(), String> {
        let mut why = "it is made with a key that is not Scopewright's".to_owned();
        for key in [&self.release, &self.backup] {
            // the old form, which signs without a hash first, does not count
            match key.verify(text.as_bytes(), signature, false) {
                Ok(()) => return Ok(()),
                Err(KeyError::UnexpectedKeyId) => {}
                Err(KeyError::InvalidSignature) => other.clone_into(&mut why),
                Err(error) => why = format!("it does not count: {error}"),
            }
        }
        Err(why)
    }
}

/// What the signature file beside a program says, before what the person answered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Seal {
    /// There is none.
    #[default]
    None,
    /// It does not count, and why.
    Unfit(String),
    /// One of the keys signed these very files.
    Fits,
}

/// What the signature beside a program does for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Signature {
    /// There is none.
    None,
    /// It does not count, and why. The program is treated as one without.
    Unfit(String),
    /// Scopewright signed these very files.
    Fits(BySignature),
}

/// Whether a signature that fits allows its program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BySignature {
    /// It does, all the program does and asks for.
    Used,
    /// Scopewright withdrew the program.
    Withdrawn,
    /// The person turned it off.
    Off,
    /// The person refused the program something before, or their old answer does not read: what they answered counts.
    Refused,
    /// The program needs what this version does not give.
    TooMuch,
    /// What the person turned off, or what they allowed, is not read.
    Unread,
}

/// The system a program runs on here, as a signed text names it: `linux-x86_64`.
fn target() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

/// The text a signature of the module program `program` for `target` is made over, such as `linux-x86_64`. The app makes the
/// same one to check it.
///
/// # Errors
///
/// `target` is not of that form, or the program or its shape file does not read.
pub fn module_text(program: &Path, target: &str) -> io::Result<String> {
    let is_named = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    if !target.split_once('-').is_some_and(|(system, processor)| is_named(system) && is_named(processor)) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the system must be named like linux-x86_64, macos-aarch64 or windows-x86_64",
        ));
    }
    let file = read_module(program).map_err(io::Error::other)?;
    text_of(&file, target)
}

/// The path of `program` with `suffix` after its whole name.
pub(crate) fn beside(program: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(program);
    name.push(suffix);
    PathBuf::from(name)
}

/// Opens the plain file `path`: no link, no pipe, no device.
fn open_plain(path: &Path) -> io::Result<File> {
    let refused = || io::Error::new(io::ErrorKind::InvalidInput, "it is no plain file");
    // looked at before it is opened: a pipe would hold the reader
    if !std::fs::symlink_metadata(path)?.is_file() {
        return Err(refused());
    }
    let file = File::open(path)?;
    if file.metadata()?.is_file() { Ok(file) } else { Err(refused()) }
}

/// Hashes what is written to it, alone and as a part of the files together.
struct Hashes {
    alone: Sha256,
    together: Sha256,
}

impl Write for Hashes {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.alone.update(bytes);
        self.together.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A hash as text: lower-case hex digits.
struct Hex([u8; 32]);

impl fmt::Display for Hex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

/// The text a signature of `file` for `target` is made over. It reads both files again, and gives none where they are others
/// than those of `file`.
fn text_of(file: &ModuleFile, target: &str) -> io::Result<String> {
    let mut shape = Vec::new();
    let shape_file = open_plain(&beside(&file.program, SHAPE_FILE_SUFFIX))?;
    shape_file.take(SHAPE_MAX as u64 + 1).read_to_end(&mut shape)?;
    // as the host of modules hashes the two together: the shape's length and bytes, the program's bytes and length
    let mut together = Sha256::new();
    together.update((shape.len() as u64).to_le_bytes());
    together.update(&shape);
    let mut hashes = Hashes { alone: Sha256::new(), together };
    let len = io::copy(&mut open_plain(&file.program)?.take(PROGRAM_BYTES_MAX + 1), &mut hashes)?;
    let Hashes { alone, mut together } = hashes;
    together.update(len.to_le_bytes());
    if Hex(together.finalize().into()).to_string() != file.hash.to_string() {
        return Err(io::Error::other("the program or its shape file changed while it was read"));
    }
    let (module, version) = (&file.shape.module, &file.shape.version);
    let (program, shape) = (Hex(alone.finalize().into()), Hex(Sha256::digest(&shape).into()));
    Ok(format!(
        "{PURPOSE}\nid {module}\nversion {version}\ntarget {target}\nprogram-sha256 {program}\nshape-sha256 {shape}\n"
    ))
}

/// The signature beside `program`; `None` where there is no such file, and why it does not read.
fn signature_of(program: &Path) -> Result<Option<Minisign>, String> {
    let file = match open_plain(&beside(program, SIGNATURE_FILE_SUFFIX)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        opened => opened.map_err(|e| format!("it is not read: {e}"))?,
    };
    let mut text = String::new();
    let len = file.take(SIGNATURE_BYTES_MAX + 1).read_to_string(&mut text);
    if len.map_err(|e| format!("it is not read: {e}"))? as u64 > SIGNATURE_BYTES_MAX {
        return Err("it is too long for a signature".to_owned());
    }
    Minisign::decode(&text).map(Some).map_err(|e| format!("it is no minisign signature: {e}"))
}

/// The keys of the app, and what the last look found signed by them.
pub(crate) struct Trust {
    keys: Option<ModuleKeys>,
    /// By the hash of a program's files, the text its signature is made over. The hash stands for the very bytes, so a start
    /// need not read them once more to know the text.
    texts: Mutex<BTreeMap<ModuleHash, String>>,
}

impl Trust {
    pub(crate) fn new(keys: Option<ModuleKeys>) -> Self {
        Self { keys, texts: Mutex::default() }
    }

    /// Notes for each of `found` what its signature says. It reads those that have one whole.
    pub(crate) fn look(&self, found: &mut [One]) {
        let mut texts = BTreeMap::new();
        for one in found {
            let Ok(file) = &one.file else { continue };
            one.seal = match self.judge(file) {
                Ok(None) => Seal::None,
                Err(why) => Seal::Unfit(why),
                Ok(Some(text)) => {
                    texts.insert(file.hash, text);
                    Seal::Fits
                }
            };
        }
        *locked(&self.texts) = texts;
    }

    /// The text that the signature beside `file` is made over, by one of the keys; `None` where there is no signature.
    fn judge(&self, file: &ModuleFile) -> Result<Option<String>, String> {
        let Some(signature) = signature_of(&file.program)? else {
            return Ok(None);
        };
        let Some(keys) = &self.keys else {
            return Err("this build of Scopewright has no key to check it with".to_owned());
        };
        let text = text_of(file, &target()).map_err(|e| format!("it is not checked: {e}"))?;
        keys.check(&text, &signature, OF_OTHER_FILES)?;
        Ok(Some(text))
    }

    /// Whether the signature beside `file` still fits now. The last look read the files; that they are the same is checked by
    /// their hash as the program starts.
    pub(crate) fn is_signed(&self, file: &ModuleFile) -> bool {
        let text = locked(&self.texts).get(&file.hash).cloned();
        let (Some(keys), Some(text)) = (&self.keys, text) else {
            return false;
        };
        let fits = |signature: Minisign| keys.check(&text, &signature, OF_OTHER_FILES).is_ok();
        signature_of(&file.program).is_ok_and(|signature| signature.is_some_and(fits))
    }
}

/// The programs whose signature fits, each by its place and its files. A copy without a signature is none of them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SignedFiles(BTreeSet<(PathBuf, ModuleHash)>);

impl SignedFiles {
    /// Those among `found`.
    pub(crate) fn among(found: &[One]) -> Self {
        let signed = found.iter().filter(|one| one.seal == Seal::Fits);
        Self(signed.filter_map(|one| one.file.as_ref().ok()).map(Self::key).collect())
    }

    /// `file` alone.
    pub(crate) fn one(file: &ModuleFile) -> Self {
        Self([Self::key(file)].into())
    }

    fn key(file: &ModuleFile) -> (PathBuf, ModuleHash) {
        (file.program.clone(), file.hash)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn contains(&self, file: &ModuleFile) -> bool {
        self.0.contains(&Self::key(file))
    }
}

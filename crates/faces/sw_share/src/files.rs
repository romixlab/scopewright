//! The files of a shared project, measured for its guests and read by range.
//!
//! A project is its own file and the stream files in its `.files` folder; a track with a keep rule has a folder of its own
//! there, a file for each piece, and the old ones are deleted as the rule says (REC-27). Each file is final up to the end of the last block the
//! tape's own walk hands out, which no writer that resumes after a crash takes back. Projects it refers to are not shared.
//!
//! Guests know the files by the names of `project.wwt`: no name or path of this PC goes out. A name they send is looked up in
//! the list and never joined to a path, a link among the files is passed over, and a file is read only while it is the one
//! that was measured.

use crate::share::Admission;
use eventfull_store::layout::{files_dir, parse_stream_file, parse_stream_folder};
use exact_units::Bytes;
use sha2::{Digest as _, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{File, Metadata};
use std::io::{Error, ErrorKind, Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use sw_share_guest_api::{ByteRange, FILES_MAX, FilesNowOwned, Generation, GuestError, Seen, SharedFileOwned};
use ww_api::prelude::MaxLen;
use ww_tape::{PieceIdent, PieceTapes, TapeReader};
use ww_tape_fs::FileSource;
use ww_tape_fs::chain::parse_piece_name;
use ww_tape_fs::follow::{ChainFollower, FollowError, FollowFrom, FollowOptions, FollowStart, POLL_DEFAULT};

/// The name guests know the project's own file by.
pub(crate) const PROJECT_FILE: &str = "project.wwt";
/// What the names of its stream files start with, as eventfull lays them beside [PROJECT_FILE].
const STREAMS: &str = "project.files/";
/// Most files still written that are held open between two measures.
const OPEN_MAX: usize = 64;

/// The files of one shared project, as they were at the last measure.
pub(crate) struct Files {
    project: PathBuf,
    /// Tells this list from that of an earlier run.
    list: u64,
    /// Counts the changes.
    mark: u64,
    /// The mark at which a file last left the list: who knows an older one gets the whole list.
    left_at: u64,
    files: BTreeMap<String, Walk>,
}

/// A file as guests may read it.
#[derive(Debug, Clone)]
pub(crate) struct Readable {
    path: PathBuf,
    ident: Ident,
    ranges: Vec<ByteRange>,
    /// The bytes of all ranges.
    pub(crate) len: Bytes<u64>,
}

impl Files {
    /// The files of the project at `project`, in a list numbered `list`. Nothing is read before [Self::measure].
    pub(crate) fn new(project: PathBuf, list: u64) -> Self {
        Self { project, list, mark: 0, left_at: 0, files: BTreeMap::new() }
    }

    /// Reads what each file gained since the last measure: the project's own before its stream files, so none is shorter than
    /// the project says.
    ///
    /// # Errors
    ///
    /// The project's own file is gone or no plain file, there are more than [FILES_MAX], or a read failed.
    pub(crate) fn measure(&mut self) -> std::io::Result<()> {
        let mark = self.mark + 1;
        let mut changed = false;
        let project = self.files.entry(PROJECT_FILE.to_owned()).or_insert_with(|| Walk::new(self.project.clone(), false));
        if !project.measure(mark, &mut changed)? {
            return Err(Error::new(ErrorKind::NotFound, "the project's file is gone"));
        }
        let folder = files_dir(&self.project);
        let there = stream_names(&folder)?;
        let before = self.files.len();
        self.files.retain(|name, _| name.strip_prefix(STREAMS).is_none_or(|name| there.contains(name)));
        let mut left = self.files.len() != before;
        for name in there {
            let path = folder.join(&name);
            let walk = self.files.entry(format!("{STREAMS}{name}")).or_insert_with(|| Walk::new(path, true));
            let was = walk.is_listed();
            let there = walk.measure(mark, &mut changed)?;
            left |= was && !there;
        }
        self.let_go_past_max();
        if left {
            self.left_at = mark;
        }
        if left || changed {
            self.mark = mark;
        }
        Ok(())
    }

    /// Closes the walks past [OPEN_MAX]. One let go is opened again, at its newest checkpoint, once its file grew.
    fn let_go_past_max(&mut self) {
        for walk in self.files.values_mut().filter(|walk| walk.chain.is_some()).skip(OPEN_MAX) {
            walk.chain = None;
        }
    }

    /// The files that changed after what `seen` names; `None` where none did.
    pub(crate) fn since(&self, seen: Seen) -> Option<FilesNowOwned> {
        let known = seen.list == self.list && seen.mark <= self.mark && seen.mark >= self.left_at;
        if known && seen.mark == self.mark {
            return None;
        }
        let after = if known { seen.mark } else { 0 };
        let files = self.files.iter().filter_map(|(name, walk)| walk.changed(name, after));
        Some(FilesNowOwned {
            seen: Seen { list: self.list, mark: self.mark },
            whole: !known,
            files: MaxLen::new(files.collect()).ok()?,
        })
    }

    /// What `seen` is after an answer without a change.
    pub(crate) fn unchanged(&self) -> FilesNowOwned {
        FilesNowOwned {
            seen: Seen { list: self.list, mark: self.mark },
            whole: false,
            files: MaxLen::new(Vec::new()).expect("empty fits"),
        }
    }

    /// The `ranges` of the file `name` in `generation`, where `admission` and the file allow them.
    ///
    /// # Errors
    ///
    /// The first check they fail.
    pub(crate) fn readable(
        &self,
        name: &str,
        generation: Generation,
        ranges: Vec<ByteRange>,
        admission: &Admission,
    ) -> Result<Readable, GuestError> {
        if ranges.len() > admission.ranges_max {
            return Err(GuestError::TooMuch);
        }
        let len = ranges.iter().map(|range| u64::from(range.len.get())).fold(0_u64, u64::saturating_add);
        if len > admission.answer_max.get() {
            return Err(GuestError::TooMuch);
        }
        let walk = self.files.get(name).ok_or(GuestError::NoSuchFile)?;
        let known = walk.known.as_ref().filter(|known| known.end > 0).ok_or(GuestError::NoSuchFile)?;
        if known.generation != generation {
            return Err(GuestError::OldGeneration);
        }
        let is_in = |range: &ByteRange| {
            let end = range.offset.get().checked_add(u64::from(range.len.get()));
            range.len.get() > 0 && end.is_some_and(|end| end <= known.end)
        };
        if ranges.is_empty() || !ranges.iter().all(is_in) {
            return Err(GuestError::OutOfRange);
        }
        Ok(Readable {
            path: walk.path.clone(),
            ident: known.ident,
            ranges,
            len: Bytes::new(len),
        })
    }
}

impl Readable {
    /// The bytes of the ranges, one after the other.
    ///
    /// # Errors
    ///
    /// The file is another one by now, or the read failed.
    pub(crate) fn read(&self) -> std::io::Result<Vec<u8>> {
        if plain_file(&self.path)?.is_none() {
            return Err(ErrorKind::NotFound.into());
        }
        let mut file = File::open(&self.path)?;
        // the open file is asked, not the path: it stays this file whatever the path leads to later
        if Ident::of(&file.metadata()?) != self.ident {
            return Err(Error::new(ErrorKind::NotFound, "the file was replaced"));
        }
        let mut bytes = vec![0; usize::try_from(self.len.get()).map_err(Error::other)?];
        let mut rest = &mut bytes[..];
        for range in &self.ranges {
            let len = usize::try_from(range.len.get()).map_err(Error::other)?;
            let (into, after) = std::mem::take(&mut rest).split_at_mut(len);
            file.seek(SeekFrom::Start(range.offset.get()))?;
            file.read_exact(into)?;
            rest = after;
        }
        Ok(bytes)
    }
}

/// Which file a path led to: the file system's own number of it, 0 where it tells none, and when it was made. The number
/// alone is given to a new file once the old one is gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Ident {
    number: u64,
    made: u128,
}

impl Ident {
    fn of(meta: &Metadata) -> Self {
        #[cfg(unix)]
        let number = std::os::unix::fs::MetadataExt::ino(meta);
        #[cfg(not(unix))]
        let number = 0;
        let made = meta.created().ok().and_then(|at| at.duration_since(UNIX_EPOCH).ok());
        Self { number, made: made.map_or(0, |made| made.as_nanos()) }
    }

    /// The generation of the file whose tape starts with piece `first`: it stays while the file grows, and a copy renamed
    /// over the file has another. It is hashed, so it tells a guest nothing of this PC's disk.
    fn generation(self, first: &PieceIdent) -> Generation {
        let mut hash = Sha256::new();
        hash.update(self.number.to_le_bytes());
        hash.update(self.made.to_le_bytes());
        hash.update(first.id.0);
        hash.update(first.owner.0);
        hash.update(first.seq.to_le_bytes());
        let digest: [u8; 32] = hash.finalize().into();
        let mut generation = [0; 16];
        generation.copy_from_slice(digest.split_at(16).0);
        Generation(generation)
    }
}

/// What the last walk found of a file.
struct Known {
    ident: Ident,
    generation: Generation,
    /// Bytes `0..end` are final in this generation.
    end: u64,
    closed: bool,
    /// The change of the list at which this was found.
    mark: u64,
    /// The file's length and time of change before that walk: a file let go is walked again once they differ.
    looked: (u64, Option<std::time::SystemTime>),
}

/// One file, walked by a follower that is let go once the tape is closed.
struct Walk {
    path: PathBuf,
    is_stream: bool,
    chain: Option<ChainFollower>,
    known: Option<Known>,
}

impl Walk {
    fn new(path: PathBuf, is_stream: bool) -> Self {
        Self { path, is_stream, chain: None, known: None }
    }

    fn is_listed(&self) -> bool {
        self.known.as_ref().is_some_and(|known| known.end > 0)
    }

    /// Reads what the file gained, and says in `changed` whether it did; whether a plain file is there.
    fn measure(&mut self, mark: u64, changed: &mut bool) -> std::io::Result<bool> {
        let before = self.known.as_ref().map(|known| (known.generation, known.end, known.closed));
        let there = plain_file(&self.path)?;
        let Some(meta) = &there else {
            (self.chain, self.known) = (None, None);
            return Ok(false);
        };
        self.read(meta)?;
        // renamed over meanwhile: what was read may be of either, and the next measure reads the new one
        let after = plain_file(&self.path)?;
        if after.is_none_or(|after| Ident::of(&after) != Ident::of(meta)) {
            (self.chain, self.known) = (None, None);
            return Ok(true);
        }
        if let Some(known) = &mut self.known
            && before != Some((known.generation, known.end, known.closed))
        {
            known.mark = mark;
            *changed = true;
        }
        Ok(true)
    }

    /// What a guest is told of this file, called `name`, where it changed after the measure `after`; 0 is before all.
    fn changed(&self, name: &str, after: u64) -> Option<SharedFileOwned> {
        let known = self.known.as_ref().filter(|known| known.end > 0 && (known.mark > after || after == 0))?;
        Some(SharedFileOwned {
            name: MaxLen::new(name.to_owned()).ok()?,
            generation: known.generation,
            end: ww_si::Bytes::new(known.end),
            closed: known.closed && self.is_stream,
        })
    }

    /// Reads what the file looked at as `meta` gained.
    fn read(&mut self, meta: &Metadata) -> std::io::Result<()> {
        let ident = Ident::of(meta);
        let looked = (meta.len(), meta.modified().ok());
        if self.known.as_ref().is_some_and(|known| known.ident != ident || meta.len() < known.end) {
            (self.chain, self.known) = (None, None);
        }
        let same = self.known.as_ref().is_some_and(|known| known.looked == looked);
        if self.chain.is_none() && (same || !self.begin(ident)?) {
            return Ok(());
        }
        let (Some(chain), Some(known)) = (self.chain.as_mut(), self.known.as_mut()) else {
            return Ok(());
        };
        read_on(chain, &mut known.end)?;
        known.looked = looked;
        known.closed = chain.is_closed();
        if known.closed {
            self.chain = None;
        }
        Ok(())
    }

    /// Opens the walk at the file's newest checkpoint or close, else at its first block; false while the tape has no good
    /// head.
    fn begin(&mut self, ident: Ident) -> std::io::Result<bool> {
        let Some((first, from)) = start_of(&self.path) else {
            return Ok(false);
        };
        let generation = ident.generation(&first);
        if self.known.as_ref().is_some_and(|known| known.generation != generation) {
            self.known = None;
        }
        let options = FollowOptions {
            start: FollowStart::First,
            poll: POLL_DEFAULT,
            tapes: PieceTapes::One,
        };
        let at = from.as_ref().map_or(0, FollowFrom::offset);
        let chain = match from {
            Some(from) => ChainFollower::from_checkpoint(&self.path, options, from).map_err(Error::other)?,
            None => ChainFollower::new(&self.path, options).map_err(Error::other)?,
        };
        self.chain = Some(chain);
        let new = Known {
            ident,
            generation,
            end: 0,
            closed: false,
            mark: 0,
            looked: (0, None),
        };
        let known = self.known.get_or_insert(new);
        known.end = known.end.max(at);
        Ok(true)
    }
}

/// The first piece of the tape at `path`, and where a walk of it may start: right after its newest checkpoint or close.
/// `None` while the tape has no good head; no start where neither is found or reads.
fn start_of(path: &Path) -> Option<(PieceIdent, Option<FollowFrom>)> {
    let tape = TapeReader::open(FileSource::open(path).ok()?).ok()?;
    let first = tape.head(0).ok()?.head.as_ref().map(|(head, _)| head.ident)?;
    let from = (0..tape.pieces().len()).rev().find_map(|piece| match FollowFrom::checkpoint(&tape, piece, 0) {
        // a piece just cut has no checkpoint yet: the close of the piece before it bounds the walk
        Ok(None) => FollowFrom::after_close(&tape, piece).transpose(),
        read => read.transpose(),
    });
    Some((first, from.and_then(Result::ok)))
}

/// The names of the stream files in `folder`, and of the pieces in the folders of its tracks with a keep rule, as
/// `<track>/<piece>`; none where there is no such folder. Other names in it are passed over.
///
/// # Errors
///
/// There are more than a list may hold, or the folder does not read.
fn stream_names(folder: &Path) -> std::io::Result<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    for name in names_in(folder)? {
        if parse_stream_folder(&name).is_some() {
            let pieces = names_in(&folder.join(&name))?.into_iter();
            let pieces = pieces.filter(|piece| parse_piece_name(piece).is_some());
            names.extend(pieces.map(|piece| format!("{name}/{piece}")));
        } else if parse_stream_file(&name).is_some() {
            names.insert(name);
        }
        // one place is the project's own file
        if names.len() >= FILES_MAX {
            return Err(too_many());
        }
    }
    Ok(names)
}

/// The names in `folder`; none where it is no folder, a link, or gone.
///
/// # Errors
///
/// There are more than a list may hold, or the folder does not read.
fn names_in(folder: &Path) -> std::io::Result<Vec<String>> {
    let entries = match std::fs::symlink_metadata(folder) {
        Ok(meta) if meta.is_dir() => std::fs::read_dir(folder)?,
        Ok(_) => return Ok(Vec::new()),
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut names = Vec::new();
    for entry in entries {
        let Ok(name) = entry?.file_name().into_string() else { continue };
        if names.len() >= FILES_MAX {
            return Err(too_many());
        }
        names.push(name);
    }
    Ok(names)
}

fn too_many() -> Error {
    Error::other(format!("the project has more than {FILES_MAX} files"))
}

/// What `path` leads to where it is a plain file; `None` for a link, a folder or nothing.
fn plain_file(path: &Path) -> std::io::Result<Option<Metadata>> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => Ok(meta.is_file().then_some(meta)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}
/// Moves `end` past each block that `chain` has to hand out by now, those before an error too.
fn read_on(chain: &mut ChainFollower, end: &mut u64) -> std::io::Result<()> {
    loop {
        match chain.try_next() {
            Ok(Some(followed)) => {
                let len = u64::try_from(followed.block.bytes().len()).unwrap_or(u64::MAX);
                *end = (*end).max(followed.offset.saturating_add(len));
            }
            Err(FollowError::Io(error)) => return Err(error),
            // a block whose definitions do not hold is final all the same, and the next block's end covers it
            Err(FollowError::Definitions { .. } | FollowError::Track { .. }) => {}
            // the walk reads no further: what it handed out so far is final
            Ok(None) | Err(_) => return Ok(()),
        }
    }
}

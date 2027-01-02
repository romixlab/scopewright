//! Files read in parts.

use super::{find, locked};
use crate::media::{LOOKED_AT_MAX, media_type};
use crate::rows::{cut, json_len, json_len_of};
use crate::tables::store_error;
use eventfull_core::BlobRef;
use eventfull_store::Store;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use sw_api_types::DataRefOwned;
use sw_data_api::{
    DATA_REPLY_MAX, DataError, DiskError, FilePartOwned, PART_BYTES_MAX, PART_TEXT_MAX, PartContentOwned, PartWanted, WallTime,
};
use ww_api::prelude::MaxLen;
use ww_si::units::Line;
use ww_si::{Bytes, Count, Index};

/// Most files whose last part and lines are remembered.
const KNOWN_MAX: usize = 8;
/// Lines between two whose place is remembered.
const LINE_STEP: u64 = 1024;
/// What a reply takes in JSON beside its content and its path.
const AROUND_JSON: usize = 1024;

/// What the bytes of a file are read from.
pub trait FileSource {
    /// What it is known by: two of one key have the same bytes.
    fn key(&self) -> FileKey;

    /// How long it is.
    fn size(&self) -> Bytes<u64>;

    /// Bytes from `at` on, as many as are read at once: 1 MiB at most, none past the end.
    ///
    /// # Errors
    ///
    /// Its place does not give them.
    fn read_at(&self, at: Bytes<u64>) -> Result<Vec<u8>, DataError>;
}

/// What a file that is read in parts is known by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileKey {
    /// The bytes of a project, by their hash and length.
    Stored(BlobRef),
    /// A file of this PC as it was at a moment.
    OnDisk {
        /// Where it lies.
        path: std::path::PathBuf,
        /// Its length.
        size: Bytes<u64>,
        /// When it changed last.
        changed: WallTime,
    },
    /// A text that is held whole.
    Text(Arc<str>),
}

/// A file of a project as it was kept once: a file put in its place later does not change what is read.
pub struct StoredFile<'a> {
    store: &'a Store,
    blob: BlobRef,
}

impl<'a> StoredFile<'a> {
    /// The file whose bytes `store` keeps as `blob`.
    #[must_use]
    pub const fn new(store: &'a Store, blob: BlobRef) -> Self {
        Self { store, blob }
    }
}

impl FileSource for StoredFile<'_> {
    fn key(&self) -> FileKey {
        FileKey::Stored(self.blob)
    }

    fn size(&self) -> Bytes<u64> {
        Bytes::new(self.blob.len)
    }

    fn read_at(&self, at: Bytes<u64>) -> Result<Vec<u8>, DataError> {
        self.store.blob_at(&self.blob, at).map_err(|error| store_error(&error))
    }
}

/// A text as a file, such as that of a script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextFile(Arc<str>);

impl TextFile {
    /// The file that holds `text`.
    #[must_use]
    pub fn new(text: &str) -> Self {
        Self(Arc::from(text))
    }

    /// Its text.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.0
    }
}

impl FileSource for TextFile {
    fn key(&self) -> FileKey {
        FileKey::Text(Arc::clone(&self.0))
    }

    fn size(&self) -> Bytes<u64> {
        Bytes::new(self.0.len() as u64)
    }

    fn read_at(&self, at: Bytes<u64>) -> Result<Vec<u8>, DataError> {
        let from = usize::try_from(at.get()).unwrap_or(usize::MAX);
        Ok(self.0.as_bytes().get(from..).unwrap_or_default().to_vec())
    }
}

/// Reads files in parts, and remembers of the last ones what the next part needs: a file read from its start to
/// its end is read once, and a line far into it is found without a second look at those before.
#[derive(Debug, Default)]
pub struct Reads {
    known: Mutex<VecDeque<Arc<Known>>>,
}

#[derive(Debug)]
struct Known {
    key: FileKey,
    file: Mutex<File>,
}

impl Reads {
    /// The part that is `wanted` of the file that lies at `at` of `store` now. Past the end it is empty.
    ///
    /// Parts asked one after the other may be of two files where one is put in between: [Self::part_of] with a [StoredFile]
    /// reads one alone.
    ///
    /// # Errors
    ///
    /// As [find]; [DiskError::NoText] where lines are wanted and the part is no text in UTF-8; [DataError::Damaged].
    pub fn part(&self, store: &Store, at: &DataRefOwned, wanted: PartWanted) -> Result<FilePartOwned, DataError> {
        let blob = find(store, at.path.0.as_str())?;
        self.part_of(&StoredFile::new(store, blob), at, wanted)
    }

    /// The part of `source` that is `wanted`, answered as that of the file `at`. Past the end it is empty.
    ///
    /// # Errors
    ///
    /// [DiskError::NoText] where lines are wanted and the part is no text in UTF-8, and those of the source.
    pub fn part_of(&self, source: &dyn FileSource, at: &DataRefOwned, wanted: PartWanted) -> Result<FilePartOwned, DataError> {
        let path = at.path.0.as_str();
        let known = self.known(source);
        let mut file = locked(&known.file);
        let media_type = MaxLen::new(media_type(path, file.first(source)?).to_owned()).expect("a known media type is short");
        let room = DATA_REPLY_MAX.saturating_sub(AROUND_JSON + json_len(path));
        let (content, end, next) = match wanted {
            PartWanted::BytesFrom(from) => file.bytes(source, from.get(), room)?,
            PartWanted::LinesFrom { line, lines } => file.lines(source, line.get(), lines, room)?,
            PartWanted::Unknown(_) => return Err(DataError::Disk { why: DiskError::NoText }),
        };
        let left_out = Bytes::new(file.len().saturating_sub(end));
        let next = next.filter(|_| left_out != Bytes::new(0));
        Ok(FilePartOwned { at: at.clone(), media_type, content, left_out, next })
    }

    /// What is known of `source`, the one used last at the front.
    fn known(&self, source: &dyn FileSource) -> Arc<Known> {
        let key = source.key();
        let mut all = locked(&self.known);
        let at = all.iter().position(|known| known.key == key);
        let known = at
            .and_then(|at| all.remove(at))
            .unwrap_or_else(|| Arc::new(Known { key, file: Mutex::new(File::new(source.size())) }));
        all.push_front(Arc::clone(&known));
        all.truncate(KNOWN_MAX);
        known
    }
}

/// What the file `blob` at `path` of `store` is, by its first bytes.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn media_type_of(store: &Store, blob: BlobRef, path: &str) -> Result<&'static str, DataError> {
    media_type_from(&StoredFile::new(store, blob), path)
}

/// What the file `source`, called `name`, is, by its first bytes.
///
/// # Errors
///
/// Those of the source.
#[cfg(not(target_arch = "wasm32"))]
pub fn media_type_from(source: &dyn FileSource, name: &str) -> Result<&'static str, DataError> {
    File::new(source.size()).first(source).map(|first| media_type(name, first))
}

/// A part to answer, where it ends in the file, and what to ask for after it.
type Answer = (PartContentOwned, u64, Option<PartWanted>);

/// One file while it is read.
#[derive(Debug)]
struct File {
    size: Bytes<u64>,
    /// The bytes that say what it is, once they were read.
    first: Option<Vec<u8>>,
    /// The stored part read last and the byte it begins at.
    part: Option<(u64, Vec<u8>)>,
    /// Where each [LINE_STEP]th line begins, as far as the file was looked through.
    starts: Vec<u64>,
    /// The bytes looked through for lines, whole stored parts, and the lines that end in them.
    looked: (u64, u64),
}

impl File {
    fn new(size: Bytes<u64>) -> Self {
        Self { size, first: None, part: None, starts: vec![0], looked: (0, 0) }
    }

    fn len(&self) -> u64 {
        self.size.get()
    }

    /// The bytes that say what it is.
    fn first(&mut self, source: &dyn FileSource) -> Result<&[u8], DataError> {
        if self.first.is_none() {
            self.first = Some(self.window(source, 0, LOOKED_AT_MAX)?);
        }
        Ok(self.first.as_deref().unwrap_or_default())
    }

    /// The bytes from `at` to the end of the stored part they lie in; none past the end.
    fn stored_part(&mut self, source: &dyn FileSource, at: u64) -> Result<&[u8], DataError> {
        let holds = |(from, bytes): &(u64, Vec<u8>)| *from <= at && at < from.saturating_add(bytes.len() as u64);
        if !self.part.as_ref().is_some_and(holds) {
            let bytes = source.read_at(Bytes::new(at))?;
            self.part = Some((at, bytes));
        }
        let (from, bytes) = self.part.as_ref().expect("read above");
        // below the length of a part, which fits a usize
        Ok(bytes.get((at - from) as usize..).unwrap_or_default())
    }

    /// At most `most` bytes from `from` on; fewer at the end alone.
    fn window(&mut self, source: &dyn FileSource, from: u64, most: usize) -> Result<Vec<u8>, DataError> {
        let mut out = Vec::new();
        while out.len() < most {
            let part = self.stored_part(source, from.saturating_add(out.len() as u64))?;
            if part.is_empty() {
                break;
            }
            out.extend_from_slice(part.get(..most - out.len()).unwrap_or(part));
        }
        Ok(out)
    }

    /// The bytes from `from` on, as many as `room` bytes of JSON hold.
    fn bytes(&mut self, source: &dyn FileSource, from: u64, room: usize) -> Result<Answer, DataError> {
        let mut bytes = self.window(source, from, PART_BYTES_MAX)?;
        // a number and its comma
        let sizes = bytes.iter().map(|byte| match byte {
            0..10 => 2,
            10..100 => 3,
            _ => 4,
        });
        bytes.truncate(fitting(sizes, room));
        let end = from.saturating_add(bytes.len() as u64);
        let content = PartContentOwned::Bytes(MaxLen::new(bytes).expect("a window of PART_BYTES_MAX"));
        Ok((content, end, Some(PartWanted::BytesFrom(Bytes::new(end)))))
    }

    /// At most `lines` lines from `line` on, whole ones as long as one fits. A line longer than a part goes on by its bytes.
    fn lines(&mut self, source: &dyn FileSource, line: u64, lines: Count<Line, u32>, room: usize) -> Result<Answer, DataError> {
        let from = self.start_of(source, line)?;
        let window = self.window(source, from, PART_TEXT_MAX)?;
        let is_cut = from.saturating_add(window.len() as u64) < self.len();
        let text = text_of(&window, is_cut).ok_or(DataError::Disk { why: DiskError::NoText })?;
        let sizes = text.bytes().map(json_len_of);
        let text = cut(text, fitting(sizes, room));
        let is_rest = !is_cut && text.len() == window.len();
        let (taken, end) = whole_lines(text, lines, is_rest);
        let shown = text.get(..end).unwrap_or_default();
        let next = if end > 0 && !shown.ends_with('\n') {
            PartWanted::BytesFrom(Bytes::new(from.saturating_add(end as u64)))
        } else {
            PartWanted::LinesFrom { line: Index::new(line.saturating_add(taken)), lines }
        };
        let content = PartContentOwned::Text(MaxLen::new(shown.to_owned()).expect("a window of PART_TEXT_MAX"));
        Ok((content, from.saturating_add(end as u64), Some(next)))
    }

    /// The byte the line `line` begins at, 0 the first; the length of the file past its last line.
    fn start_of(&mut self, source: &dyn FileSource, line: u64) -> Result<u64, DataError> {
        while self.looked.1 < line && self.looked.0 < self.len() {
            self.look_on(source)?;
        }
        if self.looked.1 < line {
            return Ok(self.len());
        }
        // both are there: a line that began was looked through
        let step = usize::try_from(line / LINE_STEP).unwrap_or(usize::MAX);
        let mut at = self.starts.get(step).copied().unwrap_or(0);
        let mut left = line % LINE_STEP;
        while left > 0 {
            let part = self.stored_part(source, at)?;
            let ends = part.iter().enumerate().filter(|(_, byte)| **byte == b'\n').map(|(end, _)| end + 1);
            let (passed, end) = ends.take(left as usize).enumerate().last().map_or((0, 0), |(n, end)| (n as u64 + 1, end));
            let goes_on = passed < left;
            let step = if goes_on { part.len() } else { end };
            if step == 0 {
                return Ok(self.len());
            }
            (at, left) = (at.saturating_add(step as u64), left - passed);
        }
        Ok(at)
    }

    /// Looks through the next stored part for lines.
    fn look_on(&mut self, source: &dyn FileSource) -> Result<(), DataError> {
        let (from, mut lines) = self.looked;
        let mut starts = Vec::new();
        let part = self.stored_part(source, from)?;
        let len = part.len() as u64;
        for (at, _) in part.iter().enumerate().filter(|(_, byte)| **byte == b'\n') {
            lines += 1;
            if lines.is_multiple_of(LINE_STEP) {
                starts.push(from + at as u64 + 1);
            }
        }
        if len == 0 {
            return Err(DataError::Damaged);
        }
        self.starts.append(&mut starts);
        self.looked = (from + len, lines);
        Ok(())
    }
}

/// How many whole lines of `text` are given of the `lines` wanted, and the byte where they end. All of `text` is given where
/// not one line ends in it, and where it `is_rest` of the file, whose last line may have no line end.
fn whole_lines(text: &str, lines: Count<Line, u32>, is_rest: bool) -> (u64, usize) {
    if lines.get() == 0 {
        return (0, 0);
    }
    let ends = text.bytes().enumerate().filter(|(_, byte)| *byte == b'\n').map(|(at, _)| at + 1);
    let last = ends.take(lines.get() as usize).enumerate().last();
    let (taken, end) = last.map_or((0, 0), |(at, end)| (at as u64 + 1, end));
    let goes_on = is_rest && taken < u64::from(lines.get());
    if goes_on || taken == 0 { (taken, text.len()) } else { (taken, end) }
}

/// `bytes` as a text, without a last character that `is_cut`; `None` for what is no text.
fn text_of(bytes: &[u8], is_cut: bool) -> Option<&str> {
    let text = match core::str::from_utf8(bytes) {
        Ok(text) => text,
        Err(error) if is_cut && error.error_len().is_none() => core::str::from_utf8(bytes.get(..error.valid_up_to())?).ok()?,
        Err(_) => return None,
    };
    (!text.contains('\0')).then_some(text)
}

/// How many of the things that take `sizes` fit into `room`.
fn fitting(sizes: impl Iterator<Item = usize>, room: usize) -> usize {
    let mut left = room;
    sizes
        .take_while(|size| {
            let fits = *size <= left;
            left = left.saturating_sub(*size);
            fits
        })
        .count()
}

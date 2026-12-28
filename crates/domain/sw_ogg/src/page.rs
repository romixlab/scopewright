//! The pages of an Ogg file: found by their mark, checked by their checksum.

use crate::OggError;
use exact_units::units::Item;
use exact_units::{Bytes, Count};
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use symphonia_core::checksum::Crc32;
use symphonia_core::io::Monitor as _;

/// What every page begins with.
const MARK: [u8; 4] = *b"OggS";
/// The length of a page's header before its lacing values.
const HEAD_LEN: usize = 27;
/// The longest page: its header, 255 lacing values, and 255 segments of 255 bytes.
const PAGE_LEN_MAX: usize = HEAD_LEN + 255 + 255 * 255;
/// Bytes of the file held at once.
const WINDOW_LEN: usize = 2 * PAGE_LEN_MAX;
/// Most marks without a good page behind them: each costs a checksum over a whole page, so a file made of them ends here.
const REFUSED_MAX: Count<Item, u32> = Count::new(4096);

/// The page goes on with a packet the page before it began.
const FLAG_CONTINUED: u8 = 1;
/// The page is the first of its stream.
const FLAG_FIRST: u8 = 2;
/// The page is the last of its stream.
const FLAG_LAST: u8 = 4;

/// A page whose checksum is right.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Page {
    flags: u8,
    /// The position after the last sample of the packets that end on the page; none where no packet ends on it.
    pub(crate) granule: Option<i64>,
    /// Which stream of the file it belongs to.
    pub(crate) serial: u32,
    /// Its number in its stream.
    pub(crate) sequence: u32,
    /// The lengths of its segments: a packet ends with the first one below 255.
    pub(crate) laces: Vec<u8>,
    /// The bytes of its segments.
    pub(crate) body: Vec<u8>,
}

impl Page {
    /// Whether it goes on with a packet of the page before.
    pub(crate) const fn is_continued(&self) -> bool {
        self.flags & FLAG_CONTINUED != 0
    }

    /// Whether it is the first page of its stream.
    pub(crate) const fn is_first(&self) -> bool {
        self.flags & FLAG_FIRST != 0
    }

    /// Whether it is the last page of its stream.
    pub(crate) const fn is_last(&self) -> bool {
        self.flags & FLAG_LAST != 0
    }

    /// The page `bytes` begin with, and its length; none where no whole page with a right checksum is there.
    fn read(bytes: &[u8]) -> Option<(Self, usize)> {
        let (whole, body_at) = whole(bytes)?;
        let page = Self {
            flags: *whole.get(5)?,
            granule: Some(i64::from_le_bytes(field(whole, 6)?)).filter(|granule| *granule >= 0),
            serial: u32::from_le_bytes(field(whole, 14)?),
            sequence: u32::from_le_bytes(field(whole, 18)?),
            laces: whole.get(HEAD_LEN..body_at)?.to_vec(),
            body: whole.get(body_at..)?.to_vec(),
        };
        Some((page, whole.len()))
    }
}

/// The bytes of the page `bytes` begin with, and where in them its body begins; none where no whole page with a right
/// checksum is there.
fn whole(bytes: &[u8]) -> Option<(&[u8], usize)> {
    let head = bytes.get(..HEAD_LEN)?;
    if !is_head(head) {
        return None;
    }
    let body_at = HEAD_LEN + usize::from(*head.get(26)?);
    let laces = bytes.get(HEAD_LEN..body_at)?;
    let end = body_at + laces.iter().map(|lace| usize::from(*lace)).sum::<usize>();
    let whole = bytes.get(..end)?;
    if checksum(whole)? != u32::from_le_bytes(field(head, 22)?) {
        return None;
    }
    Some((whole, body_at))
}

/// Whether `head` begins as a page's header does.
fn is_head(head: &[u8]) -> bool {
    // the byte after the mark is the version, always 0
    head.starts_with(&MARK) && head.get(4) == Some(&0)
}

/// The `N` bytes of `bytes` from `at` on.
fn field<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    bytes.get(at..)?.first_chunk().copied()
}

/// The checksum of `page`, its own checksum field taken as 0.
fn checksum(page: &[u8]) -> Option<u32> {
    let mut crc = Crc32::new(0);
    crc.process_buf_bytes(page.get(..22)?);
    crc.process_buf_bytes(&[0; 4]);
    crc.process_buf_bytes(page.get(26..)?);
    Some(crc.crc())
}

/// Bytes from the start of `bytes`, where no good page is, to where the next may begin: at least one.
fn to_next_mark(bytes: &[u8]) -> usize {
    let after = bytes.get(1..).unwrap_or_default();
    let mark = after.windows(MARK.len()).position(|four| four == MARK);
    // without a mark its first three bytes may still be the last ones here
    mark.map_or(bytes.len().saturating_sub(MARK.len() - 1).max(1), |at| at + 1)
}

/// The pages of `source`, one after the other. A step that lacks bytes keeps what it read and passed, so the same step goes
/// on from there when it is asked again.
#[derive(Debug)]
pub(crate) struct Pages<R> {
    source: R,
    /// Bytes read and not passed yet, behind those passed since the last read.
    window: Vec<u8>,
    /// How many bytes of the window are passed.
    passed: usize,
    /// Where in the source the first byte not passed stands.
    at: Bytes<u64>,
    /// The source has no more bytes than the window.
    is_ended: bool,
    /// The source may stand elsewhere than behind the window: a read of it failed.
    is_astray: bool,
    skipped: Bytes<u64>,
    refused: Count<Item, u32>,
}

impl<R: Read + Seek> Pages<R> {
    /// The pages of `source` from where it stands, which counts as its start.
    pub(crate) fn new(source: R) -> Self {
        Self {
            source,
            window: Vec::new(),
            passed: 0,
            at: Bytes::new(0),
            is_ended: false,
            is_astray: false,
            skipped: Bytes::new(0),
            refused: Count::new(0),
        }
    }

    /// Where the next page is looked for.
    pub(crate) const fn at(&self) -> Bytes<u64> {
        self.at
    }

    /// Bytes passed that belong to no good page, since the start or the last [Self::seek].
    pub(crate) const fn skipped(&self) -> Bytes<u64> {
        self.skipped
    }

    /// Goes to `at`, and counts anew what is skipped.
    pub(crate) fn seek(&mut self, at: Bytes<u64>) -> Result<(), OggError> {
        self.source.seek(SeekFrom::Start(at.get()))?;
        self.window.clear();
        self.passed = 0;
        self.at = at;
        self.is_ended = false;
        self.is_astray = false;
        self.skipped = Bytes::new(0);
        self.refused = Count::new(0);
        Ok(())
    }

    /// The next good page; none at the end of the source.
    ///
    /// # Errors
    ///
    /// [OggError::Wanted] names the bytes that are not here yet: the same call then goes on where this one stopped.
    pub(crate) fn page(&mut self) -> Result<Option<Page>, OggError> {
        loop {
            self.fill()?;
            let bytes = self.window.get(self.passed..).unwrap_or_default();
            if bytes.len() < HEAD_LEN || self.refused >= REFUSED_MAX {
                let left = bytes.len();
                self.skip(left);
                return Ok(None);
            }
            if let Some((page, len)) = Page::read(bytes) {
                self.pass(len);
                return Ok(Some(page));
            }
            let is_marked = bytes.starts_with(&MARK);
            let bad = to_next_mark(bytes);
            if is_marked {
                self.refused += Count::new(1);
            }
            self.skip(bad);
        }
    }

    /// Goes to where the last page of the source is sure to begin after: the length of the source.
    pub(crate) fn seek_last(&mut self) -> Result<Bytes<u64>, OggError> {
        let len = Bytes::new(self.source.seek(SeekFrom::End(0))?);
        self.seek(Bytes::new(len.get().saturating_sub(WINDOW_LEN as u64)))?;
        Ok(len)
    }

    /// Reads the pages from here to the end of the source, and puts the last position those of stream `serial` say into
    /// `last`, which keeps what was found when bytes are lacking.
    pub(crate) fn last_granule(&mut self, serial: u32, last: &mut Option<i64>) -> Result<(), OggError> {
        while let Some(page) = self.page()? {
            if page.serial == serial {
                *last = page.granule.or(*last);
            }
        }
        Ok(())
    }

    /// Reads on until the window holds the longest page, or the source ends. This is the one place that reads.
    fn fill(&mut self) -> Result<(), OggError> {
        if self.is_ended || self.window.len() - self.passed >= PAGE_LEN_MAX {
            return Ok(());
        }
        self.window.drain(..self.passed);
        self.passed = 0;
        let room = WINDOW_LEN - self.window.len();
        let at = self.at + Bytes::new(self.window.len() as u64);
        if self.is_astray {
            self.source.seek(SeekFrom::Start(at.get()))?;
            self.is_astray = false;
        }
        // what was read before an error is in the window
        let held = self.window.len();
        match self.source.by_ref().take(room as u64).read_to_end(&mut self.window) {
            Ok(read) => self.is_ended = read < room,
            Err(e) => {
                self.is_astray = true;
                let read = self.window.len() - held;
                if e.kind() != ErrorKind::WouldBlock {
                    return Err(e.into());
                }
                if self.window.len() < PAGE_LEN_MAX {
                    let at = at + Bytes::new(read as u64);
                    return Err(OggError::Wanted { at, len: Bytes::new((room - read) as u32) });
                }
            }
        }
        Ok(())
    }

    /// Passes `len` bytes of the window.
    fn pass(&mut self, len: usize) {
        self.passed += len;
        self.at += Bytes::new(len as u64);
    }

    /// Passes `len` bytes of the window that belong to no good page.
    fn skip(&mut self, len: usize) {
        self.pass(len);
        self.skipped += Bytes::new(len as u64);
    }
}

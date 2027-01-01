//! The binary export of Logic 2: a file for each channel, described in two pages of Saleae's support site,
//! "Binary Export Format - Logic 2" (version 0) and "Binary and CSV Export Formats - 2025 Update" (version 1).
//!
//! All numbers are little-endian. A file begins with `<SALEAE>`, its version and its type. Then come runs of samples, each
//! with its times and its length: one in version 0, as many as a count says in version 1.

use core::fmt;
use ww_si::units::{Chunk, Sample};
use ww_si::{Bytes, Count};

/// What each file begins with.
pub const SIGNATURE: &[u8] = b"<SALEAE>";
/// Most runs of a file.
pub const RUNS_MAX: Count<Chunk, u64> = Count::new(1 << 16);
/// The bytes of a time of a change.
pub const TIME_LEN: Bytes<u64> = Bytes::new(8);
/// The bytes of an analog sample.
pub const VOLTS_LEN: Bytes<u64> = Bytes::new(4);

/// The bytes before the runs, without their count.
const HEAD_LEN: Bytes<u64> = Bytes::new(16);
/// The bytes of the count of runs.
const COUNT_LEN: Bytes<u64> = Bytes::new(8);

/// Why a file is none that is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryError {
    /// It does not begin as such a file does.
    Signature,
    /// Its version is not read.
    Version(i32),
    /// Its type is not read.
    Type(i32),
    /// It says that it has more runs than are read.
    TooMany(u64),
}

impl fmt::Display for BinaryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Signature => f.write_str("it does not begin as the binary export of Logic 2 does"),
            Self::Version(version) => write!(f, "its format has version {version}, and 0 and 1 are read"),
            Self::Type(number) => write!(f, "it holds data of type {number}, and 0 (digital) and 1 (analog) are read"),
            Self::TooMany(runs) => write!(f, "it says that it has {runs} parts, and at most {} are read", RUNS_MAX.get()),
        }
    }
}

impl core::error::Error for BinaryError {}

/// What a file holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The times of the changes of a digital channel.
    Digital,
    /// The samples of an analog channel.
    Analog,
}

/// Samples that follow each other without a pause.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Run {
    /// The level before the first change of a digital channel.
    pub is_high: bool,
    /// The samples a second; `None` where the file does not say them.
    pub rate: Option<f64>,
    /// When it begins, in seconds.
    pub begin: f64,
    /// When it ends, in seconds; `None` where only its samples tell.
    pub end: Option<f64>,
    /// Its changes or samples.
    pub items: Count<Sample, u64>,
    /// Where they begin in the file.
    pub at: Bytes<u64>,
}

/// Finds the runs of a file. It is handed the bytes it [wants](Self::wants) until it wants none.
#[derive(Debug, Clone)]
pub struct Runs {
    kind: Kind,
    version: i32,
    size: Bytes<u64>,
    at: Bytes<u64>,
    /// The runs still to find; `None` before their count is read.
    left: Option<u64>,
    found: Vec<Run>,
    is_cut: bool,
}

impl Runs {
    /// The runs of a file of `size` bytes that begins with `head`.
    ///
    /// # Errors
    ///
    /// [BinaryError] when it is none that is read.
    pub fn new(head: &[u8], size: Bytes<u64>) -> Result<Self, BinaryError> {
        let mut numbers = Numbers(head.strip_prefix(SIGNATURE).ok_or(BinaryError::Signature)?);
        let (version, kind) = numbers.i32().zip(numbers.i32()).ok_or(BinaryError::Signature)?;
        if !(0..=1).contains(&version) {
            return Err(BinaryError::Version(version));
        }
        let kind = match kind {
            0 => Kind::Digital,
            1 => Kind::Analog,
            other => return Err(BinaryError::Type(other)),
        };
        Ok(Self {
            kind,
            version,
            size,
            at: HEAD_LEN,
            left: (version == 0).then_some(1),
            found: Vec::new(),
            is_cut: false,
        })
    }

    /// What the file holds.
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// The runs found, in the order of the file.
    pub fn found(&self) -> &[Run] {
        &self.found
    }

    /// Whether the file ends before its last run does.
    pub fn is_cut(&self) -> bool {
        self.is_cut
    }

    /// The bytes before the samples of a run.
    fn run_head(&self) -> Bytes<u64> {
        Bytes::new(match (self.version, self.kind) {
            (0, Kind::Digital) => 28,
            (0, Kind::Analog) => 32,
            (_, Kind::Digital) => 36,
            (_, Kind::Analog) => 40,
        })
    }

    /// Which bytes it has to see next: their place and their number. `None` once all runs are found.
    pub fn wants(&mut self) -> Option<(Bytes<u64>, Bytes<u64>)> {
        let len = match self.left {
            Some(0) => return None,
            Some(_) => self.run_head(),
            None => COUNT_LEN,
        };
        if self.is_cut || self.at.saturating_add(len) > self.size {
            self.is_cut = true;
            return None;
        }
        Some((self.at, len))
    }

    /// Takes the `bytes` it wanted.
    ///
    /// # Errors
    ///
    /// [BinaryError::TooMany] when they say that there are too many runs.
    pub fn take(&mut self, bytes: &[u8]) -> Result<(), BinaryError> {
        let mut numbers = Numbers(bytes);
        let Some(left) = self.left else {
            let runs = numbers.u64().unwrap_or(0);
            if runs > RUNS_MAX.get() {
                return Err(BinaryError::TooMany(runs));
            }
            (self.left, self.at) = (Some(runs), self.at.saturating_add(COUNT_LEN));
            return Ok(());
        };
        let run = match self.kind {
            Kind::Digital => digital(&mut numbers, self.version),
            Kind::Analog => analog(&mut numbers, self.version),
        };
        let Some(mut run) = run else {
            self.is_cut = true;
            return Ok(());
        };
        let at = self.at.saturating_add(self.run_head());
        let unit = match self.kind {
            Kind::Digital => TIME_LEN,
            Kind::Analog => VOLTS_LEN,
        };
        let there = self.size.saturating_sub(at).get() / unit.get();
        self.is_cut = run.items.get() > there;
        run.items = Count::new(run.items.get().min(there));
        run.at = at;
        self.at = at.saturating_add(Bytes::new(run.items.get() * unit.get()));
        self.left = Some(left - 1);
        self.found.push(run);
        Ok(())
    }
}

/// The head of a run of a digital channel.
fn digital(numbers: &mut Numbers<'_>, version: i32) -> Option<Run> {
    let is_high = numbers.u32()? != 0;
    let rate = if version == 0 { None } else { Some(numbers.f64()?) };
    Some(Run {
        is_high,
        rate,
        begin: numbers.f64()?,
        end: Some(numbers.f64()?),
        items: Count::new(numbers.u64()?),
        at: Bytes::new(0),
    })
}

/// The head of a run of an analog channel. The time of its trigger is not used: times count from it.
fn analog(numbers: &mut Numbers<'_>, version: i32) -> Option<Run> {
    let begin = numbers.f64()?;
    #[expect(clippy::cast_precision_loss, reason = "a rate is far below 2^53")]
    let rate = if version == 0 {
        numbers.u64()? as f64
    } else {
        numbers.f64()?;
        numbers.f64()?
    };
    // the samples of the device that one of the file stands for
    let every = numbers.u64()?.max(1);
    #[expect(clippy::cast_precision_loss, reason = "a few thousand at most")]
    let rate = rate / every as f64;
    Some(Run {
        is_high: false,
        rate: Some(rate),
        begin,
        end: None,
        items: Count::new(numbers.u64()?),
        at: Bytes::new(0),
    })
}

/// Takes little-endian numbers from the front of bytes.
struct Numbers<'b>(&'b [u8]);

impl Numbers<'_> {
    fn next<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (first, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*first)
    }

    fn i32(&mut self) -> Option<i32> {
        self.next().map(i32::from_le_bytes)
    }

    fn u32(&mut self) -> Option<u32> {
        self.next().map(u32::from_le_bytes)
    }

    fn u64(&mut self) -> Option<u64> {
        self.next().map(u64::from_le_bytes)
    }

    fn f64(&mut self) -> Option<f64> {
        self.next().map(f64::from_le_bytes)
    }
}

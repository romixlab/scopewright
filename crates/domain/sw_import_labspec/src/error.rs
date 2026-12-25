//! Why bytes can't be read as a spectrum.

use std::fmt;

use exact_units::Bytes;

/// Why bytes can't be read as a spectrum. Each names the place in the file, and what it met there.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum LabspecError {
    /// The file does not begin as an `.ngs` file does.
    NotLabspec,
    /// The file is larger than [FILE_MAX](crate::FILE_MAX).
    TooLarge {
        /// Its size.
        size: Bytes<u64>,
    },
    /// The file, or the block, ends before a part of it does.
    Short {
        /// Where the part begins.
        at: Bytes<u64>,
        /// The part.
        what: &'static str,
        /// The bytes it needs.
        needs: Bytes<u64>,
        /// The bytes left.
        left: Bytes<u64>,
    },
    /// A version, a kind or a number of something that no known file has, so how to read on is not known.
    Unseen {
        /// Where it stands.
        at: Bytes<u64>,
        /// What it is.
        what: &'static str,
        /// What the file has there.
        met: String,
        /// What known files have there.
        known: &'static str,
    },
    /// Two parts of the file contradict each other.
    Disagree {
        /// Where the second stands.
        at: Bytes<u64>,
        /// What it is.
        what: &'static str,
        /// What it says.
        says: u64,
        /// What the part before it said.
        expected: u64,
    },
    /// Bytes are left behind the last part known of a block or of the file.
    Left {
        /// Where they begin.
        at: Bytes<u64>,
        /// What has ended.
        what: &'static str,
        /// How many there are.
        left: Bytes<u64>,
    },
    /// The first or the last place on the x axis is no finite number.
    Axis {
        /// Where the two stand.
        at: Bytes<u64>,
    },
}

impl fmt::Display for LabspecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotLabspec => f.write_str("the file is no .ngs file of LabSpec"),
            Self::TooLarge { size } => write!(f, "the file has {} bytes, more than an .ngs file may have", size.get()),
            Self::Short { at, what, needs, left } => {
                write!(f, "byte {}: {what} needs {} bytes, and {} are left", at.get(), needs.get(), left.get())
            }
            Self::Unseen { at, what, met, known } => {
                write!(f, "byte {}: {what} is {met}, which is not known; known is {known}", at.get())
            }
            Self::Disagree { at, what, says, expected } => {
                write!(f, "byte {}: {what} is {says}, and {expected} fits the part before", at.get())
            }
            Self::Left { at, what, left } => write!(f, "byte {}: {} bytes follow the end of {what}", at.get(), left.get()),
            Self::Axis { at } => write!(f, "byte {}: the x axis has no finite first and last place", at.get()),
        }
    }
}

impl std::error::Error for LabspecError {}

//! What a project file of a newer build states of its format, and what this build reads.

use ww_api::prelude::*;

/// The format a project file of a newer Scopewright is written in, beside the one this build reads.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq),
    ww_repr = u4,
    display
)]
pub enum NewerFormat {
    /// the file holds types on wire w{line}.{revision}, this build reads w{reads_line}.{reads_revision}
    Wire {
        /// Line of the wire the file states.
        line: u32,
        /// Revision of the wire the file states.
        revision: u32,
        /// Line of the wire this build reads.
        reads_line: u32,
        /// Revision of the wire this build reads.
        reads_revision: u32,
    },
    /// the file is of tape format {file}, this build reads {reads}
    Tape {
        /// Tape format of the file.
        file: u8,
        /// Tape format this build reads.
        reads: u8,
    },
}

//! How a file is shown before it is written.

use super::EXPORT_NAME_MAX;
use ww_api::prelude::*;

/// Longest start of a text file a preview shows, in bytes: 4 KiB.
pub const EXPORT_PREVIEW_TEXT_MAX: usize = 4_096;
/// Most points of a channel's course in a preview.
pub const EXPORT_WAVE_POINTS_MAX: usize = 240;

/// How a preview shows a file.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum ExportShown {
    /// As the table it is: `columns` and `rows`.
    Table,
    /// As its first lines: `text`.
    Text,
    /// As sound: `says_file` and `waves`.
    Sound,
    /// As arrays of numbers: `says_file`, then their first values in `columns` and `rows`.
    Arrays,
    /// Its format shows nothing before the export.
    Nothing,
    /// Its format's program can open connections, so it gets no value before the export.
    HeldBack,
}

/// The course of one channel of a sound.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ExportWave<'i> {
    /// The channel's name.
    pub name: MaxLen<&'i str, EXPORT_NAME_MAX>,
    /// Equal parts of the span, in order.
    pub points: MaxLen<RefVec<'i, ExportWavePoint>, EXPORT_WAVE_POINTS_MAX>,
}

/// The samples of one part of the span, in steps of 1/127 of the largest magnitude any channel reaches in it.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, Default, PartialEq, Eq))]
pub struct ExportWavePoint {
    /// The least sample; 0 with `most` 0 where nothing is recorded.
    pub least: i8,
    /// The greatest sample.
    pub most: i8,
}

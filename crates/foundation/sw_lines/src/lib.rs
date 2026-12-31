//! Logic lines as a decoder reads them (DEC-8): levels as changes in time, the filter of short pulses before every decoder
//! of lines, and what says how good the input was.
//!
//! A host reads the lines from wherever they are stored, joins them and gives them to a decoder as [LineBatch]es. The
//! decoder is a [LinesDecoder] in an [OverLines], which puts the [Stage] before it: no decoder of lines has a filter of its
//! own. A source of lines may be a capture of pins, a simulation or later an analog track with thresholds; here they are
//! alike, and none is assumed to have a sample rate.

#![no_std]

extern crate alloc;

mod batch;
mod filter;
mod level;
mod over;
mod pace;
mod recent;
mod stage;

pub use batch::{CHANGES_MAX, LINE_BATCH_PATH, LineBatch, LineStep, TimeBase, encode, encode_params};
pub use filter::Clean;
pub use level::{Alphabet, Level, Levels};
pub use over::{LINES, LinesDecoder, NOTES, OverLines, Reading};
pub use recent::Recent;
pub use stage::{Filter, PaceOf, Setup, Stage};

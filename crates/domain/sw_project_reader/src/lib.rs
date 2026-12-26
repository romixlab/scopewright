//! A project read without the app (SCR-11): its runs and tracks by name, samples into buffers the caller gives, events
//! and tables as columns. Nothing is written.
//!
//! [Project] opens a file and lists its [Run]s; a [Track] gives [Samples], an [Overview] or [Events] of a span of
//! time, counted from the start of its run. What a read cannot give is told by its [Note]s, or it is a [ProjectError].

mod columns;
mod data;
mod error;
mod events;
mod grid;
mod named;
mod notes;
mod overview;
mod project;
mod samples;
mod span;
mod table;
mod track;

pub use columns::{CELL_BYTES_MAX, Column, Columns, Values};
pub use data::{ENTRIES_MAX, Entry, EntryKind, FILE_BYTES_MAX, File};
pub use error::{ErrorKind, ProjectError};
pub use eventfull_dataset::{Condition, ConditionValue, ReadPart};
pub use events::{EVENTS_MAX, Events, LATE_MAX};
pub use grid::{GRID_READ_MAX, Grid, GridAxis, GridQuantity};
pub use named::{Lost, Named};
pub use notes::{Gap, Note, NoteKind};
pub use overview::{Overview, POINTS_MAX};
pub use project::{Project, Run, RunKind};
pub use samples::{SAMPLES_MAX, Samples};
pub use span::{Span, nanos_of_seconds, nanos_of_text};
pub use sw_reader::{Number, SamplePiece};
pub use table::{TABLE_CELLS_MAX, Table};
pub use track::{Track, TrackKind};
pub use ww_tape::samples::Scalar;

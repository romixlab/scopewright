//! Projects, tapes and sessions: the sources of a session, the shared view, the Who track, the saved project file.
//!
//! Written so far: the session's [Tapes], each a named group of [Run]s of the session's eventfull store
//! ([sw_capture::Captures]); tape 1 gathers them all (PLAT-8). The first act on hardware opens a bench run when nothing
//! records (Q5); a recording and a file opened ([Tapes::begin_file], FILE-2) each add a run. Each run has its
//! [WhoTrack] of acts, spans there, a track per actor (AI-8), and its [DeviceTrack]s; [ActDescriber] tells an act as
//! text (AI-20). [Changes] keeps what changed, for the session's change feed (AI-10), and [View] is the shared view.
//! The I2C transactions and SPI transfers the session made are spans of a track per bus ([BusTracks], I2C-2,
//! SPI-3). A saved project stores each tape as a user item, and the recipe of each derived track ([recipes]); [Tapes::extract] moves runs to a tape of
//! their own as one entry. [Tapes::make_tracks] adds a run of tracks a script or an agent fills (SCR-1).
//! Comments and markers are user items too, put and changed by the actors as entries of the project track ([Editor]).

mod added;
mod buses;
mod changes;
mod clip;
mod colour;
mod compare;
mod copy;
mod decoders_kept;
mod describe;
mod export;
mod extent;
mod extract;
mod far;
mod field_views;
mod file;
#[cfg(test)]
mod fixtures;
mod import;
mod item;
mod items;
mod keep_rules;
mod lane_filters;
mod layout;
mod looks;
mod made;
mod made_blocks;
mod made_series;
mod made_values;
mod making;
mod off;
mod old_scripts;
mod one_each;
pub mod recipes;
mod record;
mod recorded_items;
mod row_names;
mod run;
pub mod scripts;
mod sounds;
mod space;
mod stored;
mod stray;
mod tape;
mod tape_error;
#[cfg(test)]
mod tape_tests;
mod tapes;
mod tour;
mod unsaved;
mod view;
mod who;
mod why;

pub use added::AddedBy;
pub use buses::{BusError, BusItem, BusTracks};
pub use changes::{Changes, Position, Reading};
pub use clip::Clip;
pub use compare::{CompareFault, apart};
pub use copy::{CopyWriter, TrackCopy};
pub use decoders_kept::{DecoderLeftOut, DecodersKept, KEPT_DECODERS_MAX};
pub use describe::ActDescriber;
pub use extent::RunsExtent;
pub use extract::Extracted;
pub use far::{FAR, FarFiles};
pub use field_views::{AxisOf, FieldsShown, fields_shown};
pub use file::{FileRun, Recorded};
pub use import::{Arrived, FileImport, Import, ImportRun, Shown};
pub use items::{
    ArgumentError, Child, Editor, EntryEdit, EntryShown, Gone, ItemError, MarkSpot, MarkerShown, Placed, TakeBackError, ThreadError,
    markers,
};
pub use layout::ProjectLayoutError;
pub use made::{
    MadeError, MadePayload, MadeRun, MadeSamples, MadeTrack, MadeTracks, NewKind, NewMade, NewSeries, Unfit, WrongTrack, made_shape,
};
pub use made_blocks::{BusSpans, Levels, PlainElement, PlainSeries, SampleValues};
pub use made_series::unit_of;
pub use made_values::{Unmade, new_made, payloads, plain_series};
pub use recorded_items::{ItemsImport, ItemsWriter, is_no_items};
pub use row_names::{RowAt, row_names};
pub use run::{DeviceTrack, Run, RunKind};
pub use sounds::SoundsChosen;
pub use space::OffFile;
pub use stray::Adopted;
pub use tape::{RUNS_MAX, Tape};
pub use tape_error::{AddedFull, TapeError, TrackError};
pub use tapes::{ActRef, Joins, TAPES_MAX, Tapes, TapesMoved};
pub use tour::WaitNumber;
pub use view::{Asked, Cursor, Led, Mover, PlayAsk, PlayheadPut, Pointer, View};
pub use who::{Doer, WhoError, WhoTrack};
pub use why::Stopped;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_decode as _;
use sw_devices as _;

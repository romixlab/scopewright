//! Item types on tracks that no ww_stdlib crate owns: power readings, USB Power Delivery messages, register
//! accesses, decoded fields, acts on the Who track, the tapes of a project, the I2C transactions the app sent.
//!
//! An item type is named as eventfull names one, by crate and path ([ITEMS_CRATE] and the type's path). Written so
//! far: the [act] on hardware, a span item of the Who track (AI-8), the [tape], a user item of the project per tape
//! (PLAT-8), the [derived] track's recipe, a user item of the project per result of an analysis, the [colour] and
//! the [layout] of the project itself and that of its [timeline] (PLAT-8), how the project's data is exported, a user
//! item of the project ([export], FILE-15), the [i2c] call, a span item of a bus's I2C track (I2C-2), what a [script]
//! decoded and the scripts of a project ([project_script], SCR-1), and the [sound] source, the application item of the
//! run a sound file was read onto (FILE-6), and what a comment on an area of a window is about, a child of the comment
//! ([area_note], TL-364). A [recipe] of steps on tables is a value at a path of the project, and how a table came to be
//! that one made is the application item of its run (DATA-16). The [table_source] names the file a table of the project
//! was read from (DATA-1), a [derived_table] the span of a track one was made from (DATA-7), a [project_setting] is
//! what a project sets for all who open it (DATA-11), and a [track_look] is the script that shows the items of a track, a [track_filter] the filter of its lane
//! (SCR-12). A [burst_group] is a burst with its decay and its group (TL-388). A [keep_rule] says how much of a recorded track is held (REC-27). A [script_entry] ties a script to a place of the timeline (SCR-13), its child [check_source] says what
//! makes the lane of an analysis that a check reads, and a [sound_choice] says which sound tracks are muted and soloed
//! (FILE-19). A [row_name] is what a row of a digital lane is called (LA-4), and a [field_view] the fields of tracks put into a lane or on an axis
//! (TL-383). An [attached_decoder] is a decoder the project keeps attached (DEC-12). An [spi] transfer is one item wherever it comes from (SPI-1), and a [logic] mark says what a capture of
//! logic lines was set to and where it triggered (LA-1). A signal of a simulation is a [wave] (FILE-38). A note on [lines] tells how good a decoder's input was (DEC-8). The items of network captures and of CAN signals have crates of their own, `sw_net_items` and
//! `sw_can_items`; how such a crate is named is an [ItemCrate].
//!
//! Every type here is stored on tapes, so the crate is on a stable wire line ([WIRE], `w1.0` or later) and changes
//! only as wire_weaver's evolution rules allow (its docs, `evolution/versions.md`). It names no type of a crate on
//! the design line `w0`, such as the command API's.

#![cfg_attr(not(feature = "std"), no_std)]

pub mod act;
pub mod area_note;
pub mod attached_decoder;
pub mod burst_group;
pub mod check_source;
pub mod colour;
pub mod definitions;
pub mod derived;
pub mod derived_table;
pub mod export;
pub mod field_view;
pub mod i2c;
#[cfg(feature = "std")]
mod item;
mod item_crate;
pub mod keep_rule;
pub mod layout;
pub mod lines;
pub mod logic;
pub mod pd;
pub mod project_script;
pub mod project_setting;
pub mod recipe;
pub mod registers;
pub mod row_name;
pub mod script;
pub mod script_entry;
pub mod sound;
pub mod sound_choice;
pub mod spi;
#[cfg(feature = "std")]
mod spi_text;
pub mod table_source;
pub mod tape;
pub mod timeline;
pub mod track_filter;
pub mod track_look;
pub mod wave;

use ww_api::ww_version::{FullVersion, WireVersion};

#[cfg(feature = "std")]
pub use definitions::type_ref_owned;
pub use item_crate::ItemCrate;

/// The crate that names every item type here: the first half of an eventfull item type.
pub const ITEMS_CRATE: &str = "sw_items";

/// The crate's name and version, as a track names the crate of its item type.
pub const ITEMS_VERSION: FullVersion<'static> = ww_api::full_version!();

/// The wire version of every item type here, as `[package.metadata.wire_weaver]` in `Cargo.toml` declares it.
pub const WIRE: WireVersion = ww_api::wire_version!();

/// This crate, as a track and a run name it.
pub const ITEMS: ItemCrate = ItemCrate {
    version: ITEMS_VERSION,
    wire: WIRE,
    hash: &definitions::SOURCE_API_HASH,
    bundle: definitions::SOURCE_BUNDLE,
};

/// The contract's version: raised with every change of its schema snapshot (`schema/v{VERSION}.json`).
pub const VERSION: u32 = 15;

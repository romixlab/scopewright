//! The readers of files that come with the app (DATA-15), behind the contract a module has: the app runs its own and those
//! of a module alike.

mod can_log;
mod csv;
mod importers;
mod labspec;

use eventfull_reader_module::{Group as _, Module};

/// The id of the module, which its settings groups start with.
pub const MODULE: &str = "tech.vhrd.scopewright-readers";
/// The id of the reader of a text with a table.
pub const CSV: &str = "csv";
/// The id of the reader of a LabSpec spectrum.
pub const LABSPEC: &str = "labspec-ngs";

pub use sw_captures::{SALEAE, SALEAE_EXTENSIONS, SIGROK, SIGROK_EXTENSIONS};
pub use sw_mcap::{MCAP, MCAP_EXTENSIONS};
pub use sw_pcap::{EXTENSIONS as PACKETS_EXTENSIONS, PACKETS};
pub use sw_sound_reader::{FILES as SOUND, RAW as SOUND_RAW};
pub use sw_waves::{FST, FST_EXTENSIONS, GHW, GHW_EXTENSIONS, VCD, VCD_EXTENSIONS};

pub use can_log::{CAN_LOG, CAN_LOG_EXTENSIONS, LogItems, LogItemsOwned, is_can_log};
pub use csv::{
    CsvColumn, CsvColumnOwned, CsvDecimal, CsvEncoding, CsvKind, CsvLine, CsvQuote, CsvRole, CsvRoleOwned, CsvSeparator, CsvSettings,
    CsvSettingsOwned,
};
pub use importers::{IMPORTERS, Makes, OwnImporter};
pub use labspec::{LabspecSettings, TextCodePage};

/// The app's own readers.
pub fn built_in() -> Module {
    let tables = labspec::add(csv::add(empty(MODULE, "Files")));
    let lanes = sw_waves::add(sw_mcap::add(can_log::add(sw_pcap::add(sw_sound_reader::add(tables)))));
    sw_captures::add(lanes)
}

/// The reader of LabSpec files alone, for a program of its own. Its id is that of its settings group, which is the same as in
/// the app: a program never has the id of a module of the app.
pub fn labspec_alone() -> Module {
    labspec::add(empty(LabspecSettings::ID, "LabSpec files"))
}

fn empty(id: &str, label: &str) -> Module {
    Module::new(id, label, env!("CARGO_PKG_VERSION"), "MIT OR Apache-2.0")
}

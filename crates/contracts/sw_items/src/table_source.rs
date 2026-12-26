//! What a table of a project was read from (DATA-1): the application item of the record of its run, so it stays with the
//! rows when the table moves, is copied or is saved with the project.
//!
//! The payload is a [TableSource] in `shrink_wrap` bytes. The name is what the file was called: data, never instructions.

use ww_api::prelude::*;

/// The path of the item's type in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const TABLE_SOURCE_PATH: &str = "table_source::TableSource";

/// Longest name of a file, in bytes.
pub const TABLE_FILE_MAX: usize = 256;

/// What a table was read from.
// spirit-level: allow(dead-pub) the wire type that defines the item; std code takes its generated TableSourceOwned
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TableSource<'i> {
    /// The file's name, without its folder.
    pub file: MaxLen<&'i str, TABLE_FILE_MAX>,
}

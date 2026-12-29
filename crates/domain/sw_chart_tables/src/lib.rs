//! Charts of the sciences and of networks from the tables of a project (DATA-21, TL-375): which kinds fit a table,
//! which column takes which role, and the reading of the table.
//!
//! - [offers_of]: the kinds that a table's columns fit, and what the others lack;
//! - [TableChart]: what a chart of a table shows, the JSON document a tile saves and `charts.read` takes; a column of
//!   another table names it;
//! - [listed]: the tables of a project with their columns, for a menu, and [Other], one of them opened;
//! - [Tables]: the tables a document names, read a column at a time.

mod chart;
mod listed;
mod names;
mod network;
mod offers;
mod roles;
mod tables;

pub use chart::{CHART_JSON_MAX, ENTRY_VIEW, NotAChart, TableChart, column_input, column_of, table_of};
pub use listed::{LISTED_MAX, Listed, Other, listed};
pub use names::{field_title, kind_title};
pub use offers::{Offer, offers_of};
pub use tables::{Tables, stored};
pub use ve_chart_doc::{DocError, Field, FieldChoice, FieldUnit, FileError, Kind, Made, NoFiles, ReadCell, ReadTable, Sources, Takes};

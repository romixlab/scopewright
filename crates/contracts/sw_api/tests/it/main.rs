//! The command API's model: every command survives a JSON round trip, and the schema snapshots match it; the
//! numbering of every contract's snapshots at a release.

mod errors;
mod items;
mod model;
mod release;
mod round_trip;
mod rust_values;
mod schema;

//! Charts for agents, reports and the command line (AI-43): a [Figure] is read from a description, tells what its numbers
//! say and is drawn in a [Format]. [ChartsArea] serves the commands on them.
//!
//! A description may come from anybody. `ve_chart_doc` limits what it takes, and a [Files] reads only what its caller
//! lets it.

mod area;
mod figure;
#[cfg(not(target_arch = "wasm32"))]
mod files;
mod format;
mod table_tiles;
mod tiles;

#[cfg(not(target_arch = "wasm32"))]
pub use area::NamedFile;
pub use area::{ChartHost, ChartsArea};
pub use figure::Figure;
#[cfg(not(target_arch = "wasm32"))]
pub use figure::{FigureError, Picture};
#[cfg(not(target_arch = "wasm32"))]
pub use files::Files;
pub use format::Format;
#[cfg(not(target_arch = "wasm32"))]
pub use sw_chart_tracks::{ReadError, read_text};
pub use ve_chart_doc::limits::DOCUMENT_BYTES_MAX;
pub use ve_chart_doc::{DocError, FileError, Kind, NoFiles, Sources, kinds};

/// The extension that a file named without one takes, where a description names it.
pub const TABLE_EXTENSION: &str = "csv";
/// That of a file of a network which an open chart names.
pub const NETWORK_EXTENSION: &str = "s2p";

/// What the description of a chart of the kind called `name` may say: the fields every one has, the types of its values,
/// and the kind with an example. `None` where no kind has that name.
///
/// # Panics
///
/// Never: the schema is plain JSON, whatever `name` is.
pub fn description(name: &str) -> Option<serde_json::Value> {
    let kind = serde_json::to_value(Kind::named(name)?).expect("a kind is plain JSON");
    let mut all = serde_json::to_value(ve_chart_doc::Schema).expect("the schema is plain JSON");
    let all = all.as_object_mut().expect("the schema is an object");
    // every kind is in it, and one was asked for
    all.remove("kinds");
    all.insert("kind".to_owned(), kind);
    Some(serde_json::Value::Object(std::mem::take(all)))
}

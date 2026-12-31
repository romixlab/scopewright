//! Jobs a stranger's agent does in Scopewright, counted (AI-44).
//!
//! [run] serves a [bench::Bench] of made-up devices and data on a socket, starts an agent in an empty folder that has only the
//! server under test, reads its log and looks at the state of the bench afterwards. [table] writes what was counted.

pub mod agent;
pub mod alone;
pub mod answer;
pub mod bench;
pub mod failed;
pub mod files;
pub mod jobs;
pub mod judge;
pub mod log;
pub mod looker;
pub mod relay;
pub mod runs;
pub mod scene;
pub mod stop;
pub mod table;

pub use failed::Failed;
pub use runs::{Order, Ran, run};
pub use stop::Stop;

// The decoders the bench knows, as the app links them.
inventory::submit!(sw_decode::Linked(&sw_decode_net::DECODER));
inventory::submit!(sw_decode::LinkedFile(&sw_decode_dbc::DBC));

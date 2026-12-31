//! Decoders attached to the sources of a session (DEC-1): attaching, detaching, and their tracks as sources.
//!
//! An attached decoder follows its session through [SessionHost] and the text of a decoder script through [Texts]. It decodes
//! every run that holds its inputs, the oldest first, then what is recorded, each run as a job of the session.

mod absent;
mod again;
mod attached;
mod chain;
mod decoding;
mod host;
mod kept;
mod listed;
mod logged;
mod rates;
mod scripted;
mod unready;
mod wired;

pub use again::{Again, Differs, attach_again};
pub use attached::{Asked, At, Decoded, Decoders, Made, attach, attach_to_file, detach};
pub use host::{SessionHost, Texts};
pub use listed::sources;
pub use rates::rate;
pub use unready::{Unready, of_text};
pub use wired::sources_named;

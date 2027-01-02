//! The `library` area of the command API, as an app serves it: decoders, register maps, boards and saved I2C lists.
//!
//! [LibraryArea] answers the commands. What it needs of the app and of the caller's session it reaches through
//! [LibraryHost] and [LibrarySession].

mod boards;
mod decoders;
mod host;
mod library;
pub mod regmaps;

pub use decoders::Details;
pub use host::{LibraryHost, LibrarySession};
pub use library::LibraryArea;

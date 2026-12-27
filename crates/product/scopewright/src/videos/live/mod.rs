//! Films of the windows while they are worked in (PLAT-82).
//!
//! [Films] finds the window that shows what a film is of. That window notes in each of its frames where the subject is and what
//! lies on it ([Take]), and a thread per film reads the window's frames, keeps those whose notes agree, and writes the file
//! (module `writer`). The window never waits for the file: a frame nobody could take is left out and counted.

mod films;
mod notes;
mod plays;
mod sound;
mod subject;
mod take;
mod writer;

pub(crate) use films::Films;
pub(crate) use take::{follow, follow_drawn};

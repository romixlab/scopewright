//! What the person draws around in a window, on its way to an agent, a comment, a bug report or the clipboard (PLAT-79).
//!
//! The windows share the [`board`] and each draws its own part of it ([`over`]): the drawing just made with its menu, the
//! outlines agents got, those that wait for an agent. What becomes of a drawing is followed in the main window's frame
//! ([`Areas`]): its picture and what lay under it are kept as an area, and what the person chose is done with it. An
//! agent gets a link on its prompt (AI-34); the app never presses Enter. An area given to an agent that is still to be
//! started waits for its prompt ([`wait`]).

mod asks;
mod board;
mod drawing;
mod kept;
mod made;
mod offers;
mod over;
mod selection;
mod wait;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use board::commands;
pub(crate) use board::{follow_drawing, use_commands, write_comment};
pub(crate) use over::{over, over_tiles};
pub(crate) use selection::{Act, Areas, Around, Commented};

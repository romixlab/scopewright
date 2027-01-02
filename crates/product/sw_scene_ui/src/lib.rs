//! What the windows of the app show, and the pictures and films made of it.
//!
//! - [scene]: the windows and their tiles as they were drawn last, told by each window at the end of its frame.
//! - [context]: what a tile tells of itself to an area drawn over it (AI-37).
//! - [note_tiles]: which open tile shows what a comment on an area names (TL-364).
//! - [picture_ask]: the person's dialog for a picture of a tile or the window (FILE-41).
//! - [pictures]: the pictures the session asks for (AI-33).
//! - [videos]: the films of the screen and of recorded time (PLAT-82, PLAT-83).
//!
//! It knows no page and no settings of the app: the app calls it in each frame of its windows.

// the compiler looks through the session's nested types to see that they may go to another thread
#![recursion_limit = "256"]

pub mod context;
pub mod note_tiles;
mod offstage;
pub mod picture_ask;
pub mod pictures;
pub mod scene;
pub mod videos;

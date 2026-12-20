//! The start page's demo loop: scenes whose signals draw the word SCOPEWRIGHT, written into a store of its own
//! (PLAT-56).
//!
//! [Director] plays the loop. Each [Director::advance] moves its clock on, begins the scene due in a store of its own
//! ([Director::captures]), writes what the scene records up to then, and says how the view shows it
//! ([Director::camera]). The timeline draws that store while the person's session holds no track; the person's
//! session never sees it.
//!
//! Scene 1, bits: [font] draws the word 8 rows high, one bit lane per row, and [bits] gives the samples of 8 lanes at
//! 500 kHz, the word's columns about 81 ms each. One column of the O holds the word again, twice over, down to 7 samples
//! a column, for the deep zoom (PLAT-57).

pub mod bits;
mod director;
pub mod font;

pub use director::{Camera, DemoError, Director, GPIO_LABEL, LOOP, STEP_MAX};

//! Work on tables as jobs of a session (DATA-16): tried without keeping anything, the answer kept for whoever began it.
//!
//! - [Tries]: those that run or wait to be read, and how many each caller may have.
//! - [JobSession]: the session, as they see it.
//! - [Came]: what one comes to.

mod places;
mod tries;

pub use places::{Came, JobSession, Stands, TRIES_MAX, TRIES_OF_ONE_MAX, TRIES_OF_OTHERS_MAX, Tries, caller_of};
pub use tries::{NewTry, NotBegun};

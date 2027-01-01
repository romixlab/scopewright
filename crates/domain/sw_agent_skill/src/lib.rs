//! The skill for coding agents in the folders those agents read (AI-47): put there by the person, kept at the release of
//! the app, taken away again.
//!
//! These folders steer the person's other agents. So [Skill::install] and [Skill::remove] take a [PersonsHand], which only a
//! click in the window and an answer typed at a terminal make, and [Skill::renew], which runs without one, changes only what
//! the app made itself. What that is stands in a record in the install's folder ([RECORD_FILE]); everything else is left
//! alone and told. Nothing is made or followed through a link.

mod act;
mod copy;
mod error;
mod look;
mod record;
mod skill;

pub use act::{Done, Step};
pub use copy::MARK_FILE;
pub use error::SkillError;
pub use look::{Closed, Foreign, Look, Reader, Spot, State};
pub use record::{Means, RECORD_FILE};
pub use skill::{Offer, PersonsHand, SKILL_FOLDER, Skill, carry};

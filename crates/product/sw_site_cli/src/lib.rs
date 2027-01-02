//! The website's static pages (WEB-1): [Sources] reads `site/` and what the pages tell from the repository,
//! [read_release] the release they offer, and [build()] makes a [Site] of them or says what is wrong.
//!
//! The pages hold to three things. They claim no more of a feature than its file under `features/`. They load nothing
//! from another server and keep nothing of a visitor. And each stays within its size.

mod assets;
mod build;
mod changelog;
mod claims;
mod error;
mod html;
mod links;
mod release;
mod sizes;
mod source;
mod template;

pub use build::{Site, build};
pub use error::{Error, Problem};
pub use release::{read_release, read_web};
pub use sizes::Weight;
pub use source::Sources;

/// The address of the site, without a `/` at its end.
pub const ORIGIN: &str = "https://scopewright.vhrd.tech";

//! The module as an app uses it: as a program, and step after step on made spectra.

#![expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]

mod chain;
mod contract;
mod made;

//! The app's own steps, run as the app runs them.

#![expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]

mod baseline;
mod bursts;
mod combine;
mod contract;
mod cut;
mod find;
mod fit;
mod known;
mod made;
mod normalise;
mod resample;
mod ripple;
mod rows;
mod smooth;
mod spikes;

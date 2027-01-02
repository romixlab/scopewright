//! The mathematics of bursts (TL-388): how one burst decays, whether it rings, its shape ([measure]), and the groups of
//! bursts that are alike ([group]).
//!
//! It knows plain numbers alone. A time is in samples and a frequency in periods a sample. The same numbers give the
//! same bits on every PC: a fixed order, and exponentials and roots from libm.

#![no_std]

extern crate alloc;

mod decay;
mod envelope;
mod features;
mod fit;
mod group;
mod inside;
mod level;
mod matrix;
mod measure;
mod place;
mod ring;
mod split;
mod tree;

pub use decay::{Decay, NoDecay, Term, Terms};
pub use features::{Compared, Feature};
pub use group::{Chosen, GROUPS_MAX, GroupError, Groups, GroupsAsked, Least, group};
pub use measure::{Measured, SHAPE_PARTS, measure};
pub use place::Placed;

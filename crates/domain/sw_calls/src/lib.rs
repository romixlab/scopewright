//! What the gate and the commands behind it share about a call: its arguments as text, who makes it, and what let it run.
//!
//! The gate reads a call's arguments as [Args] and leaves a [Binding] in [Bindings] for one that is looked at again as it
//! runs. The command takes it out by its [BindingKey]: one of another crate through [Leaves], which puts none in. Nothing here decides or lets anything run.

mod args;
mod leaves;
mod who;

pub use args::Args;
pub use leaves::{BINDINGS_MAX, Binding, BindingKey, Bindings, Leave, Leaves, SENDS_NOW, carried};
pub use who::{Who, caller, is_a_person, is_person};

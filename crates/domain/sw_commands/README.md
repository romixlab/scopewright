# sw_commands

Implements the command API: checks each call against the caller's policy, dispatches to the domain crates, logs
edits per actor.

Layer `domain`. Not written yet: the crate map (`crates.toml` at the root) reserves its name, its layer and its
dependencies.

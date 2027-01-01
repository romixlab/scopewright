---
id: DEV-24
title: Values as Rust expressions
status: done
summary: "Arguments, property values, sink items, answers and stream items read and write as Rust: `Ok(Mode::Power)`, `Some(500)`, `q!(120 Ω)` (`sw_tree/src/value.rs`, wire_weaver CLT-103)."
code:
  - crates/domain/sw_tree/src/value.rs
  - crates/domain/sw_tree_form/src/lib.rs
  - crates/ui/sw_tree_ui/src/editor.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/tree/termination.rs
  - crates/ui/sw_tree_ui/tests/it/requests.rs
agents:
  inside: how the device view writes values, told by DEV-5
---

JSON is gone: a view saved with it opens with Rust; Debug stays, the model's form with every number's type. A struct has
an editor per field (`Field::Group`, `sw_tree_form/src/lib.rs`, `sw_tree_ui/src/editor.rs`). Tests:
`sw_commands_tests/tests/it/tree/termination.rs`, `sw_tree/tests/it/model.rs`; `sw_tree_ui/tests/it/requests.rs`.

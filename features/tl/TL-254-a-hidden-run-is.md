---
id: TL-254
title: A hidden run is dropped
status: done
summary: "A run that a later run hid over its track could not be dropped: the store refused it as still shown."
code:
  - crates/domain/sw_capture/src/shown.rs
tests:
  - crates/domain/sw_capture/tests/it/main.rs
agents:
  inside: a bug fixed in how a result is dropped
---

`Captures::unshow` now also takes back the puts a later put hides (`sw_capture/src/shown.rs`). Test:
`sw_capture/tests/it/main.rs`.

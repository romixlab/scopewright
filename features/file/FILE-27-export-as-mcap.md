---
id: FILE-27
title: Export as MCAP
status: testing
summary: Rows, samples, CAN frames, levels and log lines are written as an MCAP file that Foxglove, Rerun and ROS 2 tools open.
code:
  - crates/domain/sw_mcap/src/export
  - crates/domain/sw_mcap/src/container
  - crates/domain/sw_export/src/modules.rs
  - crates/domain/sw_export/src/offers.rs
tests:
  - crates/domain/sw_mcap/tests/it/export.rs
  - crates/domain/sw_mcap/tests/it/container.rs
  - crates/domain/sw_export/tests/it/mcap.rs
  - crates/tests/sw_commands_tests/tests/it/exports.rs
related: [FILE-15, FILE-20, FILE-28, CAN-3]
agents:
  area: project
  can: Write a track or table as an MCAP file for Foxglove, Rerun or ROS 2 tools.
  reach: [session.exports.start, scopewright export]
  lacks: A file holds one track, or the buses of one CAN log.
  words: [robotics, rosbag]
---

An open container of messages, each with a time and a schema. The messages are protobuf and their descriptor lies in the
file: Foxglove plots the fields as they are, and Rerun reads them by reflection, while it shows JSON as plain bytes.

- Done: a row with a time is a message with a field for each column; samples are a message a frame with a number for each
  channel. The unit, the name and the sentence of a field stand in the metadata of its channel.
- Done: log lines are `foxglove.Log`, which both viewers show as a log. CAN frames are `scopewright.CanFrame` with a channel
  for each bus, levels `scopewright.Level` with one for each signal: no published schema of Foxglove fits them.
- Done: every time is on the one clock of the session, in nanoseconds since 1970 where it has a date.
- Done: the clock, the facts and the gaps are metadata records. A gap in samples is one message of NaN, which breaks the curve.
- Done: chunks of 1 MiB in LZ4, with their index, statistics and checksums.
- Done: a table without a time, a spectrum above all, shows the format off with the reason.
- In Rerun a person adds a view for plain numbers; Foxglove needs a plot with the field chosen.
- Left: several tracks in one file. The export contract gives a format one track or the buses of one log.

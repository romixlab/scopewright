---
id: FILE-28
title: MCAP files read
status: testing
summary: An MCAP file of Foxglove, ROS 2 or Rerun opens on the timeline with a group of tracks for each topic.
code:
  - crates/domain/sw_mcap/src/import
  - crates/domain/sw_mcap/src/decode
  - crates/domain/sw_mcap/src/container
  - crates/domain/sw_readers/src/importers.rs
  - crates/commands/sw_sound_commands/src/items_file.rs
tests:
  - crates/domain/sw_mcap/tests/it/import.rs
  - crates/domain/sw_mcap/tests/it/by_hand.rs
  - crates/domain/sw_mcap/tests/it/corpus.rs
  - crates/tests/sw_commands_tests/tests/it/mcap_files.rs
related: [FILE-26, FILE-27, DATA-15, CAN-8]
agents:
  area: files
  can: Open an MCAP file of Foxglove, ROS 2 or Rerun, a group of tracks for each topic.
  reach: [session.tapes.open_file]
  lacks: Messages in FlatBuffers, CBOR or ROS 2 IDL are not read.
  words: [robotics, rosbag, topic]
---

File, Import, MCAP…, a drop on the timeline and `session.tapes.open_file` open it.

- Done: messages in protobuf, JSON and the CDR of ROS 2 with a `ros2msg` schema. A number is a graph, a flag, a named value
  or a text a state; `imu.acceleration.x` lies in the groups of its topic and message.
- Done: `foxglove.Log` and `rcl_interfaces/msg/Log` are log lines; `scopewright.CanFrame` and `can_msgs/msg/Frame` are
  frames on a track for each topic, which a DBC file takes.
- Done: an item stands at the time its message was logged. The recording has a date where the file counts from 1970.
- Done: chunks as they are, in LZ4 and in Zstandard. A cut or damaged file is read as far as it goes.
- Done: what is not read is listed with the reason: other encodings, bytes, lists of more than 16 values, attached files,
  metadata, messages that break off.
- Limits: 1,000 tracks, 4,096 channels, a record of 64 MiB, a chunk of 128 MiB once decompressed.
- Left: `ros2idl` and `omgidl` schemas, FlatBuffers and CBOR; a schema in JSON is not needed and not read.

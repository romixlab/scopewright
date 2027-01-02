---
id: FILE-33
title: Joint found by a move
status: wip
summary: A move of one joint by hand tells which track moves it, with sign, ratio, zero and how sure that is.
code:
  - crates/contracts/sw_poses_api/src/find.rs
  - crates/domain/sw_poses/src/find.rs
  - crates/domain/sw_poses/src/find
  - crates/domain/sw_track_reads/src/over.rs
  - crates/commands/sw_pose_commands/src/poses.rs
  - crates/ui/sw_poses_ui/src/wizard.rs
  - crates/ui/sw_poses_ui/src/wizard
tests:
  - crates/domain/sw_poses/src/find/tests.rs
  - crates/tests/sw_commands_tests/tests/it/poses_find.rs
  - crates/ui/sw_poses_ui/tests/it/wizard.rs
related: [FILE-31, FILE-32]
agents:
  area: robots
  can: Find which track moves a joint of a robot, with sign, ratio and zero, from a move there and back.
  reach: [poses.find, window]
  lacks: It moves no motor, so somebody moves the joint by hand.
  words: [robot, encoder, gear, calibrate, direction, wizard]
---

A person binds a track to a joint (FILE-31) and often does not know which way it counts, by which ratio, and where its zero is.
The Robot view (FILE-32) has the button "Find it by a move" in the form of each joint. The wizard only reads: the person moves the
joint by hand, there and back.

- Done: `poses.find` takes the time of the move, how far the joint went, where it stood, and a time in which nothing moved. It
  answers the bindings that fit, as `poses.bind` takes them, the surest first.
- Done: each number is judged against its own noise. One that went to one side and came back is a candidate. Noise alone gives
  none, and the wizard says "Nothing moved". Two numbers that moved are two candidates.
- Done: a recording that ended before the time of the move is not looked at, and not counted.
- Done: a speed, a counter and a number in another unit are named with the reason, and never proposed.
- Done: a move by eye counts within 15 % and gives the common gear that fits best; other gears that fit are named. A measured
  move counts within 2 % and gives an uncommon ratio too.
- Done: a track without a unit gets the likeliest one, and counts without the counts of a turn a common encoder. Both are told as
  guesses. The joint moves right with a guessed encoder, but encoder and gear may share the ratio otherwise.
- Done: the wizard watches the tracks while they are recorded, or reads the piece marked on the timeline. It names what moves
  meanwhile.
- Done: a ghost in the robot view shows where the joint is asked to go, then the robot with the chosen proposal: at the playhead,
  or where the joint was farthest.
- Done: taking a proposal is one `poses.bind`, so one undo takes it back. Before that nothing is bound.
- Left: an encoder of one turn that wraps during the move is not recognised; choose a move without the wrap.
- Left: an angle of a motor that moves a sliding joint over a lead screw, as in FILE-31.
- Left: the ratio from both end stops without typing the way between them.

---
id: TL-356
title: Play and jump by recordings
status: done
summary: Play stops at a recording's end, a second play goes on, and two buttons jump between the starts and ends of recordings.
code:
  - crates/ui/sw_timeline_ui/src/transport/mod.rs
  - crates/ui/sw_timeline_ui/src/play.rs
  - crates/contracts/sw_view_api/src/lib.rs
  - crates/domain/sw_session/src/view.rs
  - crates/commands/sw_commands/src/view.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/past_lane.rs
  - crates/ui/sw_timeline_ui/tests/it/transport.rs
  - crates/tests/sw_commands_tests/tests/it/view.rs
  - crates/product/scopewright/tests/it/timeline_bar.rs
media:
  - crates/product/scopewright/tests/snapshots/record_panel.png
related: [TL-286, FILE-7, AI-1]
agents:
  area: sound
  can: Play one recording to its end, or jump to the start or end of one.
  reach: [view.play_stretch, view.jump_stretch]
  lacks: An agent plays or jumps only while the person follows it.
  words: [playback, skip, next]
---

- A recording here is a stretch of time in which a lane holds data: of the lanes selected, else of all lanes shown.
  Stretches that overlap or touch count as one. eventfull finds them (its TL-359).
- The first play button, a plain triangle, and Space play to the end of the recording under the playhead, or of the next
  one, and pause there. A gap passes in real time. Pressed again it goes on with the next one, after the last with the
  first. While anything plays, the button is pause.
- The second, a triangle with a double tip, and Shift+Space play on through the gaps to the end of the project. Pressed
  while the first kind plays, play goes on past the end of the recording without a stop. It is lit while it plays this way,
  and a press then pauses.
- The two jumps, Shift+[ and Shift+], put the playhead at the previous or next start or end; the view moves there
  smoothly. The jump back ends at the session's start; a click with Ctrl (Cmd on macOS) goes there at once.
- A click with Shift on either, or Ctrl+Shift+[ and Ctrl+Shift+], goes to the nearest start or end of any one lane's
  recording, the others recording on or not. A button is off only while no click on it goes anywhere.
- While it plays, a jump back passes over an edge the playhead crossed less than half a second ago.
- `view.play_stretch` plays as the first button does, `view.jump_stretch` as the two jumps, also by any one lane, for an
  agent the person follows. They ask the timeline that shows, else the one shown last; an ask no timeline takes within a
  second is dropped.
- In a window under 1200 px the transport shows the playhead's time alone, and the length in its tooltip: the tools beside
  it keep their room.

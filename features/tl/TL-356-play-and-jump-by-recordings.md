---
id: TL-356
title: Play and jump by recordings
status: done
summary: A second play stops at the end of a recording, and two buttons jump to the previous or next start or end of one.
code:
  - crates/ui/sw_timeline_ui/src/transport/mod.rs
  - crates/ui/sw_timeline_ui/src/play.rs
  - crates/contracts/sw_view_api/src/lib.rs
  - crates/domain/sw_session/src/view.rs
  - crates/domain/sw_commands/src/view.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/past_lane.rs
  - crates/ui/sw_timeline_ui/tests/it/transport.rs
  - crates/domain/sw_commands/tests/it/view.rs
  - crates/product/scopewright/tests/it/timeline_bar.rs
media:
  - crates/product/scopewright/tests/snapshots/sources_tool.png
related: [TL-286, FILE-7, AI-1]
---

- A recording here is a stretch of time in which a lane holds data: of the lanes selected, else of all lanes shown.
  Stretches that overlap or touch count as one. eventfull finds them (its TL-359).
- The triangle with a double tip, Shift+Space, plays to the end of the recording under the playhead, or of the next one,
  and pauses there. A gap passes in real time. Pressed again it goes on with the next one, after the last with the first.
  Pressed while it runs, it pauses.
- The two jumps, Shift+[ and Shift+], put the playhead at the previous or next start or end; the view moves there
  smoothly. The jump back ends at the session's start; a click with Shift goes there at once.
- While it plays, a jump back passes over an edge the playhead crossed less than half a second ago.
- `view.play_stretch` and `view.jump_stretch` do the same for an agent the person follows. They ask the timeline that
  shows, else the one shown last; an ask no timeline takes within a second is dropped.
- In a window under 1200 px the transport shows the playhead's time alone, and the length in its tooltip: the tools beside
  it keep their room.

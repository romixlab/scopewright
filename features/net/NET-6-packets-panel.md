---
id: NET-6
title: Packets panel
status: wip
summary: The packets of a capture as a table by a filter, with one packet as a tree and as bytes.
code:
  - crates/ui/sw_net_ui/src
tests:
  - crates/ui/sw_net_ui/tests/it
related: [NET-1, NET-5]
---

The widget kind `packets`, opened on the frames track of a capture.

- Done: the filter, a list that grows by a button, the tree and the bytes of the selected packet.
- Open: an entry in the menu of the frames lane, columns that sort and resize, a link with the timeline's selection.

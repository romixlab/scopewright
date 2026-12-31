---
id: DEV-35
title: Farm of many dongles
status: done
summary: Every dongle as a tile by the computer it sits on, with cut, cycle and update for all or the picked ones.
code:
  - crates/ui/sw_portwright_ui/src/farm.rs
  - crates/ui/sw_portwright_ui/src/farm/
  - crates/domain/sw_portwright_farm/src
tests:
  - crates/ui/sw_portwright_ui/tests/it/farm/
  - crates/domain/sw_portwright_farm/src/tests.rs
related: [DEV-4, DEV-34, PWR-1, PWR-2, TL-379]
agents:
  area: devices
  can: Watch many Portwrights as tiles, and cut, cycle or update all of them or the picked ones.
  reach: [window]
  words: [farm, rack, fleet, power cycle]
---

A tile has the dongle's colour and role, its current with the last seconds, its last console line, its switch and its
power cycle. A click picks it, a double click opens its power panel, a click on the line opens the console. The tooltip
adds serial number, place and firmware.

- The last seconds are a small lane (TL-379) with the lowest and highest value. A click on it shows the moment on the
  timeline and does not pick the tile. The look of each lane is saved by the dongle's role.

- Red is trouble and has a word: the trip, "gone 8 s", "failed". A dongle that left keeps its last values, greyed, until
  it is forgotten or returns.
- A dongle's own switch and cycle act at once. A button that reaches several asks first and names each by colour, role
  and serial number. So does one that reaches a single dongle, unless that one is picked and the filter shows it. The
  named ones are acted on, whoever comes or goes meanwhile.
- The buttons reach the picked dongles, or all of them, also those the filter hides.
- After a press each dongle has its own outcome. Cut runs one after the other; a cut is done once the dongle says that
  its plug is off, and failed when it does not say so within 3 s. Cycle reaches all at once.
- Update always asks. It writes one dongle after the other; the first that fails or has left stops the rest, which show
  as not started. The question names what each dongle records and drives, which the update ends (DEV-4).
- What the firmware lacks is off with the reason. One too old for the introspection shows as old.
- Tiles in view are followed closely, the others at most once a second and without their console. Twenty mock dongles in
  view, each with a new current every 16 ms: 1.4 ms a frame on average, 2.9 ms at the 99th percentile (release build,
  CPU time of the frame), of which the lanes take 0.6 and 0.9 ms. Few lanes are laid out in one frame, so with twenty
  one shows a new value up to 4 frames late. A dongle in view sends about 64 values a second, one out of view about 4.
- The filter and the size of the tiles are saved with the layout, the picked dongles are not.

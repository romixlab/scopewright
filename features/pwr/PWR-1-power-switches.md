---
id: PWR-1
title: Power switches
status: wip
summary: Plug VBUS, header VBUS and the relay; power cycle with an off time, a pulse, why a guard switched off.
code:
  - crates/domain/sw_portwright/src/power.rs
  - crates/domain/sw_portwright/src/power/describe.rs
  - crates/domain/sw_portwright/src/power/limits.rs
  - crates/domain/sw_portwright/src/power/off_after.rs
  - crates/ui/sw_portwright_ui/src/power.rs
  - crates/ui/sw_portwright_ui/src/power/auto_off.rs
  - crates/ui/sw_portwright_ui/src/power/cycle.rs
  - crates/ui/sw_portwright_ui/src/power/guard.rs
tests:
  - crates/ui/sw_portwright_ui/tests/it/power.rs
  - crates/ui/sw_portwright_ui/tests/it/auto_off.rs
  - crates/ui/sw_portwright_ui/tests/it/older.rs
media:
  - crates/ui/sw_portwright_ui/tests/snapshots/power.png
  - crates/ui/sw_portwright_ui/tests/snapshots/power_auto_off-dark.png
  - crates/ui/sw_portwright_ui/tests/snapshots/power_auto_off-light.png
related: [PLAT-75]
agents:
  area: power
  can: Switch or cycle plug VBUS, header VBUS and relay, and set current limits, by the dongle's own commands.
  reach: [hub.connect, layouts.open_widget#portwright-power]
  words: [power cycle, reset the board, supply, over-current]
---

The Power panel shows the way of the power from the computer to the device. The plug's switch, the three limits of its
guard, the power cycle and the short pulse are drawn as what they do. The header's VBUS and the relay stand below.

- A guard's delay before it trips is the dongle's: a limit set here keeps it. No control changes it.
- A limit set while the switch is off goes out with the next switching on. A write of the mode would switch on.
- The switch, the limits and the cycles are off while the PD source drives plug VBUS.
- The switch and its limits wait for each other: both write the mode, and a late limit would switch on again.
- A control takes no click before the dongle has said its state and its mode.
- A power cycle cuts VBUS, the data lines or both, and lets SBU go. The dongle times it. The data lines alone can be cut
  while VBUS is off.
- A cycle shows its time from the moment the dongle says that the lines are cut.
- A plug whose set time ran out (`plug.vbus_off_after`, API 0.13.3) is off, not cut, and says why. A click switches it on.
- "Auto-off" counts down how long the plug stays on. The dongle counts and says no ticks: the panel counts from the time
  on the dongle's clock at which it said the value.
- Renew sets the same time again. "Set time" sets another one, or never. Both write `plug.vbus_off_after` alone, as a
  write of the mode sets the limits anew.
- Both need the plug on. On a firmware without the property, 0.38.1 and older, they are off and say why.
- The states and the modes of a VBUS switch read as words on a track, with the reason of a cut.

Left: the measured value and the time of a cut, and how long the switch has been on: the dongle does not say them.

---
id: TL-365
title: Spotlight settings
status: done
summary: Settings for the light on what the pointer is over; on or off, its animation, its width, the card's updates.
code:
  - crates/foundation/sw_settings/src/timeline.rs
  - crates/ui/sw_timeline_ui/src/spotlight.rs
tests:
  - crates/product/scopewright/tests/it/settings.rs
  - crates/ui/sw_timeline_ui/tests/it/spotlight.rs
agents:
  inside: settings for the light under the pointer
---

- Done: `timeline.spotlight` (on by default) dims all but the item pointed at in its lane. Off, every item stays as
  bright and the card tells the same.
- Done: `timeline.spotlight_animation` is `"off"` by default: the light comes and goes at once. A number eases it over
  1 to 1000 ms.
- Done: `timeline.torch_width` is the light's width over a dense group, 8 to 200 points, 24 by default.
- Done: `timeline.card_update` is how long the card's numbers stand while something moves, 50 to 1000 ms, 200 by default.
- Done: the Timeline page of the Settings window shows all four, and a change applies in every window at once
  (eventfull TL-206, TL-55).

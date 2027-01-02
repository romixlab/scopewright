---
id: SCR-9
title: Safe values of a script
status: done
summary: A script declares safe values as data, and the app sets those it wrote however the script ends.
code:
  - crates/domain/sw_script/src/safe.rs
  - crates/domain/sw_script/src/run_host.rs
  - crates/domain/sw_script_rhai/src/walk/safe.rs
  - crates/commands/sw_scripts/src/safe.rs
  - crates/domain/sw_actors/src/scripts.rs
  - crates/ui/sw_script_ui/src/ask.rs
tests:
  - crates/domain/sw_script_rhai/tests/it/safe.rs
  - crates/product/scopewright/tests/it/script_safe.rs
related: [SCR-1, SCR-10, AI-1]
agents:
  area: scripts
  can: Declare safe values in a script, which the app sets on the device however the script ends.
  reach: [scripts.create, scripts.check]
  words: [safety, switch off, crash]
---

`safe(#{ "pw0.plug.vbus_mode": "ForceOff" });` stands once, first in a script, with its values written out. The check
reads it from the text, so the app knows the values also when the script hangs or its process died.

- Before the first call of a run each property must be there, be writable, take the value and lie within the rights of
  whoever started the script. Otherwise the run is refused with the line.
- Only properties the run wrote are set, the last written first. One that somebody else set meanwhile is left alone.
- The order at the end: `on_end`, the safe values, then the setting for the rest (list or put back).
- A safe value wins over the value from before the run, at a normal end too.
- A script that hangs or whose process died has no `on_end`. The app sets the safe values and puts the rest back.
- A write that fails is told in the output with its property and its error. The others still go out.
- All of them together have 5 s, shared evenly, so one that never answers does not keep the others back.
- The declaration gives no right and asks for nothing. Off and the value from before the run need no question at the
  end. Any other value goes out as the script's own call would, after a stop only where no question is needed.
- The card before a run, `script check` and the check's report show the values.

This is not a safety system. The app sets the values. When Scopewright or the PC dies, a device that guards its
outputs sets its own safe values, not those of the script (SCR-10); any other keeps what was set last.

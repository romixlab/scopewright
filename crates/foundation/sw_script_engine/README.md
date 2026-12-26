---
kind: reference
---

# sw_script_engine

The engine a script runs in: Rhai compiled to bytecode, with limits on its steps, values and text, and its errors as faults (SCR-1).

Layer `foundation`, no dependencies on the workspace: it knows no command, no session and no host. So a program beside
Scopewright can run untrusted texts with it too.

- `engine`: a Rhai engine that keeps `Limits`. It has no files, no network, no modules, no `eval`, no clock and no
  `sleep`; what a script may reach beyond that, its caller registers.
- `compile`: a text as bytecode, refused where reading it would take too long.
- `Meter`: counts the steps of a script and ends it at its limit, or when its caller says so.
- `Fault`: what ended a script, where, with the values it met.
- `is_shallow`: whether a value is nested no deeper than is told or compared.

The memory of a whole script is not among what it checks. A caller that runs a text nobody vouches for does so in a
process that the system holds to a limit, as `sw_script_process` does.

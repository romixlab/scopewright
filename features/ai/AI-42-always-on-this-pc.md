---
id: AI-42
title: Always on this PC
status: done
summary: A person's yes to an agent's question can be kept on this PC, in every project, until taken back.
code:
  - crates/domain/sw_actors/src/kept.rs
  - crates/domain/sw_actors/src/kept/file.rs
  - crates/contracts/sw_api_types/src/kept.rs
  - crates/foundation/sw_paths/src/private.rs
  - crates/ui/sw_actors_ui/src/always.rs
  - crates/product/scopewright/src/always.rs
tests:
  - crates/domain/sw_actors/src/tests/kept.rs
  - crates/tests/sw_commands_tests/tests/it/kept_grants.rs
  - crates/tests/sw_fake_agent/tests/it/strip.rs
  - crates/product/scopewright/tests/it/always.rs
related: [AI-3, AI-32]
agents:
  area: agents
  can: Keep a yes to an agent on this PC for every project, until it is taken back.
  reach: [window]
  words: [always allow, permission]
---

A grant of AI-3 ends as its project closes, so the same questions come back each day. "Always on this PC" at a question keeps
the yes: it holds in every project and after a restart.

- It is for the agent's program (Claude, Codex or Gemini in a tile) and the PC that runs it, for the app or one device, and
  for the effects that asked. A script counts as the agent that started it. A grant for the program on this PC does not hold
  for the same program on another PC, nor the other way round; another PC is known by the whole address it was started at.
- A device is known by the hub's key, and only a USB device with a serial number can have such a grant. A key that names a
  port, a debug probe, a CAN node or a network name would pass to the next board in that place. Serial numbers can repeat: a
  board with the serial number of another one counts as that one.
- What has none, with the reason on the button: a call that asks each time, a file that agents follow as instructions, a
  permanent change, a call that does not declare what it does, a question a rule written by a person asks, an agent in no
  tile, and a command the person typed as a tile's program, here or on another PC.
- A picture of the window or of a private tile and the switch to another release have none either, and no kept yes to another
  command covers them (`is_guarded`). A test walks the API: a command that saves or sends is in that list or in the list of
  those a kept yes covers.
- The reading of files outside the app's folders, which an agent on another PC asks for (AI-32), is a kind of its own: for any
  file, for that program on that PC. No other kept yes covers it, it covers nothing else, and no grant for the session does.
- A destructive call may have one; the button names the device and the effects. No key takes the button: it needs a click.
- Only a person gives, reads or takes back one. `actors.answer` with `Always` gives it, `actors.kept_grants` reads them,
  `actors.revoke` takes one back. A policy that refuses, a stop and a rule written by a person go before it.
- A stop holds the agents it stops and leaves the list as it is: the panel says how many yeses still count for the next agent.
- The list is `allowed_agents/grants.json` in the app's folder, open to the person's user alone, written whole or not at all
  under a lock. It is read at each question it could answer, so one taken back in another window counts no more at once.
  When a call ran on a grant is noted about once an hour, and never brings back one that was taken out.
- A file that does not read, that belongs to another user, that other users may write, or that is of another version grants
  nothing. File and folder are judged as they were found, before their rights are set. Settings, Agents says why. The next "Always" puts it aside as `grants.json.broken` and begins a new list.
- No agent, tool or script reaches the folder through a command. A program that runs as the person, such as an agent with a
  terminal, can change the file; the settings page says so.

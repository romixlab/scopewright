---
id: AI-3
title: Policies by effect
status: done
summary: Per actor, device and effect, a command runs, asks or is refused.
code:
  - crates/commands/sw_commands/src/gate.rs
  - crates/commands/sw_commands/src/reaching.rs
  - crates/domain/sw_actors/src/refusals.rs
  - crates/ui/sw_actors_ui/src/waiting.rs
tests:
  - crates/tests/sw_commands_tests/tests/it
  - crates/ui/sw_actors_ui/tests/it
  - crates/faces/sw_serve/tests/it/asks.rs
related: [PLAT-72, AI-42]
agents:
  area: agents
  can: Read who you are, who else is there, what the policy allows, what was granted, and which calls wait.
  reach: [actors.policy, actors.approvals, actors.grants, actors.me, actors.list]
  lacks: Only the person answers a question or changes the policy.
  words: [permission, approve, allow, refuse]
---

A person may approve one action, grant a device for the session, or let an agent run fully on its own.

- The policy, grants, approvals held up to 5 minutes, the stop switch and path confinement live in `sw_actors`.
  The gate asks them on every call (`sw_commands/src/gate.rs`, `gate/held.rs`).
- Leave given for a role is for the device the role had then, by its hub key (`sw_actors/src/places.rs`):
  - A grant and a waiting approval carry that key. When the role gets another device or is taken away, its grants end and
    its waiting calls are withdrawn. A device unplugged and back has the same key and keeps its grants.
  - A policy rule that names a role follows the same rule. An Allow turns to Ask, shown in the policy, when the role
    gets another device. An Ask or a Refuse holds for whatever has the name, and for the device it was set for under any
    other name. A rule for any device names none, so it stays as it is.
- An approval names its project and carries the call's whole arguments, up to 1 MiB. One that shows less can only be
  refused. It is for the project the call was fixed to as it was asked, whatever its caller does since; a close of that
  project withdraws it. A grant counts in the project it was given for alone, and ends with it.
  One that is kept on this PC counts in all (AI-42).
- Whatever the policy allows, an agent or a script asks before it cuts a recording (`sw_commands/src/reaching.rs`): when
  it closes a project that records or deletes a tape of it, takes, moves or opens anew a device that another project
  records, or ends the wait of its unplugged input. A restart of the app and the deletion of a recovered project always ask.
- Closing a project without saving it and deleting a tape ask each time too, except in a project that the caller itself
  made in this run with a command (`session.new`, `session.demo`), until another caller does more there than read: the
  person, another agent, or a script. A script and its starter are two callers. An opened project is nobody's own.
  What another caller puts in through a comparison counts there too (`compare::route`). These commands run in the
  project the gate checked or nowhere (`reaching::checked`).
- What all projects share (how an input is recorded and laid out, a device's name and pin) is asked about only while another
  project records, and once: the yes holds in every project until the caller's program ends, for the scripts it starts from
  then on too. Loading a layout asks each time while another project records, and nothing otherwise.
- What is harmless is not asked about (`reaching::harmless`): a new saved layout, a picture as a PNG that replaces none, the
  move of a project's data from RAM to disk, a save of a project that the caller itself made as above, a new comparison of
  projects, the projects folder in the file manager, the level of an input, and a check for updates. Levels that take an
  input from another program (`take_over`) ask. What of these is written to the disk asks once the disk has less left than the
  setting `data.keep_free`. A rule written by a person still asks, and a script asks as before.
- No grant covers such a call, and its question offers none. Every other question names the device and the
  effects that a grant covers. A test walks the API: a destructive command asks each time or is listed with the reason
  why a grant may cover it.
- A question the person refused waits 10 s before the same actor may put it again, twice as long after each further
  refusal, at most about 21 minutes (`sw_actors/src/refusals.rs`). It is the same question whatever its arguments, and a
  script's counts as its starter's. An approval or Resume ends the wait. A person's own script never waits, nor does the
  agent of a new tile for what an earlier one of its name was refused.
- A question that its caller takes back, or that ends as its caller leaves, is put at most once in 10 s. A person's
  own never waits.
- Agents and tools in no tile count as one: nothing but the name they give themselves tells them apart. A refusal of
  one makes all of them wait. The next one to join is stopped or silenced as the last one was, until the person lets
  one of them go on. A stop or Silence leaves the others that are connected alone.
- Silence on a waiting call lets an agent or a tool ask nothing, with its scripts, also when a script made the
  call: what would ask is refused, what the policy or a grant allows runs. Let it ask, in its row, undoes it. As a stop,
  it holds for the tile and the name. What takes back a script's own run goes out all the same,
  unless the person refused it: that holds until the run is stopped.
- The Agents panel answers waiting calls, lists actors and grants, edits the policy and holds the one stop button
  (`sw_actors_ui`). Its Save policy is a plain button. It shows in the Edit menu's Agents window (PLAT-72) and in a widget.
- A call that starts to wait wakes the window: the bottom bar counts the waiting calls and names the new
  one (`sw_actors_ui/src/waiting.rs`). That message has Answer, which opens the Agents window at the call, and warns
  until the call is over; then it says how it ended, until Clear in the list takes it away (`scopewright/src/app/asked.rs`).
- Command-api.md section 7 runs as a test (`sw_commands_tests/tests/it`, `sw_actors_ui/tests/it`).

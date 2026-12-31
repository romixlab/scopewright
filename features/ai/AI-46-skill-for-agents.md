---
id: AI-46
title: Skill for agents
status: wip
summary: An agent that has no connection to the app learns from a short skill which command, script or package does a job.
code:
  - skills/scopewright
  - examples
tests:
  - crates/product/scopewright/src/skill.rs
  - crates/product/scopewright/tests/fixtures/skill_requests.json
  - crates/product/scopewright/tests/it/skill_cli.rs
  - crates/faces/sw_py/tests/test_skill.py
related: [AI-47, AI-31, SCR-1, SCR-3, SCR-11, DATA-14]
agents:
  inside: a text for agents, which sends them to the guide where the abilities are listed
---

- Done: `SKILL.md` has what stays the same between versions: how to ask `scopewright guide`, which door fits which work, the
  rules, how to check a result. What the app can do is told by the installed app alone.
- Done: a reference each for scripts, Python and modules. An agent reads one when it does that work.
- Done: the examples in the references are the files of `examples/`. `vc_skill` writes them into the texts, and a test finds a
  text that is not current. The scripts run on the demo dongle, the Python programs on a made project and a served app.
- Done: a test parses every command line of the texts with the program's own definitions and asks the guide what they ask it.
- Done: `SKILL.md` has at most 4,000 bytes, a reference 8,000, the name and description together 500 characters.
- Done: a click or a command puts it into the folders of a person's agents and keeps it at the release in use (AI-47).
- Planned: a measure of the description: ten requests should open the skill and ten should not. They are written down, not run.

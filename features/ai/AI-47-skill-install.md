---
id: AI-47
title: Install the skill for agents
status: wip
summary: A click or `scopewright self skill install` puts the skill into the folders of the person's agents and keeps it at the release in use.
code:
  - crates/domain/sw_agent_skill
  - crates/product/scopewright/src/self_skill.rs
  - crates/product/scopewright/src/skill_page.rs
  - crates/ui/sw_agent_ui/src/skill.rs
tests:
  - crates/domain/sw_agent_skill/tests/it/links.rs
  - crates/domain/sw_agent_skill/tests/it/copies.rs
  - crates/domain/sw_agent_skill/tests/it/foreign.rs
  - crates/domain/sw_agent_skill/tests/it/homes.rs
  - crates/product/scopewright/tests/it/self_skill.rs
  - crates/tests/sw_commands_tests/tests/it/data_steps/reach.rs
related: [AI-46, PLAT-52, DATA-14]
agents:
  area: agents
  can: Tell where the skill for coding agents lies and whether it is installed.
  reach: [scopewright self skill, window]
  lacks: Only the person installs or removes it.
  words: [skill, Claude Code, Codex]
---

The skill goes to `~/.agents/skills/scopewright` and, where `~/.claude` is there, to `~/.claude/skills/scopewright`.

- `scopewright self skill` says where the skill is and what an install would write. `self skill install` and `self skill
  remove` show the same, then wait for a typed `yes`. They refuse without a terminal, and in a terminal that an agent runs.
- Settings, Agents and the start page of the agent tile show each place, what will be written there, the buttons and a copy
  of each path.
- No command of the app installs it, so neither an agent over MCP nor a script or a module does. The type that an install
  takes is made in two places, the button and the answer at a terminal, and a test holds that. A program that runs as the
  person can still write into these folders by itself.
- `skill.toml` in the install's folder records what the app made. A folder, a file or a link that is not in it, or is no
  longer as recorded, is left as it is and told. A home folder that is a link, a link on the way, a missing home folder and a
  folder without rights each end in a message.
- On Linux it is a link into the release's folder. Windows allows links to administrators and in developer mode alone, so
  there it is always a copy, with a mark that names the release. A copy that somebody changed is not renewed.
- The app leads what it made to its release at each start, and `self switch` and `self install` do so at once. A renewal adds
  nothing: a link that the person deleted stays deleted. `self uninstall` takes the links away.
- Missing: the uninstaller on Windows leaves the copy, so `self skill remove` comes first. `CLAUDE_CONFIG_DIR` is not followed.
  macOS has no install with releases yet, so the skill is not offered there. A release from before this feature does not
  lead the link back.

---
id: AI-26
title: Start of an agent
status: wip
summary: The tile starts Claude, Codex, Gemini, a shell or any command, with the login shell's environment, in the project's folder.
code:
  - crates/domain/sw_agent/src/presets.rs
  - crates/domain/sw_agent/src/find.rs
  - crates/domain/sw_agent/src/shell_env.rs
  - crates/domain/sw_agent/src/command.rs
  - crates/ui/sw_agent_ui/src/start.rs
  - crates/ui/sw_agent_ui/src/start/folder.rs
  - crates/ui/sw_agent_ui/src/start/shared.rs
tests:
  - crates/tests/sw_fake_agent/tests/it/tile.rs
agents:
  inside: how the tile that AI-25 tells finds and starts a program
---

- The start page lists every preset: Claude, Codex, Gemini, Shell, Command. One whose program is not found stays listed,
  disabled, with the folders searched, a link to its install page and a field for its path.
- Found: first in the login shell's `PATH`, then in the folders the installers use (`~/.local/bin`, `~/.claude/local`,
  Homebrew, npm's). The program's own folder is then last in its `PATH`. Only a file that may be run counts: its mode on Unix, an ending of `PATHEXT` on Windows.
- The login shell's environment is asked for once per app, off the UI thread: `$SHELL -l -i -c` with a marker around
  `env -0`, at most 5 s. Past that, or when the shell fails, the app's own environment is used and a notice says so.
  Windows asks nothing. The environment is never logged.
- The folder is the one of the project's file. A project without a file, or the demo: the folder the app keeps projects in
  (`~/Scopewright/projects`), which the first start makes. Never the home folder by itself.
- A folder the person types holds for that project, also after the app started again; emptied, it is the project's again.
  The field's tooltip says why it is this folder.
- A tile's next start stays in the folder its program ran in. One that an earlier app started in the home folder, which
  nobody chose, starts anew in the project's; Resume still goes on in the home folder, where the conversation is.
- What is set on the page holds for the other start pages and the Agent panel too (AI-38). A tile that ran before keeps its folder.
- Claude: `--mcp-config` with the server as JSON text, and `--session-id UUID` or `--resume UUID`. Never
  `--strict-mcp-config`, so the person's own servers stay.
- A new conversation of Claude or Codex ends with a first prompt (AI-30).
- Codex: `-c mcp_servers.scopewright.command`, `.args` and `.env_vars`, which names both variables; Codex passes no other. A
  conversation goes on with `codex resume --last`, or its picker.
- Gemini takes no server on its command line. Connect shows and runs, once, `gemini mcp add -s user` with both variables.
  A conversation goes on with `--resume latest`, or its picker.
- Connect is off once the app's own file is gone, such as after an update.
- Shell is the login shell, is not connected to the app and gets no variable of it. Command is split into arguments as a shell would and never
  passed to one; an open quote is refused.
- No argument or button ever changes an agent's trust, sandbox or permissions: no `--trust`, no
  `default_tools_approval_mode`, no `--dangerously...`. The agent asks its own questions in its terminal.
- Missing: a Browse button at the field for the path.
- Not run yet: Gemini's connect and resume.

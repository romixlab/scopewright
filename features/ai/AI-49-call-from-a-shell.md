---
id: AI-49
title: Call from a shell
status: testing
summary: "`scopewright call COMMAND [JSON]` makes one call to the running app and prints the result as JSON."
code:
  - crates/product/scopewright/src/call_cli.rs
  - crates/product/scopewright/src/call_cli
  - crates/product/scopewright/src/agent.rs
  - crates/faces/sw_serve/src/bridge.rs
  - crates/foundation/sw_client/src/seen.rs
tests:
  - crates/product/scopewright/tests/it/call_cli.rs
  - crates/faces/sw_serve/tests/it/programs.rs
related: [AI-12, AI-40, FILE-21, PLAT-4]
agents:
  area: agents
  can: Call one command of the running app from a shell or a script, with its result as JSON.
  reach: [scopewright call]
  lacks: Streams are followed over MCP.
  words: [command line, automation, JSON, CI]
---

- Done: the call goes through the bridge, the socket and the tools of `scopewright mcp` (AI-12), so the same policy, questions
  and records hold. The app shows it as the agent `scopewright call`; in a tile it is that tile's agent.
- Done: the arguments are a JSON object in the command line, from standard input (`-`) or a file (`@FILE`). `--value` writes
  a property, `--project` names the project by its number.
- Done: the result goes to standard output, a refusal to standard error. The exit codes are in `--help`.
- Done: a call that waits for the person says so once on standard error. The app tells of it after 5 s. `--timeout` and Ctrl-C end the
  call and take the question back. A command refused or taken back is not asked about again for 10 s or more, for any program in
  a shell: the app refuses it at once and says how long.
- Done: `--list [FILTER]` and `--help COMMAND` show what the running app's tools `list` and `describe` answer.
- Done: with several apps running and no `--app`, the error names each window with its process and projects. `--app` takes the
  number of a window, a PID or the name of an open project. macOS does not tell the PID.
- Done: the shell completes commands, windows and projects. Commands of devices are not among them.
- A relative path in the arguments is looked up in the app's folders, as for any agent.
- On Windows the release build has no console (PLAT-4): the output shows only in a pipe or a file. Not yet tried there.

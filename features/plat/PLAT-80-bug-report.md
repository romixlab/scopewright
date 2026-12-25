---
id: PLAT-80
title: Bug report
status: wip
summary: "A window shows every part of a report about the app whole, and the person alone sends it: a public issue, a private send or a file."
---

- Parts: the person's words, the picture, what lay under the area, the versions, the last log lines, how to reach the
  person. Each has a switch, and what leaves is what the window shows.
- The picture shows recorded data until its switch is off. Terminals and widgets that did not say what they hold are
  blank until the person switches them on. Recorded values as text are out until switched on.
- In log lines the home folder reads `~`, the user `USER` and the host `HOST` before the person sees them. A click takes
  a line out.
- The address of the issue carries the title, the text and the versions alone, at most 6 KiB.
- The private send is off with its reason: the inbox is not running.
- `reports.draft` lets an agent fill in a report. Its fields are marked, a guess is headed as one, and it never sends:
  the gate refuses `set`, `save`, `issue`, `send` and `open` to all but a person, whatever the policy says.
- A saved report opens again read only.
- Built: the parts in `sw_report`, the commands in `sw_commands/src/reports/`, the guide's topic `report`. An error that
  looks like a fault of the app names it.
- The window is in `scopewright/src/report/`. Help, Report a bug opens it, as do the menu beside a drawn area, the crash
  notice and an agent. An agent's draft takes no keyboard and opens no second report.
- What the person wrote stays until the app quits, also when they close the window: at most 8 reports closed so.
- An agent changes its draft at most every 10 s, so that the person can read what is there.
- An issue saves the file in the data folder's `reports` and shows the folder, then opens GitHub's page.
- A saved report opens by File, Open, a drop on the window or `scopewright FILE`.
- Missing: the private send, which waits for its inbox.
- Tests: `scopewright/tests/it/report.rs`, `sw_report/tests/it/`, `sw_commands/tests/it/reports.rs`,
  `sw_mcp/tests/it/guide.rs`.

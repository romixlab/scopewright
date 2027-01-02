---
id: PLAT-80
title: Bug report
status: wip
summary: A window shows every part of a bug report whole; the person alone sends it as a public issue, a private message or a file.
code:
  - crates/contracts/sw_report_api/src/lib.rs
  - crates/foundation/sw_guide/guide/report.md
  - crates/commands/sw_commands/src/reports.rs
  - crates/commands/sw_commands/src/ports/reports.rs
  - crates/commands/sw_commands/src/process/drafts.rs
  - crates/domain/sw_report/src
  - crates/product/scopewright/src/report
tests:
  - crates/product/scopewright/tests/it/report.rs
  - crates/product/scopewright/tests/it/report_send.rs
  - crates/domain/sw_report/tests/it
  - crates/tests/sw_commands_tests/tests/it/reports.rs
  - crates/faces/sw_mcp/tests/it/guide.rs
agents:
  area: project
  can: Fill in a bug report about the app for the person to read, change and send.
  reach: [reports.draft, reports.outcome]
  lacks: Only the person sends it, saves it or opens a public issue.
  words: [issue, crash, feedback]
---

- Parts: the person's words, the picture, what lay under the area, the versions, the last log lines, how to reach the
  person. Each has a switch, and what leaves is what the window shows.
- The picture shows recorded data until its switch is off. Terminals and widgets that did not say what they hold are
  blank until the person switches them on. Recorded values as text are out until switched on.
- In log lines the home folder reads `~`, the user `USER` and the host `HOST` before the person sees them. A click takes
  a line out.
- The address of the issue carries the title, the text and the versions alone, at most 6 KiB.
- The private send goes to `https://report.vhrd.tech/1/report`, the inbox of the public repository `vhrdtech/vhrd_report`.
  Only a click of the person or their own `reports.send` starts it. Each send goes once: nothing is repeated or queued.
- While a report is on its way the window says so. Then it shows the receipt number to copy, `reports.send` answers it, and
  an agent's draft becomes `Sent`.
- Each failure is told with what to do, and whether the report may have arrived: `NotSent` with a `SendError` for a
  caller. The report stays in the window and can be sent again or saved.
- A report closed on its way is kept. A notice brings its receipt or why there is none, and Help, Report a bug shows it again.
- In a browser page the private send is off with its reason.
- `reports.draft` lets an agent fill in a report. Its fields are marked, a guess is headed as one, and it never sends:
  the gate refuses `set`, `save`, `issue`, `send` and `open` to all but a person, whatever the policy says.
- A saved report opens again read only.
- Built: the parts in `sw_report`, the commands in `sw_commands/src/reports/`, the guide's topic `report`. An error that
  looks like a fault of the app names it.
- The window is in `scopewright/src/report/`. Help, Report a bug opens it, as do the menu beside a drawn area, the crash
  notice and an agent. An agent's draft takes no keyboard and opens no second report.
- What the person wrote stays until the app quits, also when they close the window: at most 8 reports closed so.
- A draft belongs to the caller who wrote it, as long as that one is connected.
- An agent changes its draft at most every 10 s, so that the person can read what is there.
- An issue saves the file in the data folder's `reports` and shows the folder, then opens GitHub's page.
- A saved report opens by File, Open, a drop on the window or `scopewright FILE`.
- The file and its types are the crate `vhrd_report`. A report that an app with `ve_report` saved still opens.
- Missing: quitting the app ends a send on its way, and nothing asks about it before.
- The server's first instructions tell an agent to offer a filled-in report when the app itself misbehaves.

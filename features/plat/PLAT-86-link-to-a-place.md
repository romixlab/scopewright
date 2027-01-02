---
id: PLAT-86
title: Links that open a recording at a place
status: wip
summary: A text link names a project, a track, a time, the zoom, an item and a layout, and opens there later.
code:
  - crates/foundation/sw_address/src/lib.rs
  - crates/foundation/sw_address/src/read.rs
  - crates/foundation/sw_address/src/path.rs
  - crates/commands/sw_links/src/lasting.rs
  - crates/commands/sw_commands/src/lasting.rs
  - crates/ui/sw_timeline_ui/src/copy_link.rs
  - crates/ui/sw_areas_ui/src/menu.rs
  - crates/product/scopewright/src/links.rs
  - crates/product/scopewright/src/links/local.rs
  - crates/product/scopewright/src/link_cli.rs
  - crates/product/sw_web/src/address.rs
  - deploy/scopewright.desktop
  - deploy/scopewright.iss
  - deploy/macos/register-links.sh
tests:
  - crates/foundation/sw_address/tests/it/main.rs
  - fuzz/fuzz_targets/place.rs
  - crates/tests/sw_commands_tests/tests/it/lasting_links.rs
  - crates/ui/sw_areas_ui/tests/it/menu.rs
  - crates/ui/sw_timeline_ui/tests/it/selected.rs
  - crates/product/scopewright/tests/it/open_link.rs
  - crates/product/scopewright/tests/it/install.rs
  - crates/product/sw_launch/tests/it/installer.rs
agents:
  area: project
  can: Copy a link to a track, time and zoom of a saved project, and open it there later.
  reach: [window, scopewright LINK]
  lacks: No command makes such a link, and those of `view.link` end with the session.
  words: [share, bookmark, URL]
---

`scopewright:place?v=1&project=…&name=…&track=I2C1&at=12.4..13.1&view=12..14` is a link to a place in a recording. The docs
of the crate `sw_address` list its keys. The links of an agent (`sw:12`, AI-28) end with the session; these stay.

- Only the project's id is required. Times count on the track's own clock, so they stay right when the project is opened on
  another day; without a track they are moments on UTC.
- What a version does not know or cannot read is told, and the rest is used.
- Copy link, in the menu of a selection and of a lane, copies one with or without the project's path on this PC. A project
  never saved and the demo give none.
- `scopewright LINK` and File, Open link… open one. On the command line a link stands alone: whoever made it can add no
  option.
- A link runs nothing, saves nothing and changes no project. Its project is taken by its id from the open ones, then from
  those opened here before. The file it names is opened only after a window showed its whole path and the person agreed, and
  only when it holds that project.
- A path to a server, a device or a pipe is refused unread. After the person agreed the disk is checked too: a drive letter
  or a folder that stands for a server is refused. Where that check cannot be made, the file is not opened.
- Without its project the link says which one is missing. It waits ten minutes while the person looks for the file, and goes
  on however they open it.
- The layout of a link is offered in a message, never loaded by itself.
- The Linux install and the Windows installer have the system open `scopewright:` addresses with the app. Windows needs the
  installer once more on a PC that has the app already: an update of the app leaves the registry alone. macOS has no
  package (PLAT-5); `deploy/macos/register-links.sh` builds a small app that hands the address over. It was not tried on a
  Mac.
- A link clicked while the app runs opens a second window, which has the project to read only when the first has it open.
- In the web build (PLAT-6) the link stands after `#` in the page's address and waits for the project the person opens
  there. `?project=` names a file of the page's own server; another server and a redirect are refused. Links that a server
  shares are left for the design of sharing.
- A link to an item that came late to its track leads to its track and time: the form of a link has no name for such an item.

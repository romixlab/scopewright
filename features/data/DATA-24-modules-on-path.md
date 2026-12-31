---
id: DATA-24
title: Modules on PATH
status: wip
summary: Programs named scopewright-NAME in the folders of PATH are listed as modules, and none is started by being found.
code:
  - crates/domain/sw_programs/src/on_path.rs
  - crates/foundation/sw_paths/src/writers.rs
  - crates/foundation/sw_settings/src/exports.rs
  - crates/product/scopewright/src/export_modules.rs
  - crates/product/scopewright/src/export_modules/page.rs
tests:
  - crates/domain/sw_programs/src/tests/on_path.rs
  - crates/tests/sw_commands_tests/tests/it/export_modules/on_path.rs
  - crates/product/scopewright/tests/it/export_modules/on_path.rs
related: [DATA-14, DATA-23, FILE-15]
agents:
  inside: where the module programs that DATA-14 lists are found
---

A package manager or a person puts a module where all programs lie. The page Module programs lists it with its folder.

- Done: the search runs off the UI thread at the start, with "Look again", and after a change of the setting.
- Done: the shape file beside the program, `PROGRAM.shape`, says what it does. The person allows it by the hash of its files; a
  program signed by Scopewright needs no click.
- Done: a folder that others can write to, or whose place others can change, does not count. Nor does a relative or an empty
  entry of PATH. The page names each with the reason.
- Done: on Linux a folder that a group can write to counts where the group is the person's own, of their number and name, with
  nobody else in it and no access list on the folder.
- Done: the first of two programs with one name is listed. The modules folders go before PATH, by name and by id. The page names
  each hidden program and what hides it.
- Done: a link is followed once. The program has the link's name, and the page says where it really lies. Both folders must
  count. The answer holds for the bytes, so a link that leads elsewhere later asks again.
- Done: Scopewright's own programs and links to them are no modules.
- Done: at most 64 folders, 32,768 entries of a folder, 64 programs and 4 GiB of them are read. The page says where one is reached.
- Done: the setting `exports.path_programs` switches it off, on the same page.
- Done: agents and scripts read which programs wait in `session.exports.modules` and `data.importers`. No command allows one.
- Left: a program without a shape file can't be allowed. To ask it for its shape after a yes needs a confined start for that
  in eventfull. The page lists it with the reason.
- Left: no command names the folder of a program, the hidden programs or the folders that do not count.
- Left: members of a group that only a directory service knows are not seen, nor are the access lists of macOS.
- Left: Windows keeps rights that are not read. There only folders in the person's profile, in Program Files and those of Windows
  itself count.

---
id: AI-9
title: Agent file reach
status: done
summary: The file commands (open, save as, export, import) pass an agent's paths through `sw_actors::confine`; a person's path is used as given.
code:
  - crates/foundation/sw_settings/src/agents.rs
  - crates/commands/sw_layout_commands/src/layouts/mod.rs
  - crates/commands/sw_commands/src/project.rs
  - crates/domain/sw_actors/src/paths.rs
  - crates/domain/sw_agent/src/presets.rs
  - crates/commands/sw_commands/src/reaching.rs
  - crates/foundation/sw_settings/src/lib.rs
agents:
  inside: which folders an agent may read and write, told when a path is refused
---

An agent's relative path lies in the app's folder for the command. Two settings say how far an agent and its scripts
reach (`sw_settings/src/agents.rs`), also those of an agent on another PC (AI-32):

- `agents.read_anywhere`, on by default: an agent opens any file the user can read, a project, a sound file or a
  layout to import. Off, it reads only inside the app's folders. An agent on another PC asks the person before each file
  outside them also while it is on (AI-32).
- `agents.write_anywhere`, off by default: a save as and an export stay inside the app's folders. An absolute
  path, a `..` or a link out of the folder, also one that leads nowhere, is refused. On, it writes anywhere.
- A project, an export, a layout or a picture that an agent or a script writes has the extension of its format, and no
  part of its path begins with a dot, whatever the settings (`sw_actors/src/paths.rs`).
- A file that the program of an agent reads as its instructions, such as `CLAUDE.md` or `AGENTS.md`, asks the person each
  time an agent or a script writes it, whatever was granted. The names are beside the presets
  (`sw_agent/src/presets.rs`), compared without letter case, also where a link has one or leads to one. The question shows
  the whole path. Only an export can have such a name (`sw_commands/src/reaching.rs`).
- The section is used whole or not at all: one that a project file sets, or with a key this version does not know,
  is held, and an agent then reads and writes only inside the app's folders.
- Layout export and import use the layouts folder (`sw_layout_commands/src/layouts/mod.rs`), sound files the sounds folder,
  then the projects folder where only that one holds the file (`sw_sound_commands/src/sound/mod.rs`).
- Project open and save-as use `<data>/projects`; a path without an extension gets `.wwt`. Without
  `agents.read_anywhere`, a project that refers to a project outside the folder (eventfull run references) does
  not open for an agent. The untitled projects stay out of an agent's reach whatever the settings: they hold other
  sessions' unsaved data (`sw_commands/src/project.rs`). A save writes the file the project was opened from.
- Tests: `sw_actors/src/paths.rs`, `sw_settings/src/lib.rs`,
  `sw_commands_tests/tests/it/{project,sound,layouts,files}.rs`,
  `sw_commands_tests/tests/it/export_modules/named.rs`.
